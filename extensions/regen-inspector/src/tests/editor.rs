// SPDX-License-Identifier: Apache-2.0
//! Exercise editor selections against independently bound private records.
use super::{Test, fixture, output, sample};
use crate::{Page, Site, hash, read_catalog, source_range};
use serde_json::{Value, json};

mod precision;

fn replace(document: &mut Value, path: &str, value: Value) -> Test {
    *document
        .pointer_mut(path)
        .ok_or("missing mutation target")? = value;
    Ok(())
}

#[test]
fn catalog_binds_distinct_local_proposals_without_rewriting_them() -> Test {
    let source = json!({"id":"page","root":"project","path":"docs/start.md","format":"commonmark","sha256":hash(b"page")});
    let catalog = json!({"format":"regen.editor-session/2","session_id":"guide","generation":"guide-1","live":true,
        "site_id":"regen-documentation","report":{"root":"/private/18:35:44","path":"generations/guide-1/guide/regen-site.json","sha256":hash(b"index")},
        "source_roots":[{"id":"project","path":"/work:tree"},{"id":"docs","path":"/work:tree/docs"}],"sources":[source]});
    let original = serde_json::to_string_pretty(&catalog)?;
    assert_eq!(read_catalog(original.as_bytes())?.proposals, catalog);
    let duplicate = original.replacen('{', "{\"l\\u0069ve\":false,", 1);
    assert!(read_catalog(duplicate.as_bytes()).is_err());
    for (path, value) in [
        ("/format", json!("regen.editor-session/1")),
        ("/session_id", json!("")),
        ("/live", json!(1)),
        ("/generation", json!("guide-2")),
        ("/report/root", json!("file:///private")),
        ("/report/root", json!(r"C:relative")),
        ("/report/root", json!(r"C:\reports:stream")),
        ("/report/path", json!("../regen-site.json")),
        ("/report/sha256", json!("F".repeat(64))),
        ("/source_roots/1/id", json!("project")),
        ("/source_roots/1/path", json!("/work:tree")),
        ("/source_roots/1/path", json!("D:/work/C:/docs")),
        ("/source_roots/0/path", json!("/private/../work")),
        ("/source_roots", json!([])),
        ("/sources/0/path", json!("docs/%2e%2e/start.md")),
        ("/sources/0/path", json!("docs/start.md:stream")),
        ("/sources/0/root", json!("unknown")),
        ("/sources/0/format", json!("shell")),
        ("/sources/0/sha256", json!("")),
        ("/sources", json!([source, source])),
        (
            "/sources",
            json!([source,{"id":"other","root":"docs","path":"start.md","format":"commonmark","sha256":hash(b"page")}]),
        ),
    ] {
        let mut bad = catalog.clone();
        replace(&mut bad, path, value)?;
        assert!(read_catalog(&serde_json::to_vec(&bad)?).is_err(), "{path}");
    }
    let mut windows = catalog;
    replace(&mut windows, "/live", json!(false))?;
    replace(&mut windows, "/report/root", json!(r"C:\Reports"))?;
    replace(&mut windows, "/report/path", json!("run:1/regen-site.json"))?;
    assert!(read_catalog(&serde_json::to_vec(&windows)?).is_err());
    replace(&mut windows, "/report/path", json!("run/regen-site.json"))?;
    let mut roots = vec![json!({"id":"project","path":r"C:\My project"})];
    roots.extend((1..32).map(|i| json!({"id":format!("r{i}"),"path":format!("D:/work/{i}")})));
    replace(&mut windows, "/source_roots", json!(roots))?;
    let encoded = serde_json::to_string(&windows)?;
    assert_eq!(read_catalog(encoded.as_bytes())?.proposals, windows);
    roots.push(json!({"id":"another","path":"D:/another"}));
    replace(&mut windows, "/source_roots", json!(roots))?;
    assert!(read_catalog(&serde_json::to_vec(&windows)?).is_err());
    Ok(())
}

