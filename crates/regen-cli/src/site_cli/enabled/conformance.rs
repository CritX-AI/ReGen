// SPDX-License-Identifier: Apache-2.0
//! Capture the actual Summary build's contracts without requesting a complete record.
use super::{Args, Error, Result, Value, build};
use regen_core::capacity::SiteCapacity;
use regen_core::contracts::{BuildPlan, Disposition, Invocation};
use regen_core::{CommonContract, evidence};
use std::cell::{Cell, RefCell};
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

const PAGES: usize = 16_384;
thread_local! {
    static ARTIFACTS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static OBSERVED_OPEN_STREAMS: Cell<Option<u64>> = const { Cell::new(None) };
    static PROBE_SINK_STREAMS: Cell<bool> = const { Cell::new(false) };
    static SINK_ADMITTED_STREAMS: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(super) fn reset_observed_open_streams() {
    OBSERVED_OPEN_STREAMS.set(None);
    SINK_ADMITTED_STREAMS.set(None);
}

pub(super) fn observed_open_streams() -> Option<u64> {
    OBSERVED_OPEN_STREAMS.get()
}

pub(super) fn set_probe_sink_open_streams(enabled: bool) {
    PROBE_SINK_STREAMS.set(enabled);
    if enabled {
        SINK_ADMITTED_STREAMS.set(None);
    }
}

pub(super) fn sink_admitted_streams() -> Option<u64> {
    SINK_ADMITTED_STREAMS.get()
}

pub(super) fn probing_sink_open_streams() -> bool {
    PROBE_SINK_STREAMS.get()
}

/// Wraps the real `StagingSink` and holds opened streams across `end()` calls
/// so `SiteProvider`'s real declarations hit `StagingSink`'s `open_streams`
/// ceiling directly.
pub(super) struct ProbingSink<'a> {
    inner: &'a mut dyn regen_core::OutputSink,
    admitted: u64,
}

impl<'a> ProbingSink<'a> {
    pub(super) fn new(inner: &'a mut dyn regen_core::OutputSink) -> Self {
        Self { inner, admitted: 0 }
    }

    pub(super) fn record(&self) {
        SINK_ADMITTED_STREAMS.set(Some(self.admitted));
    }
}

impl regen_core::OutputSink for ProbingSink<'_> {
    fn begin(
        &mut self,
        declaration: &regen_core::contracts::OutputDeclaration<'_>,
    ) -> std::result::Result<regen_core::StreamHandle, regen_core::SinkError> {
        let handle = self.inner.begin(declaration)?;
        self.admitted += 1;
        Ok(handle)
    }

    fn write(
        &mut self,
        stream: regen_core::StreamHandle,
        bytes: &[u8],
    ) -> std::result::Result<(), regen_core::SinkError> {
        self.inner.write(stream, bytes)
    }

    fn end(
        &mut self,
        _stream: regen_core::StreamHandle,
    ) -> std::result::Result<(), regen_core::SinkError> {
        // Hold the stream open on the inner StagingSink so the next declaration
        // tests concurrent open_streams admission.
        Ok(())
    }

    fn diagnostic(
        &mut self,
        diagnostic: &regen_core::contracts::Diagnostic<'_>,
    ) -> std::result::Result<(), regen_core::SinkError> {
        self.inner.diagnostic(diagnostic)
    }
}

fn capture(name: &str, write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<()> {
    ARTIFACTS.with_borrow(|artifacts| {
        let Some(directory) = artifacts else {
            return Ok(());
        };
        let path = directory.join(name);
        let result = (|| {
            let mut file = BufWriter::new(
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?,
            );
            write(&mut file)?;
            file.flush()
        })();
        result.map_err(|error| {
            Error::new(
                Disposition::ProtocolError,
                "site_conformance_io",
                format!("{}: {error}", path.display()),
            )
        })
    })
}

pub(super) fn plan(bytes: &[u8], plan: &BuildPlan<'_>) -> Result<()> {
    capture("plan.json", |file| {
        let capacity = SiteCapacity::BoundedV2.limits();
        assert!(plan.limits.open_streams <= capacity.open_streams);
        assert_eq!(
            *plan.limits,
            regen_core::contracts::Limits {
                open_streams: plan.limits.open_streams,
                ..capacity
            }
        );
        assert_eq!(plan.destinations.len(), PAGES);
        assert!(matches!(plan.nodes, [node] if node.resources.resources.len() > PAGES));
        file.write_all(bytes)
    })
}

pub(super) fn invocation(invocation: &Invocation<'_>) -> Result<()> {
    OBSERVED_OPEN_STREAMS.set(Some(invocation.limits.open_streams));
    capture("invocation.json", |file| {
        assert_eq!(invocation.contract_major.contract(), CommonContract::V2);
        assert_eq!(invocation.expected_outputs.len(), PAGES);
        assert!(invocation.resources.resources.len() > PAGES);
        serde_json::to_writer(file, invocation).map_err(io::Error::from)
    })
}

pub(super) fn inventory(generation: &build::AcceptedGeneration) -> Result<()> {
    capture("inventory.json", |file| {
        generation.with_inventory(|inventory| {
            assert_eq!(inventory.entries.len(), PAGES);
            serde_json::to_writer(file, inventory).map_err(io::Error::from)
        })
    })
}

#[test]
#[ignore = "release capacity gate; run scripts/measure-site-capacity.py --case conformance"]
fn summary_at_bounded_page_ceiling() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::var("REGEN_CAPACITY_CONFORMANCE_ROOT")?;
    let artifacts = PathBuf::from(
        std::env::var_os("REGEN_CAPACITY_CONFORMANCE_ARTIFACTS")
            .ok_or("run scripts/measure-site-capacity.py with the release regen test executable")?,
    );
    let args = Args::parse(vec![
        "run".into(),
        "--root".into(),
        root.clone(),
        "--evidence".into(),
        "summary".into(),
    ])?;
    ARTIFACTS.set(Some(artifacts.clone()));
    let result = crate::execute(&args);
    ARTIFACTS.set(None);
    let (result, code) = result?;
    assert_eq!(code, 0, "{result}");

    let summary = fs::read(PathBuf::from(root).join(".regen/runs/out/regen-summary.json"))?;
    assert_eq!(evidence::Summary::operation(&summary)?, "regen.site");
    let summary_value: Value = serde_json::from_slice(&summary)?;
    // The host's fixed sitemap is installed and bound by the summary, but is
    // outside the provider's page plan and output inventory.
    assert_eq!(
        summary_value
            .pointer("/outputs/count")
            .and_then(Value::as_u64),
        Some(PAGES as u64 + 1)
    );
    fs::write(artifacts.join("regen-summary.json"), &summary)?;
    println!("validated regen-summary.json against regen.run-summary/1");

    let limits = SiteCapacity::BoundedV2.limits();
    for (name, definition) in [
        ("plan.json", "BuildPlan"),
        ("invocation.json", "Invocation"),
        ("inventory.json", "OutputInventory"),
    ] {
        let schema = format!(
            r#"{{"$ref":"{}#/$defs/{definition}"}}"#,
            CommonContract::V2.id()
        );
        let bytes = fs::read(artifacts.join(name))?;
        build::validate_report_schema(schema.as_bytes(), &bytes, &limits)
            .map_err(|error| format!("{name} against {definition}: {error}"))?;
        println!(
            "validated {name} against {}#/$defs/{definition}",
            CommonContract::V2.id()
        );
    }
    Ok(())
}
