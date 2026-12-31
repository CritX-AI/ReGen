// SPDX-License-Identifier: Apache-2.0
//! Two distributions of the same guide. ReqIF and the policy consume only
//! the labelled appendix of the enriched Sphinx-Needs document.
use super::*;
use regen_core::BoundedBytes;

pub(super) const MAPPING:&[u8]=br#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-04-14T08:00:00Z","source_tool":"ReGen","title":"Station readings","string_max_length":4000}}"#;
pub(super) const LOSS:&[u8]=br#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"refuse","computed":"refuse"}"#;

fn append(file: &mut File, key: &str, label: &str, kind: &str, block: &str) -> Result<()> {
    let start = file.bytes.len();
    file.bytes.extend_from_slice(block.as_bytes());
    file.bytes.push(b'\n');
    file.part(key, label, kind, start, start + block.len())
}
fn complete(file: &mut File) {
    file.layer.artifact.bytes = file.bytes.len() as u64;
    file.layer.artifact.sha256 = sha256(&file.bytes);
}

// Verify each reconstructed block against its target before joining the
// CommonMark blocks. The RST table takes the HTML bridge in both directions.
fn return_block(
    output: &mut BoundedBytes,
    index: usize,
    target: Profile,
    block: &[u8],
    via_html: bool,
    limits: &Limits,
) -> Result<()> {
    let project = |from, to, bytes: &[u8]| {
        if via_html {
            let html = convert(from, Profile::Html, bytes, limits)?;
            convert(Profile::Html, to, &html, limits)
        } else {
            convert(from, to, bytes, limits)
        }
    };
    let returned = project(target, Profile::CommonMark, block)?;
    if project(Profile::CommonMark, target, &returned)? != block {
        return Err(bad(format!(
            "check /guide/{index}: reconstructed CommonMark changed the {} block",
            target.id()
        )));
    }
    let separator = if index == 0 { "" } else { "\n" };
    writeln!(
        output,
        "{separator}{}",
        text(&returned)?.trim_end_matches('\n')
    )
    .map_err(|_| output.write_error("attachment_bytes", "reconstructed CommonMark guide"))
}

// CommonMark admits a pipe table as a standalone document. Convert one
// block at a time and take the HTML bridge only for that table.
fn shared(study: &mut Study, source: Vec<u8>, limits: &Limits) -> Result<(File, File)> {
    let mut md = File::new(
        "markdown",
        "CommonMark",
        (0, 3),
        Profile::CommonMark,
        "text/markdown",
        "blocks",
        source,
    );
    let mut rst = File::new(
        "service-rst",
        "RST",
        (1, 3),
        Profile::Rst,
        "text/x-rst",
        "blocks",
        vec![],
    );
    let mut standard = File::new(
        "service-guide",
        "Standard HTML",
        (1, 4),
        Profile::Html,
        "text/html",
        "blocks",
        vec![],
    );
    let maximum = Ceilings::of(limits).attachment;
    let mut html_return = BoundedBytes::new(maximum);
    let mut rst_return = BoundedBytes::new(maximum);
    let raw = text(&md.bytes)?.to_owned();
    let mut start = 0;
    for (i, block) in raw.trim_end().split("\n\n").enumerate() {
        let (kind, label) = if block.starts_with('|') {
            ("table", "Configuration table")
        } else if block.starts_with('#') {
            ("heading", block.trim_start_matches('#').trim())
        } else {
            ("paragraph", block)
        };
        let key = format!("/guide/{i}");
        md.part(&key, label, kind, start, start + block.len())?;
        start += block.len() + 2;
        let html = convert(Profile::CommonMark, Profile::Html, block.as_bytes(), limits)?;
        let other = if kind == "table" {
            convert(Profile::Html, Profile::Rst, &html, limits)?
        } else {
            convert(Profile::CommonMark, Profile::Rst, block.as_bytes(), limits)?
        };
        return_block(&mut html_return, i, Profile::Html, &html, false, limits)?;
        return_block(
            &mut rst_return,
            i,
            Profile::Rst,
            &other,
            kind == "table",
            limits,
        )?;
        let canonical = text(&html)?.trim_end().replace(">\n<", "><");
        append(&mut standard, &key, label, kind, &canonical)?;
        append(&mut rst, &key, label, kind, text(&other)?.trim_end())?;
        rst.bytes.push(b'\n');
    }
    complete(&mut standard);
    complete(&mut rst);
    let html_return = html_return.into_bytes();
    let rst_return = rst_return.into_bytes();
    study.artifacts.push(artifact(
        "service-guide-return",
        "CommonMark from HTML",
        "trace",
        "text/markdown",
        &html_return,
    )?);
    study.artifacts.push(artifact(
        "service-rst-return",
        "CommonMark from RST",
        "trace",
        "text/markdown",
        &rst_return,
    )?);
    study.connect(
        Route {
            id: "publish",
            label: "Publish",
            adapter: "commonmark-to-html-checked",
            summary: "Rendering the reconstructed CommonMark reproduces each HTML block, \
                including the table header and both configuration rows.",
            exclude: None,
            roundtrip: Some(reversibility(md.bytes == html_return, true)),
        },
        &md,
        None,
        &standard,
    )?;
    study.connect(
        Route {
            id: "prepare",
            label: "Prepare",
            adapter: "commonmark-to-rst-checked",
            summary: "The reconstructed CommonMark reproduces each RST block. Headings and \
                paragraphs convert directly. The table passes through HTML in both directions.",
            exclude: None,
            roundtrip: Some(reversibility(md.bytes == rst_return, true)),
        },
        &md,
        None,
        &rst,
    )?;
    study.file(md)?;
    Ok((rst, standard))
}

