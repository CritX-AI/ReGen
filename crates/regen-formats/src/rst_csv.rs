// SPDX-License-Identifier: Apache-2.0
//! Checked bidirectional conversion between Sphinx-Needs reStructuredText (`rst-needs`)
//! and RFC 4180 CSV requirement tables (`id,kind,title,status,links,statement`).
use crate::{
    Context, DEFAULT_NEEDS_CONFIG, Profile,
    requirements::{
        loss::Loss,
        view::{
            Attribute, Content, Document as OutlineDoc, Item, Link, Node, Spanned, Text, TextNode,
            Title, Value, View,
        },
    },
    rst,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING, value},
    source::{check_cancel, unsupported},
};
use regen_core::{
    Cancellation, Result,
    contracts::{Disposition, Limits},
};
use std::collections::BTreeSet;

pub const COLUMNS: [&str; 6] = ["id", "kind", "title", "status", "links", "statement"];

const HELD: &[HeldBy] = &[HeldBy {
    test: "cross_group_requirements_records_and_plan_chains_round_trip",
    file: "crates/regen-cli/tests/support/chains.rs",
    corpus: "Sphinx-Needs directives and RFC 4180 requirement rows",
}];

fn with_default_config<'a>(context: &Context<'a>) -> Context<'a> {
    if context.needs_configuration.is_some() {
        *context
    } else {
        Context {
            needs_configuration: Some(DEFAULT_NEEDS_CONFIG),
            ..*context
        }
    }
}

fn pointer_segment(key: &str) -> String {
    if key.contains('~') || key.contains('/') {
        key.replace('~', "~0").replace('/', "~1")
    } else {
        key.to_owned()
    }
}

fn extract_plain_runs(nodes: &[TextNode], allow_reduction: bool, out: &mut String) -> Result<()> {
    for node in nodes {
        match node {
            TextNode::Run(run) => out.push_str(&run.value),
            TextNode::Element {
                tag,
                children,
                ..
            } if allow_reduction && tag.value != "need" => {
                extract_plain_runs(children, true, out)?;
            }
            TextNode::Element { .. } => {
                return Err(unsupported(
                    "rst_csv_text",
                    "inline formatting or nested blocks inside a need statement require --loss with text=\"reduce\"",
                    0,
                ));
            }
        }
    }
    Ok(())
}

fn extract_statement(text: Option<&Text>, allow_reduction: bool) -> Result<String> {
    let Some(blocks) = text else {
        return Ok(String::new());
    };
    let mut paragraphs = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            TextNode::Element {
                tag,
                attributes,
                children,
                ..
            } if tag.value == "p" && attributes.is_empty() => {
                let mut para = String::new();
                extract_plain_runs(children, allow_reduction, &mut para)?;
                paragraphs.push(para);
            }
            TextNode::Run(run) => paragraphs.push(run.value.clone()),
            TextNode::Element { children, .. } if allow_reduction => {
                let mut para = String::new();
                extract_plain_runs(children, true, &mut para)?;
                if !para.is_empty() {
                    paragraphs.push(para);
                }
            }
            TextNode::Element { .. } => {
                return Err(unsupported(
                    "rst_csv_text",
                    "non-paragraph blocks inside a need statement require --loss with text=\"reduce\"",
                    0,
                ));
            }
        }
    }
    Ok(paragraphs.join("\n\n"))
}

fn outline_has_non_items(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| {
        !matches!(node.content, Content::Item(_))
            || !node.residue.is_empty()
            || outline_has_non_items(&node.outline)
    })
}

