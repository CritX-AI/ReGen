// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html")]
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_render::html::{self, DomNode, Fragment, NodeValue, ParsePolicy, Recovery};
use std::{cell::Cell, collections::BTreeSet};

// Independent traversal of the public full native DOM. Template contents are
// separate document fragments, not descendants of the parsed document.
fn document_names(node: &DomNode, names: &mut BTreeSet<String>) {
    if let NodeValue::Element {
        namespace,
        local,
        attributes,
    } = &node.value
    {
        for (attribute_namespace, key, value) in attributes {
            if attribute_namespace.is_empty()
                && !value.is_empty()
                && (key == "id"
                    || (namespace == "http://www.w3.org/1999/xhtml"
                        && local == "a"
                        && key == "name"))
            {
                names.insert(value.clone());
            }
        }
    }
    for child in &node.children {
        document_names(child, names);
    }
}

fn compare_native(source: &[u8], policy: &ParsePolicy) -> html::FragmentIdentifiers {
    let limits = Limits::bounded();
    let full = html::parse(source, "fragment-source", policy, &limits, &NeverCancel).unwrap();
    let lean = html::fragment_identifiers(source, "fragment-source", policy, &limits, &NeverCancel)
        .unwrap();
    let mut expected = BTreeSet::new();
    document_names(full.tree(), &mut expected);
    assert_eq!(lean.identifiers, expected.into_iter().collect::<Vec<_>>());
    assert_eq!(lean.quirks, full.quirks);
    assert_eq!(lean.recovered_input, full.recovered_input);
    assert_eq!(lean.source.artifact_id, "fragment-source");
    assert_eq!(lean.source.sha256, regen_core::sha256(source));
    assert_eq!((lean.source.start, lean.source.end), (0, source.len()));
    for diagnostic in &lean.diagnostics {
        assert_eq!(diagnostic.observed_interval.artifact_id, "fragment-source");
        assert_eq!(diagnostic.observed_interval.sha256, lean.source.sha256);
        assert!(diagnostic.observed_interval.start <= diagnostic.observed_interval.end);
        assert!(diagnostic.observed_interval.end <= source.len());
    }
    lean
}

#[test]
fn connected_native_ids_duplicate_recovery_templates_and_namespaces() {
    let source = br#"<!doctype html><title>IDs</title>
        <p ID='first' id='discarded'><a name='legacy' id='both'></a>
        <p id='A&amp;B'><p id='Case'><p id='case'><p id=''><a name=''>
        <template id='template-owner'><p id='inert'><a name='inert-name'></template>
        <svg id='svg'><a name='svg-not-legacy' id='svg-id'/>
          <template><g id='svg-template-descendant'/></template>
          <foreignObject><a name='html-integration'></a></foreignObject></svg>
        <script>"<p id='script-not-dom'>"</script>
        <table id='table'>foster<b id='formatting'><i id='inner'>x</b>y</i><tr><td id='cell'>z</table>
        <a name='legacy'><p id='first'>duplicate IDs are a set
    "#;
    let result = compare_native(source, &ParsePolicy::document_recovery());
    for expected in [
        "first",
        "legacy",
        "both",
        "A&B",
        "Case",
        "case",
        "template-owner",
        "svg",
        "svg-id",
        "svg-template-descendant",
        "html-integration",
        "table",
        "formatting",
        "inner",
        "cell",
    ] {
        assert!(
            result.identifiers.iter().any(|id| id == expected),
            "missing {expected}"
        );
    }
    for absent in [
        "discarded",
        "inert",
        "inert-name",
        "svg-not-legacy",
        "script-not-dom",
        "",
    ] {
        assert!(
            !result.identifiers.iter().any(|id| id == absent),
            "unexpected {absent}"
        );
    }
    assert!(result.recovered_input);
    assert!(!result.diagnostics.is_empty());
    let wire = serde_json::to_value(&result).unwrap();
    assert!(wire.get("tree").is_none());
    assert!(wire.get("tokens").is_none());
    assert!(wire.get("transitions").is_none());
    assert_eq!(wire["source"]["sha256"], result.source.sha256);
}

#[test]
fn native_policy_contexts_and_disconnected_recovery_are_preserved() {
    for source in [
        b"<!doctype html><frameset><frame></frameset><body id='ignored-body'><a name='ignored-anchor'>".as_slice(),
        b"<!doctype html><select><button><selectedcontent></selectedcontent></button><option selected><span id='selected'>x</span></option></select>",
        b"<!doctype html><table> \n text&amp;more<!-- split -->again<tr><td id='cell'>x</table>",
    ] { compare_native(source, &ParsePolicy::document_recovery()); }
    for scripting in [false, true] {
        let mut policy = ParsePolicy::document_recovery();
        policy.scripting = scripting;
        compare_native(b"<!doctype html><noscript><a id='noscript' name='noscript-name'>x</a></noscript><p id='visible'>x", &policy);
    }
    for (namespace, local, source) in [
        (
            "http://www.w3.org/1999/xhtml",
            "table",
            b"<tr><td id='cell'>x".as_slice(),
        ),
        (
            "http://www.w3.org/1999/xhtml",
            "textarea",
            b"<a id='not-markup'>text&amp;more",
        ),
        (
            "http://www.w3.org/2000/svg",
            "svg",
            b"<a id='svg' name='not-legacy'/><g id='shape'/>",
        ),
    ] {
        let policy = ParsePolicy {
            recovery: Recovery::DeclaredRecovery,
            scripting: false,
            fragment: Some(Fragment {
                namespace: namespace.into(),
                local: local.into(),
                attributes: vec![("id".into(), "context-not-output".into())],
                scripting: false,
                form_ancestor: false,
            }),
        };
        let result = compare_native(source, &policy);
        assert!(
            !result
                .identifiers
                .iter()
                .any(|name| name == "context-not-output")
        );
    }
}

