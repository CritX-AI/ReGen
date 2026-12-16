// SPDX-License-Identifier: Apache-2.0
//! Exercise the public reader on the same compact page as the extension tests.
use crate::{Page, Site, hash, marker, wire};
use serde_json::{Value, json};

mod editor;

type Test<T = (), E = Box<dyn std::error::Error>> = Result<T, E>;

fn output(path: &str, data: &[u8], media: &str, profile: &Value) -> Value {
    let id = format!("site-{}", hash(path.as_bytes()));
    json!({"destination":path,"artifact":{"id":id,"role":id,"media_type":media,"profile":profile,"bytes":data.len(),"sha256":hash(data),"display_name":null}})
}

fn sample(change: Option<(&str, Value)>) -> Test<(Value, Vec<u8>, String)> {
    let case: Value = serde_json::from_str(include_str!("../test/case.json"))?;
    let object = |name| {
        case.get(name)
            .and_then(Value::as_object)
            .cloned()
            .ok_or("missing fixture object")
    };
    let source = object("source")?;
    let mut config = source.clone();
    config.insert("id".into(), json!("configuration"));
    let mut body = object("body")?;
    let mut report = object("report")?;
    let html = case
        .get("html")
        .and_then(Value::as_str)
        .ok_or("missing html")?;
    body.insert("configuration".into(), json!(config));
    body.insert(
        "sources".into(),
        json!([[source.get("id"), source.get("sha256")]]),
    );
    body.insert("profiles".into(), json!([source.get("profile")]));
    body.get_mut("page")
        .and_then(Value::as_object_mut)
        .ok_or("missing page")?
        .insert("context_artifact".into(), json!(source));
    let mut body = Value::Object(body);
    if let Some((path, value)) = change {
        *body
            .pointer_mut(path)
            .ok_or("missing fixture mutation target")? = value;
    }
    let bytes = serde_json::to_vec(&body)?;
    let shard = output(
        "regen-site-pages/home-de.json",
        &bytes,
        "application/json",
        case.get("profile").ok_or("missing report profile")?,
    );
    let page = output(
        "index.html",
        html.as_bytes(),
        "text/html",
        source.get("profile").ok_or("missing source profile")?,
    );
    report.insert("configuration".into(), Value::Object(config));
    report.insert(
        "resources".into(),
        json!([{"logical_name":"source.json","kind":"data","artifact":source}]),
    );
    report.insert("payloads".into(), json!([page, shard]));
    let mut report = Value::Object(report);
    report
        .pointer_mut("/page_reports/0")
        .and_then(Value::as_object_mut)
        .ok_or("missing entry")?
        .insert("report".into(), shard);
    Ok((report, bytes, html.to_owned()))
}

fn fixture(change: Option<(&str, Value)>) -> Test<Page> {
    let (report, bytes, html) = sample(change)?;
    let site = Site::read(
        &serde_json::to_vec(&report)?,
        html.as_bytes(),
        "/",
        "/regen-site.json",
    )?;
    Ok(site.bind(&bytes, &"c".repeat(64), true)?)
}

#[test]
fn only_the_selected_page_must_be_html() -> Test {
    let (mut report, bytes, html) = sample(None)?;
    let shard = output(
        "regen-site-pages/agents-de.json",
        b"{}",
        "application/json",
        report
            .pointer("/page_reports/0/report/artifact/profile")
            .ok_or("missing shard profile")?,
    );
    let text = output(
        "agents.txt",
        b"text",
        "text/plain",
        report
            .pointer("/payloads/0/artifact/profile")
            .ok_or("missing profile")?,
    );
    let mut append = |table: &str, row| -> Test {
        report
            .get_mut(table)
            .and_then(Value::as_array_mut)
            .ok_or("missing table")?
            .push(row);
        Ok(())
    };
    append(
        "routes",
        json!({
            "translation_id":"agents","language":"de","destination":"agents.txt","route":"/agents.txt",
            "canonical":"https://example.org/agents.txt","url":"/agents.txt","media_type":"text/plain"
        }),
    )?;
    append(
        "page_reports",
        json!({
            "id":"agents-de","translation_id":"agents","language":"de","destination":"agents.txt",
            "source_ids":["de"],"report":shard
        }),
    )?;
    append("payloads", text)?;
    append("payloads", shard)?;
    let read = |report: &Value, path, data| -> Test<Site> {
        Ok(Site::read(
            &serde_json::to_vec(report)?,
            data,
            path,
            "/regen-site.json",
        )?)
    };
    let site = read(&report, "/", html.as_bytes())?;
    assert_eq!(site.bind(&bytes, &"c".repeat(64), true)?.id(), "home-de");
    assert!(
        matches!(read(&report, "/agents.txt", b"text"), Err(e) if e.to_string().contains("not HTML"))
    );
    *report
        .pointer_mut("/routes/1/media_type")
        .ok_or("missing type")? = json!("application/json");
    assert!(
        matches!(read(&report, "/", html.as_bytes()), Err(e) if e.to_string().contains("media type"))
    );
    Ok(())
}