#[test]
fn editor_positions_exclude_the_initial_bom_and_count_utf16_per_line() -> Test {
    let bytes = "\u{feff}é𝄞\r\n中X\rQ\n𝄞".as_bytes();
    let sha = hash(bytes);
    for (from, to, start, end) in [
        (0.0, 9.0, (0, 0), (0, 3)),
        (3.0, 5.0, (0, 0), (0, 1)),
        (5.0, 14.0, (0, 1), (1, 1)),
        (11.0, 11.0, (1, 0), (1, 0)),
        (16.0, 17.0, (2, 0), (2, 1)),
        (14.0, 22.0, (1, 1), (3, 2)),
    ] {
        let result: Value = serde_json::from_str(&source_range(bytes, &sha, from, to)?)?;
        assert_eq!(
            result,
            json!({"start":{"line":start.0,"character":start.1},"end":{"line":end.0,"character":end.1}})
        );
    }
    for (from, to) in [
        (-1.0, 0.0),
        (1.0, 3.0),
        (3.0, 4.0),
        (6.0, 9.0),
        (9.0, 10.0),
        (10.0, 11.0),
        (11.0, 9.0),
        (5.5, 9.0),
        (0.0, 23.0),
        (0.0, 4_294_967_305.0),
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
    ] {
        assert!(source_range(bytes, &sha, from, to).is_err(), "{from}..{to}");
    }
    assert!(source_range(b"changed", &sha, 0.0, 3.0).is_err());
    assert!(source_range(b"x\xff", &hash(b"x\xff"), 0.0, 1.0).is_err());
    Ok(())
}

#[test]
fn observed_and_browser_selections_agree_without_exposing_private_bindings() -> Test {
    let (report, shard, html) = sample(None)?;
    let bytes = serde_json::to_vec(&report)?;
    let digest = hash(html.as_bytes());
    let observe = Site::observed;
    let site = observe(&bytes, &digest, 16.0, "/guide/", "/guide/regen-site.json")?;
    assert_eq!(site.id(), "sample");
    assert_eq!(site.report(), hash(&bytes));
    let mut page = site.bind(&shard, &"c".repeat(64), true)?;
    let case: Value = serde_json::from_str(include_str!("../../test/case.json"))?;
    let original = case
        .get("original")
        .and_then(Value::as_str)
        .ok_or("missing source")?
        .as_bytes();
    let expected = json!([{"role":"content","pointer":"/name",
        "range":{"start":{"line":0,"character":8},"end":{"line":0,"character":13}}}]);
    let inputs: Value = serde_json::from_str(&page.locate(&[0, 0], "a", "content", "exact")?)?;
    assert_eq!(
        inputs,
        json!([{"artifact":"de","bytes":27,"source":"source.json",
        "sha256":hash(original),"normalized":false}])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&page.choices("de", original)?)?,
        expected
    );
    assert!(page.choices("de", b"changed").is_err());
    for attachment in ["copy", "owner"] {
        page.locate(&[0, 0], "a", "content", attachment)?;
        let copy: Value = serde_json::from_str(&page.choices("de", original)?)?;
        assert_eq!(copy.pointer("/0/role"), Some(&json!("text")));
        assert_eq!(copy.pointer("/0/range"), expected.pointer("/0/range"));
    }
    for (tag, mode, attachment) in [
        ("a", "template", "copy"),
        ("a", "content", "changed"),
        ("a", "any", "exact"),
        ("p", "content", "exact"),
    ] {
        assert!(page.locate(&[0, 0], tag, mode, attachment).is_err());
    }
    assert!(page.choices("de", original).is_err());
    let mut multiple = fixture(Some(("/page/elements/1/origin", json!(1))))?;
    multiple.locate(&[0, 0], "a", "content", "exact")?;
    let choices: Value = serde_json::from_str(&multiple.choices("de", original)?)?;
    assert_eq!(
        choices,
        json!([
            {"role":"text","pointer":"/name","range":{"start":{"line":0,"character":8},"end":{"line":0,"character":13}}},
            {"role":"attribute","pointer":"/other","range":{"start":{"line":0,"character":22},"end":{"line":0,"character":26}}}
        ])
    );
    let edits: Value = serde_json::from_str(&multiple.edit_choices("de", original)?)?;
    assert_eq!(
        edits,
        json!([
            {"role":"text","pointer":"/name","range":choices.pointer("/0/range"),
             "byte_start":8,"byte_end":13,"basis":"native_json","value_kind":"string"},
            {"role":"attribute","pointer":"/other","range":choices.pointer("/1/range"),
             "byte_start":22,"byte_end":26,"basis":"native_json","value_kind":"string"}
        ])
    );
    assert!(multiple.edit_choices("de", &[0; 27]).is_err());
    multiple.locate(&[0, 0], "a", "content", "copy")?;
    assert_eq!(
        serde_json::from_str::<Value>(&multiple.choices("de", original)?)?,
        json!([choices.get(0)])
    );
    let index = "/regen-site.json";
    for size in [15.0, 16.25, 4_294_967_312.0] {
        assert!(observe(&bytes, &digest, size, "/", index).is_err());
    }
    assert!(observe(&bytes, &hash(b"changed"), 16.0, "/", index).is_err());
    for (path, location) in [
        ("index.html", "regen-site.json"),
        ("//index.html", "//regen-site.json"),
        ("/../index.html", "/../regen-site.json"),
        ("/index.html?query", index),
        ("/", "/guide/regen-site.json"),
    ] {
        assert!(observe(&bytes, &digest, 16.0, path, location).is_err());
    }
    for (dom, marker) in [('c', false), ('d', true)] {
        let site = observe(&bytes, &digest, 16.0, "/", index)?;
        let mut stale = site.bind(&shard, &dom.to_string().repeat(64), marker)?;
        assert!(stale.locate(&[0, 0], "a", "content", "exact").is_err());
    }
    for (path, value) in [
        ("/payloads/0/artifact/id", json!("unrelated")),
        ("/routes/0/translation_id", json!("other")),
        ("/page_reports/0/source_ids", json!(["missing"])),
        ("/generation/capacity", json!("unknown")),
    ] {
        let mut bad = report.clone();
        replace(&mut bad, path, value)?;
        assert!(
            observe(&serde_json::to_vec(&bad)?, &digest, 16.0, "/", index).is_err(),
            "{path}"
        );
    }
    Ok(())
}

