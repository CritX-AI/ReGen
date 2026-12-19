// SPDX-License-Identifier: Apache-2.0
use super::{Test, bind_with, docs_id, guide_inputs, hash, output, read_catalog, replace};
use crate::wire::Wire;
use serde_json::{Value, json};

fn sample() -> Test<Value> {
    Ok(serde_json::from_str(include_str!(
        "../../../test/markdown.json"
    ))?)
}

#[test]
fn closed_private_versions_and_numeric_path_order() -> Test {
    let mut catalog = sample()?.field("catalog")?.clone();
    let parse = |value: &Value| read_catalog(value.to_string().as_bytes());
    let rows = catalog
        .pointer("/markdown/0/ranges")
        .ok_or("missing ranges")?
        .list()?;
    let duplicate = json!([rows.first(), rows.first()]);
    let mut missing = catalog.clone();
    missing
        .as_object_mut()
        .ok_or("missing catalog")?
        .remove("markdown");
    assert!(parse(&missing).is_err());
    for (path, value) in [
        ("/format", json!("regen.editor-session/2")),
        ("/live", json!(false)),
        ("/site_id", json!("other")),
        ("/markdown", Value::Null),
        (
            "/markdown",
            json!([
                catalog.pointer("/markdown/0"),
                catalog.pointer("/markdown/0")
            ]),
        ),
        (
            "/markdown/0/source_artifact",
            json!(docs_id("original/other.md")),
        ),
        ("/sources/0/path", json!("../other.md")),
        ("/markdown/0/ranges", duplicate),
        (
            "/markdown/0/ranges/0",
            json!(["1", "a", "/data/body", 0, 3, "extra"]),
        ),
        ("/markdown/0/ranges/0/1", json!("a".repeat(257))),
        ("/markdown/0/ranges/0/2", json!("/title")),
        ("/markdown/0/ranges/0/3", json!(17)),
        ("/markdown/0/ranges/0/3", json!(-1)),
        ("/markdown/0/ranges/0/4", json!(17.5)),
        ("/markdown/0/ranges/0/4", json!(8_388_609)),
    ] {
        let mut bad = catalog.clone();
        replace(&mut bad, path, value)?;
        assert!(parse(&bad).is_err(), "{path}");
    }
    for id in ["docs-short".to_owned(), format!("docs-{}", "A".repeat(64))] {
        let mut bad = catalog.clone();
        replace(&mut bad, "/sources/0/id", json!(id))?;
        replace(&mut bad, "/markdown/0/source_artifact", json!(id))?;
        assert!(parse(&bad).is_err(), "{id}");
    }
    let mut extra = catalog.clone();
    extra
        .pointer_mut("/markdown/0")
        .and_then(Value::as_object_mut)
        .ok_or("missing page")?
        .insert("path".into(), json!("unregistered.md"));
    assert!(parse(&extra).is_err());
    let row = |path: &str| json!([path, "s".repeat(256), "/data/studio_opening", 1, 8_388_608]);
    let deepest = vec!["4294967295"; 64].join(".");
    replace(
        &mut catalog,
        "/markdown/0/ranges",
        json!([row("2"), row("10"), row(&deepest)]),
    )?;
    assert_eq!(parse(&catalog)?.markdown.len(), 1);
    for key in [
        "",
        ".1",
        "1.",
        "1..2",
        "01",
        "-1",
        "+1",
        "1.4294967296",
        "11",
        &vec!["1"; 65].join("."),
    ] {
        replace(&mut catalog, "/markdown/0/ranges/0/0", json!(key))?;
        assert!(parse(&catalog).is_err(), "{key}");
    }
    Ok(())
}

#[test]
fn logical_resource_and_registered_locator_are_independent() -> Test {
    let fixture = sample()?;
    let mut catalog = fixture.field("catalog")?.clone();
    replace(
        &mut catalog,
        "/source_roots/0/path",
        json!(r"D:\Shared docs"),
    )?;
    replace(&mut catalog, "/sources/0/path", json!("chapters/start.md"))?;
    let selected = select(catalog.clone(), &[1, 1, 2, 1], "a", "body")?;
    assert_eq!(
        selected.pointer("/0/range"),
        Some(&json!({"start":{"line":2,"character":13},"end":{"line":2,"character":34}}))
    );

    // A plausible locator cannot compensate for a different logical name,
    // even on a page with no ranges to validate against the shard.
    replace(&mut catalog, "/markdown/0/ranges", json!([]))?;
    let (mut index, body, html) = guide_inputs(
        br#"{"title":"Guide","data":{}}"#,
        fixture.string("original")?.as_bytes(),
    )?;
    replace(
        &mut index,
        "/resources/1/logical_name",
        json!("original/chapters/start.md"),
    )?;
    assert!(matches!(
        bind_with(index, &body, &html, Some(catalog)),
        Err(error) if error.to_string().contains("Invalid Markdown binding")
    ));
    Ok(())
}

