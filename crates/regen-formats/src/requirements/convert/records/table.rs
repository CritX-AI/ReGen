// SPDX-License-Identifier: Apache-2.0
//! A table group is one identified row followed by its empty-ID rows. It cannot cross a set boundary.
use super::{
    Builder, CONSUMED, Columns, EXCLUDED_MEMBER, IDENTIFIER, KEYED, MEMBER_UNMAPPED, Pending,
    STRING, VALUE_KIND, read_sets, spanned, view_json,
};
use crate::requirements::{
    loss::{By, Losses, MAPPING, token},
    mapping::{EmptyId, LinkMember, RECORDS_INVALID, Records, Role, Set, TABLE_FORMAT, Table},
    view::{Attribute, Item, Spanned, TextNode, Title, Value},
};
use crate::{
    Context,
    json::{Document, Kind, Node},
    source::check_cancel,
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

use crate::{Destination, Profile, source::sample};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
const JOIN: By = ("json/string", "contribution to joined text");
const TRIM: By = ("json/string", "declared edge trim");
const CONTROL: &str = "table-control";

struct Cell<'a> {
    set: &'a str,
    row: usize,
    display_row: usize,
    column: &'a str,
}
impl Cell<'_> {
    fn members<'n, 'a>(&self, record: &'n Node<'a>) -> Result<&'n [crate::json::Member<'a>]> {
        let Kind::Object(members) = &record.kind else {
            return Err(self.error(
                VALUE_KIND,
                record,
                "supply a row object with the declared columns",
            ));
        };
        if let Some((column, member)) = members.iter().enumerate().find(|(_, m)| m.key.is_empty()) {
            return Err(self.error(
                MEMBER_UNMAPPED,
                &member.value,
                &format!("empty header at column {}; supply a name", column + 1),
            ));
        }
        Ok(members)
    }
    fn pointer(&self) -> String {
        format!("{}/{}/{}", self.set, self.row, token(self.column))
    }
    fn error(&self, code: &'static str, node: &Node<'_>, why: &str) -> Error {
        let value = node
            .string()
            .ok()
            .map_or_else(String::new, |s| format!(" = {}", sample(s)));
        let address = if self.set.len().saturating_add(self.column.len()) <= 80 {
            format!("pointer {:?}", self.pointer())
        } else {
            format!("set {}, zero-based index {}", sample(self.set), self.row)
        };
        crate::source::unsupported(
            code,
            format!(
                "row {}, column {}{value} ({address}), bytes {}..{}: {why}",
                self.display_row,
                sample(self.column),
                node.span.start,
                node.span.end
            ),
            node.span.start,
        )
    }
    fn text<'n>(&self, node: &'n Node<'_>) -> Result<&'n str> {
        match &node.kind {
            Kind::String(text) => Ok(text),
            _ => Err(self.error(
                VALUE_KIND,
                node,
                "supply a string in this column, not null or another value",
            )),
        }
    }
    fn moved(&self, losses: &mut Losses, target: impl Into<Destination>, rule: By) {
        let at = self.pointer();
        losses.drop_by(at.clone(), MAPPING, CONSUMED);
        losses.moved.push((at, target.into(), rule));
    }
}

