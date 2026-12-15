// SPDX-License-Identifier: Apache-2.0
//! Host-side byte observation and fixture transport, not model business logic.
use regen_core::{BindingStorage, sha256};
use regen_state::{Observations, bundle, example, logo, wire};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
#[cfg(feature = "diagram-palette")]
#[path = "support/diagram_palette_prepare.rs"]
mod diagram_palette_prepare;
#[cfg(feature = "four-part")]
#[path = "support/four_part_prepare.rs"]
mod four_part_prepare;
#[cfg(any(feature = "four-part", feature = "diagram-palette"))]
#[path = "support/model_sources.rs"]
mod model_sources;
mod support;
fn capacity_args(
    args: &[String],
) -> Result<(regen_state::capacity::CapacityProfile, &[String]), Box<dyn std::error::Error>> {
    use regen_state::capacity::CapacityProfile;
    if args.first().is_some_and(|arg| arg == "--capacity-profile") {
        let profile = args
            .get(1)
            .ok_or("--capacity-profile requires an explicit profile ID")?;
        Ok((CapacityProfile::from_id(profile)?, &args[2..]))
    } else {
        Ok((CapacityProfile::BoundedV1, args))
    }
}
fn binding(id: &str, bytes: &[u8]) -> regen_core::Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}
fn source_files(root: &Path, relative: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        if entry.file_type()?.is_symlink() {
            return Err(std::io::Error::other("source symlink rejected"));
        }
        if entry.file_type()?.is_dir() {
            source_files(root, &path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}
fn source_bundle(root: &Path) -> std::io::Result<Vec<u8>> {
    let mut files = vec![
        PathBuf::from("Cargo.toml"),
        PathBuf::from("Cargo.lock"),
        PathBuf::from("rust-toolchain.toml"),
    ];
    source_files(root, Path::new("crates/regen-core"), &mut files)?;
    source_files(root, Path::new("crates/regen-formats"), &mut files)?;
    source_files(root, Path::new("crates/regen-state"), &mut files)?;
    files.sort();
    let mut out = b"regen.example.source-bundle/1\n".to_vec();
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for path in files {
        let name = path
            .to_str()
            .ok_or_else(|| std::io::Error::other("non-UTF8 source path"))?;
        let bytes = fs::read(root.join(&path))?;
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}
fn prepare(args: &[String], logo_model: bool) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 4 {
        return Err("prepare ROOT TOOLCHAIN_OBSERVATION WASM_MODULE OUTPUT_DIRECTORY".into());
    }
    let root = Path::new(&args[0]);
    let output = Path::new(&args[3]);
    let source = source_bundle(root)?;
    let toolchain = fs::read(&args[1])?;
    let native = fs::read(env::current_exe()?)?;
    let wasm = fs::read(&args[2])?;
    let deps = fs::read(root.join("Cargo.lock"))?;
    let (model_id, schema_prefix, numeric_id, model, state, command, projection, snapshot, numeric) =
        if logo_model {
            (
                "regen.logo.cut-aperture",
                "urn:regen:logo",
                "regen.logo.integer-policy",
                logo::MODEL,
                logo::STATE_SCHEMA,
                logo::COMMAND_SCHEMA,
                logo::PROJECTION_SCHEMA,
                logo::SNAPSHOT_SCHEMA,
                logo::NUMERIC,
            )
        } else {
            (
                "regen.example.two-channel",
                "urn:regen:example",
                "regen.example.integer-policy",
                example::MODEL,
                example::STATE_SCHEMA,
                example::COMMAND_SCHEMA,
                example::PROJECTION_SCHEMA,
                example::SNAPSHOT_SCHEMA,
                example::NUMERIC,
            )
        };
    let identity = wire::Identity {
        model: binding(model_id, model)?,
        state_schema: binding(&format!("{schema_prefix}:state:1"), state)?,
        command_schema: binding(&format!("{schema_prefix}:command:1"), command)?,
        projection_schema: binding(&format!("{schema_prefix}:projection:1"), projection)?,
        snapshot_schema: binding(&format!("{schema_prefix}:snapshots:1"), snapshot)?,
        source: Some(wire::BytesIdentity::capture(&source)),
        toolchain: Some(binding("regen.example.toolchain", &toolchain)?),
        native_provider: Some(binding("regen.example.native-provider", &native)?),
        wasm_module: Some(wire::BytesIdentity::capture(&wasm)),
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding(numeric_id, numeric)?,
        dependency_inventory: Some(wire::BytesIdentity::capture(&deps)),
    };
    identity.validate()?;
    if logo_model {
        fs::create_dir(output)?;
    } else {
        fs::create_dir_all(output)?;
    }
    for (name, bytes) in [
        ("source.bundle", source.as_slice()),
        ("toolchain.txt", toolchain.as_slice()),
        ("native.bin", native.as_slice()),
        ("model.wasm", wasm.as_slice()),
        ("Cargo.lock", deps.as_slice()),
        ("model.json", model),
        ("state.schema.json", state),
        ("command.schema.json", command),
        ("projection.schema.json", projection),
        ("snapshot.schema.json", snapshot),
        ("numeric.json", numeric),
        ("common.schema.json", regen_core::COMMON_SCHEMA_BYTES),
    ] {
        fs::write(output.join(name), bytes)?;
    }
    fs::write(
        output.join("identity.json"),
        serde_json::to_vec_pretty(&identity)?,
    )?;
    if logo_model {
        let state = serde_json::to_vec(&logo::State::default())?;
        fs::write(output.join("initial-state.json"), &state)?;
        let call = support::input(
            &identity,
            regen_state::contracts::ModelCallOperation::Project,
            &state,
            None,
            None,
        )?;
        let result = bundle::evaluate(&call, &identity)?;
        let report = support::result(&result)?;
        if report.disposition != "completed" {
            return Err("initial logo projection did not complete".into());
        }
        let projection = support::emitted(&result, "projection")?
            .ok_or("initial logo projection payload missing")?;
        fs::write(output.join("initial-projection.json"), projection)?;
        fs::write(output.join("initial-call.bin"), call)?;
        fs::write(output.join("initial-result.bin"), result)?;
    }
    Ok(())
}
fn observed(directory: &Path, identity: &wire::Identity) -> Result<(), Box<dyn std::error::Error>> {
    let read = |p: &str| fs::read(directory.join(p));
    let model = read("model.json")?;
    let state = read("state.schema.json")?;
    let command = read("command.schema.json")?;
    let projection = read("projection.schema.json")?;
    let snapshot = read("snapshot.schema.json")?;
    let source = read("source.bundle")?;
    #[cfg(any(feature = "four-part", feature = "diagram-palette"))]
    if matches!(
        identity.model.id(),
        "regen.four-part" | "regen.diagram-palette-studio"
    ) && !model_sources::verify(&source)
    {
        return Err(
            "source observation differs from the compiled model/render source closure".into(),
        );
    }
    let toolchain = read("toolchain.txt")?;
    let native = fs::read(env::current_exe()?)?;
    let native_copy = read("native.bin")?;
    if native != native_copy {
        return Err("running native artifact differs from admitted provider".into());
    }
    let wasm = read("model.wasm")?;
    let numeric = read("numeric.json")?;
    let deps = read("Cargo.lock")?;
    Observations {
        model: &model,
        state_schema: &state,
        command_schema: &command,
        projection_schema: &projection,
        snapshot_schema: &snapshot,
        source: &source,
        toolchain: &toolchain,
        native_provider: &native,
        wasm_module: Some(&wasm),
        numeric_policy: &numeric,
        dependency_inventory: &deps,
    }
    .verify(identity)?;
    Ok(())
}
fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (capacity, args) = capacity_args(args)?;
    if args.len() != 3 {
        return Err("run [--capacity-profile ID] IDENTITY_JSON INPUT_BUNDLE OUTPUT_BUNDLE".into());
    }
    let path = Path::new(&args[0]);
    let identity: wire::Identity = wire::decode(&fs::read(path)?)?;
    observed(path.parent().ok_or("identity directory")?, &identity)?;
    let input = fs::read(&args[1])?;
    match bundle::evaluate_with_profile(&input, &identity, capacity) {
        Ok(output) => {
            fs::write(&args[2], output)?;
            println!("status=0");
            Ok(())
        }
        Err(error) => {
            eprintln!("status={} {error}", bundle::status(&error) as i32);
            Err(error.into())
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    operation: i32,
    status: i32,
    input: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected: Option<String>,
}
const MAX_CASE_MANIFEST: u64 = 1_048_576;
const MAX_FIXTURE_CASES: usize = 2048;
fn manifest_bytes(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_CASE_MANIFEST {
        return Err("fixture case-manifest byte bound".into());
    }
    let mut bytes = vec![0; metadata.len() as usize];
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0])? != 0 {
        return Err("fixture case-manifest changed during capture".into());
    }
    Ok(bytes)
}
fn admit_cases(
    bytes: &[u8],
    pin: &str,
    count: usize,
) -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    if !regen_core::valid_digest(pin) || !(1..=MAX_FIXTURE_CASES).contains(&count) {
        return Err("independent case-manifest pin and exact bounded count required".into());
    }
    if bytes.len() as u64 > MAX_CASE_MANIFEST || sha256(bytes) != pin {
        return Err("fixture case-manifest pin".into());
    }
    let cases: Vec<Case> = wire::decode(bytes)?;
    if cases.len() != count {
        return Err("exact fixture count".into());
    }
    let file = |name: &str| {
        !name.is_empty()
            && name.as_bytes()[0].is_ascii_alphanumeric()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let mut names = std::collections::HashSet::with_capacity(count);
    for case in &cases {
        if !file(&case.name)
            || !names.insert(case.name.as_str())
            || !(1..=5).contains(&case.operation)
            || !(0..=5).contains(&case.status)
            || !file(&case.input)
            || if case.status == 0 {
                !case.expected.as_deref().is_some_and(file)
            } else {
                case.expected.is_some()
            }
        {
            return Err("fixture metadata or duplicate name".into());
        }
    }
    Ok(cases)
}
fn check(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (capacity, args) = capacity_args(args)?;
    if args.len() != 4 {
        return Err("check [--capacity-profile ID] IDENTITY_JSON CASE_DIRECTORY CASE_MANIFEST_SHA256 CASE_COUNT".into());
    }
    let count: usize = args[3].parse()?;
    if count.to_string() != args[3] {
        return Err("exact case count spelling".into());
    }
    let directory = Path::new(&args[1]);
    let manifest_path = directory.join("cases.json");
    let original = manifest_bytes(&manifest_path)?;
    let cases = admit_cases(&original, &args[2], count)?;
    // No identity/model observation or named case is read until corpus admission.
    let identity_path = Path::new(&args[0]);
    let identity_bytes = fs::read(identity_path)?;
    let identity: wire::Identity = wire::decode(&identity_bytes)?;
    observed(
        identity_path.parent().ok_or("identity directory")?,
        &identity,
    )?;
    for case in cases {
        let input = fs::read(directory.join(&case.input))?;
        let actual = bundle::evaluate_with_profile(&input, &identity, capacity);
        match actual {
            Ok(bytes) => {
                assert_eq!(case.status, 0, "{}", case.name);
                assert_eq!(
                    bytes,
                    fs::read(directory.join(case.expected.ok_or("missing expected output")?))?,
                    "{}",
                    case.name
                );
            }
            Err(error) => assert_eq!(bundle::status(&error) as i32, case.status, "{}", case.name),
        }
        println!(
            "{} opcode={} status={}",
            case.name, case.operation, case.status
        );
    }
    if manifest_bytes(&manifest_path)? != original || fs::read(identity_path)? != identity_bytes {
        return Err("fixture identity or case-manifest changed during qualification".into());
    }
    println!("case_manifest_sha256={} case_count={count}", args[2]);
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (command, rest) = args.split_first().ok_or(
        "prepare/prepare-logo/prepare-four-part/prepare-diagram-palette/run/check required",
    )?;
    match command.as_str() {
        "prepare" => prepare(rest, false),
        "prepare-logo" => prepare(rest, true),
        #[cfg(feature = "four-part")]
        "prepare-four-part" => four_part_prepare::prepare(rest),
        #[cfg(feature = "diagram-palette")]
        "prepare-diagram-palette" => diagram_palette_prepare::prepare(rest),
        "run" => run(rest),
        "check" => check(rest),
        _ => Err("unknown command".into()),
    }
}

#[cfg(test)]
mod corpus_tests {
    use super::*;
    const ORIGINAL: &[u8] = br#"[{"name":"meaningful-left","operation":2,"status":0,"input":"left.in","expected":"left.expected"},{"name":"reject","operation":1,"status":1,"input":"reject.in","expected":null}]"#;

    #[test]
    fn exact_manifest_bytes_and_count_are_independent_inputs() {
        let pin = sha256(ORIGINAL);
        assert_eq!(admit_cases(ORIGINAL, &pin, 2).unwrap().len(), 2);
        for (hash, count) in [
            ("", 2),
            ("A", 2),
            (pin.as_str(), 0),
            (pin.as_str(), 1),
            (pin.as_str(), 3),
            (pin.as_str(), 2049),
        ] {
            assert!(admit_cases(ORIGINAL, hash, count).is_err());
        }
        for candidate in [
            br#"[{"name":"meaningful-left","operation":2,"status":0,"input":"left.in","expected":"left.expected"}]"#.as_slice(),
            br#"[{"name":"replacement","operation":2,"status":0,"input":"left.in","expected":"left.expected"},{"name":"reject","operation":1,"status":1,"input":"reject.in","expected":null}]"#,
            &ORIGINAL[..ORIGINAL.len() - 1],
        ] {
            assert!(admit_cases(candidate, &pin, 2).err().unwrap().to_string().contains("case-manifest pin"));
        }
        for candidate in [
            br#"[{"name":"a","name":"b","operation":1,"status":1,"input":"a.in","expected":null}]"#
                .as_slice(),
            br#"[{"name":"a","operation":1,"status":1,"input":"a.in"}]"#,
            br#"[{"name":"a","operation":1,"status":0,"input":"a.in","expected":null}]"#,
            br#"[{"name":"a","operation":99,"status":1,"input":"a.in","expected":null}]"#,
        ] {
            assert!(admit_cases(candidate, &sha256(candidate), 1).is_err());
        }
    }

    #[test]
    fn mismatched_manifest_refuses_before_identity_or_case_reads() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("regen-corpus-{}-{unique}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("cases.json"), ORIGINAL).unwrap();
        // Neither the identity nor any named input/expected file exists.
        let result = check(&[
            root.join("absent-identity.json").to_str().unwrap().into(),
            root.to_str().unwrap().into(),
            sha256(b"independent original manifest"),
            "2".into(),
        ]);
        fs::remove_dir_all(&root).unwrap();
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("case-manifest pin")
        );
    }
}
