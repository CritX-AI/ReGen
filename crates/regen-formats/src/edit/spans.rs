// SPDX-License-Identifier: Apache-2.0
use super::{Change, Limits, Profile, Range, Result, V, bad, closed, data, json};
use crate::json;

pub(super) struct Node {
    span: Range<usize>,
    layout: Layout,
    items: Vec<Member>,
}
struct Member {
    key: String,
    start: usize,
    value: Node,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Leaf,
    Flow(bool),
    #[cfg_attr(
        not(any(feature = "toml", feature = "yaml")),
        expect(
            dead_code,
            reason = "J-INTERFACE: only the optional block format readers construct this layout"
        )
    )]
    Block(bool),
}
impl Node {
    fn new(span: Range<usize>) -> Self {
        Self {
            span,
            layout: Layout::Leaf,
            items: vec![],
        }
    }
    fn push(&mut self, key: String, start: usize, value: Self) {
        self.items.push(Member { key, start, value });
    }
}
fn json_tree(node: &json::Node<'_>) -> Node {
    let mut out = Node::new(node.span.clone());
    match &node.kind {
        json::Kind::Object(fields) => {
            out.layout = Layout::Flow(false);
            for f in fields {
                out.push(f.key.to_string(), f.key_span.start, json_tree(&f.value));
            }
        }
        json::Kind::Array(items) => {
            out.layout = Layout::Flow(true);
            for (i, item) in items.iter().enumerate() {
                out.push(i.to_string(), item.span.start, json_tree(item));
            }
        }
        _ => (),
    }
    out
}
#[cfg(feature = "toml")]
fn toml_tree(n: &crate::toml::Node<'_>) -> Node {
    let mut out = Node::new(n.range());
    if let Some(t) = n.as_table_like() {
        out.layout = if n.as_inline_table().is_some() {
            Layout::Flow(false)
        } else {
            Layout::Block(false)
        };
        for (k, v) in t.iter_spanned() {
            let item = toml_tree(v);
            let start = if v.as_value().is_some() {
                k.span().start
            } else {
                item.span.start
            };
            out.push(k.get_ref().to_string(), start, item);
        }
    } else if let Some(xs) = n.sequence() {
        out.layout = if n.as_array_of_tables().is_some() {
            Layout::Block(true)
        } else {
            Layout::Flow(true)
        };
        for (i, v) in xs.iter().enumerate() {
            out.push(i.to_string(), v.range().start, toml_tree(v));
        }
    }
    out
}
fn line(s: &str, at: usize) -> Result<usize> {
    Ok(s.get(..at)
        .ok_or_else(bad)?
        .rfind('\n')
        .map_or(0, |i| i + 1))
}
fn next_line(s: &str, at: usize) -> Result<usize> {
    Ok(s.get(at..)
        .ok_or_else(bad)?
        .find('\n')
        .map_or(s.len(), |i| i + at + 1))
}
#[cfg(feature = "yaml")]
fn yaml_tree(doc: &crate::yaml::Document<'_>, node: &crate::yaml::Node<'_>) -> Result<Node> {
    use crate::yaml::Kind;
    let s = doc.source();
    let mut out = Node::new(node.span.clone());
    // The scanner reports block content after the header. Include the
    // indicator when replacing a scalar, but leave the last EOL to its line.
    if matches!(
        node.style,
        Some(granit_parser::ScalarStyle::Literal | granit_parser::ScalarStyle::Folded)
    ) {
        let start = line(s, node.span.start)?;
        let header = s
            .get(..start)
            .ok_or_else(bad)?
            .trim_end_matches(['\r', '\n', ' ', '\t']);
        let header_line = header.rsplit('\n').next().ok_or_else(bad)?;
        let source = header_line
            .split_once('#')
            .map_or(header_line, |(code, _)| code);
        let marker = source.rfind(['|', '>']).ok_or_else(bad)?;
        out.span.start = header.len() - header_line.len() + marker;
        if s.get(..out.span.end).is_some_and(|x| x.ends_with("\r\n")) {
            out.span.end -= 2;
        } else if s
            .get(..out.span.end)
            .is_some_and(|x| x.ends_with(['\n', '\r']))
        {
            out.span.end -= 1;
        }
    }
    let child = |i| doc.node(i).ok_or_else(bad);
    let flow = s
        .get(node.span.start..)
        .is_some_and(|x| x.starts_with(['[', '{']));
    match &node.kind {
        Kind::Mapping(map) => {
            out.layout = if flow {
                Layout::Flow(false)
            } else {
                Layout::Block(false)
            };
            for &(k, v) in map {
                let key = child(k)?;
                let Kind::String(name) = &key.kind else {
                    return Err(bad());
                };
                out.push(name.to_string(), key.span.start, yaml_tree(doc, child(v)?)?);
            }
        }
        Kind::Sequence(items) => {
            out.layout = if flow {
                Layout::Flow(true)
            } else {
                Layout::Block(true)
            };
            for (i, &item) in items.iter().enumerate() {
                let v = yaml_tree(doc, child(item)?)?;
                let mut start = v.span.start;
                if !flow {
                    let begin = line(s, start)?;
                    if let Some(at) = s.get(begin..start).ok_or_else(bad)?.rfind('-') {
                        start = begin + at;
                    }
                }
                out.push(i.to_string(), start, v);
            }
        }
        _ => (),
    }
    if matches!(out.layout, Layout::Block(_))
        && let (Some(first), Some(last)) = (out.items.first(), out.items.last())
    {
        out.span = first.start..last.value.span.end;
    }
    Ok(out)
}
pub(super) fn parse(p: Profile, input: &str) -> Result<Node> {
    let b = input.as_bytes();
    let l = &Limits::bounded();
    match p {
        #[cfg(feature = "toml")]
        Profile::Toml => Ok(toml_tree(crate::toml::Document::parse(b, l)?.root())),
        #[cfg(feature = "yaml")]
        Profile::Yaml => {
            let doc = crate::yaml::Document::parse(b, l)?;
            yaml_tree(&doc, doc.root())
        }
        _ if p == Profile::Json || crate::is_foundation(p) || crate::is_cert(p) => {
            Ok(json_tree(json::Document::parse(b, l)?.root()))
        }
        _ => Err(bad()),
    }
}
pub(super) fn tokens(p: &str) -> Result<Vec<String>> {
    if p.len() > 16384 || p.chars().any(char::is_control) || (!p.is_empty() && !p.starts_with('/'))
    {
        return Err(bad());
    }
    p.split('/')
        .skip(1)
        .map(|t| {
            if t.split('~').skip(1).any(|s| !s.starts_with(['0', '1'])) {
                return Err(bad());
            }
            Ok(t.replace("~1", "/").replace("~0", "~"))
        })
        .collect()
}
fn render(p: Profile, v: &V) -> Result<String> {
    if p != Profile::Toml {
        return Ok(v.to_string());
    }
    match v {
        V::Null => Err(bad()),
        V::Object(o) => Ok(format!(
            "{{ {} }}",
            o.iter()
                .map(|(k, v)| Ok(format!("{} = {}", json!(k), render(p, v)?)))
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        )),
        V::Array(xs) => Ok(format!(
            "[{}]",
            xs.iter()
                .map(|x| render(p, x))
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        )),
        _ => Ok(v.to_string()),
    }
}
fn insert(
    s: &str,
    p: Profile,
    parent: &Node,
    key: &str,
    value: &V,
) -> Result<(Range<usize>, String)> {
    let items = &parent.items;
    let seq = match parent.layout {
        Layout::Leaf => return Err(bad()),
        Layout::Block(b) | Layout::Flow(b) => b,
    };
    let index = if seq && key != "-" {
        let n = key.parse::<usize>().map_err(|_int| bad())?;
        if n > items.len() || n.to_string() != key {
            return Err(bad());
        }
        n
    } else {
        if !seq && items.iter().any(|m| m.key == key) {
            return Err(bad());
        }
        items.len()
    };
    let value = render(p, value)?;
    let mut pair = if seq {
        value
    } else if p == Profile::Toml {
        format!("{} = {value}", json!(key))
    } else {
        format!("{}: {value}", json!(key))
    };
    if matches!(parent.layout, Layout::Flow(_)) {
        let (at, content) = if let Some(next) = items.get(index) {
            (next.start, format!("{pair}, "))
        } else if let Some(last) = items.last() {
            (last.value.span.end, format!(", {pair}"))
        } else {
            (parent.span.start + 1, pair)
        };
        return Ok((at..at, content));
    }
    if seq && p == Profile::Toml {
        return Err(bad());
    }
    let newline = if s.contains("\r\n") { "\r\n" } else { "\n" };
    let start = items.first().map_or(parent.span.start, |x| x.start);
    let indent = if p == Profile::Toml {
        String::new()
    } else {
        " ".repeat(start - line(s, start)?)
    };
    let at = if p == Profile::Toml {
        // A dotted table has no header. Reuse its exact local prefix,
        // including quoted parts and spaces around each dot.
        if let Some(first) = items.first() {
            let prefix = s.get(line(s, first.start)?..first.start).ok_or_else(bad)?;
            if prefix.trim_end().ends_with('.') {
                pair.insert_str(0, prefix);
            }
        }
        if let Some(first) = items
            .iter()
            .find(|x| matches!(x.value.layout, Layout::Block(_)))
        {
            line(s, first.start)?
        } else if let Some(last) = items.last() {
            next_line(s, last.value.span.end)?
        } else if parent.span.start == 0 && parent.span.end == s.len() {
            0
        } else {
            next_line(s, parent.span.start)?
        }
    } else if let Some(next) = items.get(index) {
        line(s, next.start)?
    } else {
        next_line(s, parent.span.end)?
    };
    let lead = if at == 0 || s.get(..at).is_some_and(|x| x.ends_with('\n')) {
        ""
    } else {
        newline
    };
    let dash = if seq { "- " } else { "" };
    Ok((at..at, format!("{lead}{indent}{dash}{pair}{newline}")))
}
fn remove(s: &str, p: Profile, parent: &Node, index: usize) -> Result<(Range<usize>, String)> {
    let m = parent.items.get(index).ok_or_else(bad)?;
    let mut r = m.start..m.value.span.end;
    if p == Profile::Yaml
        && parent.items.len() == 1
        && let Layout::Block(seq) = parent.layout
    {
        return Ok((r, if seq { "[]".into() } else { "{}".into() }));
    }
    if p == Profile::Toml && matches!(parent.layout, Layout::Block(_)) {
        let start = line(s, r.start)?;
        if s.get(start..r.start)
            .is_some_and(|x| x.trim_end().ends_with('.'))
        {
            r.start = start;
        }
    }
    if matches!(parent.layout, Layout::Flow(_)) {
        let between = |a, b| {
            s.get(a..b)
                .and_then(|x| x.find(','))
                .map(|i| i + a)
                .ok_or_else(bad)
        };
        if let Some(next) = parent.items.get(index + 1) {
            r.end = between(r.end, next.start)? + 1;
        } else if let Some(prev) = index.checked_sub(1).and_then(|i| parent.items.get(i)) {
            r.start = between(prev.value.span.end, r.start)?;
        } else if let Some(comma) = s.get(r.end..parent.span.end).and_then(|x| x.find(',')) {
            r.end += comma + 1;
        }
    } else {
        let start = line(s, r.start)?;
        let end = next_line(s, r.end)?;
        if s.get(start..r.start).is_none_or(|x| !x.trim().is_empty()) {
            return Err(bad());
        }
        if s.get(r.end..end).is_some_and(|x| x.trim().is_empty()) {
            r = start..end;
        }
    }
    Ok((r, String::new()))
}
pub(super) fn resolve(
    s: &str,
    p: Profile,
    root: &Node,
    op: &V,
    marker: Option<&V>,
) -> Result<Change> {
    let pointer = data(&op["pointer"])?;
    let mut parts = tokens(pointer)?;
    let last = parts.pop();
    let mut parent = root;
    for part in parts {
        parent = &parent
            .items
            .iter()
            .find(|x| x.key == part)
            .ok_or_else(bad)?
            .value;
    }
    let name = data(&op["op"])?;
    let mut object = false;
    let (span, after) = if name == "insert" {
        closed(op, &["op", "pointer", "value", "pii"])?;
        insert(
            s,
            p,
            parent,
            &last.ok_or_else(bad)?,
            op.get("value").ok_or_else(bad)?,
        )?
    } else {
        let idx = last
            .as_ref()
            .map(|k| {
                parent
                    .items
                    .iter()
                    .position(|m| m.key == *k)
                    .ok_or_else(bad)
            })
            .transpose()?;
        let span = idx
            .and_then(|i| parent.items.get(i))
            .map_or_else(|| root.span.clone(), |m| m.value.span.clone());
        if p == Profile::Toml
            && idx
                .and_then(|i| parent.items.get(i))
                .is_some_and(|m| matches!(m.value.layout, Layout::Block(_)))
        {
            return Err(bad());
        }
        match name {
            "set" | "replace" => {
                closed(op, &["op", "pointer", "value", "pii"])?;
                (span, render(p, op.get("value").ok_or_else(bad)?)?)
            }
            "redact" => {
                closed(op, &["op", "pointer", "marker", "pii"])?;
                object = match op.get("marker").or(marker).map(data).transpose()? {
                    Some("string") => false,
                    None => p == Profile::Json || crate::is_foundation(p) || crate::is_cert(p),
                    Some("withheld" | "object") if p != Profile::Toml => true,
                    _ => return Err(bad()),
                };
                (span, String::new())
            }
            "remove" => {
                closed(op, &["op", "pointer", "pii"])?;
                remove(s, p, parent, idx.ok_or_else(bad)?)?
            }
            _ => return Err(bad()),
        }
    };
    // An indicator-line comment belongs to the scalar header. Keep it
    // beside a replacement when the scalar changes to flow style.
    let mut after = after;
    if p == Profile::Yaml
        && matches!(name, "set" | "replace")
        && let Some(raw) = s.get(span.clone())
        && raw.starts_with(['|', '>'])
        && let Some((_, comment)) = raw.lines().next().and_then(|l| l.split_once('#'))
    {
        after.push_str(" #");
        after.push_str(comment);
    }
    Ok(Change {
        span,
        pointer: pointer.into(),
        op: if name == "set" { "replace" } else { name }.into(),
        after,
        private: false,
        marker: object,
    })
}