fn locate(file: &mut File, id: &str, kind: &str, prefix: &str, end: &str) -> Result<()> {
    let raw = text(&file.bytes)?;
    let start = raw
        .find(prefix)
        .ok_or_else(|| bad(format!("missing {id} in {}", file.layer.label)))?;
    let size = raw
        .get(start..)
        .and_then(|tail| tail.find(end))
        .ok_or_else(|| bad(format!("missing end of {id}")))?;
    file.part(id, id, kind, start, start + size + end.len())
}

pub(super) fn record(
    study: &mut Study,
    md: Vec<u8>,
    appendix: Vec<u8>,
    observations: &Value,
    limits: &Limits,
) -> Result<()> {
    let (rst, standard) = shared(study, md, limits)?;
    let mut needs = File::new(
        "needs",
        "Sphinx-Needs",
        (2, 3),
        Profile::RstNeeds,
        "text/x-rst",
        "blocks",
        [rst.bytes.as_slice(), &appendix].concat(),
    );
    needs.layer.elements.clone_from(&rst.layer.elements);
    needs.layer.totals = rst.layer.totals;
    needs.values.clone_from(&rst.values);
    let mut reqif = File::new(
        "reqif",
        "ReqIF",
        (3, 2),
        Profile::Reqif,
        "application/reqif+xml",
        "requirements",
        convert(Profile::RstNeeds, Profile::Reqif, &appendix, limits)?,
    );
    let returned = convert(Profile::Reqif, Profile::RstNeeds, &reqif.bytes, limits)?;
    if returned != appendix {
        return Err(bad(
            "ReqIF did not restore the canonical Sphinx-Needs appendix",
        ));
    }
    study.artifacts.push(artifact(
        "needs-return",
        "Returned requirements",
        "trace",
        "text/x-rst",
        &returned,
    )?);
    let mut policy = File::new(
        "policy",
        "CERT policy",
        (3, 3),
        Profile::CertPolicy,
        "application/json",
        "criteria",
        convert(Profile::RstNeeds, Profile::CertPolicy, &appendix, limits)?,
    );
    let doc = json_value(&policy.bytes)?;
    let criteria = list(&doc, "criteria")?;
    let raw = text(&appendix)?;
    let mut directives = raw.split(".. req:: ");
    let intro = directives
        .next()
        .and_then(|s| s.strip_prefix(".. _PG-SRS:\n\n"))
        .ok_or_else(|| bad("label the integration appendix PG-SRS"))?
        .trim_end();
    if criteria.len() != 6
        || !intro.starts_with("PostgreSQL integration\n")
        || intro.lines().count() != 2
    {
        return Err(bad("expected PostgreSQL integration and six CERT criteria"));
    }
    let mut offset_in_needs = rst.bytes.len()
        + raw
            .find(".. req:: ")
            .ok_or_else(|| bad("missing requirements"))?;
    needs.part(
        "/integration",
        "PostgreSQL integration",
        "heading",
        rst.bytes.len(),
        offset_in_needs,
    )?;
    let mut rendered = format!("{}{intro}\n\n", text(&rst.bytes)?);
    let paths = [
        "/transport",
        "/database",
        "/images",
        "/execution",
        "/migration",
        "/audit_days",
    ];
    for (i, (criterion, path)) in criteria.iter().zip(paths).enumerate() {
        let id = format!("REQ-{:02}", i + 1);
        let directive = directives
            .next()
            .ok_or_else(|| bad(format!("missing {id}")))?;
        let (options, body) = directive
            .trim_end()
            .split_once("\n\n   ")
            .ok_or_else(|| bad(format!("supply one paragraph for {id}")))?;
        if !options.lines().any(|line| line == format!("   :id: {id}"))
            || body.contains('\n')
            || field(criterion, "id")? != id
            || field(criterion, "check")? != "binding_field_equals"
            || field(criterion, "path")? != "deployment.txt"
            || field(criterion, "pointer")? != path
            || observations
                .pointer(path)
                .is_none_or(|value| Some(value) != criterion.get("expected"))
        {
            return Err(bad(format!(
                "{id} does not match the deployment readback at {path}"
            )));
        }
        let start = offset_in_needs + ".. req:: ".len();
        offset_in_needs = start + directive.len();
        needs.part(
            &id,
            &id,
            "requirement",
            start - ".. req:: ".len(),
            start + directive.trim_end().len(),
        )?;
        locate(
            &mut reqif,
            &id,
            "SPEC-OBJECT",
            &format!("<SPEC-OBJECT IDENTIFIER=\"{id}\""),
            "</SPEC-OBJECT>",
        )?;
        let encoded = serde_json::to_string(criterion).map_err(|e| bad(e.to_string()))?;
        let offset = text(&policy.bytes)?
            .find(&encoded)
            .ok_or_else(|| bad(format!("missing criterion {id}")))?;
        policy.part(&id, &id, "criterion", offset, offset + encoded.len())?;
        rendered.push_str(&format!("{id}. {body}\n\n"));
    }
    if directives.next().is_some() {
        return Err(bad("unexpected extra requirement"));
    }
    let mut regulated = File::new(
        "regulated-guide",
        "Regulated HTML",
        (3, 4),
        Profile::Html,
        "text/html",
        "blocks",
        convert(Profile::Rst, Profile::Html, rendered.as_bytes(), limits)?,
    );
    let html = text(&regulated.bytes)?;
    if !html.starts_with(text(&standard.bytes)?) {
        return Err(bad("the shared HTML blocks differ"));
    }
    let lines = html.lines().map(str::to_owned).collect::<Vec<_>>();
    if lines.len() != needs.values.len() {
        return Err(bad("unexpected regulated HTML structure"));
    }
    let mut offset = 0;
    for (line, e) in lines.iter().zip(&needs.layer.elements) {
        if e.kind == "requirement" && !line.starts_with(&format!("<p>{}. ", e.label)) {
            return Err(bad("missing requirement block in HTML"));
        }
        regulated.part(&e.address, &e.label, &e.kind, offset, offset + line.len())?;
        offset += line.len() + 1;
    }
    study.connect(
        Route {
            id: "enrich",
            label: "Enrich",
            adapter: "sphinx-needs-appendix",
            summary: "Keep the RST guide and append the PostgreSQL integration section with \
                six named requirements and their CERT checks.",
            exclude: None,
            roundtrip: None,
        },
        &rst,
        None,
        &needs,
    )?;
    let only = Some("Only requirement directives are exported");
    study.connect(
        Route {
            id: "export",
            label: "Export",
            adapter: "rst-needs-to-reqif",
            summary: "Export the six directives to ReqIF. The inverse restores the complete \
                appendix byte for byte after excluding ReqIF-specific metadata.",
            exclude: only,
            roundtrip: Some("bytes"),
        },
        &needs,
        None,
        &reqif,
    )?;
    study.connect(
        Route {
            id: "derive",
            label: "Derive",
            adapter: "rst-needs-to-critx-cert-policy-checked",
            summary: "Compare each policy criterion with deployment.txt, the readback of \
                Compose, Kubernetes and Podman Quadlet. All six field comparisons hold.",
            exclude: only,
            roundtrip: Some("none"),
        },
        &needs,
        None,
        &policy,
    )?;
    study.connect(
        Route {
            id: "render",
            label: "Render",
            adapter: "rst-to-html-checked",
            summary: "Render the shared RST and one numbered paragraph per requirement. The \
                CERT attributes stay in the machine-readable appendix.",
            exclude: None,
            roundtrip: Some("none"),
        },
        &needs,
        None,
        &regulated,
    )?;
    let summary = format!(
        "All {} shared headings, paragraphs and tables are byte-identical. The only additions are PostgreSQL integration and REQ-01 through REQ-06.",
        standard.values.len()
    );
    study.connect(
        Route {
            id: "html-diff",
            label: "Compare",
            adapter: "html-block-comparison",
            summary: &summary,
            exclude: None,
            roundtrip: None,
        },
        &standard,
        None,
        &regulated,
    )?;
    for file in [rst, standard, needs, reqif, policy, regulated] {
        study.file(file)?;
    }
    Ok(())
}
