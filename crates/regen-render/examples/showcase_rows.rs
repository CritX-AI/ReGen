// SPDX-License-Identifier: Apache-2.0
//! Emit the short-list page for the embedded reader exercise.
use regen_core::{NeverCancel, contracts::Limits, sha256};
use regen_render::showcase::{COMPONENT_CSS, COMPONENT_JS, render_fragment};
use serde_json::json;
use std::io::{self, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut page = io::stdout().lock();
    writeln!(
        page,
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><title>Result rows</title><style>body{{padding-block:100vh}}{COMPONENT_CSS}</style>"
    )?;
    for count in [4, 1, 2] {
        if count == 2 {
            writeln!(
                page,
                "<section id='scroll-host' style='height:320px;overflow:auto;border:4px solid'><div style='padding-block:320px'>"
            )?;
        }
        let artifacts: Vec<_> = (0..=count).map(|i| {
            let id = format!("value-{i}");
            json!({"id":id,"label":id,"role":"output","media_type":"text/plain","content":id,"sha256":sha256(id.as_bytes())})
        }).collect();
        let relations: Vec<_> = (0..count).map(|i| json!({"from":format!("value-{i}"),"to":format!("value-{}",i+1),"label":"Copy",
            "check":{"outcome":"held","title":"Value kept","summary":"The copy retained the value."}})).collect();
        let model = json!({"format":"regen.static-showcase/1","title":"Checking copies","summary":"Each row is one copy.","artifacts":artifacts,"relations":relations,"notes":[]});
        page.write_all(&render_fragment(
            &serde_json::to_vec(&model)?,
            &format!("rows-{count}"),
            &Limits::bounded(),
            &NeverCancel,
        )?)?;
        if count == 2 {
            writeln!(page, "</div></section>")?;
        }
    }
    writeln!(page, "<script>{COMPONENT_JS}</script>")?;
    Ok(())
}