fn docs_id(name: &str) -> String {
    format!("docs-{}", hash(name.as_bytes()))
}

fn guide(normalized: &[u8], markdown: &[u8]) -> Test<Page> {
    let (index, body, html) = guide_inputs(normalized, markdown)?;
    bind(index, &body, &html)
}

fn guide_inputs(normalized: &[u8], markdown: &[u8]) -> Test<(Value, Value, String)> {
    let (mut index, shard, html) = sample(None)?;
    let mut body: Value = serde_json::from_slice(&shard)?;
    let page = docs_id("pages/home.json");
    let artifact = |id, bytes: &[u8], media, profile| {
        json!({
            "id":id,"role":"documentation-source","media_type":media,"sha256":hash(bytes),"bytes":bytes.len(),
            "display_name":null,"profile":{"id":profile,"version":"1.0.0","sha256":"a".repeat(64)}
        })
    };
    let input = artifact(
        page.clone(),
        normalized,
        "application/json",
        "json-rfc8259-unique-utf8",
    );
    let original = artifact(
        docs_id("original/index.md"),
        markdown,
        "text/plain",
        "asset-inventory-and-opaque-copy",
    );
    for value in [&mut index, &mut body] {
        replace(value, "/site_id", json!("regen-documentation"))?;
    }
    for path in [
        "/languages/0/code",
        "/routes/0/language",
        "/page_reports/0/language",
    ] {
        replace(&mut index, path, json!("en"))?;
    }
    replace(
        &mut index,
        "/resources",
        json!([
        {"logical_name":"pages/home.json","kind":"data","artifact":input},
        {"logical_name":"original/index.md","kind":"asset","artifact":original}]),
    )?;
    replace(&mut index, "/page_reports/0/source_ids", json!([page]))?;
    replace(&mut body, "/page/language", json!("en"))?;
    replace(&mut body, "/strings/1", json!("en"))?;
    replace(&mut body, "/sources", json!([[page, hash(normalized)]]))?;
    replace(&mut body, "/origins/0/2", json!("/title"))?;
    replace(&mut body, "/spans/0", json!([0, 9, 16]))?;
    Ok((index, body, html))
}

fn bind(index: Value, body: &Value, html: &str) -> Test<Page> {
    bind_with(index, body, html, None)
}

fn bind_with(mut index: Value, body: &Value, html: &str, catalog: Option<Value>) -> Test<Page> {
    let shard = serde_json::to_vec(body)?;
    let row = output(
        "regen-site-pages/home-de.json",
        &shard,
        "application/json",
        index
            .pointer("/payloads/1/artifact/profile")
            .ok_or("missing profile")?,
    );
    replace(&mut index, "/payloads/1", row.clone())?;
    replace(&mut index, "/page_reports/0/report", row)?;
    let site = Site::read(
        &serde_json::to_vec(&index)?,
        html.as_bytes(),
        "/guide/",
        "/guide/regen-site.json",
    )?;
    if let Some(mut catalog) = catalog {
        replace(&mut catalog, "/report/sha256", json!(site.report()))?;
        let verified = read_catalog(&serde_json::to_vec(&catalog)?)?;
        Ok(site.bind_editor(&shard, &"c".repeat(64), &verified)?)
    } else {
        Ok(site.bind(&shard, &"c".repeat(64), true)?)
    }
}

