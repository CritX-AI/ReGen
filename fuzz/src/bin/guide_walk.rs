// SPDX-License-Identifier: Apache-2.0
#![no_main]
#[path = "../../../crates/regen-cli/src/guide_paths.rs"]
mod guide_paths;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use std::collections::BTreeMap;
regen_fuzz::target!(|bytes: &[u8]| {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let includes = BTreeMap::from([("fragment".into(), "guide/part.md")]);
    let mut name = None::<String>;
    for event in Parser::new(text) {
        match event {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                if let Ok(path) = guide_paths::resolve(
                    "guide/index.md",
                    dest_url.split('#').next().unwrap_or_default(),
                ) {
                    assert!(regen_core::portable_path(&path));
                }
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang)))
                if lang.as_ref() == "regen-include" =>
            {
                name = Some(String::new())
            }
            Event::Text(value) => {
                if let Some(name) = &mut name {
                    name.push_str(&value);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(name) = name.take() {
                    assert_eq!(
                        guide_paths::include(&includes, name.trim()).ok().copied(),
                        (name.trim() == "fragment").then_some("guide/part.md")
                    );
                }
            }
            _ => (),
        }
    }
});