#[test]
fn large_native_text_attributes_and_table_runs_fit_unchanged_selected_memory() {
    let mut limits = Limits::bounded();
    limits.memory_bytes = 128 * 1024 * 1024;
    // More than the old 512x admission can accept, without a trace allocation.
    let text = "x".repeat(1_960_000);
    for source in [
        format!("<!doctype html><p id='large'>{text}</p>"),
        format!("<!doctype html><p id='large' title='{text}'>x</p>"),
        format!("<!doctype html><table>{text}<tr><td id='large'>x</table>"),
        format!("<!doctype html><script>{text}</script><p id='large'>x"),
    ] {
        let result = html::fragment_identifiers(
            source.as_bytes(),
            "large-source",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(result.identifiers, ["large"]);
        assert_eq!(result.source.sha256, regen_core::sha256(source.as_bytes()));
    }
    // Many actual native attribute entries, not just one large value.
    let mut source = String::from("<!doctype html><p id='many'");
    for index in 0..4096 {
        source.push_str(&format!(" data-k{index}='{index}'"));
    }
    source.push_str(">text");
    assert_eq!(
        html::fragment_identifiers(
            source.as_bytes(),
            "many-attributes",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel
        )
        .unwrap()
        .identifiers,
        ["many"]
    );
    limits.memory_bytes = 1024 * 1024;
    let error = html::fragment_identifiers(
        text.as_bytes(),
        "too-large",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
}

#[test]
fn selected_limits_strict_input_and_mid_parse_cancellation_fail_truthfully() {
    let policy = ParsePolicy::document_recovery();
    let mut limits = Limits::bounded();
    limits.depth = 12;
    let shallow = format!(
        "<!doctype html>{}<p id='deep'>x{}",
        "<div>".repeat(4),
        "</div>".repeat(4)
    );
    assert!(
        html::fragment_identifiers(
            shallow.as_bytes(),
            "shallow",
            &policy,
            &limits,
            &NeverCancel
        )
        .is_ok()
    );
    let deep = format!("<!doctype html>{}<p id='deep'>x", "<div>".repeat(30));
    assert_eq!(
        html::fragment_identifiers(deep.as_bytes(), "deep", &policy, &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    limits = Limits::bounded();
    limits.diagnostics = 1;
    assert_eq!(
        html::fragment_identifiers(
            b"<p id=x id=y><p a=1 a=2><p b=1 b=2>",
            "diagnostics",
            &policy,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    let source = b"<!doctype html><table><b id=a><i id=b><template><p id=c></template></b></i><tr><td id=d>text";
    for units in 1..64 {
        let mut limits = Limits::bounded();
        limits.units = units;
        match html::fragment_identifiers(source, "limited", &policy, &limits, &NeverCancel) {
            Ok(result) => assert!(!result.identifiers.iter().any(|name| name == "c")),
            Err(error) => assert_eq!(error.disposition, Disposition::LimitExceeded),
        }
    }
    // Admit entry, then cancel at the next native checkpoint. No assumption
    // about the tokenizer's number of checks or coalesced text chunk size.
    struct CancelDuringParse(Cell<bool>);
    impl Cancellation for CancelDuringParse {
        fn is_cancelled(&self) -> bool {
            self.0.replace(true)
        }
    }
    let cancel = CancelDuringParse(Cell::new(false));
    let source = format!(
        "<!doctype html><p id='never-returned'>{}",
        "text".repeat(4096)
    );
    assert_eq!(
        html::fragment_identifiers(
            source.as_bytes(),
            "cancelled",
            &policy,
            &Limits::bounded(),
            &cancel
        )
        .unwrap_err()
        .disposition,
        Disposition::Cancelled
    );
    let strict = ParsePolicy {
        recovery: Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    assert_eq!(
        html::fragment_identifiers(
            b"<p id=a id=b>",
            "strict",
            &strict,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "html_parse"
    );
    assert!(html::fragment_identifiers(b"<!doctype html><html><head><title>x</title></head><body><p id='ok'>x</p></body></html>", "strict", &strict, &Limits::bounded(), &NeverCancel).is_ok());
    assert!(
        html::fragment_identifiers(&[0xff], "utf8", &policy, &Limits::bounded(), &NeverCancel)
            .is_err()
    );
    assert!(
        html::fragment_identifiers(b"", "../invalid", &policy, &Limits::bounded(), &NeverCancel)
            .is_err()
    );
    let mut limits = Limits::bounded();
    limits.input_resource_bytes = 16;
    assert_eq!(
        html::fragment_identifiers(
            source.as_bytes(),
            "input-limit",
            &policy,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
}
