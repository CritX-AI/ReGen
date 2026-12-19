// SPDX-License-Identifier: Apache-2.0
#![no_main]
#[path = "../../../crates/regen-cli/src/documentation_disclosures.rs"]
mod documentation_disclosures;
#[path = "../../../crates/regen-cli/src/documentation_skill.rs"]
mod documentation_skill;
#[path = "../../../crates/regen-cli/src/guide_paths.rs"]
mod guide_paths;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use regen_core::contracts::Limits;
use std::collections::BTreeMap;

regen_fuzz::target!(|bytes: &[u8]| {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    match documentation_skill::parse(text) {
        Ok(skill) => {
            assert!(text.len() <= documentation_skill::BLOCK_BYTES);
            let fields = serde_json::json!(skill);
            assert!(fields["name"].is_string());
            for key in ["name", "description", "license", "version"] {
                if let Some(value) = fields[key].as_str() {
                    assert!(!value.is_empty() && value.len() <= documentation_skill::FIELD_BYTES);
                }
            }
        }
        Err(error) => assert!(matches!(error.code, "docs_skill" | "limit_exceeded")),
    }

    let events: Vec<_> = Parser::new(text).into_offset_iter().collect();
    let mut previous = None;
    for (index, block) in
        documentation_disclosures::balanced(text, &events, Limits::bounded().depth)
    {
        assert!(previous.is_none_or(|last| last < index));
        assert!(index <= block.through && block.through < events.len());
        assert_eq!(block.span.start, events[index].1.start);
        assert!(text.get(block.span).is_some_and(|s| !s.is_empty()));
        assert!(!block.html.is_empty());
        previous = Some(block.through);
    }
    let includes = BTreeMap::from([("fragment".into(), "guide/part.md")]);
    let mut name = None::<String>;
    for (event, _) in events {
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
