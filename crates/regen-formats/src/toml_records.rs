// SPDX-License-Identifier: Apache-2.0
//! Keep the TOML envelope explicit. A JSON array alone is never a TOML document.
use crate::{
    Profile,
    json::Document,
    rules::{Adapter, HeldBy, SPELLING, value},
    source::{append, unsupported},
};
use regen_core::{Cancellation, Result, contracts::Limits};

pub(super) fn tables() -> &'static [Adapter] {
    const RULES: &[crate::rules::Rule] = &[value(&[], &[]), SPELLING[0], SPELLING[1], SPELLING[2]];
    static TABLES: std::sync::OnceLock<Vec<Adapter>> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        crate::TOML_RECORD_CONVERSIONS
            .iter()
            .filter(|&&(_, a, b)| a.available() && b.available())
            .map(|&(id, source, target)| Adapter {
                id,
                source,
                target,
                round_trip: None,
                rules: RULES,
                held_by: &[HeldBy {
                    test: "ordered_record_tables",
                    file: "crates/regen-cli/tests/support/chains.rs",
                    corpus: "TOML records and ordered CSV and TSV",
                }],
            })
            .collect()
    })
}

pub(super) fn convert(
    source: Profile,
    target: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    lf: bool,
) -> Result<Vec<u8>> {
    let invalid = || {
        unsupported(
            "toml_records",
            "supply only a nonempty [[records]] array of tables",
            0,
        )
    };
    let json = match source {
        Profile::Toml => crate::toml::Document::parse_with_cancel(bytes, limits, cancel)?
            .to_json_checked(limits, cancel)?,
        Profile::Jsonl => crate::jsonl::Document::parse_with_cancel(bytes, limits, cancel)?
            .to_json_checked(limits, cancel)?,
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => {
            crate::csv::Document::parse_as(source, bytes, limits, cancel)?
                .to_json(false, false, limits, cancel)?
        }
        _ => return Err(invalid()),
    };
    let doc = Document::parse_with_cancel(&json, limits, cancel)?;
    let records = if source == Profile::Toml {
        if doc.root().object()?.len() != 1 {
            return Err(invalid());
        }
        doc.root().get("records").ok_or_else(invalid)?
    } else {
        doc.root()
    };
    let rows = records.array()?;
    if rows.is_empty() || rows.iter().any(|r| r.object().is_err()) {
        return Err(invalid());
    }
    let slice = |span| json.get(span).ok_or_else(invalid);
    let out = match target {
        Profile::Toml => {
            let maximum = limits
                .output_bytes
                .min(limits.memory_bytes.saturating_sub(doc.storage_bytes()));
            let mut out = Vec::new();
            for row in rows {
                let single = Document::parse_with_cancel(slice(row.span.clone())?, limits, cancel)?;
                append(&mut out, b"[[records]]\n", maximum)?;
                append(
                    &mut out,
                    &crate::toml::from_json_checked(&single, limits, cancel)?,
                    maximum,
                )?;
            }
            crate::toml::Document::parse_with_cancel(&out, limits, cancel)?;
            out
        }
        Profile::Jsonl => {
            let array = Document::parse_with_cancel(slice(records.span.clone())?, limits, cancel)?;
            crate::jsonl::from_json_checked(&array, limits, cancel)?
        }
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => {
            return crate::csv::from_json_as(
                target,
                slice(records.span.clone())?,
                lf,
                limits,
                cancel,
            );
        }
        _ => return Err(invalid()),
    };
    crate::finish_lines(out, lf, bytes.len(), limits, cancel)
}