#[test]
fn exact_occurrences_copy_and_changed_element() -> Test {
    let page = fixture(None)?;
    let select = |mode, attached, changed| page.select(&[0, 0], "a", mode, attached, changed);
    assert_eq!(
        serde_json::from_str::<Value>(&select("content", "exact", false)?)?,
        json!({"ids":["label-1","label-2"],"source":"source.json","pointer":"/name","start":8,"end":13,"basis":"native"})
    );
    assert!(select("content", "copy", false)?.contains("observed-copy"));
    assert!(select("template", "copy", false).is_err());
    assert!(select("content", "changed", false).is_err());
    assert!(select("content", "exact", true).is_err());
    assert!(
        page.select(&[0, 0, 0], "img", "content", "exact", false)
            .is_err()
    );
    assert!(
        page.select(&[0, 0], "div", "content", "exact", false)
            .is_err()
    );
    Ok(())
}

#[test]
fn multiple_contributors_reveal_only_a_count_and_bad_tables_are_not_a_page() -> Test {
    let page = fixture(Some(("/page/elements/1/origin", json!(1))))?;
    assert_eq!(
        serde_json::from_str::<Value>(&page.select(&[0, 0], "a", "content", "exact", false)?)?,
        json!({"count":2,"basis":"native"})
    );
    for (path, value, reason) in [
        ("/spans/0/2", json!(28), "source span"),
        ("/origins/0/2", json!("/name\n"), "Control character"),
        (
            "/origins/0",
            json!([0, 0, null, "native_template", null, "template"]),
            "source basis",
        ),
        (
            "/page/origins",
            json!({"/bad\tfield":0}),
            "unsafe metadata key",
        ),
        (
            "/page/navigation/0/0",
            json!(vec![0; 65]),
            "Invalid native DOM path",
        ),
        (
            "/page/navigation/1/0",
            json!([0, 0]),
            "Ambiguous native DOM path",
        ),
        ("/page/navigation/0/3", json!([0, 1]), "one exact"),
        ("/page/elements/0/origin", json!(2), "table reference"),
        (
            "/page/elements/0/output_end",
            json!(17),
            "source occurrence",
        ),
        ("/page/navigation/1/2", json!([0]), "DOM occurrence"),
        (
            "/page/rendering/observations",
            json!([["emit", 0, 1, [1], []]]),
            "observation",
        ),
        ("/sources/0/1", json!("a".repeat(64)), "source digest"),
        (
            "/page/destination",
            json!("other.html"),
            "page report identity",
        ),
    ] {
        assert!(
            matches!(fixture(Some((path,value))), Err(e) if e.to_string().contains(reason)),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn bounded_unique_utf8_and_loopback_locator_grammar() -> Test {
    let prefix = format!("regen-source-binding/1 {} ", "a".repeat(64));
    assert_eq!(
        marker(&format!("{prefix}../regen-site.json"), false)?,
        "../regen-site.json"
    );
    for bad in [
        "https://example.org/regen-site.json",
        "//host/regen-site.json",
        "%2e%2e/regen-site.json",
        "regen-site.json\n",
    ] {
        assert!(marker(&format!("{prefix}{bad}"), false).is_err());
    }
    for bytes in [
        br#"{"a":0,"\u0061":1}"#.as_slice(),
        b"{",
        b"null 1",
        b"\xff",
        b"9007199254740992",
        br#"{"nested":{"prototype":null}}"#,
    ] {
        assert!(wire::parse(bytes).is_err());
    }
    let malformed = wire::parse(b"{\n  \"private-input\": }");
    assert!(matches!(malformed, Err(error) if {
        let text = error.to_string();
        text.contains("Malformed metadata at line 2, column") && !text.contains("private-input")
    }));
    let nested = |n| format!("{}0{}", "[".repeat(n), "]".repeat(n));
    assert!(wire::parse(nested(64).as_bytes())?.is_array());
    assert!(wire::parse(nested(65).as_bytes()).is_err());
    assert!(wire::parse(&vec![b' '; crate::byte_limit() + 1]).is_err());
    Ok(())
}