fn fragment(change: Option<(&str, Value)>) -> Test<Page> {
    let (mut index, shard, html) = sample(None)?;
    let mut body: Value = serde_json::from_slice(&shard)?;
    let data = index.pointer("/resources/0").ok_or("missing data")?;
    let template = b"{{ body | safe }}";
    let sha = hash(template);
    let sources = json!([["de", data.pointer("/artifact/sha256")], ["layout", sha]]);
    let resources = json!([data,{"logical_name":"page.html","kind":"template","artifact":{
        "id":"layout","role":"template","media_type":"text/html","bytes":template.len(),
        "sha256":sha,"display_name":null,"profile":data.pointer("/artifact/profile")
    }}]);
    replace(&mut index, "/resources", resources)?;
    replace(
        &mut index,
        "/page_reports/0/source_ids",
        json!(["de", "layout"]),
    )?;
    replace(&mut body, "/sources", sources)?;
    replace(
        &mut body,
        "/strings",
        json!(["body", "de", "other", "insert", "literal"]),
    )?;
    replace(
        &mut body,
        "/spans",
        json!([[0, 2, 8], [0, 9, 15], [1, 0, 17]]),
    )?;
    replace(
        &mut body,
        "/origins",
        json!([
            [0, 0, "/body", "native_json", null, "string"],
            [1, 0, "/other", "native_json", null, "string"],
            [2, 0, null, "native_template", null, "template"]
        ]),
    )?;
    replace(
        &mut body,
        "/page/elements",
        json!([
            {"id":0,"structure":"body","output_start":0,"output_end":16,"origin":0,"counterparts":[1]},
            {"id":2,"structure":"other","output_start":6,"output_end":12,"origin":1,"counterparts":[1]},
            {"id":3,"structure":"interpolation","output_start":0,"output_end":16,"origin":2,"counterparts":[1]},
            {"id":4,"structure":"literal","output_start":0,"output_end":16,"origin":2,"counterparts":[1]}
        ]),
    )?;
    replace(
        &mut body,
        "/page/rendering/observations",
        json!([
            ["enter", 2, "interpolation", null],
            ["safe", true, 0],
            ["emit", 0, 16, [0], []]
        ]),
    )?;
    replace(
        &mut body,
        "/page/navigation",
        json!([
            [[0, 0], "h1", [0], [], [2]],
            [[0, 2], "p", [0], [], [2]],
            [[1], "a", [1], [1], []]
        ]),
    )?;
    if let Some((path, value)) = change {
        replace(&mut body, path, value)?;
    }
    bind(index, &body, &html)
}

#[test]
fn trusted_markup_shares_exact_navigation_but_never_text_copies() -> Test {
    let mut page = fragment(None)?;
    for (path, tag) in [([0, 0], "h1"), ([0, 2], "p")] {
        for (mode, id, source, pointer) in [
            ("content", "body", "source.json", json!("/body")),
            ("template", "insert", "page.html", Value::Null),
        ] {
            let result: Value =
                serde_json::from_str(&page.select(&path, tag, mode, "exact", false)?)?;
            let inputs: Value = serde_json::from_str(&page.locate(&path, tag, mode, "exact")?)?;
            assert_eq!(inputs.pointer("/0/source"), Some(&json!(source)));
            assert_eq!(result.get("ids"), Some(&json!([id])));
            assert_eq!(result.get("source"), Some(&json!(source)));
            assert_eq!(result.get("pointer"), Some(&pointer));
            for attachment in ["copy", "owner"] {
                assert!(page.locate(&path, tag, mode, attachment).is_err());
            }
        }
    }
    let copy: Value = serde_json::from_str(&page.select(&[1], "a", "content", "copy", false)?)?;
    assert_eq!(copy.get("ids"), Some(&json!(["other"])));
    Ok(())
}

#[test]
fn shared_markup_refuses_partial_mixed_or_untrusted_owners() {
    for (path, value) in [
        ("/page/navigation/0/3", json!([0])),
        ("/page/navigation/1/3", json!([0])),
        ("/page/navigation/0/2", json!([])),
        ("/page/navigation/1/4", json!([])),
        ("/page/navigation/1/2", json!([1])),
        ("/page/navigation/1/4", json!([3])),
        ("/page/navigation/1/2", json!([0, 1])),
        ("/page/navigation/1/4", json!([2, 3])),
        ("/page/navigation/1/2", json!([0, 0])),
        ("/page/navigation/1/4", json!([2, 2])),
        ("/page/navigation/1/0", json!([0, 0])),
        ("/page/elements/2/output_start", json!(1)),
        ("/page/elements/0/output_end", json!(15)),
        ("/origins/0/3", json!("native_converted")),
        ("/origins/0/5", json!("number")),
        ("/page/rendering/observations/0/1", json!(1)),
        ("/page/rendering/observations/0/2", json!("text")),
        ("/page/rendering/observations/1/1", json!(false)),
        ("/page/rendering/observations/2/2", json!(15)),
        ("/page/rendering/observations/2/3", json!([])),
        ("/page/rendering/observations/2/3", json!([0, 0])),
    ] {
        assert!(
            matches!(fragment(Some((path, value.clone()))), Err(e) if e.to_string().contains("DOM")),
            "{path}: {value}"
        );
    }
}