/// The first contribution is an equal move until a second cell joins it. The generated newline has no source cell.
#[derive(Default)]
struct Joined {
    value: Option<Spanned<String>>,
    first_move: Option<usize>,
    target: Option<Destination>,
}
impl Joined {
    fn push(
        &mut self,
        cell: &Cell<'_>,
        node: &Node<'_>,
        text: &str,
        losses: Option<&mut Losses>,
        target: impl FnOnce() -> String,
    ) {
        let joining = self.value.is_some();
        if let Some(value) = self.value.as_mut() {
            value.value.push('\n');
            value.value.push_str(text);
            value.span = None;
        } else {
            self.value = Some(spanned(text, node));
        }
        if let Some(losses) = losses {
            if let Some(first) = self.first_move.take().and_then(|i| losses.moved.get_mut(i)) {
                first.2 = JOIN;
            }
            if !joining {
                self.first_move = Some(losses.moved.len());
            }
            let target = self.target.get_or_insert_with(|| target().into());
            cell.moved(losses, target.clone(), if joining { JOIN } else { STRING });
        }
    }
}
struct Group {
    item: Item,
    text: Joined,
    note: String,
    attributes_target: Option<Destination>,
    link_id: Option<std::sync::Arc<String>>,
}
impl Group {
    fn new(id: Spanned<String>, kind: &str) -> Self {
        Self {
            item: Item {
                id,
                kind: Some(Spanned::derived(kind.to_owned())),
                title: None,
                text: None,
                attributes: Vec::new(),
                residue: Vec::new(),
            },
            text: Joined::default(),
            note: String::new(),
            attributes_target: None,
            link_id: None,
        }
    }
    fn finish(mut self, table: &Table) -> Item {
        if let Some(run) = self.text.value {
            let paragraph = !table.literal && crate::rst_markers::verbatim_paragraph(&run.value);
            self.item.text = Some(vec![TextNode::Element {
                tag: Spanned::derived(if paragraph { "p" } else { "pre" }.to_owned()),
                attributes: Vec::new(),
                span: run.span.clone(),
                children: vec![TextNode::Run(run)],
            }]);
        }
        if !self.note.is_empty() {
            self.item.attributes.push(Attribute {
                name: Spanned::derived("note".to_owned()),
                value: Value::String(Spanned::derived(self.note)),
            });
        }
        self.item
    }
}
fn links<'m>(
    builder: &mut Builder<'m>,
    cell: &Cell<'_>,
    node: &Node<'_>,
    link: &'m LinkMember,
    group: &mut Group,
    mut losses: Option<&mut Losses>,
) -> Result<()> {
    let (ends, array) = match &node.kind {
        Kind::Array(ends) => (ends.as_slice(), true),
        _ => (std::slice::from_ref(node), false),
    };
    if ends.is_empty() || node.string().ok() == Some("") {
        if let Some(losses) = losses {
            losses.drop_by(
                cell.pointer(),
                CONTROL,
                (
                    if array { "json/array" } else { "json/string" },
                    "empty link cell",
                ),
            );
        }
        return Ok(());
    }
    if let Some(losses) = &mut losses {
        losses.drop_by(
            cell.pointer(),
            MAPPING,
            if array { super::ENDPOINTS } else { CONSUMED },
        );
    }
    let location: Rc<str> =
        format!("row {}, column {}", cell.display_row, sample(cell.column)).into();
    let prefix = losses.as_ref().map(|_| {
        let mut path = Destination::from(format!("/links/{}", token(&link.kind)));
        if !link.incoming {
            path.item = Some(
                group
                    .link_id
                    .get_or_insert_with(|| token(&group.item.id.value).into())
                    .clone(),
            );
        }
        path
    });
    for (i, end) in ends.iter().enumerate() {
        let text = cell.text(end)?;
        if text.is_empty() {
            return Err(cell.error(
                IDENTIFIER,
                end,
                "remove the empty endpoint or supply its identifier",
            ));
        }
        if let (Some(losses), Some(prefix)) = (&mut losses, &prefix) {
            let at = cell.pointer();
            losses.moved.push((
                if array { format!("{at}/{i}") } else { at },
                prefix.child(token(text)),
                KEYED,
            ));
        }
        builder.pending.push(Pending {
            member: link,
            record: builder.view.items.len(),
            end: spanned(text, end),
            location: Some(location.clone()),
        });
    }
    Ok(())
}

