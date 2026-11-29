// SPDX-License-Identifier: Apache-2.0
//! Explicit finite Boolean experiment fixture, not a qualification or authority.
//! Observe the actual executing package and export original native bytes to one
//! NEW directory. No original report, disposition or schema is rewritten.
#[path = "support/receipt.rs"]
mod receipt;
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, BorrowedReader, Error, Result, StreamHasher,
    contracts::Disposition,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
#[derive(Serialize)]
struct Mapping<'a> {
    path: String,
    artifact: &'a ArtifactStorage,
}
#[derive(Serialize)]
struct Index<'a> {
    format: &'static str,
    report: &'a str,
    manifest: &'a str,
    invocation: &'a str,
    artifacts: &'a [Mapping<'a>],
}
fn io(error: std::io::Error) -> Error {
    Error::new(Disposition::ProviderError, "fixture_io", error.to_string())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    file.write_all(bytes).map_err(io)
}
struct Reader<'a> {
    direct: BorrowedReader<'a>,
    original: &'a dyn ArtifactReader,
}
impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        artifact: &regen_core::contracts::ArtifactRef<'_>,
        offset: u64,
        bytes: &mut [u8],
    ) -> std::result::Result<usize, regen_core::ReadError> {
        match self.direct.read_at(artifact, offset, bytes) {
            Err(regen_core::ReadError::UnknownHandle) => {
                self.original.read_at(artifact, offset, bytes)
            }
            result => result,
        }
    }
}
fn write_bound(path: &Path, artifact: &ArtifactStorage, reader: &dyn ArtifactReader) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    let mut buffer = [0u8; 65536];
    let mut digest = StreamHasher::default();
    artifact.with_view(|reference| {
        let mut offset = 0u64;
        while offset < artifact.len() {
            let requested = (artifact.len() - offset).min(buffer.len() as u64) as usize;
            let count = reader
                .read_at(reference, offset, &mut buffer[..requested])
                .map_err(|error| Error::missing(format!("original fixture read: {error:?}")))?;
            if count == 0 || count > requested {
                return Err(Error::invalid(
                    "fixture_read",
                    "original artifact reader ended inconsistently",
                ));
            }
            digest.update(&buffer[..count]);
            file.write_all(&buffer[..count]).map_err(io)?;
            offset += count as u64;
        }
        let mut probe = [0u8; 1];
        if reader
            .read_at(reference, offset, &mut probe)
            .map_err(|error| Error::missing(format!("original fixture EOF probe: {error:?}")))?
            != 0
        {
            return Err(Error::invalid(
                "fixture_changed",
                "original artifact grew after declared length",
            ));
        }
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let expected = artifact.digest().as_bytes();
        let actual = digest.finish_bytes();
        if expected.len() != 64
            || actual.iter().enumerate().any(|(index, byte)| {
                expected[index * 2] != HEX[(byte >> 4) as usize]
                    || expected[index * 2 + 1] != HEX[(byte & 15) as usize]
            })
        {
            return Err(Error::invalid(
                "fixture_changed",
                "emitted original artifact digest differs from native metadata",
            ));
        }
        Ok(())
    })
}
fn export(receipt: receipt::Receipt<'_>, output: &Path) -> Result<()> {
    let disposition = receipt.verify()?.disposition;
    let report: Value = serde_json::from_slice(receipt.report)
        .map_err(|e| Error::invalid("native_report", e.to_string()))?;
    let manifest = ArtifactStorage::deserialize(&report["scope"]["manifest"])
        .map_err(|e| Error::invalid("native_manifest_binding", e.to_string()))?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_build::COMMON_SCHEMA_SHA256,
    )?;
    let report_artifact = ArtifactStorage::capture(
        "fixture-original-assurance",
        "transformation-receipt",
        "application/json",
        common,
        receipt.report,
    )?;
    let mut artifacts = receipt.bindings;
    if !artifacts.iter().any(|a| a.id() == manifest.id()) {
        artifacts.push(&manifest);
    }
    if artifacts.iter().any(|a| a.id() == report_artifact.id()) {
        return Err(Error::invalid(
            "fixture_identity",
            "fixture report occurrence collision",
        ));
    }
    artifacts.push(&report_artifact);
    if artifacts.len() > 255 {
        return Err(Error::limit(
            "fixture population exceeds sealed consumer custody",
        ));
    }
    let mut total = 0u64;
    for artifact in &artifacts {
        if artifact.len() > MAX_FILE {
            return Err(Error::limit(
                "actual original artifact exceeds 8 MiB; use a small release executable, never replace its identity or raise custody",
            ));
        }
        total = total
            .checked_add(artifact.len())
            .ok_or_else(|| Error::limit("fixture byte total"))?;
    }
    let mappings = artifacts
        .into_iter()
        .enumerate()
        .map(|(index, artifact)| Mapping {
            path: format!("artifacts/{index:04}.bin"),
            artifact,
        })
        .collect::<Vec<_>>();
    let invocation = report["invocation"]["id"].as_str().ok_or_else(|| {
        Error::invalid("native_invocation_binding", "native invocation ID absent")
    })?;
    let index = serde_json::to_vec_pretty(&Index {
        format: "regen.receipt-fixture/1",
        report: report_artifact.id(),
        manifest: manifest.id(),
        invocation,
        artifacts: &mappings,
    })
    .map_err(|e| Error::invalid("fixture_index", e.to_string()))?;
    if index.len() > 1024 * 1024
        || total
            .checked_add(index.len() as u64)
            .is_none_or(|n| n > MAX_TOTAL)
    {
        return Err(Error::limit(
            "fixture exceeds explicit 1 MiB index / 64 MiB source custody",
        ));
    }
    // Admission precedes any destination creation. Existing paths are refused.
    fs::create_dir(output).map_err(io)?;
    fs::create_dir(output.join("artifacts")).map_err(io)?;
    let mut direct = BorrowedReader::default();
    direct.insert(&report_artifact, receipt.report)?;
    direct.insert(&manifest, receipt.manifest)?;
    let reader = Reader {
        direct,
        original: receipt.reader,
    };
    for mapping in &mappings {
        write_bound(&output.join(&mapping.path), mapping.artifact, &reader)?;
    }
    write_new(&output.join("source-index.json"), &index)?;
    println!("{}", serde_json::to_string(&json!({"source_index":output.join("source-index.json"),
        "native_report_disposition":disposition,"provider_calls":receipt.calls.get(),
        "meaning":"actual finite Boolean native SDK experiment only; supplied receipt validation is not independent assurance or Domain Acceptance"})).unwrap());
    Ok(())
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args
        .next()
        .ok_or("usage: receipt_fixture NEW_OUTPUT_DIRECTORY [identity|flip]")?;
    let inverse = args
        .next()
        .map(|s| s.into_string())
        .transpose()
        .map_err(|_| "UTF-8 fixture mode required")?
        .unwrap_or_else(|| "identity".into());
    if args.next().is_some() || !matches!(inverse.as_str(), "identity" | "flip") {
        return Err("usage: receipt_fixture NEW_OUTPUT_DIRECTORY [identity|flip]".into());
    }
    if let Err(error) = receipt::capture(&inverse, |receipt| export(receipt, Path::new(&output))) {
        eprintln!(
            "No fixture completion is claimed. Any fresh partial output is retained for inspection; an existing output directory is never replaced or cleaned."
        );
        return Err(error.into());
    }
    Ok(())
}