pub fn to_csv(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let ctx = with_default_config(context);
    let loss = match ctx.loss {
        Some(raw) => Loss::parse(raw, limits)?,
        None => Loss::default(),
    };
    let config = rst::configuration(&ctx, limits, cancel)?;
    let reading = rst::read(bytes, &ctx, limits, cancel)?;
    if !reading.computed.is_empty() || (!config.computed.is_empty() && !loss.authored_only) {
        return Err(unsupported(
            "rst_csv_computed",
            "computed directives or configuration options cannot be projected to CSV without authored-only loss",
            0,
        ));
    }
    let view = &reading.view;
    if view.items.is_empty() {
        return Err(unsupported(
            "rst_csv_empty",
            "supply at least one Sphinx-Needs directive to write CSV requirement rows",
            0,
        ));
    }
    let has_non_item_prose = !view.residue.is_empty()
        || view
            .documents
            .iter()
            .any(|d| !d.residue.is_empty() || outline_has_non_items(&d.outline));
    let has_outline_header = view
        .documents
        .iter()
        .any(|d| d.id.is_some() || d.title.is_some() || d.kind.is_some());
    if (has_non_item_prose && !loss.residue)
        || (has_outline_header && ctx.loss.is_some() && !loss.residue)
    {
        return Err(unsupported(
            "req_residue_refused",
            "document sections or prose outside needs are excluded only when residue loss is allowed",
            0,
        ));
    }

    for link in &view.links {
        if link.kind.value != "links" || link.condition.is_some() || !link.residue.is_empty() {
            if !loss.residue {
                return Err(unsupported(
                    "rst_csv_link",
                    "link types other than \"links\" or conditional links require residue exclusion",
                    0,
                ));
            }
        }
    }

    let mut rows = Vec::with_capacity(view.items.len());
    for (idx, item) in view.items.iter().enumerate() {
        check_cancel(cancel)?;
        if !item.residue.is_empty() && !loss.residue {
            return Err(unsupported(
                "rst_csv_attribute",
                "format-specific item residue requires residue exclusion",
                0,
            ));
        }
        let kind = item.kind.as_ref().map_or("req", |k| k.value.as_str());
        let title = match &item.title {
            Some(Title::Plain(s)) => s.value.clone(),
            None => String::new(),
            Some(Title::Marked(nodes)) => {
                if !loss.reduce {
                    return Err(unsupported(
                        "rst_csv_text",
                        "marked requirement title requires text reduction",
                        0,
                    ));
                }
                let mut t = String::new();
                extract_plain_runs(nodes, true, &mut t)?;
                t
            }
        };
        let mut status = String::new();
        for attr in &item.attributes {
            if attr.name.value == "status" {
                match &attr.value {
                    Value::String(s) | Value::Plain(s) | Value::Enum(s) => {
                        status.clone_from(&s.value);
                    }
                    _ if loss.residue => {}
                    _ => {
                        return Err(unsupported(
                            "rst_csv_attribute",
                            "status attribute must be a scalar string",
                            0,
                        ));
                    }
                }
            } else if !loss.residue {
                return Err(unsupported(
                    "rst_csv_attribute",
                    "custom attributes outside id, kind, title, status, links and statement require residue exclusion",
                    0,
                ));
            }
        }
        let item_links: Vec<&str> = view
            .links
            .iter()
            .filter(|l| {
                l.source.value == item.id.value
                    && l.kind.value == "links"
                    && l.condition.is_none()
                    && l.residue.is_empty()
            })
            .map(|l| l.target.value.as_str())
            .collect();
        let links_joined = item_links.join(";");
        let statement = extract_statement(item.text.as_ref(), loss.reduce)?;

        if context.excluded.is_some() {
            let esc = pointer_segment(&item.id.value);
            let item_ptr = format!("/items/{esc}");
            // Rules in RST_NEEDS_TO_CSV:
            // 1: rst/root -> csv/table
            // 2: rst/item -> csv/record
            // 3: rst/item-id -> csv/field (crossed)
            // 4: rst/type-ref -> csv/field
            // 5: rst/title -> csv/field
            // 6: rst/string -> csv/field
            // 7: rst/text-run -> csv/field (rewritten)
            // 8: rst/documents -> excluded (outline-loss)
            // 9: other rst/* -> excluded
            if idx == 0 {
                context.moved("", "", 1);
                context.exclude_by("/documents", "outline-loss", 8);
                context.exclude_by("/links", "normalization-loss", 9);
            }
            context.moved(&item_ptr, &format!("/{idx}"), 2);
            context.moved(&item_ptr, &format!("/{idx}/id"), 3);
            if item.kind.is_some() {
                context.moved(&format!("{item_ptr}/type"), &format!("/{idx}/kind"), 4);
            }
            if item.title.is_some() {
                context.moved(&format!("{item_ptr}/title"), &format!("/{idx}/title"), 5);
            }
            if !status.is_empty() {
                context.moved(
                    &format!("{item_ptr}/attributes/status"),
                    &format!("/{idx}/status"),
                    6,
                );
            }
            context.exclude_by(&format!("{item_ptr}/attributes"), "normalization-loss", 9);
            context.exclude_by(&format!("{item_ptr}/text"), "normalization-loss", 9);
        }

        rows.push(vec![
            item.id.value.clone(),
            kind.to_owned(),
            title,
            status,
            links_joined,
            statement,
        ]);
    }
    if context.excluded.is_some() {
        context.exclude_by("/items", "normalization-loss", 9);
    }
    crate::csv::encode_table(&COLUMNS, &rows, false, limits, cancel)
}