#[test]
fn normalized_input_can_only_reveal_its_selected_markdown_document() -> Test {
    let original = include_bytes!("../../fixtures/guide/source/index.md");
    let id = docs_id("pages/home.json");
    let source = docs_id("original/index.md");
    let data = json!({"normalized_resource":"pages/home.json","planned_route":"index.html",
        "body":"<h1>Guide</h1>\n<p>First\tline.\r\nSecond line.</p>\n","source":"index.md",
        "source_artifact":source,"source_sha256":hash(original),"source_bytes":original.len()});
    let encode = |fields: &Value| format!(r#"{{"title":"Guide","data":{fields}}}"#).into_bytes();
    let bytes = encode(&data);
    let mut page = guide(&bytes, original)?;
    let select = |p: &mut Page| p.locate(&[0, 0], "a", "content", "exact");
    assert!(page.document(&bytes, &id).is_err());
    page.locate(&[0, 0], "a", "content", "copy")?;
    assert!(page.document(&bytes, &id).is_err());
    select(&mut page)?;
    assert!(page.locate(&[0, 0], "a", "template", "exact").is_err());
    assert!(page.document(&bytes, &id).is_err());
    select(&mut page)?;
    assert!(page.document(&bytes, &source).is_err());
    select(&mut page)?;
    let mut changed = bytes.clone();
    changed.reverse();
    assert!(page.document(&changed, &id).is_err());
    select(&mut page)?;
    let result: Value = serde_json::from_str(&page.document(&bytes, &id)?)?;
    assert_eq!(
        result,
        json!({"artifact":source,"sha256":hash(original),"bytes":original.len(),"source":"index.md"})
    );
    for (path, value) in [
        ("/normalized_resource", json!("pages/other.json")),
        ("/source_artifact", json!(id)),
        ("/source_sha256", json!(hash(b"stale"))),
        ("/source_bytes", json!(1)),
        ("/source", json!("other.md")),
        ("/source", json!("\nindex.md")),
        ("/planned_route", json!("other/index.html")),
    ] {
        let mut wrong = data.clone();
        replace(&mut wrong, path, value)?;
        let bytes = encode(&wrong);
        let mut page = guide(&bytes, original)?;
        select(&mut page)?;
        assert!(page.document(&bytes, &id).is_err(), "{path}");
    }
    for order in [[0, 1], [1, 0]] {
        let (index, mut body, html) = guide_inputs(&bytes, original)?;
        replace(&mut body, "/page/elements/1/origin", json!(1))?;
        replace(&mut body, "/page/navigation/0/2", json!(order))?;
        let mut shared = |pointer: &str, basis: &str| -> Test<Page> {
            replace(
                &mut body,
                "/origins/1",
                json!([0, 0, pointer, basis, null, "string"]),
            )?;
            bind(index.clone(), &body, &html)
        };
        let mut valid = shared("/data/source", "native_json")?;
        select(&mut valid)?;
        valid.document(&bytes, &id)?;
        assert_eq!(
            serde_json::from_str::<Value>(&valid.choices(&source, original)?)?,
            json!([{"role":"document"}])
        );
        for pointer in ["/unbound", "/data/body"] {
            let mut unbound = shared(pointer, "native_json")?;
            select(&mut unbound)?;
            assert!(unbound.document(&bytes, &id).is_err(), "{pointer}");
        }
        let mut mixed = shared("/title", "native_converted")?;
        let inputs: Value = serde_json::from_str(&select(&mut mixed)?)?;
        assert_eq!(inputs.pointer("/0/normalized"), Some(&json!(false)));
        assert!(mixed.document(&bytes, &id).is_err());
    }
    let duplicate =
        String::from_utf8(bytes)?.replacen("\"body\":", r#""b\u006fdy":null,"body":"#, 1);
    let mut page = guide(duplicate.as_bytes(), original)?;
    select(&mut page)?;
    assert!(
        matches!(page.document(duplicate.as_bytes(),&id),Err(e) if e.to_string().contains("Duplicate"))
    );
    Ok(())
}
