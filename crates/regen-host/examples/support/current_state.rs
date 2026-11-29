// SPDX-License-Identifier: Apache-2.0
//! Explicit local administration of one caller-selected persistent current-state store.
use crate::support;
use regen_core::{Error, NeverCancel, Result};
use regen_host::{
    Issuer, Limits,
    backend::Store,
    file::{FileStore, Format, Root},
    time::SystemClock,
};
use regen_state::{
    example,
    store::{Head, MutationReceipt},
    wire,
};
use serde::Serialize;
use std::{collections::BTreeMap, ffi::OsString, io::Write, path::PathBuf};

#[derive(Serialize)]
struct ReadObservation<'a> {
    head: &'a Head,
    state: example::State,
    receipts: &'a [MutationReceipt],
    continuity: &'static str,
}

pub const USAGE: &str = "usage: current_state <init|read|export|import> --backend <json|yaml|sqlite> --root EXISTING_EXCLUSIVE_ROOT --workspace ID --toolchain-observation FILE --boot-id FILE --generation-id FILE [OPERATION_OPTIONS]
  init   --empty --quiescent --epoch ID --lineage ID --state STATE_JSON
  read   [--anchor HEAD_JSON]
  export --quiescent --expected-head HEAD_JSON
  import --quiescent --expected-head HEAD_JSON --source EXPORT_JSON --epoch ID --lineage ID
stdout: init/import exact head JSON; read head/state/receipts/continuity JSON; export exact Host::export JSON.
Memory cannot be reopened and is not an available backend. See regen-host/README.md for authority and observation requirements.";

enum Operation {
    Init {
        epoch: String,
        lineage: String,
        state: Vec<u8>,
    },
    Read {
        anchor: Option<Head>,
    },
    Export {
        expected: Head,
    },
    Import {
        expected: Head,
        source: Vec<u8>,
        epoch: String,
        lineage: String,
    },
}
struct Options {
    backend: String,
    root: PathBuf,
    workspace: String,
    toolchain: PathBuf,
    boot: PathBuf,
    generation: PathBuf,
    operation: Operation,
}
fn usage(message: &str) -> Error {
    Error::invalid("usage", format!("{message}\n{USAGE}"))
}
fn take(options: &mut BTreeMap<String, OsString>, name: &str) -> Result<OsString> {
    options
        .remove(name)
        .ok_or_else(|| usage(&format!("missing {name}")))
}
fn text(options: &mut BTreeMap<String, OsString>, name: &str) -> Result<String> {
    take(options, name)?
        .into_string()
        .map_err(|_| usage("UTF-8 text required"))
}
fn head(options: &mut BTreeMap<String, OsString>, workspace: &str) -> Result<Head> {
    let bytes = support::read_observation(
        &PathBuf::from(take(options, "--expected-head")?),
        Limits::default().envelope_bytes,
    )?;
    decode_head(&bytes, workspace)
}
fn decode_head(bytes: &[u8], workspace: &str) -> Result<Head> {
    let head: Head = wire::decode(bytes)?;
    head.validate()?;
    if head.workspace != workspace {
        return Err(usage("head belongs to a different workspace"));
    }
    Ok(head)
}
impl Options {
    fn parse(args: Vec<OsString>) -> Result<Self> {
        let mut args = args.into_iter();
        let operation = args
            .next()
            .ok_or_else(|| usage("operation required"))?
            .into_string()
            .map_err(|_| usage("UTF-8 operation required"))?;
        let mut options = BTreeMap::new();
        // No positional shortcuts, duplicate options, implicit heads or backend fallbacks.
        while let Some(key) = args.next() {
            let key = key
                .into_string()
                .map_err(|_| usage("UTF-8 option required"))?;
            if !matches!(
                key.as_str(),
                "--backend"
                    | "--root"
                    | "--workspace"
                    | "--toolchain-observation"
                    | "--boot-id"
                    | "--generation-id"
                    | "--empty"
                    | "--quiescent"
                    | "--epoch"
                    | "--lineage"
                    | "--state"
                    | "--anchor"
                    | "--expected-head"
                    | "--source"
            ) {
                return Err(usage(&format!("unknown option {key}")));
            }
            let value = if matches!(key.as_str(), "--empty" | "--quiescent") {
                OsString::new()
            } else {
                let value = args
                    .next()
                    .ok_or_else(|| usage(&format!("missing value for {key}")))?;
                if value.to_str().is_some_and(|v| v.starts_with("--")) {
                    return Err(usage(&format!("missing value for {key}")));
                }
                value
            };
            if options.insert(key, value).is_some() {
                return Err(usage("duplicate option"));
            }
        }
        let backend = text(&mut options, "--backend")?;
        match backend.as_str() {
            "json" => {}
            "yaml" if cfg!(feature = "yaml") => {}
            "sqlite" if cfg!(feature = "sqlite") => {}
            "memory" => return Err(usage("memory is ephemeral; reopening is not supported")),
            _ => return Err(usage("backend unavailable in this build")),
        }
        let root = PathBuf::from(take(&mut options, "--root")?);
        let workspace = text(&mut options, "--workspace")?;
        if !regen_core::valid_id(&workspace) {
            return Err(usage("invalid workspace ID"));
        }
        let toolchain = PathBuf::from(take(&mut options, "--toolchain-observation")?);
        let boot = PathBuf::from(take(&mut options, "--boot-id")?);
        let generation = PathBuf::from(take(&mut options, "--generation-id")?);
        if operation != "read" {
            take(&mut options, "--quiescent")?;
        }
        let operation = match operation.as_str() {
            "init" => {
                take(&mut options, "--empty")?;
                let epoch = text(&mut options, "--epoch")?;
                let lineage = text(&mut options, "--lineage")?;
                let state = support::read_observation(
                    &PathBuf::from(take(&mut options, "--state")?),
                    Limits::default().state_bytes,
                )?;
                Operation::Init {
                    epoch,
                    lineage,
                    state,
                }
            }
            "read" => {
                let anchor = options
                    .remove("--anchor")
                    .map(|path| {
                        let bytes = support::read_observation(
                            &PathBuf::from(path),
                            Limits::default().envelope_bytes,
                        )?;
                        decode_head(&bytes, &workspace)
                    })
                    .transpose()?;
                Operation::Read { anchor }
            }
            "export" => Operation::Export {
                expected: head(&mut options, &workspace)?,
            },
            "import" => {
                let expected = head(&mut options, &workspace)?;
                let source = support::read_observation(
                    &PathBuf::from(take(&mut options, "--source")?),
                    Limits::default().envelope_bytes,
                )?;
                let epoch = text(&mut options, "--epoch")?;
                let lineage = text(&mut options, "--lineage")?;
                Operation::Import {
                    expected,
                    source,
                    epoch,
                    lineage,
                }
            }
            _ => return Err(usage("unknown operation")),
        };
        if !options.is_empty() {
            return Err(usage("option not applicable to this operation"));
        }
        Ok(Self {
            backend,
            root,
            workspace,
            toolchain,
            boot,
            generation,
            operation,
        })
    }
}