impl Group {
    fn member<'m>(
        &mut self,
        builder: &mut Builder<'m>,
        cell: &Cell<'_>,
        node: &Node<'_>,
        role: &'m Role,
        table: &Table,
        losses: Option<&mut Losses>,
    ) -> Result<()> {
        let item = || format!("/items/{}", token(&self.item.id.value));
        match role {
            Role::Id => {
                if let Some(losses) = losses {
                    cell.moved(losses, item(), KEYED);
                }
            }
            Role::Title => {
                self.item.title = Some(Title::Plain(spanned(cell.text(node)?, node)));
                if let Some(losses) = losses {
                    cell.moved(losses, format!("{}/title", item()), STRING);
                }
            }
            Role::Text => self.text.push(cell, node, cell.text(node)?, losses, || {
                format!("{}/text/0/c/0", item())
            }),
            Role::Attribute(_) => {
                let (name, trim) = table.fields.get(cell.column).ok_or_else(|| {
                    cell.error(
                        RECORDS_INVALID,
                        node,
                        "declare the output field for this column",
                    )
                })?;
                let raw = cell.text(node)?;
                let value = if *trim { raw.trim() } else { raw };
                self.item.attributes.push(Attribute {
                    name: Spanned::derived(name.clone()),
                    value: Value::String(spanned(value, node)),
                });
                if let Some(losses) = losses {
                    let prefix = self
                        .attributes_target
                        .get_or_insert_with(|| format!("{}/attributes", item()).into());
                    cell.moved(
                        losses,
                        prefix.child(token(name)),
                        if value == raw { STRING } else { TRIM },
                    );
                }
            }
            Role::Link(link) => links(builder, cell, node, link, self, losses)?,
            Role::Excluded => {
                if let Some(losses) = losses {
                    losses.drop_by(cell.pointer(), MAPPING, EXCLUDED_MEMBER);
                }
            }
        }
        Ok(())
    }
    fn fold(
        &mut self,
        cell: &Cell<'_>,
        node: &Node<'_>,
        role: &Role,
        policy: EmptyId,
        collect_notes: bool,
        losses: Option<&mut Losses>,
    ) -> Result<()> {
        let is_annotation = policy == EmptyId::Note;
        match role {
            Role::Text => {
                let item = &self.item.id.value;
                let text = cell.text(node)?;
                if is_annotation && collect_notes {
                    use std::fmt::Write as _;
                    let offset = self.text.value.as_ref().map_or(0, |v| v.value.len() + 1);
                    if !self.note.is_empty() { self.note.push('\n'); }
                    let _ = write!(self.note, "[byte {offset}] {text}");
                }
                self.text.push(cell, node, text, losses, || format!("/items/{}/text/0/c/0", token(item)));
            }
            Role::Excluded => { if let Some(losses) = losses { losses.drop_by(cell.pointer(), MAPPING, EXCLUDED_MEMBER); } }
            _ if node.string().ok() == Some("") => {
                if let Some(losses) = losses {
                    let when = match (role, is_annotation) {
                        (Role::Id, true) => "empty identifier selects note",
                        (Role::Id, false) => "empty identifier continues item",
                        _ => "empty companion cell",
                    };
                    losses.drop_by(cell.pointer(), CONTROL, ("json/string", when));
                }
            }
            _ => return Err(cell.error(VALUE_KIND, node, "a continuation or note can only carry text; clear the conflicting cell, exclude its column, or supply an identifier")),
        }
        Ok(())
    }
}

fn empty_policy(
    id: &Cell<'_>,
    table: &Table,
    record: &Node<'_>,
    node: &Node<'_>,
    column: Option<&str>,
) -> Result<EmptyId> {
    let text = column.and_then(|c| record.get(c));
    let policy = if let Some(prefix) = &table.note_prefix
        && text
            .and_then(|n| n.string().ok())
            .is_some_and(|s| s.starts_with(prefix))
    {
        EmptyId::Note
    } else {
        table.otherwise
    };
    if policy == EmptyId::Refuse {
        return Err(id.error(IDENTIFIER, node, "empty identifier: supply an identifier, or declare empty_id.otherwise as continue or note instead of refuse"));
    }
    if let Some(column) = column
        && text.is_none()
    {
        return Err(Cell {
            set: id.set,
            row: id.row,
            display_row: id.display_row,
            column,
        }
        .error(VALUE_KIND, record, "supply the text column for this row"));
    }
    Ok(policy)
}