pub fn from_csv(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let ctx = with_default_config(context);
    let config = rst::configuration(&ctx, limits, cancel)?;
    let doc = crate::csv::Document::parse(bytes, limits, cancel)?;
    let (header, raw_rows) = doc.rows_with_header()?;
    if raw_rows.is_empty() {
        return Err(unsupported(
            "csv_header_only",
            "supply at least one requirement row beneath the CSV header",
            0,
        ));
    }
    if !header.contains(&"id") {
        return Err(unsupported(
            "csv_rst_column",
            "CSV requirement rows must include an \"id\" column",
            0,
        ));
    }
    for &col in &header {
        if !COLUMNS.contains(&col) {
            return Err(unsupported(
                "csv_rst_column",
                "unknown requirement column; expected id, kind, title, status, links or statement",
                0,
            ));
        }
    }
    let col_idx = |name: &str| header.iter().position(|&h| h == name);
    let id_col = col_idx("id").unwrap_or(0);
    let kind_col = col_idx("kind");
    let title_col = col_idx("title");
    let status_col = col_idx("status");
    let links_col = col_idx("links");
    let stmt_col = col_idx("statement");

    let mut seen_ids = BTreeSet::new();
    let mut items = Vec::with_capacity(raw_rows.len());
    let mut links = Vec::new();
    let mut outline = Vec::with_capacity(raw_rows.len());

    for (r_idx, row) in raw_rows.iter().enumerate() {
        check_cancel(cancel)?;
        let id = row.get(id_col).copied().unwrap_or_default().trim();
        if id.is_empty() {
            return Err(unsupported(
                "csv_rst_configuration",
                "every CSV requirement row must supply a non-empty id",
                0,
            ));
        }
        if !seen_ids.insert(id) {
            return Err(unsupported(
                "csv_rst_duplicate_id",
                "duplicate requirement identifier in CSV rows",
                0,
            ));
        }
        let kind_str = kind_col
            .and_then(|i| row.get(i).copied())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("req");
        let title_opt = title_col
            .and_then(|i| row.get(i).copied())
            .filter(|s| !s.is_empty())
            .map(|s| Title::Plain(Spanned::derived(s.to_owned())));
        let mut attributes = Vec::new();
        if let Some(status_str) = status_col
            .and_then(|i| row.get(i).copied())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            attributes.push(Attribute {
                name: Spanned::derived("status".to_owned()),
                value: Value::String(Spanned::derived(status_str.to_owned())),
            });
        }
        if let Some(links_raw) = links_col
            .and_then(|i| row.get(i).copied())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            for part in links_raw.split([';', ',']) {
                let target = part.trim();
                if target.is_empty() {
                    return Err(unsupported(
                        "csv_rst_configuration",
                        "remove empty link target in links column",
                        0,
                    ));
                }
                links.push(Link {
                    kind: Spanned::derived("links".to_owned()),
                    source: Spanned::derived(id.to_owned()),
                    target: Spanned::derived(target.to_owned()),
                    condition: None,
                    residue: Vec::new(),
                });
            }
        }
        let text = match stmt_col
            .and_then(|i| row.get(i).copied())
            .filter(|s| !s.is_empty())
        {
            None => None,
            Some(stmt) => {
                let mut paras = Vec::new();
                for block in stmt.split("\n\n") {
                    if block.is_empty() {
                        return Err(unsupported(
                            "csv_rst_text",
                            "separate paragraphs in statement with a single blank line",
                            0,
                        ));
                    }
                    paras.push(TextNode::Element {
                        tag: Spanned::derived("p".to_owned()),
                        attributes: Vec::new(),
                        children: vec![TextNode::Run(Spanned::derived(block.to_owned()))],
                        span: None,
                    });
                }
                Some(paras)
            }
        };

        if context.excluded.is_some() {
            let esc = pointer_segment(id);
            let item_ptr = format!("/items/{esc}");
            if r_idx == 0 {
                context.moved("", "", 1);
            }
            context.moved(&format!("/{r_idx}"), &item_ptr, 2);
            for &col in &header {
                let src = format!("/{r_idx}/{}", pointer_segment(col));
                match col {
                    "id" => {
                        context.moved(&src, &item_ptr, 3);
                        context.exclude_by(&src, "normalization-loss", 8);
                    }
                    "kind" => {
                        context.moved(&src, &format!("{item_ptr}/type"), 4);
                        context.exclude_by(&src, "normalization-loss", 8);
                    }
                    "title" if title_opt.is_some() => {
                        context.moved(&src, &format!("{item_ptr}/title"), 5);
                        context.exclude_by(&src, "normalization-loss", 8);
                    }
                    "status" if !attributes.is_empty() => {
                        context.moved(&src, &format!("{item_ptr}/attributes/status"), 6);
                        context.exclude_by(&src, "normalization-loss", 8);
                    }
                    _ => context.exclude_by(&src, "normalization-loss", 8),
                }
            }
        }

        items.push(Item {
            id: Spanned::derived(id.to_owned()),
            kind: Some(Spanned::derived(kind_str.to_owned())),
            title: title_opt,
            text,
            attributes,
            residue: Vec::new(),
        });
        outline.push(Node {
            content: Content::Item(Spanned::derived(id.to_owned())),
            outline: Vec::new(),
            residue: Vec::new(),
        });
    }

    let view = View {
        items,
        links,
        documents: vec![OutlineDoc {
            id: None,
            title: None,
            kind: None,
            outline,
            residue: Vec::new(),
        }],
        residue: Vec::new(),
    };

    rst::from_view_checked(&view, &config, false, limits, cancel).map_err(|error| {
        if error.disposition != Disposition::Unsupported {
            return error;
        }
        let code = match error.code {
            rst::TYPE | rst::FIELD | rst::LINK_TYPE | rst::ID | rst::TITLE_MISSING => {
                "csv_rst_configuration"
            }
            rst::TEXT | rst::LIST_ITEM | rst::VALUE | rst::NULL => "csv_rst_text",
            _ => "csv_rst_shape",
        };
        error.with_code(code)
    })
}

