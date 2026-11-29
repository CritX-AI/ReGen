// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "tera")]
//! The template node-rule table against what the engine observes while rendering.
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::template::{
    self, AttributePolicy, ContextInput, NODE_RULES, Observation, OutputContext, Policy, Resource,
    Writes,
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn node_rules_agree_with_what_the_engine_observes() {
    let main = "Head {{ title }}{% if enabled %}on{% endif %}{% for item in items %}[{{ item }}]{% endfor %}{% include \"part.txt\" %}";
    let part = "Part {{ title }}";
    let sources = BTreeMap::from([("main", main), ("part", part)]);
    let data = br#"{"title":"a<b>&c","enabled":true,"items":["x","y"],"unread":"never"}"#;
    for context in [OutputContext::HtmlText, OutputContext::PlainText] {
        let policy = Policy {
            context,
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: AttributePolicy::Deny,
        };
        let rendered = template::render(
            &[
                Resource {
                    name: "main.txt",
                    artifact: "main",
                    bytes: main.as_bytes(),
                },
                Resource {
                    name: "part.txt",
                    artifact: "part",
                    bytes: part.as_bytes(),
                },
            ],
            "main.txt",
            ContextInput {
                bytes: data,
                artifact: "content",
            },
            &policy,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        let events = &rendered.observations;
        let mut seen = BTreeSet::new();
        for (id, event) in events.iter().enumerate() {
            let Observation::Enter { kind, span, .. } = event else {
                continue;
            };
            let rule = NODE_RULES
                .iter()
                .find(|rule| rule.kind == *kind)
                .unwrap_or_else(|| {
                    panic!("the engine entered a {kind} node that the table does not declare")
                });
            // A node reads when a lookup names it as its consumer.
            let reads = events.iter().any(|event| matches!(event, Observation::Lookup { consumer: Some(consumer), .. } if *consumer == id));
            // A node writes the bytes of every emit it is the innermost occurrence of.
            let own: Vec<&[u8]> = events
                .iter()
                .filter_map(|event| match event {
                    Observation::Emit {
                        start,
                        end,
                        occurrences,
                        ..
                    } if occurrences.last() == Some(&id) => Some(&rendered.bytes[*start..*end]),
                    _ => None,
                })
                .collect();
            let source = &sources[span.artifact_id.as_str()].as_bytes()[span.start..span.end];
            let writes = if own.is_empty() {
                Writes::Nothing
            } else if own.iter().all(|bytes| *bytes == source) {
                Writes::Template
            } else {
                Writes::Value
            };
            assert_eq!(
                (reads, writes),
                (rule.reads, rule.writes),
                "{kind} at {}..{} of {}",
                span.start,
                span.end,
                span.artifact_id
            );
            seen.insert(*kind);
        }
        // The table claims nothing the engine did not do here.
        assert_eq!(
            seen,
            NODE_RULES
                .iter()
                .map(|rule| rule.kind)
                .collect::<BTreeSet<_>>()
        );
        // A value is escaped for the policy's output context, and a value no node reads is neither looked up nor written.
        let text = String::from_utf8(rendered.bytes.clone()).unwrap();
        assert_eq!(
            text.contains("a<b>&c"),
            context == OutputContext::PlainText,
            "{text}"
        );
        assert_eq!(
            text.contains("a&lt;b&gt;&amp;c"),
            context == OutputContext::HtmlText,
            "{text}"
        );
        assert!(!text.contains("never") && !events.iter().any(|event| matches!(event, Observation::Lookup { direct: Some(origin), .. } if origin.pointer.as_deref() == Some("/unread"))));
    }
}