// Adjacent deletions at a flow tail would otherwise claim the same
// separator. Assign the separators from right to left in the deleted run.
pub(super) fn separators(s: &str, profile: Profile, edits: &mut [Change]) -> Result<()> {
    for i in (1..edits.len()).rev() {
        let (left, right) = edits.split_at_mut(i);
        let (Some(a), Some(b)) = (left.last_mut(), right.first_mut()) else {
            return Err(bad());
        };
        if a.op == "remove"
            && b.op == "remove"
            && a.span.end == b.span.start + 1
            && s.as_bytes().get(b.span.start) == Some(&b',')
        {
            a.span.end -= 1;
            let prior = s.get(..a.span.start).ok_or_else(bad)?.trim_end();
            if prior.ends_with(',') {
                a.span.start = prior.len() - 1;
            }
        }
        if a.op == "insert"
            && b.op == "insert"
            && a.span.start == b.span.start
            && !a.after.ends_with('\n')
            && !b.after.ends_with('\n')
            && !b.after.starts_with(',')
            && !a.after.ends_with(", ")
            && s.get(..a.span.start)
                .is_some_and(|x| x.ends_with(['[', '{']))
        {
            b.after.insert_str(0, ", ");
        }
        if matches!(profile, Profile::Json)
            || crate::is_foundation(profile)
            || crate::is_cert(profile)
        {
            // After dropping the last member, an append uses the remaining
            // object's comma only when a member survives.
            if a.op == "remove"
                && b.op == "insert"
                && a.span.end == b.span.start
                && b.after.starts_with(", ")
                && s.get(..a.span.start)
                    .is_some_and(|x| x.trim_end().ends_with(['[', '{']))
            {
                b.after.drain(..2);
            }
        }
    }
    Ok(())
}