/// The measurement interface spells original source addresses as JSON pointers. A CSV or TSV
/// header, a nested set pointer or an array-valued cell name can occur in many of them.
pub(super) fn reserve_source_addresses(
    path: &str,
    rows: &[Node<'_>],
    columns: &Columns<'_>,
    used: &mut u64,
    ceiling: u64,
    cancel: &dyn Cancellation,
) -> Result<()> {
    for row in rows {
        check_cancel(cancel)?;
        let mut bytes = path.len();
        if let Kind::Object(members) = &row.kind {
            for member in members {
                let endpoints = match &member.value.kind {
                    Kind::Array(ends)
                        if matches!(columns.role(&member.key), Some(Role::Link(_))) =>
                    {
                        ends.len()
                    }
                    _ => 0,
                };
                // Escaping can double a column name. A carried cell also records its consumed key.
                let prefix = path
                    .len()
                    .saturating_add(member.key.len().saturating_mul(2));
                bytes = bytes.saturating_add(prefix.saturating_mul(endpoints.saturating_add(2)));
            }
        }
        let observed = used.saturating_add(bytes as u64);
        if observed > ceiling {
            return Err(crate::source::exceeded(
                "memory_bytes",
                "table memory_bytes: repeated source pointer text exceeds the memory limit; request the view without a cell ledger, or select a smaller table",
                observed,
                ceiling,
                regen_core::Quantity::Bytes,
            )
            .at(row.span.start));
        }
        *used = observed;
    }
    Ok(())
}

/// Only the virtual root of a JSON Lines file is a stream. Nested arrays are JSON arrays.
pub(super) fn container(profile: Profile, address: &str, rule: By) -> By {
    if profile == Profile::Jsonl && address.is_empty() {
        ("jsonl/ordered-record-stream", "source table")
    } else {
        rule
    }
}

pub(super) fn rows<'m>(
    builder: &mut Builder<'m>,
    columns: &Columns<'m>,
    table: &Table,
    slot: usize,
    source: (&str, &[Node<'_>], Profile),
    cancel: &dyn Cancellation,
    mut losses: Option<&mut Losses>,
) -> Result<()> {
    let (path, rows, profile) = source;
    let set = columns.set;
    if let Some(entries) = &mut losses {
        entries.drop_by(
            path,
            CONTROL,
            container(profile, path, ("json/array", "source table")),
        );
    }
    let text_column = set
        .members
        .iter()
        .find(|(_, role)| *role == Role::Text)
        .map(|(name, _)| name.as_str());
    let mut group: Option<Group> = None;
    for (row, record) in rows.iter().enumerate() {
        check_cancel(cancel)?;
        let id = Cell {
            set: path,
            row,
            display_row: row + 1 + usize::from(matches!(profile, Profile::Csv | Profile::Tsv)),
            column: columns.id,
        };
        let members = id.members(record)?;
        if let Some(entries) = &mut losses {
            entries.drop_by(
                format!("{path}/{row}"),
                CONTROL,
                ("json/object", "source row"),
            );
        }
        let node = record.get(id.column).ok_or_else(|| {
            id.error(
                IDENTIFIER,
                record,
                "missing identifier column; supply the exact header or correct id in the mapping",
            )
        })?;
        let key = id.text(node)?;
        let fold = if key.is_empty() {
            Some(empty_policy(&id, table, record, node, text_column)?)
        } else {
            let next = identified(builder, set, slot, &id, node, key)?;
            if let Some(previous) = group.take() {
                builder.view.items.push(previous.finish(table));
            }
            group = Some(next);
            None
        };
        let Some(current) = &mut group else {
            return Err(id.error(
                IDENTIFIER,
                node,
                "orphan empty identifier: place this row after its identified row in this set",
            ));
        };
        for member in members {
            let cell = Cell {
                set: path,
                row,
                display_row: id.display_row,
                column: &member.key,
            };
            let role = columns.role(cell.column).ok_or_else(|| {
                cell.error(
                    MEMBER_UNMAPPED,
                    &member.value,
                    "map this exact header to a field or link, or name it under exclude",
                )
            })?;
            if let Some(policy) = fold {
                current.fold(
                    &cell,
                    &member.value,
                    role,
                    policy,
                    table.collect_notes,
                    losses.as_deref_mut(),
                )?;
            } else {
                current.member(
                    builder,
                    &cell,
                    &member.value,
                    role,
                    table,
                    losses.as_deref_mut(),
                )?;
            }
        }
    }
    if let Some(last) = group {
        builder.view.items.push(last.finish(table));
    }
    Ok(())
}

pub(in crate::requirements::convert) fn to_table_view(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: Option<&mut Losses>,
) -> Result<Vec<u8>> {
    let located = |mut e: Error| {
        if profile != Profile::Json
            && let Some(prefix) = e.offset.and_then(|n| bytes.get(..usize::try_from(n).ok()?))
        {
            e.message = format!(
                "file line {}: {}",
                prefix.split(|&byte| byte == b'\n').count(),
                e.message
            );
        }
        e
    };
    #[cfg(feature = "csv")]
    let csv;
    let root = match profile {
        Profile::Json => Document::parse_with_cancel(bytes, limits, cancel)?.into_root(),
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => {
            csv =
                crate::csv::Document::parse_as(profile, bytes, limits, cancel).map_err(located)?;
            csv.table().map_err(located)?
        }
        #[cfg(feature = "jsonl")]
        // A requirements conversion retains every row; charge that storage
        // even when the plain JSON Lines reader checked a record at a time.
        Profile::Jsonl => crate::jsonl::Document::parse_with_cancel(bytes, limits, cancel)
            .map_err(located)?
            .try_into_table()
            .map_err(located)?,
        _ => {
            return Err(Error::invalid(
                RECORDS_INVALID,
                "this source has no table reader",
            ));
        }
    };
    let resource = context.mapping.ok_or_else(|| {
        let headers = root.array().ok().and_then(|rows| rows.first()).and_then(|r| r.object().ok()).unwrap_or_default();
        if let Some((column, header)) = headers.iter().enumerate().find(|(_, header)| header.key.is_empty()) {
            return located(Error::invalid(MEMBER_UNMAPPED, format!("row 1 has an empty header at column {}; name it before mapping the table", column + 1)).at(header.key_span.start));
        }
        let shown: Vec<_> = headers.iter().take(6).map(|m| {
            if m.key.char_indices().nth(40).is_some() { sample(&m.key) } else { m.key.to_string() }
        }).collect();
        let starter = serde_json::json!({"format":TABLE_FORMAT,"sets":[{"records":"","type":"req","id":"<choose identifier header>","exclude":shown}]});
        Error::invalid(RECORDS_INVALID, format!("supply --mapping FILE. Starter (first {} of {} headers of row 1; long names abbreviated): {starter}. Replace abbreviations and add omitted headers. Choose the identifier and move each header to its role or leave it excluded.", shown.len(), headers.len()))
    })?;
    let mapping = Records::read(resource, limits, true)?;
    let builder = read_sets(
        &root,
        profile,
        limits.memory_bytes,
        &mapping,
        cancel,
        losses,
    )
    .map_err(located)?;
    write_table(&builder, limits, cancel).map_err(located)
}

fn write_table(
    builder: &Builder<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if builder.pending.is_empty() {
        return view_json::write(&builder.view, "records", limits, cancel);
    }
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    let mut kinds = BTreeMap::new();
    let mut positions: BTreeMap<_, _> = builder
        .view
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| (item.id.value.as_str(), i))
        .collect();
    for pending in &builder.pending {
        check_cancel(cancel)?;
        let record = builder
            .view
            .items
            .get(pending.record)
            .ok_or_else(|| Error::invalid(RECORDS_INVALID, "link row has no item"))?
            .id
            .value
            .as_str();
        let end = pending.end.value.as_str();
        let at = pending.end.span.as_ref().map_or(0, |s| s.start);
        let location = pending.location.as_deref().unwrap_or("link column");
        let next = positions.len();
        let end_index = *positions.entry(end).or_insert(next);
        if matches!(
            pending.member.endpoints,
            crate::requirements::mapping::Endpoints::Existing
        ) && end_index >= builder.view.items.len()
        {
            return Err(crate::source::unsupported(
                IDENTIFIER,
                format!(
                    "{location}: endpoint {} does not exist; supply its identified row or correct the link column",
                    sample(end)
                ),
                at,
            ));
        }
        let (source, target) = if pending.member.incoming {
            (end, record)
        } else {
            (record, end)
        };
        let kind = pending.member.kind.as_str();
        let (from, to) = if pending.member.incoming {
            (end_index, pending.record)
        } else {
            (pending.record, end_index)
        };
        if !seen.insert((kind, from, to)) {
            return Err(crate::source::unsupported(
                IDENTIFIER,
                format!(
                    "{location}: repeated endpoint {}; remove the duplicate link",
                    sample(end)
                ),
                at,
            ));
        }
        let next = kinds.len();
        let order = *kinds.entry(kind).or_insert(next);
        let source_order = if from < builder.view.items.len() {
            from
        } else {
            usize::MAX
        };
        links.push(((order, source_order), (kind, source, target, None)));
    }
    links.sort_by_key(|(key, _)| *key);
    view_json::write_links(
        &builder.view,
        "records",
        limits,
        cancel,
        links.into_iter().map(|(_, link)| link),
    )
}

fn identified(
    builder: &mut Builder<'_>,
    set: &Set,
    slot: usize,
    id: &Cell<'_>,
    node: &Node<'_>,
    key: &str,
) -> Result<Group> {
    if builder.known.insert(key.to_owned(), None).is_some() {
        return Err(id.error(
            IDENTIFIER,
            node,
            "duplicate identifier; supply a unique identifier",
        ));
    }
    let identifier = spanned(key, node);
    if let Some(place) = &set.document {
        builder
            .place(place, slot, &identifier)
            .map_err(|mut error| {
                error.message = format!(
                    "row {}, column {}: {}",
                    id.display_row,
                    sample(id.column),
                    error.message
                );
                error.at(node.span.start)
            })?;
    }
    Ok(Group::new(identifier, &set.kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(feature = "jsonl")]
    #[test]
    fn plain_requirements_maps_json_lines_and_refuses_oversized_tables() -> Result<()> {
        let mode = "jsonl-table-to-requirements";
        assert!(crate::StreamingConversion::select(mode, Profile::Jsonl, Profile::Json).is_none());
        let context = Context {
            mapping: Some(
                br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key"}]}"#,
            ),
            ..Context::default()
        };
        let convert = |bytes: &[u8], limits: &Limits| {
            crate::convert_plain(
                mode,
                Profile::Jsonl,
                Profile::Json,
                bytes,
                &context,
                limits,
                &regen_core::NeverCancel,
                true,
            )
        };
        let row = b"{\"Key\":\"R\"}\n";
        let limits = Limits::bounded();
        let output = convert(row, &limits)?;
        let view = Document::parse(&output, &limits)?;
        assert_eq!(
            view.root()
                .field("items")?
                .field("R")?
                .field("type")?
                .string()?,
            "req"
        );

        let limits = Limits {
            memory_bytes: 16 << 10,
            ..limits
        };
        let Err(error) = convert(&row.repeat(512), &limits) else {
            return Err(Error::missing("a JSON Lines table budget refusal"));
        };
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::LimitExceeded
        );
        let refusal = crate::source::Refusal::of(&error)
            .ok_or_else(|| Error::missing("table memory limit"))?;
        assert_eq!(refusal.what, error.message);
        assert_eq!(refusal.limit, "memory_bytes");
        assert_eq!(refusal.allowed, limits.memory_bytes);
        assert!(refusal.observed > refusal.allowed);
        Ok(())
    }

    #[test]
    fn many_endpoints_share_one_source() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let id = "A".repeat(1 << 20);
        let ends: Vec<_> = (0..4096).map(|i| format!("END{i}")).collect();
        let role = json!({"type":"test","direction":"outgoing"});
        let mut row =
            serde_json::Map::from_iter([("Key".into(), json!(id)), ("To".into(), json!(ends))]);
        let mut columns = serde_json::Map::from_iter([("To".into(), role.clone())]);
        for i in 0..512 {
            let column = format!("More{i}");
            columns.insert(column.clone(), role.clone());
            row.insert(column, format!("EXTRA{i}").into());
        }
        let mapping = json!({"format":TABLE_FORMAT,"sets":[{"records":"","type":"req","id":"Key","links":columns}]}).to_string();
        let (bytes, ledger) = crate::requirements::convert::run_recorded(
            "json-table-to-requirements",
            Profile::Json,
            Profile::Json,
            json!([row]).to_string().as_bytes(),
            &Context {
                mapping: Some(mapping.as_bytes()),
                ..Context::default()
            },
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )?;
        assert_eq!(ledger.moved.len(), 4097 + 512);
        let mut endpoints = ledger.moved.iter().filter(|(cell, ..)| cell != "/0/Key");
        let first = endpoints
            .next()
            .and_then(|(_, to, _)| to.item.as_ref())
            .ok_or("shared item")?;
        assert!(endpoints.all(|(_, to, _)| {
            to.item
                .as_ref()
                .is_some_and(|item| std::sync::Arc::ptr_eq(first, item))
        }));
        let view: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            view.pointer("/links/test")
                .and_then(|v| v.get(&id))
                .and_then(serde_json::Value::as_object)
                .ok_or("endpoints")?
                .len(),
            4096 + 512
        );
        Ok(())
    }
}