const fn rewritten(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Rewritten { target },
    }
}

const fn mapped_when(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Mapped { target },
    }
}

const fn refused(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}

pub const RST_NEEDS_TO_CSV: Adapter = Adapter {
    id: "rst-needs-to-csv-checked",
    source: Profile::RstNeeds,
    target: Profile::Csv,
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        rewritten(&["rst", "root"], &["csv", "table"], ""),
        value(&["rst", "item"], &["csv", "record"]),
        mapped_when(&["rst", "item-id"], &["csv", "field"], "id column"),
        mapped_when(&["rst", "type-ref"], &["csv", "field"], "kind column"),
        mapped_when(&["rst", "title"], &["csv", "field"], "title column"),
        mapped_when(&["rst", "string"], &["csv", "field"], "status column"),
        rewritten(&["rst", "text-run"], &["csv", "field"], "statement text"),
        Rule {
            universe: "typed_values",
            source: Some(&["rst", "documents"]),
            when: "default outline header drop",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "outline or folded link carrier",
            effect: Effect::Excluded,
        },
        refused("rst_csv_empty", "no need directives in source"),
        refused("rst_csv_computed", "computed directive or option"),
        refused("rst_csv_attribute", "unrepresented attribute"),
        refused("rst_csv_link", "non-default link or condition"),
        refused("rst_csv_text", "rich text without reduction"),
        refused("req_residue_refused", "residue refused by loss policy"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "csv-to-rst-needs-checked",
        preformatted: "bytes",
        otherwise: "rst-needs-values",
        except: "Document outline headers (id/title) are excluded by default into flat requirement rows unless --loss sets residue=\"refuse\"; non-need prose requires residue=\"exclude\".",
    }),
};

pub const CSV_TO_RST_NEEDS: Adapter = Adapter {
    id: "csv-to-rst-needs-checked",
    source: Profile::Csv,
    target: Profile::RstNeeds,
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        rewritten(&["csv", "table"], &["rst", "root"], ""),
        value(&["csv", "record"], &["rst", "item"]),
        mapped_when(&["csv", "field"], &["rst", "item-id"], "id column"),
        mapped_when(&["csv", "field"], &["rst", "type-ref"], "kind column"),
        mapped_when(&["csv", "field"], &["rst", "title"], "title column"),
        mapped_when(&["csv", "field"], &["rst", "string"], "status column"),
        rewritten(&["csv", "field"], &["rst", "text-run"], "statement column"),
        Rule {
            universe: "typed_values",
            source: None,
            when: "column header or empty cell",
            effect: Effect::Excluded,
        },
        refused("csv_header_only", "header without requirement rows"),
        refused("csv_rst_column", "missing id or unknown column"),
        refused("csv_rst_duplicate_id", "duplicate requirement id"),
        refused("csv_rst_configuration", "type or id outside config"),
        refused("csv_rst_text", "statement cannot spell in RST"),
        refused("csv_rst_shape", "view fails RST read-back"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "rst-needs-to-csv-checked",
        preformatted: "bytes",
        otherwise: "csv-values",
        except: "Omitted optional columns expand to canonical id,kind,title,status,links,statement columns.",
    }),
};
