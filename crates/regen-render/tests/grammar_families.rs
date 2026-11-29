// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "tera")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::template::{self, AttributePolicy, OutputContext, Policy, Resource};
use std::collections::BTreeMap;
fn render(source: &str) -> Vec<u8> {
    template::render(
        &[Resource {
            name: "main",
            artifact: "main",
            bytes: source.as_bytes(),
        }],
        "main",
        template::ContextInput {
            bytes: br#"{"enabled":false,"flag":false,"user":{"name":"Bob"},"xs":["A","B"]}"#,
            artifact: "content",
        },
        &Policy {
            context: OutputContext::PlainText,
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: AttributePolicy::Deny,
        },
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
    .bytes
}
#[test]
fn independent_literal_oracles_cover_remaining_native_expression_and_scope_families() {
    for (source, expected) in [
        ("{% if enabled %}yes{% else %}no{% endif %}", "no"),
        (
            "{{ -2 }}|{{ 1.5 }}|{{ true }}|{{ `ticks` }}",
            "-2|1.5|true|ticks",
        ),
        ("{{ 'a' ~ user.name ~ 'z' }}", "aBobz"),
        ("{% if 'A' in xs and not flag %}logic{% endif %}", "logic"),
        ("{{ user['name'] }}/{{ xs[0] }}", "Bob/A"),
        (
            "{% for key, value in user %}{{ key }}={{ value }}{% endfor %}",
            "name=Bob",
        ),
        (
            "{% set_global seen = 'initial' %}{% for x in xs %}{% set_global seen = x %}{% endfor %}{{ seen }}",
            "B",
        ),
        (
            "{% macro greet(who='S') %}Hi {{ who }}{% endmacro greet %}{{ self::greet() }}",
            "Hi S",
        ),
        (
            "{% macro walk(n) %}{% if n > 0 %}{{ self::walk(n=n - 1) }}{% else %}done{% endif %}{% endmacro walk %}{{ self::walk(n=4) }}",
            "done",
        ),
        ("{{ range(end=4) | reverse | join(sep=',') }}", "3,2,1,0"),
    ] {
        assert_eq!(render(source), expected.as_bytes(), "{source}");
    }
}
#[test]
fn transitive_macro_import_and_child_override_use_native_precedence() {
    let sources = [
        ("leaf", "{% macro name() %}leaf{% endmacro name %}"),
        (
            "middle",
            "{% import 'leaf' as leaf %}{% macro text() %}{{ leaf::name() }}{% endmacro text %}",
        ),
        (
            "base",
            "{% import 'middle' as m %}{% block body %}{{ m::text() }}{% endblock body %}",
        ),
        (
            "main",
            "{% extends 'base' %}{% block body %}child/{{ super() }}{% endblock body %}",
        ),
    ];
    let resources: Vec<_> = sources
        .iter()
        .map(|(name, source)| Resource {
            name,
            artifact: name,
            bytes: source.as_bytes(),
        })
        .collect();
    let result = template::render(
        &resources,
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &Policy {
            context: OutputContext::PlainText,
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: AttributePolicy::Deny,
        },
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"child/leaf");
    assert!(
        result
            .dependencies
            .iter()
            .any(|edge| edge.template == "middle" && edge.target == "leaf")
    );
}
#[test]
fn malformed_selected_grammar_is_not_reinterpreted_by_another_engine() {
    for source in [
        "{{",
        "{% for x in xs %}",
        "{% macro m(a=unknown) %}{% endmacro m %}",
        "{% import 'absent' %}",
        "{{ a + }}",
    ] {
        assert!(
            template::validate_source(source.as_bytes(), &Limits::bounded(), &NeverCancel).is_err(),
            "{source}"
        );
    }
}
#[cfg(feature = "html")]
#[test]
fn preformatted_comment_and_whitespace_source_are_not_minifier_inputs() {
    use regen_render::html::{self, InlineLanguages, MinifyPolicy, ParsePolicy};
    let source = b"<!doctype html><pre> a<!-- keep -->  b\n</pre><!--drop-->";
    let document = html::parse(
        source,
        "pre-source",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let result = html::minify(
        &document,
        &ParsePolicy::document_recovery(),
        &MinifyPolicy {
            remove_comments: true,
            remove_optional_end_tags: true,
            normalize_interelement_whitespace: true,
            inline_languages: InlineLanguages::Untouched,
        },
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        result.bytes,
        b"<!doctype html><pre> a<!-- keep -->  b\n</pre>"
    );
}