#[test]
fn current_installed_status_is_bound_to_the_attempt_and_session() -> Test {
    let catalog = read_catalog(sample()?.field("catalog")?.to_string().as_bytes())?;
    let status = json!({"format":"regen.service-status/1","session_id":"guide","kind":"development",
        "generation":"guide-1","last_good":"guide-1","attempt":1,"latest_attempt":"installed",
        "diagnostic":"complete_inventory","last_installed":{"build_id":"guide-1","entry":"/g/guide-1/guide/index.html","inventory_sha256":hash(b"files")}});
    catalog.check_status(&serde_json::to_vec(&status)?)?;
    for (path, value) in [
        ("/session_id", json!("other")),
        ("/last_good", Value::Null),
        ("/attempt", json!(2)),
        ("/kind", json!("inspection")),
        ("/latest_attempt", json!("failed")),
        ("/latest_attempt", json!("started")),
        ("/last_installed/build_id", json!("guide-2")),
        (
            "/last_installed/entry",
            json!("/g/guide-10/guide/index.html"),
        ),
    ] {
        let mut bad = status.clone();
        replace(&mut bad, path, value)?;
        assert!(
            catalog.check_status(&serde_json::to_vec(&bad)?).is_err(),
            "{path}"
        );
    }
    Ok(())
}

fn navigation() -> Value {
    json!([
        [[1, 1, 0], "h1", [0], [], [1]],
        [[1, 1, 2], "p", [0], [], [1]],
        [[1, 1, 2, 1], "a", [0], [], [1]],
        [[1, 1, 4], "p", [0], [], [1]],
        [[1, 1, 4, 1], "a", [0], [], [1]],
        [[1, 1, 4, 3], "strong", [0], [], [1]]
    ])
}

