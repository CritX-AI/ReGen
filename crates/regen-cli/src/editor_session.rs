// SPDX-License-Identifier: Apache-2.0
//! Produce a private catalog for a selected report. Detached report material stays outside the site.
use regen_core::{Error, Result, contracts::Limits};
use regen_dev::editor::{CatalogRequest, SourceLocator};
use std::{collections::BTreeMap, path::PathBuf};

use crate::Args;

pub(crate) struct Selection {
    pub report_root: PathBuf,
    pub generation: String,
    pub sources: BTreeMap<String, SourceLocator>,
}

pub(crate) fn workspace(path: String) -> SourceLocator {
    SourceLocator {
        root: "workspace".into(),
        path,
    }
}

pub(crate) fn explicit(args: &Args) -> BTreeMap<String, SourceLocator> {
    args.sources
        .iter()
        .map(|(id, path)| (id.clone(), workspace(path.clone())))
        .collect()
}

pub(super) fn create(args: &Args, limits: &Limits) -> Result<serde_json::Value> {
    let report_root = args.get("--report-root")?;
    let report_path = args.get("--report")?;
    let configured = args.values.contains_key("--config");
    let valid = if configured {
        regen_core::portable_path
    } else {
        regen_core::valid_id
    };
    if !args.sources.keys().all(|key| valid(key)) {
        return Err(Error::invalid(
            "usage",
            "invalid --source name or artifact ID",
        ));
    }
    if configured && !cfg!(all(feature = "site", feature = "evidence-zip")) {
        return Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "editor_session",
            "editor-session --config requires --features site,evidence-zip",
        ));
    }
    let root = std::fs::canonicalize(args.root_path())
        .map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    // --root selects source custody only. Output custody is independently explicit.
    let selected_report = PathBuf::from(report_root);
    let selected_report = if selected_report.is_absolute() {
        selected_report
    } else {
        root.join(selected_report)
    };
    let report_root = std::fs::canonicalize(selected_report)
        .map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    let direct = || Selection {
        report_root: report_root.clone(),
        generation: "explicit-generation".into(),
        sources: explicit(args),
    };
    // Config-based discovery always checks the installed tree and its detached record.
    #[cfg(all(feature = "site", feature = "evidence-zip"))]
    let selected = if !configured
        && report_root
            .join(report_path)
            .try_exists()
            .map_err(|e| Error::invalid("editor_session", e.to_string()))?
    {
        direct()
    } else {
        crate::site_cli::enabled::delivery::inspection::selected(&root, &report_root, args, limits)?
    };
    #[cfg(not(all(feature = "site", feature = "evidence-zip")))]
    let selected = direct();
    let roots = BTreeMap::from([("workspace".to_owned(), root)]);
    let bytes = regen_dev::editor::create(
        &CatalogRequest {
            session_id: "explicit-editor-session",
            generation: &selected.generation,
            live: false,
            report_root: &selected.report_root,
            report_path,
            source_roots: &roots,
            sources: &selected.sources,
        },
        limits,
    )?;
    serde_json::from_slice(&bytes).map_err(|e| Error::invalid("editor_session", e.to_string()))
}
