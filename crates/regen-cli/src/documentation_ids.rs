// SPDX-License-Identifier: Apache-2.0
//! Index only declared definition includes. Consume the same Markdown once at
//! the declared page, so forward links cannot outlive or switch their targets.
use super::{
    Adapter, Error, Event, Include, InputRoot, Limits, Options, Page, Result, Tag, TagEnd, Value,
    markdown_events, options, relative, route, table_markdown,
};
use regen_render::terms::Identifiers;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definitions {
    page: String,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    FirstCell,
    ListItem,
    CellCodes,
}

// Parsed event ordinal -> length of the defining token. No edits to Markdown
// bytes, synthetic headings or fabricated source coordinates.
pub(super) type Marks = BTreeMap<usize, usize>;

pub(super) struct Fragment {
    pub markdown: String,
    pub record: Value,
    pub marks: Marks,
}
pub(super) type Pending = BTreeMap<String, Fragment>;

#[derive(Default)]
pub(super) struct Index {
    targets: BTreeMap<String, usize>,
    routes: Vec<String>,
}

fn invalid(name: &str, message: impl std::fmt::Display) -> Error {
    Error::invalid(
        "docs_identifier",
        format!("regen-include {name}: {message}"),
    )
}

// Delimiters such as underscores can split a single inline word into several
// text events. Keep the original event ceiling and use the same ordinals in
// the indexing and rendering passes over a definition fragment.
pub(super) fn events(
    source: &str,
    limit: u64,
    parser_options: Options,
    definitions: bool,
) -> impl Iterator<Item = Result<(Event<'_>, std::ops::Range<usize>)>> {
    let mut input = markdown_events(source, limit, parser_options).peekable();
    std::iter::from_fn(move || {
        let first = input.next()?;
        if !definitions || !matches!(input.peek(), Some(Ok((Event::Text(_), _)))) {
            return Some(first);
        }
        let Ok((Event::Text(text), mut span)) = first else {
            return Some(first);
        };
        let mut joined = text.into_string();
        while let Some(Ok((Event::Text(next), part))) =
            input.next_if(|item| matches!(item, Ok((Event::Text(_), _))))
        {
            joined.push_str(&next);
            span.end = part.end;
        }
        Some(Ok((Event::Text(joined.into()), span)))
    })
}

impl Index {
    pub(super) fn prepare(
        includes: &BTreeMap<String, Include>,
        pages: &[Page],
        root: &InputRoot<'_>,
        limits: &Limits,
    ) -> Result<(Self, Pending)> {
        let mut index = Self::default();
        let mut pending = Pending::new();
        let mut remaining = regen_core::capacity::product_bytes(limits);
        for (name, include) in includes {
            let Some(def) = &include.defines else {
                continue;
            };
            let page = pages.iter().find(|p| p.id == def.page).ok_or_else(|| {
                invalid(
                    name,
                    format!(
                        "select definition page {} or correct defines.page",
                        def.page
                    ),
                )
            })?;
            let (markdown, record) = Adapter::include_source(root, limits, name, include)?;
            remaining = remaining
                .checked_sub(markdown.len() as u64)
                .ok_or_else(|| {
                    Error::limit("documentation identifier includes exceed the memory budget")
                })?;
            let marks = index.collect(name, def.kind, &markdown, limits)?;
            index.routes.push(route(page));
            pending.insert(
                name.clone(),
                Fragment {
                    markdown,
                    record,
                    marks,
                },
            );
        }
        Ok((index, pending))
    }