fn native_error(mut failure: regen_host::backend::Failure) -> Error {
    // Retain the native disposition/code/offset and expose uncertain phase and pending
    // candidate/prior information without retrying or flattening a post-write failure.
    failure.error.message = format!(
        "{}; phase: {:?}; pending: {:?}",
        failure.error.message, failure.phase, failure.pending
    );
    failure.error
}

fn execute<B: Store>(
    store: B,
    options: &Options,
    prepared: &support::Prepared,
    clock: &SystemClock,
    auth: &support::LocalAuthority,
) -> Result<Vec<u8>> {
    prepared.with_host(&store, auth, clock, auth.issuer.clone(), Limits::default(), |host| {
        match &options.operation {
            Operation::Init { epoch, lineage, state } => {
                let head = host.initialize(regen_host::Initialization {
                    workspace: &options.workspace,
                    epoch,
                    lineage,
                    model: prepared.identity.clone(),
                    media_type: "application/json",
                    state,
                    sync_profile: support::binding(
                        "regen.example.selected-native-sync",
                        b"selected cooperating native lock, sync, replace/commit, directory sync and exact readback; OS limitations apply",
                    ),
                }, &NeverCancel).map_err(native_error)?;
                regen_state::metadata_json(&head)
            }
            Operation::Read { anchor } => {
                let stored = host.read(&options.workspace, anchor.as_ref(), &NeverCancel).map_err(native_error)?;
                let state = wire::decode(&stored.state_payload.bytes(host.limits.state_bytes)?)?;
                serde_json::to_vec(&ReadObservation {
                    head: &stored.envelope.head,
                    state,
                    receipts: &stored.envelope.receipts,
                    continuity: if anchor.is_some() { "caller-supplied-anchor-checked" } else { "cold-read-no-independent-anchor" },
                }).map_err(wire::json_error)
            }
            Operation::Export { expected } => host.export(&options.workspace, expected, true, &NeverCancel).map_err(native_error),
            Operation::Import { expected, source, epoch, lineage } => {
                let head = host.import(source, expected, epoch, lineage, true, &NeverCancel).map_err(native_error)?;
                regen_state::metadata_json(&head)
            }
        }
    })?
}

pub fn run(
    args: Vec<OsString>,
    output: &mut dyn Write,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    if args.len() == 1 && args[0] == "--help" {
        writeln!(output, "{USAGE}")?;
        return Ok(());
    }
    let options = Options::parse(args)?;
    let root = Root::authorize(&options.root)?;
    let toolchain = support::read_observation(&options.toolchain, 1_048_576)?;
    let prepared = support::Prepared::new(&toolchain)?;
    let issuer = Issuer {
        boot: std::str::from_utf8(&support::read_observation(&options.boot, 130)?)?
            .trim()
            .into(),
        generation: std::str::from_utf8(&support::read_observation(&options.generation, 130)?)?
            .trim()
            .into(),
    };
    issuer.validate()?;
    let auth = support::LocalAuthority::new(issuer);
    let clock = SystemClock::default();
    let bytes = match options.backend.as_str() {
        "json" => execute(
            FileStore::new(root, Format::Json),
            &options,
            &prepared,
            &clock,
            &auth,
        )?,
        #[cfg(feature = "yaml")]
        "yaml" => execute(
            FileStore::new(root, Format::Yaml),
            &options,
            &prepared,
            &clock,
            &auth,
        )?,
        #[cfg(feature = "sqlite")]
        "sqlite" => {
            let store = regen_host::sqlite::Sqlite::new(root);
            if matches!(&options.operation, Operation::Init { .. }) {
                let budget = regen_host::time::Budget::new(&clock, &NeverCancel, 5000, 2000)?;
                store
                    .migrate_empty_v0(true, &Limits::default(), &budget)
                    .map_err(native_error)?;
            }
            execute(store, &options, &prepared, &clock, &auth)?
        }
        _ => return Err(usage("backend unavailable in this build").into()),
    };
    // In particular, export bytes are not reconstructed, wrapped or newline-terminated.
    output.write_all(&bytes)?;
    Ok(())
}