// Model a single trusted fragment; the host test also joins the same authored
// ranges to a real docs-dev generation, with its own shell and DOM paths.
fn select(catalog: Value, path: &[u32], tag: &str, field: &str) -> Test<Value> {
    let mut fixture = sample()?;
    let mut catalog = catalog;
    // The alternate fragment has a different astral scalar with identical
    // byte and UTF-16 widths. Both mappings cross the BOM and CRLF lines.
    if field != "body" {
        for name in ["original", "fragment"] {
            let text = fixture.string(name)?.replace('𝛂', "𝄞");
            replace(&mut fixture, &format!("/{name}"), json!(text))?;
        }
        replace(
            &mut catalog,
            "/sources/0/sha256",
            json!(hash(fixture.string("original")?.as_bytes())),
        )?;
    }
    let original = fixture.string("original")?.as_bytes();
    let id = docs_id("original/index.md");
    let source = docs_id("pages/home.json");
    let fragment = fixture.string("fragment")?;
    let prefix = format!("{{\"data\":{{\"{field}\":");
    let scalar = serde_json::to_string(fragment)?;
    let data = json!({"source":"index.md","normalized_resource":"pages/home.json","planned_route":"index.html",
        "source_artifact":id,"source_sha256":hash(original),"source_bytes":original.len()});
    let normalized = format!(
        "{prefix}{scalar},{}{}",
        data.to_string().get(1..).ok_or("missing data")?,
        "}"
    );
    let (mut index, mut body, _) = guide_inputs(normalized.as_bytes(), original)?;
    let html = format!("<!doctype html><html><head></head><body>{fragment}</body></html>");
    let start = html.find(fragment).ok_or("missing fragment")?;
    let end = start + fragment.len();
    let payload = output(
        "index.html",
        html.as_bytes(),
        "text/html",
        index
            .pointer("/payloads/0/artifact/profile")
            .ok_or("missing profile")?,
    );
    replace(&mut index, "/payloads/0", payload)?;
    let template = format!("{{{{ page.data.{field} | safe }}}}");
    let digest = hash(template.as_bytes());
    let layout = json!({"logical_name":"page.html","kind":"template","artifact":{"id":"layout","role":"template",
        "media_type":"text/html","bytes":template.len(),"sha256":digest,"display_name":null,"profile":body.pointer("/profiles/0")}});
    index
        .get_mut("resources")
        .and_then(Value::as_array_mut)
        .ok_or("missing resources")?
        .push(layout);
    replace(
        &mut index,
        "/page_reports/0/source_ids",
        json!([source, "layout"]),
    )?;
    replace(
        &mut body,
        "/sources",
        json!([[source, hash(normalized.as_bytes())], ["layout", digest]]),
    )?;
    replace(
        &mut body,
        "/spans",
        json!([
            [0, prefix.len(), prefix.len() + scalar.len()],
            [1, 0, template.len()]
        ]),
    )?;
    replace(
        &mut body,
        "/origins",
        json!([
            [
                0,
                0,
                format!("/data/{field}"),
                "native_json",
                null,
                "string"
            ],
            [1, 0, null, "native_template", null, "template"]
        ]),
    )?;
    replace(
        &mut body,
        "/page/elements",
        json!([
        {"id":0,"structure":"fragment","output_start":start,"output_end":end,"origin":0,"counterparts":[1]},
        {"id":2,"structure":"interpolation","output_start":start,"output_end":end,"origin":1,"counterparts":[1]}]),
    )?;
    replace(
        &mut body,
        "/page/rendering/observations",
        json!([
            ["enter", 1, "interpolation", null],
            ["safe", true, 0],
            ["emit", start, end, [0], []]
        ]),
    )?;
    replace(&mut body, "/page/navigation", navigation())?;
    let mut page = bind_with(index, &body, &html, Some(catalog))?;
    page.locate(path, tag, "content", "exact")?;
    page.document(normalized.as_bytes(), &source)?;
    let choices: Value = serde_json::from_str(&page.choices(&id, original)?)?;
    let edits: Value = serde_json::from_str(&page.edit_choices(&id, original)?)?;
    if let Some(range) = choices.pointer("/0/range") {
        let key = path
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".");
        let rows = fixture
            .pointer("/catalog/markdown/0/ranges")
            .ok_or("missing ranges")?
            .list()?;
        let row = rows
            .iter()
            .find(|row| row.get(0) == Some(&json!(key)))
            .ok_or("missing row")?;
        assert_eq!(
            edits,
            json!([{"role":"markdown","range":range,"byte_start":row.get(3),
            "byte_end":row.get(4),"value_kind":"markdown"}])
        );
    } else {
        assert_eq!(edits, choices);
    }
    Ok(choices)
}

#[test]
fn guide_ranges_preserve_original_bytes_and_do_not_guess_missing_paths() -> Test {
    let fixture = sample()?;
    let catalog = fixture.field("catalog")?;
    let ranges = catalog
        .pointer("/markdown/0/ranges")
        .ok_or("missing ranges")?
        .list()?;
    for (row, expected) in ranges.iter().zip(fixture.rows("expected")?) {
        let [key, tag, ..] = row.tuple::<5>()?;
        let path = key
            .text()?
            .split('.')
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()?;
        let [line, start, end] = expected.tuple()?;
        let positions = json!([{"role":"markdown","range":{"start":{"line":line,"character":start},"end":{"line":line,"character":end}}}]);
        assert_eq!(
            select(catalog.clone(), &path, tag.text()?, "body")?,
            positions
        );
        for field in ["map_opening", "studio_opening"] {
            let opening = catalog
                .to_string()
                .replace("/data/body", &format!("/data/{field}"));
            assert_eq!(
                select(serde_json::from_str(&opening)?, &path, tag.text()?, field)?,
                positions
            );
        }
    }
    let first = |c| select(c, &[1, 1, 2, 1], "a", "body");
    let mut missing = catalog.clone();
    replace(&mut missing, "/markdown/0/ranges", json!([ranges.first()]))?;
    assert_eq!(first(missing)?, json!([{"role":"document"}]));
    for (pointer, value) in [
        ("/markdown/0/destination", json!("other/index.html")),
        ("/markdown/0/ranges/2/0", json!("1.1.2.0")),
        ("/markdown/0/ranges/2/1", json!("span")),
        ("/markdown/0/ranges/2/2", json!("/data/studio_opening")),
        ("/markdown/0/ranges/2/3", json!(28)),
        ("/markdown/0/ranges/2/4", json!(187)),
        ("/markdown/0/ranges/0/4", json!(18)),
        ("/sources/0/sha256", json!(hash(b"other"))),
    ] {
        let mut bad = catalog.clone();
        replace(&mut bad, pointer, value)?;
        assert!(first(bad).is_err(), "{pointer}");
    }
    Ok(())
}
