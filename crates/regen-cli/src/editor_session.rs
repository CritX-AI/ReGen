// SPDX-License-Identifier: Apache-2.0
//! Explicit private source catalog production; no site payload or file writing.
use regen_core::{Error, Result, contracts::Limits};
use regen_dev::editor::{CatalogRequest, SourceLocator};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub fn create(
    root: &Path,
    report_root: &str,
    report_path: &str,
    sources: &BTreeMap<String, String>,
    limits: &Limits,
) -> Result<serde_json::Value> {
    let root =
        std::fs::canonicalize(root).map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    // --root selects source custody only. Output custody is independently explicit.
    let selected_report = PathBuf::from(report_root);
    let selected_report = if selected_report.is_absolute() {
        selected_report
    } else {
        root.join(selected_report)
    };
    let report_root = std::fs::canonicalize(selected_report)
        .map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    let roots = BTreeMap::from([("workspace".to_owned(), root)]);
    let locators = sources
        .iter()
        .map(|(id, path)| {
            (
                id.clone(),
                SourceLocator {
                    root: "workspace".into(),
                    path: path.clone(),
                },
            )
        })
        .collect();
    let bytes = regen_dev::editor::create(
        &CatalogRequest {
            session_id: "explicit-editor-session",
            generation: "explicit-generation",
            live: false,
            report_root: &report_root,
            report_path,
            source_roots: &roots,
            sources: &locators,
        },
        limits,
    )?;
    serde_json::from_slice(&bytes).map_err(|e| Error::invalid("editor_session", e.to_string()))
}