    pub(super) fn links(&self, page: &Page, budget: u64) -> Result<Option<Identifiers<'_>>> {
        if self.targets.is_empty() {
            return Ok(None);
        }
        let from = route(page);
        let paths = self
            .routes
            .iter()
            .map(|to| {
                if to == &from {
                    String::new()
                } else {
                    relative(&from, to)
                }
            })
            .collect();
        Identifiers::new(&self.targets, paths, budget).map(Some)
    }

    fn collect(&mut self, name: &str, kind: Kind, source: &str, limits: &Limits) -> Result<Marks> {
        let (markdown, _) = table_markdown(source, limits.units, options())?;
        let mut marks = Marks::new();
        let mut first = false;
        let mut leading = false;
        let mut links = 0usize;
        let mut input = events(&markdown, limits.units, options(), true)
            .enumerate()
            .peekable();
        while let Some((n, item)) = input.next() {
            let (event, span) = item?;
            match &event {
                Event::Start(Tag::Link { .. } | Tag::Image { .. }) => links += 1,
                Event::End(TagEnd::Link | TagEnd::Image) => links = links.saturating_sub(1),
                _ => {}
            }
            match event {
                Event::Start(Tag::TableRow) if kind != Kind::ListItem => first = true,
                Event::Start(Tag::TableCell) if first => leading = kind == Kind::FirstCell,
                Event::Start(Tag::Item) if kind == Kind::ListItem => leading = true,
                Event::Start(Tag::Paragraph | Tag::Strong | Tag::Emphasis) if leading => (),
                Event::Code(text) if leading || (first && links == 0) => {
                    self.insert(name, &text, limits)?;
                    marks.insert(n, text.len());
                    leading = false;
                    if kind == Kind::FirstCell {
                        first = false;
                    }
                }
                Event::Text(text) if leading => {
                    let token = text.split(char::is_whitespace).next().unwrap_or_default();
                    let id = token.strip_suffix('.').unwrap_or(token);
                    if token.len() == text.len()
                        && let Some((_, Ok((next, _)))) = input.peek()
                        && !matches!(next, Event::End(_) | Event::SoftBreak | Event::HardBreak)
                    {
                        return Err(invalid(
                            name,
                            "separate a leading identifier from its description",
                        ));
                    }
                    self.insert(name, id, limits)?;
                    marks.insert(n, id.len());
                    leading = false;
                    first = false;
                }
                _ if leading => {
                    return Err(invalid(
                        name,
                        format!(
                            "expected a leading identifier near Markdown byte {}",
                            span.start
                        ),
                    ));
                }
                Event::End(TagEnd::TableCell) => first = false,
                _ => (),
            }
        }
        if marks.is_empty() {
            return Err(invalid(
                name,
                "no identifiers; check defines.kind and the rendered Markdown",
            ));
        }
        Ok(marks)
    }

    fn insert(&mut self, name: &str, id: &str, limits: &Limits) -> Result<()> {
        if !Identifiers::valid(id) {
            return Err(invalid(
                name,
                format!(
                    "invalid identifier {:?}; use up to 128 ASCII letters, digits, hyphens or underscores, starting with a letter and including a digit or hyphen",
                    id.chars().take(128).collect::<String>()
                ),
            ));
        }
        if self.targets.len() >= 16_384 {
            return Err(invalid(
                name,
                "identifier count exceeds 16,384; split the guide",
            ));
        }
        if self.targets.len() as u64 >= limits.units {
            return Err(Error::limit(
                "documentation identifier count exceeds the unit budget",
            ));
        }
        if self
            .targets
            .insert(id.to_owned(), self.routes.len())
            .is_some()
        {
            return Err(invalid(
                name,
                format!("duplicate definition of {id}; keep one authoritative entry"),
            ));
        }
        Ok(())
    }
}

pub(super) fn take(
    name: &str,
    def: &Definitions,
    page: &Page,
    pending: &mut Pending,
) -> Result<Fragment> {
    if page.id != def.page {
        return Err(invalid(
            name,
            format!("place the definition include only on {}", def.page),
        ));
    }
    pending
        .remove(name)
        .ok_or_else(|| invalid(name, "embed the definition include only once"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_target_count_and_unit_limits() -> Result<()> {
        let mut ids = Index::default();
        let limits = Limits {
            units: 16_385,
            ..Limits::bounded()
        };
        for n in 0..16_384 {
            ids.insert("ids", &format!("R{n}"), &limits)?;
        }
        assert!(
            matches!(ids.insert("ids","R16384",&limits), Err(e) if e.message.contains("16,384"))
        );
        let mut small = Index::default();
        let one = Limits { units: 1, ..limits };
        small.insert("ids", "R1", &one)?;
        assert!(matches!(small.insert("ids","R2",&one), Err(e) if e.code=="limit_exceeded"));
        Ok(())
    }

    #[test]
    fn empty_wrong_page_and_linked_code_are_not_definitions() -> Result<()> {
        let mut ids = Index::default();
        let limits = Limits::bounded();
        assert!(ids.collect("empty", Kind::FirstCell, "", &limits).is_err());
        let marks = ids.collect(
            "groups",
            Kind::CellCodes,
            "Group | Contents\n--- | ---\n`A1` [`B2`](other.md) | `C3`\n",
            &limits,
        )?;
        assert_eq!(marks.len(), 1);
        assert!(ids.targets.contains_key("A1"));
        let page = Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "b.md".into(),
            title: "B".into(),
            slug: "b".into(),
            id: "page-b".into(),
        };
        let def = Definitions {
            page: "page-a".into(),
            kind: Kind::CellCodes,
        };
        assert!(
            matches!(take("groups",&def,&page,&mut Pending::new()),Err(e) if e.message.contains("only on page-a"))
        );
        Ok(())
    }
}
