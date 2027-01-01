// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "tera")]
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits, Universe},
};
use regen_render::template::{self, AttributePolicy, Observation, OutputContext, Policy, Resource};
use std::{cell::Cell, collections::BTreeMap};
fn policy() -> Policy {
    Policy {
        context: OutputContext::PlainText,
        trusted_safe: false,
        environment: BTreeMap::new(),
        attributes: AttributePolicy::Deny,
    }
}
fn one(source: &str, data: &[u8]) -> template::Rendered {
    try_one(source, data).unwrap()
}

fn try_one(source: &str, data: &[u8]) -> regen_core::Result<template::Rendered> {
    template::render(
        &[Resource {
            name: "main.txt",
            artifact: "template-main",
            bytes: source.as_bytes(),
        }],
        "main.txt",
        template::ContextInput {
            bytes: data,
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
}
#[test]
fn literal_full_family_oracles() {
    let data = br#"{"user":{"name":"Bob"},"xs":["A","B"],"empty":[],"flag":false}"#;
    let cases = [
        ("Hi {{ user.name | upper }}!", "Hi BOB!"),
        ("{% set alias = user.name %}{{ alias }}", "Bob"),
        (
            "{% if flag %}wrong{% elif user.name == 'Bob' %}right{% else %}wrong{% endif %}",
            "right",
        ),
        (
            "{% for value in xs %}{% if loop.first %}F{% endif %}{{ loop.index }}:{{ value }};{% endfor %}",
            "F1:A;2:B;",
        ),
        (
            "{% for value in empty %}wrong{% else %}empty{% endfor %}",
            "empty",
        ),
        (
            "{% for value in xs %}{% if loop.first %}{% continue %}{% endif %}{{ value }}{% break %}{% endfor %}",
            "B",
        ),
        (
            "{% filter upper %}hello {{ user.name }}{% endfilter %}",
            "HELLO BOB",
        ),
        (
            "{% raw %}{{ not_a_lookup }}{% endraw %}{# original comment #}x",
            "{{ not_a_lookup }}x",
        ),
        ("{{ (2 + 3) * 4 }}", "20"),
        ("{{ [1, 2] | join(sep=',') }}", "1,2"),
        (
            "{% if user.name is starting_with('B') %}test{% endif %}",
            "test",
        ),
        (
            "{{ get_env(name='REGRESS_MISSING', default='declared-default') }}",
            "declared-default",
        ),
        ("{{ missing | default(value='fallback') }}", "fallback"),
        (" A \n {{- user.name -}} \n Z ", " ABobZ "),
    ];
    for (source, expected) in cases {
        let result = one(source, data);
        assert_eq!(result.bytes, expected.as_bytes(), "{source}");
        assert!(!result.static_branches_are_runtime_coverage);
    }
}
#[test]
fn integer_arithmetic_preserves_values_and_decisions() {
    fn comparisons(expression: &str, bound: &str) -> String {
        use std::fmt::Write as _;

        let mut source = String::new();
        for operator in ["==", "!=", "<", "<=", ">", ">="] {
            write!(
                source,
                "{{% if {expression} {operator} {bound} %}}1{{% else %}}0{{% endif %}}"
            )
            .unwrap();
        }
        source
    }

    let min = i128::from(i64::MIN);
    let above_i64 = -min;
    let max = i128::from(u64::MAX);
    for (a, operator, b, expected) in [
        (above_i64 + 1, "+", min, 1),
        (min, "+", above_i64 + 1, 1),
        (above_i64 - 1, "+", 1, above_i64),
        (max, "+", -1, max - 1),
        (0, "-", 1, -1),
        (0, "-", above_i64, min),
        (max, "-", max - 1, 1),
        (min, "*", -1, above_i64),
        (-1, "*", above_i64, min),
        (max, "*", 1, max),
        (
            4_294_967_296,
            "*",
            4_294_967_295,
            18_446_744_069_414_584_320,
        ),
        (min, "/", -1, above_i64),
        (min, "%", -1, 0),
        (max, "%", -1, 0),
        (-7, "%", 3, -1),
        (7, "%", -3, 1),
    ] {
        let data = format!(r#"{{"a":{a},"b":{b},"z":{expected}}}"#);
        for expression in [format!("a {operator} b"), format!("{a} {operator} {b}")] {
            let source = format!("{{{{ {expression} }}}} {}", comparisons(&expression, "z"));
            assert_eq!(
                one(&source, data.as_bytes()).bytes,
                format!("{expected} 100101").as_bytes(),
                "{a} {operator} {b} as {expression}"
            );
        }
    }
    let data = br#"{"a":-1,"b":18446744073709551615}"#;
    for (left, right) in [("a", "b"), ("-1", "18446744073709551615")] {
        assert_eq!(one(&comparisons(left, right), data).bytes, b"011100");
        assert_eq!(one(&comparisons(right, left), data).bytes, b"010011");
    }
}

#[test]
fn numeric_literals_fractional_and_chained_expressions() {
    for (source, expected) in [
        ("{{ (0 - 1) + 1 }}", "0"),
        (
            "{{ 7 / 2 }}|{{ -7 / 2 }}|{{ 7 / -2 }}|{{ -7 / -2 }}",
            "3.5|-3.5|-3.5|3.5",
        ),
        (
            "{{ 1.5 + 2 }}|{{ 1 - 1.5 }}|{{ -1.5 * 2 }}|{{ 4.5 / 2 }}|{{ -4.5 % 2 }}|{{ 4.0 / 2 }}",
            "3.5|-0.5|-3|2.25|-0.5|2",
        ),
        (
            "{{ 'n=' ~ 18446744073709551615 }}",
            "n=18446744073709551615",
        ),
        (
            "{% macro show(n=18446744073709551615) %}{{ n }}{% endmacro show %}{{ self::show() }}",
            "18446744073709551615",
        ),
    ] {
        assert_eq!(one(source, b"{}").bytes, expected.as_bytes(), "{source}");
    }

    assert_eq!(
        one("{{ n / 2.0 }}", br#"{"n":18446744073709551616.0}"#).bytes,
        b"9223372036854775808"
    );
}

#[test]
fn grouped_negation_in_output_and_conditions() {
    for (expression, expected) in [
        ("(not true)", "false"),
        ("(not false)", "true"),
        ("not (not true)", "true"),
        ("(not a) and b", "true"),
        ("not (a or b)", "false"),
        ("((not (a == b)))", "true"),
    ] {
        let source = format!(
            "{{{{ {expression} }}}}|{{% if {expression} %}}true{{% else %}}false{{% endif %}}"
        );
        assert_eq!(
            one(&source, br#"{"a":false,"b":true}"#).bytes,
            format!("{expected}|{expected}").as_bytes(),
            "{source}"
        );
    }
}

#[test]
fn absolute_value_and_divisibility_keep_integer_precision() {
    assert!(try_one("{{ 1e308 | round(precision=1) }}", b"{}").is_err());
    assert!(try_one("{{ 1 is divisibleby([1]) }}", b"{}").is_err());
    assert!(try_one("{{ 18446744073709551616 is divisibleby(2) }}", b"{}").is_err());
    let data = br#"{"min":-9223372036854775808,"odd":9007199254740993,"even":9007199254740992}"#;
    for (source, expected) in [
        ("{{ -9223372036854775808 | abs }}", "9223372036854775808"),
        ("{{ min | abs }}", "9223372036854775808"),
        ("{{ -1.25 | abs }}", "1.25"),
        ("{{ 9007199254740993 is divisibleby(2) }}", "false"),
        ("{{ 18446744073709551615 is divisibleby(2) }}", "false"),
        ("{{ 18446744073709551615 is divisibleby(3) }}", "true"),
        ("{{ min is divisibleby(-1) }}", "true"),
        ("{{ even is divisibleby(odd) }}", "false"),
        ("{{ odd is divisibleby(0) }}", "false"),
        ("{{ even is divisibleby(0.0) }}", "false"),
    ] {
        assert_eq!(one(source, data).bytes, expected.as_bytes(), "{source}");
    }
}

#[test]
fn arithmetic_refuses_nonfinite_products_and_collapsed_fractions() {
    for (expression, message) in [
        ("18446744073709551615 / 2", "Inexact integer quotient"),
        ("18014398509481985 / 2", "Inexact integer quotient"),
        ("n / -2", "Inexact integer quotient"),
        ("1e308 * 10.0", "Nonfinite product"),
    ] {
        for source in [
            format!("{{{{ {expression} }}}}"),
            format!("{{% if {expression} > 0 %}}yes{{% endif %}}"),
        ] {
            let error = try_one(&source, br#"{"n":18014398509481985}"#).unwrap_err();
            assert_eq!(error.code, "tera");
            assert!(error.message.contains(message), "{error}");
        }
    }
    assert_eq!(
        one("{{ 1e40 / 2.0 }}", b"{}").bytes,
        format!("{}", 5e39_f64).as_bytes()
    );
    assert_eq!(
        one("{{ 9007199254740991 / 2 }}", b"{}").bytes,
        b"4503599627370495.5"
    );
}

#[test]
fn sole_native_inheritance_macro_include_and_exact_closure() {
    let sources = [
        (
            "base.txt",
            "{% block title %}Base{% endblock title %}|{% block body %}base{% endblock body %}",
        ),
        (
            "tools.txt",
            "{% macro greet(who, prefix='Hi') %}{{ prefix }} {{ who }}{% endmacro greet %}",
        ),
        ("piece.txt", "[{{ user.name }}]"),
        (
            "page.txt",
            "{% extends 'base.txt' %}{% import 'tools.txt' as tools %}{% block title %}Child/{{ super() }}{% endblock title %}{% block body %}{{ tools::greet(who=user.name) }}{% include ['missing.txt', 'piece.txt'] %}{% include 'optional.txt' ignore missing %}{% endblock body %}",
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
        "page.txt",
        template::ContextInput {
            bytes: br#"{"user":{"name":"Bob"}}"#,
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"Child/Base|Hi Bob[Bob]");
    assert!(
        result
            .dependencies
            .iter()
            .any(|edge| edge.kind == "extends" && edge.target == "base.txt")
    );
    assert!(
        result
            .dependencies
            .iter()
            .any(|edge| edge.kind == "import" && edge.target == "tools.txt")
    );
    assert!(
        result
            .dependencies
            .iter()
            .any(|edge| !edge.present && edge.target == "missing.txt")
    );
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Argument { key, declaration: Some(declaration), defaulted: true, .. } if key == "prefix" && declaration.artifact_id == "tools.txt")));
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Argument { key, declaration: Some(declaration), defaulted: false, .. } if key == "who" && declaration.artifact_id == "page.txt")));
    let duplicate = [
        Resource {
            name: "same",
            artifact: "one",
            bytes: b"1",
        },
        Resource {
            name: "same",
            artifact: "two",
            bytes: b"2",
        },
    ];
    assert!(
        template::render(
            &duplicate,
            "same",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &policy(),
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    let cycle = [
        Resource {
            name: "a",
            artifact: "a",
            bytes: b"{% include 'b' %}",
        },
        Resource {
            name: "b",
            artifact: "b",
            bytes: b"{% include 'a' %}",
        },
    ];
    assert!(
        template::render(
            &cycle,
            "a",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &policy(),
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
}
#[test]
fn equal_text_does_not_conflate_actual_values_controls_aliases_and_indexes() {
    let source = "{% set alias = a %}{% if choose %}{{ alias }}{% else %}{{ b }}{% endif %}{% for item in xs %}{{ item }}{% endfor %}{{ xs[index] }}";
    let data = br#"{"a":"same","b":"same","choose":true,"xs":["same","same"],"index":1}"#;
    let result = one(source, data);
    assert_eq!(result.bytes, b"samesamesamesame");
    let direct: Vec<_> = result
        .observations
        .iter()
        .filter_map(|event| {
            if let Observation::Lookup {
                direct: Some(origin),
                ..
            } = event
            {
                origin.pointer.as_deref()
            } else {
                None
            }
        })
        .collect();
    assert!(direct.contains(&"/a"));
    assert!(direct.contains(&"/choose"));
    assert!(!direct.contains(&"/b"));
    assert!(direct.contains(&"/index"));
    assert!(result.observations.iter().any(|event| matches!(
        event,
        Observation::Lookup {
            binding: Some(_),
            ..
        }
    )));
    for event in &result.observations {
        if let Observation::Enter { span, .. } = event {
            assert_eq!(span.sha256, regen_core::sha256(source.as_bytes()));
            assert!(span.start <= span.end && span.end <= source.len());
        }
        if let Observation::Lookup {
            direct: Some(origin),
            ..
        } = event
        {
            assert_eq!(origin.span.sha256, regen_core::sha256(data));
            assert!(origin.span.end <= data.len());
        }
    }
    assert_ne!(
        result.bytes,
        one(
            source,
            br#"{"a":"wrong","b":"same","choose":true,"xs":["same","same"],"index":1}"#
        )
        .bytes
    );
}
#[test]
fn original_leaf_population_includes_comments_trimmed_and_unselected_code() {
    let source = "first\r\n{# comment #}{% if false %}{{ absent }}{% else %}{{- 1 -}}{% endif %}{% macro unused() %}hidden{% endmacro unused %}";
    let mut leaves = Vec::new();
    let mut branches = 0;
    template::source_units(
        source.as_bytes(),
        "original-template",
        &Limits::bounded(),
        &NeverCancel,
        |unit| {
            if *unit.universe == Universe::LexicalTrivia {
                let span = unit.span.unwrap();
                leaves.push((span.start, span.end));
            }
            if *unit.universe == Universe::ProgramBranches {
                branches += 1;
            }
            Ok(())
        },
    )
    .unwrap();
    leaves.sort();
    let mut cursor = 0;
    for (start, end) in leaves {
        assert_eq!(start, cursor);
        assert!(end > start);
        cursor = end;
    }
    assert_eq!(cursor, source.len() as u64);
    assert!(branches > 0);
}
#[derive(Debug)]
struct After {
    calls: Cell<usize>,
    maximum: usize,
}
impl Cancellation for After {
    fn is_cancelled(&self) -> bool {
        let calls = self.calls.get() + 1;
        self.calls.set(calls);
        calls >= self.maximum
    }
}
#[test]
fn native_parser_limits_and_mid_parse_cancellation_are_typed() {
    let source = "{{ x }}".repeat(64);
    let mut limits = Limits::bounded();
    limits.expansion_nodes = 1;
    let error = template::source_units(source.as_bytes(), "bounded", &limits, &NeverCancel, |_| {
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let cancellation = After {
        calls: Cell::new(0),
        maximum: 50,
    };
    let error = template::source_units(
        source.as_bytes(),
        "cancelled",
        &Limits::bounded(),
        &cancellation,
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::Cancelled);
    let valid = format!("{}ok{}", "{% if true %}".repeat(8), "{% endif %}".repeat(8));
    assert_eq!(one(&valid, b"{}").bytes, b"ok");
    let deep = format!(
        "{}ok{}",
        "{% if true %}".repeat(256),
        "{% endif %}".repeat(256)
    );
    let mut limits = Limits::bounded();
    limits.depth = 8;
    assert_eq!(
        template::source_units(deep.as_bytes(), "deep", &limits, &NeverCancel, |_| Ok(()))
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    assert!(
        template::source_units(
            b"{% if true %}",
            "invalid",
            &Limits::bounded(),
            &NeverCancel,
            |_| Ok(())
        )
        .is_err()
    );
}
#[test]
fn concurrent_native_invocations_do_not_share_budgets() {
    std::thread::scope(|scope| {
        let limited = scope.spawn(|| {
            let mut limits = Limits::bounded();
            limits.expansion_nodes = 1;
            template::source_units(
                "{{ x }}".repeat(64).as_bytes(),
                "limited",
                &limits,
                &NeverCancel,
                |_| Ok(()),
            )
            .unwrap_err()
            .disposition
        });
        let ordinary = scope.spawn(|| {
            for _ in 0..16 {
                assert_eq!(one("{{ value }}", br#"{"value":"ok"}"#).bytes, b"ok");
            }
        });
        assert_eq!(limited.join().unwrap(), Disposition::LimitExceeded);
        ordinary.join().unwrap();
    });
}
#[derive(Debug)]
struct QueueGuard {
    peak: Cell<usize>,
}
impl tera::observation::ParseGuard for QueueGuard {
    fn checkpoint(&self, _: usize, _: usize, queue_bytes: usize, _: usize) -> bool {
        self.peak.set(self.peak.get().max(queue_bytes));
        queue_bytes <= 64
    }
    fn failed(&self, _: usize, _: &'static str) {
        panic!("queue guard must reject before native allocation failure");
    }
}
#[test]
fn queue_growth_is_admitted_before_allocation() {
    let guard = QueueGuard { peak: Cell::new(0) };
    assert!(tera::observation::occurrences_bounded("{{ x }}", 1000, 1000, Some(&guard)).is_err());
    assert!(guard.peak.get() > 64);
    assert!(tera::observation::occurrences_bounded("{{ x }}", 1000, 1000, None).is_ok());
}

#[derive(Debug)]
struct NativeStorage {
    ceiling: usize,
    peak: Cell<usize>,
    rejected: Cell<bool>,
    queue: Cell<usize>,
    rule_depth: Cell<usize>,
}
impl NativeStorage {
    fn new(ceiling: usize) -> Self {
        Self {
            ceiling,
            peak: Cell::new(0),
            rejected: Cell::new(false),
            queue: Cell::new(0),
            rule_depth: Cell::new(0),
        }
    }
}
impl tera::observation::ParseGuard for NativeStorage {
    fn checkpoint(&self, _: usize, _: usize, queue: usize, depth: usize) -> bool {
        self.queue.set(self.queue.get().max(queue));
        self.rule_depth.set(self.rule_depth.get().max(depth));
        true
    }
    fn failed(&self, _: usize, _: &'static str) {}
}
impl tera::observation::StorageGuard for NativeStorage {
    fn admit(&self, bytes: usize) -> tera::Result<()> {
        assert!(
            !self.rejected.get(),
            "native builder continued after admission rejection"
        );
        self.peak.set(self.peak.get().max(bytes));
        if bytes > self.ceiling {
            self.rejected.set(true);
            return Err(tera::Error::resource_limit(
                "synthetic native storage boundary",
            ));
        }
        Ok(())
    }
}
fn parsed_with_storage(
    name: &str,
    source: &str,
    guard: &NativeStorage,
) -> tera::Result<tera::Template> {
    tera::Template::new_bounded(
        name,
        None,
        source,
        usize::MAX,
        usize::MAX,
        Some(guard),
        Some(guard),
    )
}
#[test]
fn native_ast_storage_is_separate_from_rule_depth_and_reserves_before_growth() {
    let literal = "public synthetic body; ".repeat(128);
    let source = format!(
        "{{% macro card(label='default') %}}{{% filter upper %}}{{{{ label }}}}:{}{{% endfilter %}}{{% endmacro card %}}{{% block outer %}}{{% block inner %}}{}{{% if (2 + 3) * 4 == 20 and true %}}{{{{ [1,2,3] | join(sep=',') }}}}{{% endif %}}{{% endblock inner %}}{{% endblock outer %}}",
        literal, literal
    );
    let recording = NativeStorage::new(usize::MAX);
    let template = parsed_with_storage("shape.txt", &source, &recording).unwrap();
    assert!(recording.queue.get() > 0);
    assert!(recording.rule_depth.get() > 1);
    assert!(template.blocks.contains_key("outer"));
    assert!(template.blocks.contains_key("inner"));
    assert!(template.macros.contains_key("card"));
    let owned = template.storage_bytes().unwrap();
    assert!(
        owned > source.len(),
        "nested block and macro bodies are genuinely owned copies"
    );
    assert!(recording.peak.get() >= owned);
    let limited = NativeStorage::new(recording.peak.get() - 1);
    assert!(parsed_with_storage("shape.txt", &source, &limited).is_err());
    assert!(limited.rejected.get());
    // AST storage admission does not change Pest's token queue or native rule
    // stack. The low-storage attempt reached those same native observations.
    assert_eq!(limited.queue.get(), recording.queue.get());
    assert_eq!(limited.rule_depth.get(), recording.rule_depth.get());
    let admitted = NativeStorage::new(recording.peak.get());
    assert_eq!(
        parsed_with_storage("shape.txt", &source, &admitted)
            .unwrap()
            .ast,
        template.ast
    );
    assert_eq!(
        one(&source, b"{}").bytes,
        format!("{literal}1,2,3").as_bytes()
    );
    // Every declared member is parsed/retained, including unused sophisticated
    // templates. This exercises cross-template storage, not just a small
    // expression in isolation or an assertion about a selected default cap.
    let names: Vec<_> = (0..8).map(|index| format!("shape-{index}.txt")).collect();
    let resources: Vec<_> = names
        .iter()
        .map(|name| Resource {
            name,
            artifact: name,
            bytes: source.as_bytes(),
        })
        .collect();
    let rendered = template::render(
        &resources,
        &names[0],
        template::ContextInput {
            bytes: b"{}",
            artifact: "public-context",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(rendered.bytes, format!("{literal}1,2,3").as_bytes());
}
#[test]
fn native_nested_bodies_and_unused_macros_remain_in_owned_population() {
    let body = "retained public text ".repeat(96);
    let flat = tera::Template::new(
        "same.txt",
        None,
        &format!("{{% block outer %}}{body}{{% endblock outer %}}"),
    )
    .unwrap();
    let nested = tera::Template::new("same.txt", None, &format!("{{% block outer %}}{{% block inner %}}{body}{{% endblock inner %}}{{% endblock outer %}}")).unwrap();
    let with_macro = tera::Template::new("same.txt", None, &format!("{{% macro unused(arg='default') %}}{body}{{% endmacro unused %}}{{% block outer %}}{body}{{% endblock outer %}}")).unwrap();
    assert!(nested.storage_bytes().unwrap() > flat.storage_bytes().unwrap() + body.len());
    assert!(with_macro.storage_bytes().unwrap() > flat.storage_bytes().unwrap() + body.len());
    let tera::ast::Node::Block(_, inner, _) = nested.blocks["outer"].body[0].semantic() else {
        panic!("native outer block lost its nested block");
    };
    assert_eq!(nested.blocks["inner"].body, inner.body);
}
#[test]
fn native_inheritance_reserves_only_actual_definition_clones_before_mutation() {
    fn closure() -> tera::Tera {
        let mut tera = tera::Tera::default();
        for (name, source) in [
            (
                "base.txt",
                "{% block body %}base{% endblock body %}{% block unused %}retained{% endblock unused %}",
            ),
            (
                "middle.txt",
                "{% extends 'base.txt' %}{% block body %}middle/{{ super() }}{% endblock body %}",
            ),
            (
                "page.txt",
                "{% extends 'middle.txt' %}{% block body %}page/{{ super() }}{% endblock body %}",
            ),
            ("unrelated.txt", "unrelated public literal"),
        ] {
            tera.templates.insert(
                name.into(),
                tera::Template::new(name, None, source).unwrap(),
            );
        }
        tera
    }
    let mut admitted = closure();
    let recording = NativeStorage::new(usize::MAX);
    admitted
        .build_inheritance_chains_bounded(Some(&recording))
        .unwrap();
    assert_eq!(
        admitted.render("page.txt", &tera::Context::new()).unwrap(),
        "page/middle/baseretained"
    );
    assert_eq!(
        admitted.templates["page.txt"].blocks_definitions["body"].len(),
        3
    );
    assert!(
        !admitted.templates["page.txt"]
            .blocks_definitions
            .contains_key("unused")
    );
    assert!(
        admitted.templates["unrelated.txt"]
            .blocks_definitions
            .is_empty()
    );
    let mut unrelated = closure();
    unrelated.templates.insert(
        "unrelated.txt".into(),
        tera::Template::new(
            "unrelated.txt",
            None,
            &"large unrelated public literal ".repeat(1024),
        )
        .unwrap(),
    );
    let unrelated_storage = NativeStorage::new(usize::MAX);
    unrelated
        .build_inheritance_chains_bounded(Some(&unrelated_storage))
        .unwrap();
    assert_eq!(unrelated_storage.peak.get(), recording.peak.get());
    let mut rejected = closure();
    let limited = NativeStorage::new(recording.peak.get() - 1);
    assert!(
        rejected
            .build_inheritance_chains_bounded(Some(&limited))
            .is_err()
    );
    assert!(limited.rejected.get());
    assert!(
        rejected
            .templates
            .values()
            .all(|template| template.parents.is_empty() && template.blocks_definitions.is_empty())
    );
    let exact = NativeStorage::new(recording.peak.get());
    rejected
        .build_inheritance_chains_bounded(Some(&exact))
        .unwrap();
    assert_eq!(
        rejected.render("page.txt", &tera::Context::new()).unwrap(),
        admitted.render("page.txt", &tera::Context::new()).unwrap()
    );
}
#[test]
fn flat_native_pratt_operators_are_depth_bounded_before_ast_construction() {
    let source = format!("{{{{ {} }}}}", vec!["1"; 192].join(" + "));
    let mut limits = Limits::bounded();
    limits.depth = 4;
    assert_eq!(
        template::validate_source(source.as_bytes(), &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    assert_eq!(one("{{ (2 + 3) * 4 }}", b"{}").bytes, b"20");
}
#[cfg(feature = "html")]
#[test]
fn normal_html_escape_safe_trust_and_unsafe_contexts_are_separate() {
    let source = [Resource {
        name: "page.html",
        artifact: "template",
        bytes: b"<p>{{ value }}</p>",
    }];
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    let result = template::render(
        &source,
        "page.html",
        template::ContextInput {
            bytes: br#"{"value":"<>&"}"#,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"<p>&lt;&gt;&amp;</p>");
    for bytes in [
        b"<p>{{ value | safe }}</p>".as_slice(),
        b"<script>{{ value }}</script>",
        b"<style>{{ value }}</style>",
        b"<a href='{{ value }}'>x</a>",
    ] {
        assert!(
            template::render(
                &[Resource {
                    name: "page.html",
                    artifact: "template",
                    bytes
                }],
                "page.html",
                template::ContextInput {
                    bytes: br#"{"value":"</script>"}"#,
                    artifact: "content"
                },
                &selected,
                None,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    }
    selected.trusted_safe = true;
    assert_eq!(
        template::render(
            &[Resource {
                name: "page.html",
                artifact: "template",
                bytes: b"<p>{{ value | safe }}</p>"
            }],
            "page.html",
            template::ContextInput {
                bytes: br#"{"value":"<b>x</b>"}"#,
                artifact: "content"
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
        .bytes,
        b"<p><b>x</b></p>"
    );
}

#[test]
fn owned_roots_and_empty_lexical_inventory_are_actual_original_ranges() {
    for source in [b"".as_slice(), b"plain", b"Hello {{ name }}"] {
        let mut roots = Vec::new();
        let mut lexical = Vec::new();
        template::source_units(
            source,
            "original",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                if unit.path.is_empty() {
                    let span = unit.span.expect("owned roots have actual spans");
                    roots.push((*unit.universe, span.start, span.end));
                }
                if *unit.universe == Universe::LexicalTrivia {
                    lexical.push(unit.span.unwrap().end - unit.span.unwrap().start);
                }
                Ok(())
            },
        )
        .unwrap();
        for universe in [Universe::Syntax, Universe::TypedValues] {
            assert!(roots.contains(&(universe, 0, source.len() as u64)));
        }
        assert!(!lexical.is_empty());
        assert_eq!(lexical.iter().sum::<u64>(), source.len() as u64);
    }
}

#[test]
fn required_static_include_groups_are_checked_even_when_unexecuted() {
    let missing = [Resource {
        name: "main",
        artifact: "template",
        bytes: b"{% if false %}{% include 'required-but-absent' %}{% endif %}",
    }];
    let error = template::render(
        &missing,
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::DependencyIncomplete);
    let resources = [
        Resource { name: "main", artifact: "template", bytes: b"{% include ['absent', 'present', 'later'] %}{% include 'optional' ignore missing %}" },
        Resource { name: "present", artifact: "present", bytes: b"selected" },
        Resource { name: "later", artifact: "later", bytes: b"not-selected" },
    ];
    let result = template::render(
        &resources,
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"selected");
    let candidates: Vec<_> = result
        .dependencies
        .iter()
        .filter(|edge| !edge.ignore_missing)
        .collect();
    assert_eq!(
        candidates
            .iter()
            .map(|edge| edge.target.as_str())
            .collect::<Vec<_>>(),
        ["absent", "present", "later"]
    );
    assert_eq!(
        candidates
            .iter()
            .map(|edge| edge.candidate)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(
        candidates
            .iter()
            .all(|edge| edge.group == candidates[0].group)
    );
    assert!(
        result
            .dependencies
            .iter()
            .any(|edge| edge.ignore_missing && !edge.present && edge.target == "optional")
    );
    assert!(!result.observations.iter().any(
        |event| matches!(event, Observation::Enter { span, .. } if span.artifact_id == "later")
    ));
}

#[test]
fn literal_assignment_and_default_sources_are_real_native_occurrences() {
    let source = "{% set alias = 'literal-origin' %}{{ alias }}{{ missing | default(value='actual-default') }}";
    let rendered = one(source, b"{}");
    assert_eq!(rendered.bytes, b"literal-originactual-default");
    let (assignment, contributors) = rendered
        .observations
        .iter()
        .enumerate()
        .find_map(|(id, event)| match event {
            Observation::Assignment {
                declaration: Some(span),
                contributor_events,
                ..
            } => {
                assert_eq!(
                    &source[span.start..span.end],
                    "{% set alias = 'literal-origin' %}"
                );
                Some((id, contributor_events))
            }
            _ => None,
        })
        .unwrap();
    assert!(contributors.iter().any(|id| matches!(&rendered.observations[*id], Observation::Evaluate { span, .. } if &source[span.start..span.end] == "'literal-origin'")));
    assert!(rendered.observations.iter().any(
        |event| matches!(event, Observation::Lookup { binding: Some(id), .. } if *id == assignment)
    ));
    assert!(rendered.observations.iter().any(|event| matches!(event, Observation::Evaluate { span, .. } if &source[span.start..span.end] == "'actual-default'")));
    let unused = one(
        "{{ value | default(value='unused-default') }}",
        br#"{"value":"present"}"#,
    );
    assert_eq!(unused.bytes, b"present");
    assert!(!unused.observations.iter().any(|event| matches!(event, Observation::Evaluate { span, .. } if &"{{ value | default(value='unused-default') }}"[span.start..span.end] == "'unused-default'")));
}

#[test]
fn environment_origin_is_bound_by_selected_resource_not_equal_text() {
    let mut selected = policy();
    selected
        .environment
        .insert("SITE_TITLE".into(), "same".into());
    let template = [Resource {
        name: "main",
        artifact: "template",
        bytes: b"{{ get_env(name='SITE_TITLE') }}",
    }];
    let bytes = br#"{"environment":{"SITE_TITLE":"same","OTHER":"same"}}"#;
    let mismatch = template::render(
        &template,
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &selected,
        Some(Resource {
            name: "policy",
            artifact: "policy",
            bytes,
        }),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(mismatch.disposition, Disposition::InvalidInput);
    let bytes = br#"{"environment":{"SITE_TITLE":"same"}}"#;
    let result = template::render(
        &template,
        "main",
        template::ContextInput {
            bytes: br#"{"unrelated":"same"}"#,
            artifact: "content",
        },
        &selected,
        Some(Resource {
            name: "policy",
            artifact: "policy",
            bytes,
        }),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"same");
    let origin = result
        .observations
        .iter()
        .find_map(|event| match event {
            Observation::Function {
                name,
                direct: Some(origin),
                origin_unknown: false,
                ..
            } if name == "get_env" => Some(origin),
            _ => None,
        })
        .unwrap();
    assert_eq!(origin.pointer.as_deref(), Some("/environment/SITE_TITLE"));
    assert_eq!(origin.span.artifact_id, "policy");
    assert_eq!(&bytes[origin.span.start..origin.span.end], br#""same""#);
    let unknown = template::render(
        &template,
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert!(unknown.observations.iter().any(|event| matches!(
        event,
        Observation::Function {
            direct: None,
            origin_unknown: true,
            ..
        }
    )));
}

#[test]
fn output_and_native_static_temporary_failures_keep_typed_limits() {
    for source in [
        "abcdefgh",
        "{% filter upper %}abcdefgh{% endfilter %}",
        "{% macro m() %}abcdefgh{% endmacro m %}{{ self::m() | upper }}",
    ] {
        let mut limits = Limits::bounded();
        limits.output_bytes = 4;
        let error = template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content",
            },
            &policy(),
            None,
            &limits,
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.disposition, Disposition::LimitExceeded, "{source}");
    }
}

#[test]
fn join_and_indent_admit_real_products_not_just_argument_sizes() {
    let data =
        serde_json::to_vec(&serde_json::json!({"xs":vec!["";500], "separator":"x".repeat(16000)}))
            .unwrap();
    let source = [Resource {
        name: "main",
        artifact: "template",
        bytes: b"{{ xs | join(sep=separator) }}",
    }];
    let error = template::render(
        &source,
        "main",
        template::ContextInput {
            bytes: &data,
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(
        one(
            "{{ xs | join(sep=separator) }}",
            br#"{"xs":["A","","B"],"separator":"--"}"#
        )
        .bytes,
        b"A----B"
    );
    assert_eq!(
        one("{{ ['A','B'] | join(sep='\\n') }}", b"{}").bytes,
        b"A\nB"
    );
    let data = serde_json::to_vec(
        &serde_json::json!({"text":"a\n".repeat(500), "prefix":"x".repeat(16000)}),
    )
    .unwrap();
    let error = template::render(
        &[Resource {
            name: "main",
            artifact: "template",
            bytes: b"{{ text | indent(prefix=prefix) }}",
        }],
        "main",
        template::ContextInput {
            bytes: &data,
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(
        one(
            "{{ text | indent(prefix='--', first=true, blank=true) }}",
            br#"{"text":"a\n\nb"}"#
        )
        .bytes,
        b"--a\n--\n--b"
    );
}

#[cfg(feature = "html")]
#[test]
fn every_interpolation_obeys_context_even_without_lookups() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.environment.insert("PAYLOAD".into(), "1+1".into());
    for source in [
        "<script>{{ '1+1' }}</script>",
        "<script>{{ get_env(name='PAYLOAD') }}</script>",
        "<style>{{ 'red' }}</style>",
        "<a onclick=\"{{ 'alert(1)' }}\">x</a>",
        "<{{ 'a' }}>x</a>",
    ] {
        let error = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "page",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.code, "unsafe_html_context", "{source}");
    }
}

#[cfg(feature = "html")]
#[test]
fn quoted_site_attributes_use_native_decoded_values_and_no_raw_trust() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let source = b"<a href=\"{{ url }}\" title=\"{{ title }}\" class='{{ class }}' lang=\"{{ language }}\" dir='{{ direction }}' hreflang=\"{{ alternate }}\"><img src=\"{{ logo }}\" alt='{{ name }}'></a>";
    let data = br#"{"url":"/about?q=1&x=2","title":"a\"&<b","class":"nav active","logo":"/logo.svg","name":"A'B","language":"de-CH","direction":"rtl","alternate":"en\" onclick=\"alert(1)"}"#;
    let result = template::render(
        &[Resource {
            name: "page",
            artifact: "template",
            bytes: source,
        }],
        "page",
        template::ContextInput {
            bytes: data,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let parsed = regen_render::html::parse(
        &result.bytes,
        "output",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for (name, value) in [
        ("href", "/about?q=1&x=2"),
        ("title", "a\"&<b"),
        ("class", "nav active"),
        ("src", "/logo.svg"),
        ("alt", "A'B"),
        ("lang", "de-CH"),
        ("dir", "rtl"),
        ("hreflang", "en\" onclick=\"alert(1)"),
    ] {
        assert!(
            parsed
                .attributes
                .iter()
                .any(|attribute| attribute.normalized_name == name
                    && attribute.value.as_deref() == Some(value))
        );
    }
    assert!(
        !parsed
            .attributes
            .iter()
            .any(|attribute| attribute.normalized_name == "onclick")
    );
    assert!(
        !result
            .observations
            .iter()
            .any(|event| matches!(event, Observation::Safe { .. }))
    );
    for source in [
        "<a href=\"{{ value }}\">x</a>",
        "<a href=\"java{{ value }}\">x</a>",
        "<a href=\"java&#x73;cript:{{ value }}\">x</a>",
        "<a {{ value }}=\"x\">x</a>",
        "<a href={{ value }}>x</a>",
        "<a onclick=\"{{ value }}\">x</a>",
        "<script src=\"{{ value }}\"></script>",
    ] {
        let value = if source.contains("java{{") {
            "script:alert(1)"
        } else {
            "javascript:alert(1)"
        };
        let data = serde_json::to_vec(&serde_json::json!({"value":value})).unwrap();
        let error = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "page",
            template::ContextInput {
                bytes: &data,
                artifact: "content",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.code, "unsafe_html_context", "{source}");
    }
    for value in [
        "java\tscript:alert(1)",
        " javascript:alert(1)",
        "data:text/html,x",
        "//evil.invalid/x",
        "\\\\evil.invalid/x",
    ] {
        let data = serde_json::to_vec(&serde_json::json!({"value":value})).unwrap();
        assert!(
            template::render(
                &[Resource {
                    name: "page",
                    artifact: "template",
                    bytes: b"<a href=\"{{ value }}\">x</a>"
                }],
                "page",
                template::ContextInput {
                    bytes: &data,
                    artifact: "content"
                },
                &selected,
                None,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    }
    // Validate the full combined attribute, not separately safe fragments.
    let data = br#"{"a":"java","b":"script:alert(1)"}"#;
    assert!(
        template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: b"<a href=\"{{ a }}{{ b }}\">x</a>"
            }],
            "page",
            template::ContextInput {
                bytes: data,
                artifact: "content"
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
}

#[cfg(feature = "html")]
#[test]
fn quoted_site_metadata_graphics_and_responsive_images_preserve_decoded_values() {
    let source = r#"<meta name="description" content="{{ text }}"><time datetime="{{ date }}">Date</time><div data-phrases="{{ text }}" aria-controls="{{ control }}"><svg viewBox="0 0 {{ extent }} {{ extent }}"><path d="{{ path }}"></path></svg><img src="/small.jpg" srcset="{{ images }}" width="{{ width }}" height="40" alt=""></div>"#;
    let values = serde_json::json!({
        "text": "A\"'><img src=x onerror=alert(1)>&B",
        "date": "2026-10-31\" onmouseover=\"alert(1)",
        "control": "panel\" onclick=\"alert(1)",
        "extent": "462.588",
        "path": "M0 0L24 24Z",
        "images": "/small.jpg 480w, /large.jpg?x=1&y=2 960w",
        "width": 960,
    });
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let data = serde_json::to_vec(&values).unwrap();
    let result = template::render(
        &[Resource {
            name: "page",
            artifact: "template",
            bytes: source.as_bytes(),
        }],
        "page",
        template::ContextInput {
            bytes: &data,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let parsed = regen_render::html::parse(
        &result.bytes,
        "output",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for (name, expected) in [
        ("content", values["text"].as_str().unwrap()),
        ("datetime", values["date"].as_str().unwrap()),
        ("data-phrases", values["text"].as_str().unwrap()),
        ("aria-controls", values["control"].as_str().unwrap()),
        ("viewbox", "0 0 462.588 462.588"),
        ("d", "M0 0L24 24Z"),
        ("srcset", values["images"].as_str().unwrap()),
        ("width", "960"),
    ] {
        assert!(
            parsed
                .attributes
                .iter()
                .any(|attribute| attribute.normalized_name == name
                    && attribute.value.as_deref() == Some(expected)),
            "{name}"
        );
    }
    assert!(
        !parsed
            .attributes
            .iter()
            .any(|attribute| matches!(attribute.normalized_name.as_str(), "onclick" | "onerror"))
    );
    assert_eq!(
        parsed
            .tokens
            .iter()
            .filter(|token| token.kind == "start_tag" && token.name.as_deref() == Some("img"))
            .count(),
        1
    );
}

#[cfg(feature = "html")]
#[test]
fn svg_label_coordinates_preserve_values_without_enabling_attribute_injection() {
    let source = r#"<svg viewBox="0 0 240 100"><text x="{{ x }}" y="{{ y }}">{{ label }}<tspan x="{{ x }}" y="{{ y }}">Next</tspan></text></svg>"#;
    let values = serde_json::json!({
        "x": "24\" onload=\"alert(1)",
        "y": "54",
        "label": "<script>alert(1)</script>",
    });
    let data = serde_json::to_vec(&values).unwrap();
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let result = template::render(
        &[Resource {
            name: "page",
            artifact: "template",
            bytes: source.as_bytes(),
        }],
        "page",
        template::ContextInput {
            bytes: &data,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let parsed = regen_render::html::parse(
        &result.bytes,
        "output",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        parsed
            .attributes
            .iter()
            .filter(|attribute| attribute.normalized_name == "x"
                && attribute.value.as_deref() == values["x"].as_str())
            .count(),
        2
    );
    assert_eq!(
        parsed
            .attributes
            .iter()
            .filter(|attribute| attribute.normalized_name == "y"
                && attribute.value.as_deref() == Some("54"))
            .count(),
        2
    );
    assert!(
        !parsed
            .attributes
            .iter()
            .any(|attribute| attribute.normalized_name == "onload")
    );
    assert!(
        !parsed
            .tokens
            .iter()
            .any(|token| token.kind == "start_tag" && token.name.as_deref() == Some("script"))
    );
}

#[cfg(feature = "html")]
#[test]
fn quoted_site_extensions_do_not_admit_active_or_malformed_contexts() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    for (source, value) in [
        (
            "<meta http-equiv='refresh' content='{{ value }}'>",
            "0;url=javascript:alert(1)",
        ),
        (
            "<meta name='description' http-equiv='refresh' content='{{ value }}'>",
            "0;url=/away",
        ),
        ("<meta content='{{ value }}'>", "unclassified"),
        (
            "<div style='{{ value }}'></div>",
            "background:url(/image.svg)",
        ),
        (
            "<iframe srcdoc='{{ value }}'></iframe>",
            "<script>alert(1)</script>",
        ),
        (
            "<svg><animate attributeName='{{ value }}'></animate></svg>",
            "onload",
        ),
        ("<div x='{{ value }}'></div>", "24"),
        (
            "<svg><text x={{ value }}>Label</text></svg>",
            "24 onload=alert(1)",
        ),
        ("<div data-value={{ value }}></div>", "x onclick=alert(1)"),
        (
            "<img srcset='{{ value }}'>",
            "/a.jpg 1x, javascript:alert(1) 2x",
        ),
        (
            "<img srcset='{{ value }}'>",
            "/a.jpg 1x, data:image/svg+xml,x 2x",
        ),
        ("<img srcset='{{ value }}'>", "//remote.invalid/a.jpg 1x"),
        ("<img srcset='{{ value }}'>", "/a.jpg 1x 2x"),
        ("<img srcset='{{ value }}'>", "/a.jpg 0w"),
        ("<img srcset='{{ value }}'>", "/a.jpg NaNx"),
        ("<img srcset='{{ value }}'>", "/a.jpg 10h"),
        ("<img srcset='{{ value }}'>", "/a.jpg 1x,"),
        ("<script srcset='{{ value }}'></script>", "/a.jpg 1x"),
    ] {
        let data = serde_json::to_vec(&serde_json::json!({"value":value})).unwrap();
        let error = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "page",
            template::ContextInput {
                bytes: &data,
                artifact: "content",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.code, "unsafe_html_context", "{source}: {value}");
    }
}

#[test]
fn nul_data_survives_native_loop_observations_without_control_nul() {
    let result = one(
        "{% for key,value in data %}{{ key }}:{{ value }}{% endfor %}",
        br#"{"data":{"\u0000":"x"}}"#,
    );
    assert_eq!(result.bytes, b"\0:x");
    assert!(result.observations.iter().any(
        |event| matches!(event, Observation::Lookup { loop_key: Some(key), .. } if key == "\0")
    ));
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Lookup { direct: Some(origin), .. } if origin.span.artifact_id == "content" && origin.pointer.is_none())));
    let wire = serde_json::to_value(result).unwrap();
    fn control_safe(value: &serde_json::Value) {
        match value {
            serde_json::Value::String(value) => assert!(!value.contains('\0')),
            serde_json::Value::Array(values) => {
                for value in values {
                    control_safe(value);
                }
            }
            serde_json::Value::Object(values) => {
                for (key, value) in values {
                    assert!(!key.contains('\0'));
                    control_safe(value);
                }
            }
            _ => {}
        }
    }
    control_safe(&wire);
    assert!(
        wire["observations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["loop_key"]
                == serde_json::json!({"encoding":"utf8_hex","bytes":"00"}))
    );
}

#[cfg(feature = "html")]
#[test]
fn native_macro_markup_keeps_static_structure_and_checked_nested_sites() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let source = "{% macro link(url,title) %}<a href=\"{{ url }}\">{{ title }}</a>{% endmacro link %}{{ self::link(url=url,title=title) }}";
    let result = template::render(
        &[Resource {
            name: "page",
            artifact: "template",
            bytes: source.as_bytes(),
        }],
        "page",
        template::ContextInput {
            bytes: br#"{"url":"/about","title":"<&>"}"#,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let parse = |bytes| {
        regen_render::html::parse(
            bytes,
            "rendered",
            &regen_render::html::ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap()
    };
    assert!(regen_render::html::compare(
        &parse(&result.bytes),
        &parse(b"<a href=\"/about\">&lt;&amp;&gt;</a>"),
        &regen_render::html::Comparison {
            comments: true,
            whitespace: true,
            attribute_order: true
        },
    ));
    let error = template::render(
        &[Resource {
            name: "page",
            artifact: "template",
            bytes: source.as_bytes(),
        }],
        "page",
        template::ContextInput {
            bytes: br#"{"url":"javascript:alert(1)","title":"x"}"#,
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(error.code, "unsafe_html_context");
    for source in [
        "{% macro payload() %}1+1{% endmacro payload %}<script>{{ self::payload() }}</script>",
        "{% macro payload() %}javascript:alert(1){% endmacro payload %}<a href=\"{{ self::payload() }}\">x</a>",
        "{% macro payload() %}a{% endmacro payload %}<{{ self::payload() }}>x</a>",
    ] {
        let error = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "page",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.code, "unsafe_html_context", "{source}");
    }
    assert_eq!(
        template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: b"<p>{{ values }}</p>"
            }],
            "page",
            template::ContextInput {
                bytes: br#"{"values":["<b>","&"]}"#,
                artifact: "content"
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
        .bytes,
        b"<p>[&lt;b&gt;, &amp;]</p>"
    );
    assert_eq!(
        template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: b"<p>{{ '<b>' ~ value }}</p>"
            }],
            "page",
            template::ContextInput {
                bytes: br#"{"value":"&"}"#,
                artifact: "content"
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
        .bytes,
        b"<p>&lt;b&gt;&amp;</p>"
    );
}

#[test]
fn ignored_macro_arguments_and_short_circuit_operands_keep_native_semantics() {
    for (source, expected) in [
        (
            "{% macro m() %}ok{% endmacro m %}{{ self::m(ignored=secret) | upper }}",
            b"OK".as_slice(),
        ),
        (
            "{% macro m(value) %}{{ value }}{% endmacro m %}{{ self::m(value=false and secret) | upper }}",
            b"FALSE".as_slice(),
        ),
        (
            "{{ get_env(name='absent', default=true or secret) }}",
            b"true".as_slice(),
        ),
        ("{{ [(false and secret)] | join }}", b"false".as_slice()),
    ] {
        // No secret binding is supplied: accidentally evaluating an ignored
        // macro argument would change native behavior, not just the evidence.
        let result = one(source, b"{}");
        assert_eq!(result.bytes, expected);
        assert!(
            !result
                .observations
                .iter()
                .any(|event| matches!(event, Observation::Lookup { key, .. } if key == "secret"))
        );
        let ignored = source.find("secret").unwrap();
        assert!(!result.observations.iter().any(|event| matches!(event,
            Observation::Evaluate { span, executed: true, .. } if span.start <= ignored && ignored + 6 <= span.end)));
    }
}

#[test]
fn magical_context_dump_preserves_pretty_bytes_and_actual_contributors() {
    let result = one("{{ __tera_context }}", br#"{"secret":"value"}"#);
    assert_eq!(result.bytes, b"{\n  \"secret\": \"value\"\n}");
    let lookup = result
        .observations
        .iter()
        .enumerate()
        .find_map(|(id, event)| match event {
            Observation::Lookup {
                key,
                direct: Some(origin),
                found: true,
                ..
            } if key == "secret" => {
                assert_eq!(origin.pointer.as_deref(), Some("/secret"));
                assert_eq!(origin.span.artifact_id, "content");
                assert_eq!(
                    origin.span.sha256,
                    regen_core::sha256(br#"{"secret":"value"}"#)
                );
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Emit { contributor_events, .. } if contributor_events.contains(&lookup))));

    let source = "{% set alias = secret %}{{ __tera_context }}";
    let result = one(source, br#"{"secret":"value"}"#);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.bytes).unwrap(),
        serde_json::json!({"alias":"value","secret":"value"})
    );
    let assignment = result
        .observations
        .iter()
        .position(|event| matches!(event, Observation::Assignment { key, .. } if key == "alias"))
        .unwrap();
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Lookup { key, binding: Some(id), .. } if key == "alias" && *id == assignment)));
}

#[test]
fn magical_dump_keeps_native_frame_merge_and_macro_isolation() {
    let source = "{% set shadow = 'outer' %}{% for value in xs %}{% set shadow = 'inner' %}{{ __tera_context }}{% endfor %}";
    let result = one(source, br#"{"xs":["item"],"value":"user","shadow":"user"}"#);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.bytes).unwrap(),
        serde_json::json!({"xs":["item"],"value":"item","shadow":"outer"})
    );
    let outer = result
        .observations
        .iter()
        .position(|event| matches!(event, Observation::Assignment { key, .. } if key == "shadow"))
        .unwrap();
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Lookup { key, binding: Some(id), .. } if key == "shadow" && *id == outer)));
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Lookup { key, kind, iteration: Some(0), direct: Some(origin), .. } if key == "value" && kind == "loop" && origin.pointer.as_deref() == Some("/xs/0"))));

    let source = "{% macro m(value) %}{% set local = value %}{{ __tera_context }}{% endmacro m %}{{ self::m(value=secret) }}";
    let result = one(source, br#"{"secret":"bound","hidden":"not-visible"}"#);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.bytes).unwrap(),
        serde_json::json!({"value":"bound","local":"bound"})
    );
    assert!(
        !result
            .observations
            .iter()
            .any(|event| matches!(event, Observation::Lookup { key, .. } if key == "hidden"))
    );
    let argument = result
        .observations
        .iter()
        .position(|event| matches!(event, Observation::Argument { key, .. } if key == "value"))
        .unwrap();
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Lookup { key, binding: Some(id), .. } if key == "value" && *id == argument)));

    let sources = [
        Resource {
            name: "main",
            artifact: "main",
            bytes: b"{% set outer = 'bound' %}{% include 'piece' %}",
        },
        Resource {
            name: "piece",
            artifact: "piece",
            bytes: b"{% set local = 'included' %}{{ __tera_context }}",
        },
    ];
    let result = template::render(
        &sources,
        "main",
        template::ContextInput {
            bytes: br#"{"secret":"value"}"#,
            artifact: "content",
        },
        &policy(),
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.bytes).unwrap(),
        serde_json::json!({"outer":"bound","local":"included","secret":"value"})
    );
}

#[derive(Debug)]
struct DumpAdmission {
    maximum: u64,
    admissions: std::cell::RefCell<Vec<u64>>,
    lookups: Cell<usize>,
}
impl tera::observation::Observer for DumpAdmission {
    fn event(&self, event: tera::observation::Event<'_>) {
        if matches!(event, tera::observation::Event::Lookup { .. }) {
            self.lookups.set(self.lookups.get() + 1);
        }
    }
    fn checkpoint(&self) -> tera::Result<()> {
        Ok(())
    }
    fn temporary_limit(&self) -> u64 {
        self.maximum
    }
    fn budget(&self, bytes: u64) -> tera::Result<()> {
        self.admissions.borrow_mut().push(bytes);
        if bytes > self.maximum {
            Err(tera::Error::resource_limit("consumer dump admission"))
        } else {
            Ok(())
        }
    }
}
#[test]
fn magical_dump_admits_snapshot_and_serialization_before_their_allocations() {
    let mut native = tera::Tera::default();
    native
        .add_raw_template("main", "{{ __tera_context }}")
        .unwrap();
    let mut context = tera::Context::new();
    context.insert("value", &"x".repeat(1024));
    // Snapshot storage is the first admission; denial precedes value lookups.
    let observer = DumpAdmission {
        maximum: 1,
        admissions: Default::default(),
        lookups: Cell::new(0),
    };
    let mut output = Vec::new();
    assert!(
        tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
            .render_observed(&observer, &mut output)
            .is_err()
    );
    assert!(output.is_empty());
    assert_eq!(observer.lookups.get(), 0);
    assert!(observer.admissions.borrow()[0] > 1);
    // A larger budget admits the borrowed snapshot, then the counting pass
    // rejects the pretty string; no rendered prefix is emitted.
    let observer = DumpAdmission {
        maximum: 512,
        admissions: Default::default(),
        lookups: Cell::new(0),
    };
    assert!(
        tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
            .render_observed(&observer, &mut output)
            .is_err()
    );
    assert!(output.is_empty());
    let admissions = observer.admissions.borrow();
    assert!(admissions[0] <= 512 && admissions.iter().any(|bytes| *bytes > 512));
    let mut limits = Limits::bounded();
    limits.output_bytes = 512;
    let data = serde_json::to_vec(&serde_json::json!({"value":"x".repeat(1024)})).unwrap();
    assert_eq!(
        template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: b"{{ __tera_context }}"
            }],
            "main",
            template::ContextInput {
                bytes: &data,
                artifact: "content"
            },
            &policy(),
            None,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
}

#[test]
fn direct_environment_is_admitted_without_a_provenance_source() {
    let mut selected = policy();
    selected
        .environment
        .insert("UNUSED".into(), "x".repeat(8 * 1024 * 1024));
    let mut limits = Limits::bounded();
    limits.memory_bytes = 64 * 1024;
    let source = [Resource {
        name: "main",
        artifact: "template",
        bytes: b"Hello",
    }];
    assert_eq!(
        template::render(
            &source,
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &selected,
            None,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    let mut selected = policy();
    selected.environment.insert("A".into(), "".into());
    selected.environment.insert("B".into(), "".into());
    let mut limits = Limits::bounded();
    limits.units = 1;
    assert_eq!(
        template::render(
            &source,
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &selected,
            None,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    let mut limits = Limits::bounded();
    limits.input_resource_bytes = 16;
    selected.environment = BTreeMap::from([("a-long-environment-key".into(), "".into())]);
    assert_eq!(
        template::render(
            &source,
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &selected,
            None,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    selected.environment = BTreeMap::from([("BIG".into(), "x".repeat(1024))]);
    let mut limits = Limits::bounded();
    limits.output_bytes = 512;
    assert_eq!(
        template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: b"{{ get_env(name='BIG') }}"
            }],
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content"
            },
            &selected,
            None,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    selected.environment = BTreeMap::from([("SMALL".into(), "value".into())]);
    let result = template::render(
        &[Resource {
            name: "main",
            artifact: "template",
            bytes: b"{{ get_env(name='SMALL') }}",
        }],
        "main",
        template::ContextInput {
            bytes: b"{}",
            artifact: "content",
        },
        &selected,
        None,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(result.bytes, b"value");
    assert!(result.observations.iter().any(|event| matches!(event, Observation::Function { name, direct: None, origin_unknown: true, .. } if name == "get_env")));
}

#[test]
fn identical_named_argument_calls_reproduce_native_observations() {
    for (source, data, output) in [
        (
            "{{ value | replace(from=needle, to=replacement) }}",
            br#"{"value":"AA","needle":"A","replacement":"B"}"#.as_slice(),
            b"BB".as_slice(),
        ),
        (
            "{% filter replace(from=needle, to=replacement) %}AA{% endfilter %}",
            br#"{"needle":"A","replacement":"B"}"#.as_slice(),
            b"BB".as_slice(),
        ),
        (
            "{{ get_env(name=selected, default=fallback) }}",
            br#"{"selected":"absent","fallback":"fallback"}"#.as_slice(),
            b"fallback".as_slice(),
        ),
        (
            "{{ range(end=stop, start=begin, step_by=step) | join(sep=',') }}",
            br#"{"begin":1,"stop":5,"step":2}"#.as_slice(),
            b"1,3".as_slice(),
        ),
        (
            "{% macro show(left,right) %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(left=first,right=second) }}",
            br#"{"first":"left","second":"right"}"#.as_slice(),
            b"left-right".as_slice(),
        ),
        (
            "{% macro show(left,right) %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(right=second,left=first) | upper }}",
            br#"{"first":"left","second":"right"}"#.as_slice(),
            b"LEFT-RIGHT".as_slice(),
        ),
        (
            "{% macro show(left='left',right='right') %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show() }}",
            b"{}".as_slice(),
            b"left-right".as_slice(),
        ),
        (
            "{% macro show(left='left',right='unused') %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(right=second,ignored=secret) }}",
            br#"{"second":"right"}"#.as_slice(),
            b"left-right".as_slice(),
        ),
        (
            "{{ missing | default(value=fallback, ignored=secret) }}",
            br#"{"fallback":"fallback"}"#.as_slice(),
            b"fallback".as_slice(),
        ),
        (
            "{{ value | default(value=secret) }}",
            br#"{"value":"kept"}"#.as_slice(),
            b"kept".as_slice(),
        ),
    ] {
        let first = one(source, data);
        assert_eq!(first.bytes, output);
        let observations = serde_json::to_vec(&first.observations).unwrap();
        for _ in 0..32 {
            let repeated = one(source, data);
            assert_eq!(repeated.bytes, output);
            assert_eq!(
                serde_json::to_vec(&repeated.observations).unwrap(),
                observations,
                "identical complete inputs must not inherit randomized argument-map iteration"
            );
        }
    }
}

#[test]
fn named_argument_winners_defaults_and_original_intervals_stay_native() {
    for (source, data, expected) in [
        (
            "{{ value | replace(from=secret, from=needle, to=secret, to=replacement) }}",
            br#"{"value":"AA","needle":"A","replacement":"B"}"#.as_slice(),
            b"BB".as_slice(),
        ),
        (
            "{{ get_env(name=secret, name=selected, default=secret, default=fallback) }}",
            br#"{"selected":"absent","fallback":"fallback"}"#.as_slice(),
            b"fallback".as_slice(),
        ),
        (
            "{% macro show(left='unused',left='left',right='right') %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(ignored=secret) }}",
            b"{}".as_slice(),
            b"left-right".as_slice(),
        ),
        (
            "{% macro show(left='unused',right='right') %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(left=secret,left=first,ignored=secret) }}",
            br#"{"first":"left"}"#.as_slice(),
            b"left-right".as_slice(),
        ),
    ] {
        let result = one(source, data);
        assert_eq!(result.bytes, expected);
        assert!(!result.observations.iter().any(|event| matches!(event,
            Observation::Lookup { key, .. } if key == "secret")));
        for (start, _) in source.match_indices("secret") {
            assert!(!result.observations.iter().any(|event| matches!(event,
                Observation::Evaluate { span, executed: true, .. }
                if span.start <= start && start + "secret".len() <= span.end)));
        }
    }

    let source = "{% macro show(left='default-left',right='default-right') %}{{ left }}-{{ right }}{% endmacro show %}{{ self::show(right=selected,ignored=secret) }}";
    let result = one(source, br#"{"selected":"supplied-right"}"#);
    assert_eq!(result.bytes, b"default-left-supplied-right");
    let mut arguments = 0;
    for (id, event) in result.observations.iter().enumerate() {
        if let Observation::Argument {
            key,
            defaulted,
            declaration,
            contributor_events,
        } = event
        {
            arguments += 1;
            let declaration = declaration.as_ref().unwrap();
            let expression = &source[declaration.start..declaration.end];
            match key.as_str() {
                "left" => {
                    assert!(*defaulted);
                    assert_eq!(expression, "'default-left'");
                }
                "right" => {
                    assert!(!defaulted);
                    assert_eq!(expression, "selected");
                }
                _ => panic!("ignored arguments must not be bound"),
            }
            assert_eq!(declaration.artifact_id, "template-main");
            assert!(!contributor_events.is_empty());
            assert!(
                contributor_events
                    .iter()
                    .all(|contributor| *contributor < id)
            );
            assert!(
                result
                    .observations
                    .iter()
                    .enumerate()
                    .any(|(lookup, event)| matches!(event,
                Observation::Lookup { key: lookup_key, binding: Some(binding), .. }
                if lookup_key == key && *binding == id && lookup > id))
            );
        }
    }
    assert_eq!(arguments, 2);
}

#[test]
fn named_argument_ordering_storage_is_admitted_before_operand_evaluation() {
    let bytes = (3 * size_of::<(&String, &tera::ast::Expr)>()) as u64;
    for source in [
        "{{ range(start=begin,end=stop,step_by=step) }}",
        "{{ '' | replace(from=needle,to=replacement,extra=unused) }}",
        "{% filter replace(from=needle,to=replacement,extra=unused) %}{% endfilter %}",
        "{% macro show(left,right,third) %}{{ left }}{% endmacro show %}{{ self::show(left=first,right=second,third=third) }}",
        "{% macro show(left='left',right='right',third='third') %}{{ left }}{% endmacro show %}{{ self::show() }}",
    ] {
        let mut native = tera::Tera::default();
        native.add_raw_template("main", source).unwrap();
        let observer = DumpAdmission {
            maximum: bytes - 1,
            admissions: Default::default(),
            lookups: Cell::new(0),
        };
        let context = tera::Context::new();
        let mut output = Vec::new();
        assert!(
            tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
                .render_observed(&observer, &mut output)
                .is_err(),
            "{source}"
        );
        assert!(output.is_empty(), "{source}");
        assert_eq!(observer.lookups.get(), 0, "{source}");
        assert_eq!(
            observer.admissions.borrow().last(),
            Some(&bytes),
            "{source}"
        );
    }
}

#[derive(Debug, Default)]
struct NamedArgumentTrace(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
impl tera::observation::Observer for NamedArgumentTrace {
    fn checkpoint(&self) -> tera::Result<()> {
        Ok(())
    }
    fn event(&self, event: tera::observation::Event<'_>) {
        use tera::observation::Event;
        let entry = match event {
            Event::Function { name: "mark", args } => {
                format!("observed:{}", args["label"].as_str().unwrap())
            }
            Event::Function { name, .. } => format!("observed:{name}"),
            Event::ArgumentBegin => "argument:begin".into(),
            Event::ArgumentEnd { key, .. } => format!("argument:end:{key}"),
            _ => return,
        };
        self.0.lock().unwrap().push(entry);
    }
}

#[test]
fn named_argument_callbacks_and_observations_share_actual_reproducible_causality() {
    use serde_json::Value;
    use std::{
        collections::HashMap,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use tera::ast::{
        Expr, ExprVal, FilterSection, FunctionCall, MacroCall, MacroDefinition, Node, WS,
    };
    for (kind, source) in [
        "{{ combine(right=mark(label='right'),left=mark(label='left')) }}",
        "{{ 'input' | combine(right=mark(label='right'),left=mark(label='left')) }}",
        "{% filter combine(right=mark(label='right'),left=mark(label='left')) %}input{% endfilter %}",
        "{% macro show(right,left) %}{{ left }}:{{ right }}{% endmacro show %}{{ self::show(right=mark(label='right'),left=mark(label='left')) }}",
        "{% macro show(right,left) %}{{ left }}:{{ right }}{% endmacro show %}{{ self::show(right=mark(label='right'),left=mark(label='left')) | upper }}",
    ].into_iter().enumerate() {
        let mut first = None;
        for iteration in 0..32 {
            let trace = NamedArgumentTrace::default();
            let sequence = Arc::new(AtomicUsize::new(0));
            let mut native = tera::Tera::default();
            let log = trace.0.clone();
            let counter = sequence.clone();
            native.register_function("mark", move |args: &HashMap<String, Value>| {
                log.lock().unwrap().push(format!("called:{}", args["label"].as_str().unwrap()));
                Ok(Value::String((counter.fetch_add(1, Ordering::Relaxed) + 1).to_string()))
            });
            let log = trace.0.clone();
            native.register_function("combine", move |args: &HashMap<String, Value>| {
                log.lock().unwrap().push("called:combine".into());
                Ok(Value::String(format!("{}:{}", args["left"].as_str().unwrap(), args["right"].as_str().unwrap())))
            });
            let log = trace.0.clone();
            native.register_filter("combine", move |_: &Value, args: &HashMap<String, Value>| {
                log.lock().unwrap().push("called:combine".into());
                Ok(Value::String(format!("{}:{}", args["left"].as_str().unwrap(), args["right"].as_str().unwrap())))
            });
            // Alternate native parser constructors and public AST constructors.
            // The latter have no intervals from which an order could be inferred.
            native.add_raw_template("main", if iteration % 2 == 0 { source } else { "" }).unwrap();
            if iteration % 2 != 0 {
                let mark = |label: &str| Expr::new(ExprVal::FunctionCall(FunctionCall {
                    name: "mark".into(),
                    args: HashMap::from([("label".into(), Expr::new(ExprVal::String(label.into())))]),
                }));
                let args = HashMap::from([("right".into(), mark("right")), ("left".into(), mark("left"))]);
                let template = native.templates.get_mut("main").unwrap();
                let node = match kind {
                    0 => Node::VariableBlock(WS::default(), Expr::new(ExprVal::FunctionCall(FunctionCall {
                        name: "combine".into(), args,
                    }))),
                    1 => Node::VariableBlock(WS::default(), Expr::with_filters(
                        ExprVal::String("input".into()), vec![FunctionCall { name: "combine".into(), args }],
                    )),
                    2 => Node::FilterSection(WS::default(), FilterSection {
                        filter: FunctionCall { name: "combine".into(), args },
                        body: vec![Node::Text("input".into())],
                    }, WS::default()),
                    3 | 4 => {
                        template.macros.insert("show".into(), MacroDefinition {
                            name: "show".into(),
                            args: HashMap::from([("right".into(), None), ("left".into(), None)]),
                            body: vec![
                                Node::VariableBlock(WS::default(), Expr::new(ExprVal::Ident("left".into()))),
                                Node::Text(":".into()),
                                Node::VariableBlock(WS::default(), Expr::new(ExprVal::Ident("right".into()))),
                            ],
                        });
                        let value = ExprVal::MacroCall(MacroCall { namespace: "self".into(), name: "show".into(), args });
                        let expression = if kind == 3 { Expr::new(value) } else {
                            Expr::with_filters(value, vec![FunctionCall { name: "upper".into(), args: HashMap::new() }])
                        };
                        Node::VariableBlock(WS::default(), expression)
                    }
                    _ => unreachable!(),
                };
                template.ast = vec![node];
            }
            let context = tera::Context::new();
            let mut output = Vec::new();
            tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
                .render_observed(&trace, &mut output).unwrap();
            assert_eq!(sequence.load(Ordering::Relaxed), 2);
            let events = trace.0.lock().unwrap().clone();
            for label in ["left", "right"] {
                let callback = events.iter().position(|event| event == &format!("called:{label}")).unwrap();
                assert_eq!(events[callback + 1], format!("observed:{label}"));
                if let Some(combine) = events.iter().position(|event| event == "called:combine") {
                    assert!(callback + 1 < combine);
                } else {
                    assert_eq!(events[callback - 1], "argument:begin");
                    assert_eq!(events[callback + 2], format!("argument:end:{label}"));
                }
            }
            // The callback return values expose execution order in the payload.
            // Compare runs rather than declaring either argument first.
            let current = (output.clone(), events);
            if let Some(first) = &first { assert_eq!(&current, first, "{source}"); }
            else { first = Some(current); }
            sequence.store(0, Ordering::Relaxed);
            trace.0.lock().unwrap().clear();
            assert_eq!(native.render("main", &context).unwrap().as_bytes(), output);
        }
    }
}

#[test]
fn unlocated_macro_defaults_and_zero_one_argument_fast_paths_stay_native() {
    use std::collections::HashMap;
    use tera::ast::{Expr, ExprVal, MacroCall, MacroDefinition, Node, WS};
    for arity in 0..=2 {
        let mut first = None;
        for _ in 0..32 {
            let mut native = tera::Tera::default();
            native.add_raw_template("main", "").unwrap();
            let template = native.templates.get_mut("main").unwrap();
            let mut parameters = HashMap::new();
            let mut body = Vec::new();
            for (index, key) in ["left", "right"].into_iter().take(arity).enumerate() {
                parameters.insert(
                    key.into(),
                    Some(Expr::new(ExprVal::Int((index + 1) as i64))),
                );
                if index != 0 {
                    body.push(Node::Text(":".into()));
                }
                body.push(Node::VariableBlock(
                    WS::default(),
                    Expr::new(ExprVal::Ident(key.into())),
                ));
            }
            if arity == 0 {
                body.push(Node::Text("ok".into()));
            }
            template.macros.insert(
                "show".into(),
                MacroDefinition {
                    name: "show".into(),
                    args: parameters,
                    body,
                },
            );
            let mut args = HashMap::from([(
                "ignored".into(),
                Expr::new(ExprVal::Ident("missing".into())),
            )]);
            if arity == 2 {
                args.insert("right".into(), Expr::new(ExprVal::Int(3)));
            }
            template.ast = vec![Node::VariableBlock(
                WS::default(),
                Expr::new(ExprVal::MacroCall(MacroCall {
                    namespace: "self".into(),
                    name: "show".into(),
                    args,
                })),
            )];
            let context = tera::Context::new();
            let trace = NamedArgumentTrace::default();
            let mut output = Vec::new();
            tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
                .render_observed(&trace, &mut output)
                .unwrap();
            assert_eq!(
                output,
                [b"ok".as_slice(), b"1".as_slice(), b"1:3".as_slice()][arity]
            );
            let events = trace.0.lock().unwrap().clone();
            assert_eq!(events.len(), arity * 2);
            let current = (output, events);
            if let Some(first) = &first {
                assert_eq!(&current, first);
            } else {
                first = Some(current);
            }

            // Integer values need 32 bytes, but a one-entry ordering buffer
            // would request only the reference tuple's size. It must not exist.
            let observer = DumpAdmission {
                maximum: 32,
                admissions: Default::default(),
                lookups: Cell::new(0),
            };
            let mut output = Vec::new();
            tera::Renderer::new(native.get_template("main").unwrap(), &native, &context)
                .render_observed(&observer, &mut output)
                .unwrap();
            if arity == 0 {
                assert!(observer.admissions.borrow().is_empty());
            }
            if arity == 1 {
                assert!(
                    observer
                        .admissions
                        .borrow()
                        .iter()
                        .all(|bytes| *bytes == 32)
                );
            }
        }
    }
}

#[cfg(feature = "html")]
#[test]
fn authored_script_urls_require_both_trust_and_safe_complete_quoted_values() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let source = b"<script src=\"{{ root }}client.js?v={{ version }}\"></script>";
    let data = br#"{"root":"/assets/","version":"abc123"}"#;
    let render = |selected: &Policy, data: &[u8]| {
        template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source,
            }],
            "page",
            template::ContextInput {
                bytes: data,
                artifact: "context",
            },
            selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
    };
    selected.trusted_safe = false;
    assert_eq!(
        render(&selected, data).unwrap_err().code,
        "unsafe_html_context"
    );
    selected.trusted_safe = true;
    let result = render(&selected, data).unwrap();
    let document = regen_render::html::parse(
        &result.bytes,
        "output",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert!(
        document
            .attributes
            .iter()
            .any(|a| a.normalized_name == "src"
                && a.value.as_deref() == Some("/assets/client.js?v=abc123"))
    );
    for root in [
        "javascript:",
        "data:text/javascript,",
        "//outside.invalid/",
        "/bad\\path/",
    ] {
        let data =
            serde_json::to_vec(&serde_json::json!({"root":root,"version":"abc123"})).unwrap();
        assert_eq!(
            render(&selected, &data).unwrap_err().code,
            "unsafe_html_context"
        );
    }
    selected.attributes = AttributePolicy::Deny;
    assert_eq!(
        render(&selected, data).unwrap_err().code,
        "unsafe_html_context"
    );
}

#[cfg(feature = "html")]
#[test]
fn svg_image_href_uses_resource_url_safety_not_navigation_schemes() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let source = b"<svg><image href=\"{{ root }}mark.svg\"/></svg>";
    for (root, admitted) in [
        ("/assets/", true),
        ("javascript:", false),
        ("mailto:", false),
        ("tel:", false),
        ("//outside.invalid/", false),
    ] {
        let data = serde_json::to_vec(&serde_json::json!({"root":root})).unwrap();
        let result = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source,
            }],
            "page",
            template::ContextInput {
                bytes: &data,
                artifact: "context",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        );
        if admitted {
            let rendered = result.unwrap();
            let document = regen_render::html::parse(
                &rendered.bytes,
                "output",
                &regen_render::html::ParsePolicy::document_recovery(),
                &Limits::bounded(),
                &NeverCancel,
            )
            .unwrap();
            assert!(
                document
                    .attributes
                    .iter()
                    .any(|a| a.normalized_name == "href"
                        && a.value.as_deref() == Some("/assets/mark.svg"))
            );
        } else {
            assert_eq!(result.unwrap_err().code, "unsafe_html_context");
        }
    }
}

#[cfg(feature = "html")]
#[test]
fn svg_use_reference_requires_explicit_trust_and_safe_resource_url() {
    let mut selected = policy();
    selected.context = OutputContext::HtmlText;
    selected.attributes = AttributePolicy::SafeQuotedSite;
    let source = b"<svg><use href=\"{{ root }}icons.svg#work\"/></svg>";
    for (trusted, root, admitted) in [
        (false, "/assets/", false),
        (true, "/assets/", true),
        (true, "javascript:", false),
        (true, "mailto:", false),
        (true, "//outside.invalid/", false),
    ] {
        selected.trusted_safe = trusted;
        let data = serde_json::to_vec(&serde_json::json!({"root":root})).unwrap();
        let result = template::render(
            &[Resource {
                name: "page",
                artifact: "template",
                bytes: source,
            }],
            "page",
            template::ContextInput {
                bytes: &data,
                artifact: "context",
            },
            &selected,
            None,
            &Limits::bounded(),
            &NeverCancel,
        );
        if admitted {
            let rendered = result.unwrap();
            let document = regen_render::html::parse(
                &rendered.bytes,
                "output",
                &regen_render::html::ParsePolicy::document_recovery(),
                &Limits::bounded(),
                &NeverCancel,
            )
            .unwrap();
            assert!(
                document
                    .attributes
                    .iter()
                    .any(|a| a.normalized_name == "href"
                        && a.value.as_deref() == Some("/assets/icons.svg#work"))
            );
        } else {
            assert_eq!(result.unwrap_err().code, "unsafe_html_context");
        }
    }
}

fn guide_shell(library: bool) -> Result<(String, tera::Context), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/regen-docs/templates/page.html"),
    )?;
    let assets: BTreeMap<_, _> = source
        .split("skin['")
        .skip(1)
        .filter_map(|tail| tail.split_once("']").map(|(name, _)| (name, name)))
        .chain(
            [
                "site.css",
                "docs.css",
                "newbrand/brand-tokens.css",
                "regen-fonts.css",
                "regen-syntax.css",
                "presentation.js",
            ]
            .map(|s| (s, s)),
        )
        .collect();
    let mut context = tera::Context::from_serialize(serde_json::json!({
        "assets":assets,"translation_id":"sample","site_root":"","language":{"code":"en","direction":"ltr"},
        "shared":{"regen_brand":true,"crates":[],"groups":[]},"navigation":[],"project":{"title":"Guide"},
        "page":{"description":"Sample","title":"Sample","data":{"body":"","contents":[],"features":["a\"<b"],
        "source_url":"","source":"","source_bytes":0,"source_sha256":"","source_artifact":"","normalized_resource":"","planned_route":""}}
    }))?;
    if library {
        context.insert("shared", &serde_json::json!({"regen_brand":false}));
        context.insert("assets", &serde_json::json!({}));
        context.insert(
            "libraries",
            &serde_json::json!({"regen-docs":{"assets":assets}}),
        );
        context.insert("library_stylesheets", &serde_json::json!([]));
        context.insert("library_scripts", &serde_json::json!([]));
    }
    Ok((source, context))
}

#[test]
fn guide_shells_default_to_critx_icons_unless_overridden() -> Result<(), Box<dyn std::error::Error>>
{
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    let defaults = [
        r#"<link rel="icon" href="newbrand/favicon.ico" sizes="32x32">"#,
        r#"<link rel="icon" type="image/svg+xml" sizes="any" href="newbrand/r1-tile.svg">"#,
        r#"<link rel="apple-touch-icon" sizes="180x180" href="newbrand/touch.png">"#,
    ];
    let custom = [r#"<link rel="icon" href="custom.svg">"#];
    for library in [false, true] {
        let (page, mut context) = guide_shell(library)?;
        for (shared, expected) in [
            (
                serde_json::json!({"regen_brand":false}),
                defaults.as_slice(),
            ),
            (
                serde_json::json!({"regen_brand":false,"favicon":"custom.svg"}),
                custom.as_slice(),
            ),
        ] {
            context.insert("shared", &shared);
            for (name, source) in [("page", page.as_str()), ("skill", skill)] {
                let html = tera::Tera::one_off(source, &context, true)?;
                let head = html.split_once("<head>").ok_or("missing head")?.1;
                let head = head
                    .split_once("</head>")
                    .ok_or("unclosed head")?
                    .0
                    .replace("&#x2F;", "/");
                let icons: Vec<_> = head
                    .lines()
                    .map(str::trim)
                    .filter(|line| line.starts_with("<link ") && line.contains("icon\""))
                    .collect();
                assert_eq!(icons, expected, "{name}, library={library}");
                assert!(!head.contains("og:") && !head.contains("twitter:"));
            }
        }
    }
    Ok(())
}

#[test]
fn guide_shells_link_nested_project_titles_to_home() -> Result<(), Box<dyn std::error::Error>> {
    let (page, mut context) = guide_shell(true)?;
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    context.insert("site_root", "../");
    for (name, source) in [("page", page.as_str()), ("skill", skill)] {
        let html = tera::Tera::one_off(source, &context, true)?;
        assert!(
            html.replace("&#x2F;", "/")
                .contains(r#"<a class="site-title" href="../index.html">Guide</a>"#),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn guide_shells_omit_repeated_project_titles() -> Result<(), Box<dyn std::error::Error>> {
    let (page, mut context) = guide_shell(false)?;
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    let guide = include_str!("../src/site/guide.html");
    // The full starter imports report macros and scripts from the generated site.
    let starter_title = include_str!("../../regen-cli/starters/site/page.html")
        .split_once("<title>")
        .and_then(|(_, rest)| rest.split_once("</title>"))
        .ok_or("starter title")?
        .0;
    context.insert("project", &serde_json::json!({"title":"CritX CERT"}));
    let mut record = context.get("page").ok_or("page")?.clone();
    for (title, expected) in [
        ("critx cert", "CritX CERT"),
        ("  CritX CERT  ", "CritX CERT"),
        ("Security policy", "CritX CERT: Security policy"),
    ] {
        *record.get_mut("title").ok_or("page title")? = title.into();
        context.insert("page", &record);
        assert_eq!(
            tera::Tera::one_off(starter_title, &context, true)?,
            expected,
            "starter: {title}"
        );
        for (name, source) in [("page", page.as_str()), ("skill", skill), ("guide", guide)] {
            let html = tera::Tera::one_off(source, &context, true)?;
            assert!(
                html.contains(&format!("<title>{expected}</title>")),
                "{name}: {title}"
            );
            if name != "guide" {
                for tag in [r#"property="og:title""#, r#"name="twitter:title""#] {
                    let meta = format!(r#"<meta {tag} content="{expected}">"#);
                    assert!(html.contains(&meta), "{name}: {meta}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn guide_and_skill_shells_load_the_diagram_skin_after_native_styles()
-> Result<(), Box<dyn std::error::Error>> {
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    let skin = "diagram-cobalt-oxide.css";
    let common = [
        "regen-viewport.css",
        "regen-diagram.css",
        "regen-matrix.css",
        "regen-showcase.css",
    ];
    let check_order = |html: &str, extra: Option<&str>| -> Result<(), Box<dyn std::error::Error>> {
        let (before, after) = html.split_once(skin).ok_or("diagram skin")?;
        for css in ["docs.css"].into_iter().chain(common).chain(extra) {
            assert!(before.contains(css), "{css}");
        }
        assert!(!after.contains(skin));
        Ok(())
    };
    let exploration = "regen-exploration.css";
    for library in [false, true] {
        let (page, mut context) = guide_shell(library)?;
        let mut assets = context.get("assets").ok_or("assets")?.clone();
        let urls = assets.as_object_mut().ok_or("asset URLs")?;
        for css in common.into_iter().chain([exploration]) {
            urls.insert(css.into(), css.into());
        }
        if library {
            context.insert(
                "library_stylesheets",
                &["lib/docs.css", "lib/diagram-cobalt-oxide.css"],
            );
        } else {
            urls.insert(skin.into(), skin.into());
        }
        context.insert("assets", &assets);
        for source in [page.as_str(), skill] {
            let html = tera::Tera::one_off(source, &context, true)?;
            check_order(&html, Some(exploration))?;
        }
    }
    let landing = include_str!("../../../libraries/regen-docs/templates/landing.html");
    let context = tera::Context::from_serialize(serde_json::json!({
        "shared": {},
        "page": {"title": "ReGen", "description": "Sample", "data": {
            "format_matrix": "Matrix", "showcase": "", "assembly_links": [],
            "showcase_assets": "guide/assets/showcase/deployment-review"
        }}
    }))?;
    check_order(&tera::Tera::one_off(landing, &context, true)?, None)
}

#[test]
fn library_shell_groups_chapters_and_keeps_unplanned_pages()
-> Result<(), Box<dyn std::error::Error>> {
    let (source, mut context) = guide_shell(true)?;
    context.insert(
        "navigation",
        &serde_json::json!([
            {"id":"extra","path":"extra.html","title":"Appendix"},
            {"id":"sample","path":"sample.html","title":"Build"},
            {"id":"intro","path":"intro.html","title":"Introduction"}
        ]),
    );
    let flat = tera::Tera::one_off(&source, &context, true)?;
    assert!(flat.contains(">Guides and reference</p>"));
    context.insert(
        "shared",
        &serde_json::json!({"regen_brand":false,"groups":[]}),
    );
    let empty_groups = tera::Tera::one_off(&source, &context, true)?;
    assert!(empty_groups.contains(">Guides and reference</p>"));
    context.insert(
        "shared",
        &serde_json::json!({"regen_brand":false,"groups":[
            {"id":"overview","label":"Overview","icon":"","pages":["intro"]},
            {"id":"implementation","label":"Implementation","icon":"terminal","pages":["sample"]}
        ]}),
    );
    let html = tera::Tera::one_off(&source, &context, true)?;
    let root = html.split_once("<html ").ok_or("missing html")?.1;
    assert!(
        root.split_once('>')
            .ok_or("missing tag end")?
            .0
            .contains(r#"data-guide-group="implementation""#)
    );
    assert!(html.contains(r#"<p class="nav-group" id="nav-overview" data-icon="book" data-guide-group="overview">Overview</p>"#));
    assert!(html.contains(r#"<p class="nav-group" id="nav-implementation" data-icon="terminal" data-guide-group="implementation">Implementation</p>"#));
    assert!(!html.contains(r#"class="badge group-place""#));
    assert!(html.contains(r#"<a href="sample.html" aria-current="page">Build</a>"#));
    let (groups, more) = html
        .split_once(">More guides</p>")
        .ok_or("missing More guides")?;
    assert!(groups.contains(">Introduction</a>"));
    assert!(!groups.contains(">Appendix</a>"));
    assert!(more.contains(">Appendix</a>"));
    assert!(!more.contains(">Build</a>"));
    Ok(())
}

#[test]
fn footer_notices_stay_out_of_guide_navigation() -> Result<(), Box<dyn std::error::Error>> {
    let (page, mut context) = guide_shell(true)?;
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    context.insert("translation_id", "footer-notice-notices");
    let mut record = context.get("page").ok_or("page")?.clone();
    let data = record
        .get_mut("data")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("data")?;
    data.insert("verbatim_file".into(), true.into());
    data.insert("source_url".into(), "notice.txt".into());
    data.insert("source".into(), "NOTICE.txt".into());
    data.insert("source_bytes".into(), 42.into());
    data.insert("planned_route".into(), "notice.html".into());
    data.insert(
        "contents".into(),
        serde_json::json!([{"id":"verbatim-notice","level":1,"title":"Notices","source_start":0,"source_end":0}]),
    );
    context.insert("page", &record);
    context.insert(
        "navigation",
        &serde_json::json!([
            {"id":"intro","path":"intro.html","title":"Introduction"},
            {"id":"agent-text","path":"all.txt","title":"Agent text"},
            {"id":"footer-notice-notices","path":"notice.html","title":"Notices"}
        ]),
    );
    for groups in [
        serde_json::json!([]),
        serde_json::json!([{"id":"start","label":"Start","pages":["intro"]}]),
    ] {
        context.insert(
            "shared",
            &serde_json::json!({"regen_brand":false,"groups":groups,
                "footer_notices":[{"id":"footer-notice-notices","title":"Notices","source":"NOTICE.txt"}]}),
        );
        for template in [page.as_str(), skill] {
            let html = tera::Tera::one_off(template, &context, true)?;
            let nav = html
                .split_once(r#"<nav aria-label="Documentation">"#)
                .and_then(|(_, tail)| tail.split_once("</nav>"))
                .ok_or("missing navigation")?
                .0;
            assert!(nav.contains(">Introduction</a>"));
            assert!(!nav.contains("aria-current") && !nav.contains("More guides"));
            assert!(!nav.contains("notice.html") && !nav.contains("all.txt"));
            assert_eq!(
                html.contains(r#"<nav class="page-tools""#),
                template == skill
            );
            assert!(html.contains("<summary>Page source and route</summary>"));
            let source = html
                .split_once(r#"<dl id="regen-documentation-source-path">"#)
                .and_then(|(_, tail)| tail.split_once("</dl>"))
                .ok_or("missing source and route")?
                .0;
            assert!(source.contains(r#"<a href="notice.txt">NOTICE.txt</a> (42 bytes)"#));
            assert!(source.contains("<dt>Source SHA-256</dt>"));
            assert!(!source.contains("<dt>Glossary source</dt>"));
            assert!(source.contains("<code>notice.html</code>"));
            let footer = html.split_once("<footer>").ok_or("missing footer")?.1;
            assert!(footer.contains(r#"<a href="notice.html" aria-current="page">Notices</a>"#));
            assert!(!footer.contains("NOTICE.txt"));
        }
    }
    let (_, mut branded) = guide_shell(false)?;
    branded.insert("translation_id", "license");
    branded.insert(
        "navigation",
        &serde_json::json!([{"id":"license","path":"license.html","title":"Licenses"}]),
    );
    for template in [page.as_str(), skill] {
        let html = tera::Tera::one_off(template, &branded, true)?;
        let footer = html
            .split_once(r#"<footer class="guide-footer">"#)
            .and_then(|(_, tail)| tail.split_once("</footer>"))
            .ok_or("missing branded footer")?
            .0;
        assert!(footer.contains("© 2027 Jan Toennemann"));
        assert!(
            footer.contains(r#"href="license.html" aria-current="page">License (Apache-2.0)</a>"#)
        );
        assert!(footer.contains(r#"href="newbrand&#x2F;NOTICE.txt">Notices</a>"#));
    }
    Ok(())
}

#[test]
fn library_shell_links_the_terminess_license_in_the_footer()
-> Result<(), Box<dyn std::error::Error>> {
    let (source, context) = guide_shell(true)?;
    let html = tera::Tera::one_off(&source, &context, true)?;
    let footer = html.split_once("<footer>").ok_or("missing footer")?.1;
    let footer = footer.split_once("</footer>").ok_or("unclosed footer")?.0;
    assert!(footer.trim().starts_with(r#"<p class="footer-notices">"#));
    assert!(footer.contains(r#"href="newbrand&#x2F;NOTICE.txt">Notices</a>"#));
    assert!(footer.contains(">IBM Plex Sans license</a>"));
    assert!(footer.contains(r#"href="font-notices.txt">Font notices</a>"#));
    assert!(!footer.contains("Original component terms"));
    assert!(footer.contains(r#"href="fonts&#x2F;terminess-OFL.txt">Terminess license</a>"#));
    Ok(())
}

#[test]
fn library_shells_mark_external_guide_links_and_omit_empty_license_links()
-> Result<(), Box<dyn std::error::Error>> {
    let (page, mut context) = guide_shell(true)?;
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    let mut record = context.get("page").ok_or("page")?.clone();
    *record.pointer_mut("/data/body").ok_or("page body")? =
        r#"<a href="https://regen.critx.ai/guide/build/">Build</a>"#.into();
    context.insert("page", &record);
    let mut libraries = context.get("libraries").ok_or("libraries")?.clone();
    libraries
        .pointer_mut("/regen-docs/assets")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("library assets")?
        .insert("fonts/terminess-OFL.txt".into(), "".into());
    context.insert("libraries", &libraries);
    for source in [page.as_str(), skill] {
        let html = tera::Tera::one_off(source, &context, true)?;
        assert!(
            html.contains(
                r#"<a rel="external" href="https://regen.critx.ai/guide/build/">Build</a>"#
            )
        );
        assert!(!html.contains(">Terminess license</a>"));
    }
    Ok(())
}

#[test]
fn skill_shell_escapes_metadata_and_keeps_the_article_for_markdown()
-> Result<(), Box<dyn std::error::Error>> {
    let source = include_str!("../../../libraries/regen-docs/templates/skill.html");
    for library in [false, true] {
        let (_, mut context) = guide_shell(library)?;
        let mut page = context.get("page").ok_or("page")?.clone();
        let data = page
            .get_mut("data")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or("data")?;
        data.insert("body".into(), "<h1>Build</h1>".into());
        data.insert("assurance".into(), serde_json::json!(["G1"]));
        data.insert("skill".into(), serde_json::json!({
            "name":"build<test>", "description":"Inspect <script> & files", "license":"MIT & BSD"
        }));
        context.insert("page", &page);
        let html = tera::Tera::one_off(source, &context, true)?;
        let (header, _) = html
            .split_once(r#"<article class="cx-flow"><h1>Build</h1></article>"#)
            .ok_or("authored article")?;
        for expected in [
            r#"data-icon="terminal">Agent skill</span>"#,
            r#"<code class="skill-id">build&lt;test&gt;</code>"#,
            r#"<span class="badge skill-license">MIT &amp; BSD</span>"#,
            r#"<p class="skill-description">Inspect &lt;script&gt; &amp; files</p>"#,
            r#"data-assurance-claim="regen:G1""#,
        ] {
            assert!(header.contains(expected), "{expected}");
        }
        assert!(!header.contains(">Source file</span>"));
        assert!(!header.contains(">Source path</span>"));
        assert_eq!(html.contains(r#"<p class="footer-notices">"#), library);
        assert_eq!(html.contains(">Terminess license</a>"), library);
    }
    Ok(())
}

#[test]
fn guide_shell_escapes_feature_names_in_badge_text_and_attributes()
-> Result<(), Box<dyn std::error::Error>> {
    let (source, mut context) = guide_shell(false)?;
    let skill = include_str!("../../../libraries/regen-docs/templates/skill.html");
    for template in [source.as_str(), skill] {
        let partial = tera::Tera::one_off(template, &context, true)?;
        assert!(partial.contains(r#"<span class="feature-badge" data-feature="a&quot;&lt;b""#));
        assert!(partial.contains(">a&quot;&lt;b</span>"));
        assert!(!partial.contains("#doc-diagram-1-view-"));
    }
    context.insert(
        "navigation",
        &serde_json::json!([{"id":"features","path":"../matrix/index.html","title":"Features"}]),
    );
    for template in [source.as_str(), skill] {
        let html = tera::Tera::one_off(template, &context, true)?.replace("&#x2F;", "/");
        for escaped in [
            "data-feature=\"a&quot;&lt;b\"",
            "../matrix/index.html#doc-diagram-1-view-more-node-a&quot;&lt;b\"",
            ">a&quot;&lt;b</a>",
        ] {
            assert!(html.contains(escaped), "{escaped}");
        }
    }
    Ok(())
}
