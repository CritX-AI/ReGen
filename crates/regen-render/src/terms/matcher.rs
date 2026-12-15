// SPDX-License-Identifier: Apache-2.0
//! Recognition of surface forms and explicit references in one run of prose.
//!
//! Forms live in one trie keyed by their case-insensitive key; an exact claim
//! keeps its written characters and is checked against the text. Scanning
//! goes left to right: at each position where a word may start, the longest
//! form that ends on a word boundary and that some applicable entry or
//! protected phrase claims wins; the scan resumes after it. A protected phrase,
//! or a winning form that holds one, consumes its span unmarked; two or more
//! entries claiming the winning span leave it unmarked and are reported as
//! ambiguous.
use super::{
    FormKind, Glossary, Page, Result, escape_attribute, escape_text, invalid, space, valid_id, word,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Debug, Default)]
pub(super) struct Trie {
    nodes: Vec<Node>,
}
#[derive(Debug, Default)]
struct Node {
    edges: Vec<(char, u32)>,
    claims: Vec<Claim>,
}
#[derive(Clone, Debug)]
pub(super) struct Claim {
    pub(super) owner: Owner,
    pub(super) kind: FormKind,
    /// The written form, for a claim that matches exactly as written.
    pub(super) exact: Option<Box<[char]>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    Entry(u32),
    Protected(u32),
}
impl Trie {
    pub(super) fn insert(&mut self, key: &[char], claim: Claim) {
        if self.nodes.is_empty() {
            self.nodes.push(Node::default());
        }
        let mut node = 0usize;
        for &character in key {
            node = match self.nodes[node]
                .edges
                .binary_search_by_key(&character, |(edge, _)| *edge)
            {
                Ok(at) => self.nodes[node].edges[at].1 as usize,
                Err(at) => {
                    let next = self.nodes.len();
                    self.nodes.push(Node::default());
                    self.nodes[node].edges.insert(at, (character, next as u32));
                    next
                }
            };
        }
        self.nodes[node].claims.push(claim);
    }
    fn child(&self, node: usize, character: char) -> Option<usize> {
        let edges = &self.nodes.get(node)?.edges;
        edges
            .binary_search_by_key(&character, |(edge, _)| *edge)
            .ok()
            .map(|at| edges[at].1 as usize)
    }
}

/// One recognition in a run of prose; ranges are UTF-8 byte offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found<'g> {
    /// A form of the one applicable entry that claims it.
    Term {
        range: Range<usize>,
        id: &'g str,
        form: FormKind,
    },
    /// A protected phrase: never marked, and nothing inside it either.
    Protected { range: Range<usize> },
    /// A form that two or more applicable entries claim: never marked.
    Ambiguous {
        range: Range<usize>,
        ids: Vec<&'g str>,
    },
    /// A form of the entry whose own text this is: not marked.
    Own { range: Range<usize>, id: &'g str },
}

pub(super) fn scan<'g>(
    glossary: &'g Glossary,
    applicable: &[bool],
    text: &str,
    own: Option<usize>,
) -> Vec<Found<'g>> {
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    let offset = |index: usize| characters.get(index).map_or(text.len(), |(at, _)| *at);
    let mut found = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index].1;
        if space(character) || (index > 0 && word(characters[index - 1].1) && word(character)) {
            index += 1;
            continue;
        }
        let Some((end, claims)) = longest(&glossary.trie, applicable, &characters, index) else {
            index += 1;
            continue;
        };
        let range = offset(index)..offset(end);
        // A protected phrase is never marked, nor a longer form that holds one.
        if claims
            .iter()
            .any(|claim| matches!(claim.owner, Owner::Protected(_)))
            || shelters(&glossary.trie, &characters, index, end)
        {
            found.push(Found::Protected { range });
        } else {
            let mut entries: Vec<(usize, FormKind)> = Vec::new();
            for claim in &claims {
                if let Owner::Entry(entry) = claim.owner
                    && !entries.iter().any(|(known, _)| *known == entry as usize)
                {
                    entries.push((entry as usize, claim.kind));
                }
            }
            entries.sort();
            let id = |entry: usize| glossary.entries[entry].id.as_str();
            found.push(match (entries.as_slice(), own) {
                (_, Some(own)) if entries.iter().any(|(entry, _)| *entry == own) => {
                    Found::Own { range, id: id(own) }
                }
                ([(entry, form)], _) => Found::Term {
                    range,
                    id: id(*entry),
                    form: *form,
                },
                _ => Found::Ambiguous {
                    range,
                    ids: entries.iter().map(|(entry, _)| id(*entry)).collect(),
                },
            });
        }
        index = end;
    }
    found
}

/// Whether a protected phrase lies inside the span `start..end` (character
/// indices), found as the scan would find it: at a place where a word may
/// start, ending on a word boundary at or before `end`.
fn shelters(trie: &Trie, characters: &[(usize, char)], start: usize, end: usize) -> bool {
    (start..end).any(|at| {
        let character = characters[at].1;
        !space(character)
            && !(at > 0 && word(characters[at - 1].1) && word(character))
            && protected_from(trie, characters, at, end)
    })
}

/// Whether a protected phrase starts at `start` and ends at or before `end`.
fn protected_from(trie: &Trie, characters: &[(usize, char)], start: usize, end: usize) -> bool {
    let mut node = 0usize;
    let mut index = start;
    while index < end {
        let character = characters[index].1;
        if space(character) {
            match trie.child(node, ' ') {
                Some(next) => node = next,
                None => return false,
            }
            while index < end && space(characters[index].1) {
                index += 1;
            }
            continue;
        }
        for folded in character.to_lowercase() {
            match trie.child(node, folded) {
                Some(next) => node = next,
                None => return false,
            }
        }
        index += 1;
        let boundary = index == characters.len()
            || !word(characters[index].1)
            || !word(characters[index - 1].1);
        if boundary
            && trie.nodes[node]
                .claims
                .iter()
                .any(|claim| matches!(claim.owner, Owner::Protected(_)))
        {
            return true;
        }
    }
    false
}

/// The longest claimed form starting at `start`: its end (a character index)
/// and the claims that accept it there.
fn longest<'t>(
    trie: &'t Trie,
    applicable: &[bool],
    characters: &[(usize, char)],
    start: usize,
) -> Option<(usize, Vec<&'t Claim>)> {
    let mut node = 0usize;
    let mut index = start;
    let mut best = None;
    while index < characters.len() {
        let character = characters[index].1;
        if space(character) {
            // A run of white space is one space of a form; no form ends in one.
            match trie.child(node, ' ') {
                Some(next) => node = next,
                None => return best,
            }
            while index < characters.len() && space(characters[index].1) {
                index += 1;
            }
            continue;
        }
        for folded in character.to_lowercase() {
            match trie.child(node, folded) {
                Some(next) => node = next,
                None => return best,
            }
        }
        index += 1;
        let claims = &trie.nodes[node].claims;
        let boundary = index == characters.len()
            || !word(characters[index].1)
            || !word(characters[index - 1].1);
        if claims.is_empty() || !boundary {
            continue;
        }
        let accepted: Vec<&Claim> = claims
            .iter()
            .filter(|claim| match claim.owner {
                Owner::Protected(_) => true,
                Owner::Entry(entry) => {
                    applicable[entry as usize]
                        && claim
                            .exact
                            .as_deref()
                            .is_none_or(|exact| written(characters, start, index, exact))
                }
            })
            .collect();
        if !accepted.is_empty() {
            best = Some((index, accepted));
        }
    }
    best
}

/// Whether the text between two character indices is `exact`, a run of
/// white space standing for one space.
fn written(characters: &[(usize, char)], start: usize, end: usize, exact: &[char]) -> bool {
    let mut expected = exact.iter();
    let mut index = start;
    while index < end {
        let character = characters[index].1;
        if space(character) {
            if expected.next() != Some(&' ') {
                return false;
            }
            while index < end && space(characters[index].1) {
                index += 1;
            }
            continue;
        }
        if expected.next() != Some(&character) {
            return false;
        }
        index += 1;
    }
    expected.next().is_none()
}

/// A run of prose split at its explicit references.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// `[[id|display]]`: an unambiguous use of the entry `id`, shown as `display`.
    Reference {
        id: &'a str,
        display: &'a str,
    },
}

/// The explicit reference at the start of `text`, if one starts there: `[[`
/// directly followed by an entry id and `|`. Then it must close with `]]`, and
/// its display text must hold a character other than white space and no `[`,
/// `]` or `|`; otherwise it refuses. `Some((id, display, length))`.
fn reference_at(text: &str) -> Result<Option<(&str, &str, usize)>> {
    let Some(after) = text.strip_prefix("[[") else {
        return Ok(None);
    };
    let id_end = after
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .unwrap_or(after.len());
    let id = &after[..id_end];
    if !valid_id(id) || !after[id_end..].starts_with('|') {
        return Ok(None);
    }
    let excerpt = || {
        let shown: String = text.chars().take(48).collect();
        if shown.len() < text.len() {
            format!("{shown}…")
        } else {
            shown
        }
    };
    let Some(length) = after[id_end + 1..].find("]]") else {
        return Err(invalid(format!(
            "the explicit reference \"{}\" is not closed with ]]",
            excerpt()
        )));
    };
    let display = &after[id_end + 1..id_end + 1 + length];
    if !display.chars().any(|c| !space(c)) || display.contains(['[', ']', '|']) {
        return Err(invalid(format!(
            "the explicit reference \"{}\" must be written [[id|text]], the text without brackets or bars",
            excerpt()
        )));
    }
    Ok(Some((id, display, 2 + id_end + 1 + length + 2)))
}

/// Split `text` at its explicit references `[[id|display]]`.
/// A reference starts where `[[` is
/// directly followed by an entry id and `|` ([`reference_at`] says what it must
/// then be); any other `[[` or `]]` is text. Ids are not resolved here.
pub fn references(text: &str) -> Result<Vec<Piece<'_>>> {
    let mut pieces = Vec::new();
    let (mut cursor, mut search) = (0, 0);
    while let Some(relative) = text[search..].find("[[") {
        let start = search + relative;
        match reference_at(&text[start..])? {
            Some((id, display, length)) => {
                if start > cursor {
                    pieces.push(Piece::Text(&text[cursor..start]));
                }
                pieces.push(Piece::Reference { id, display });
                cursor = start + length;
                search = cursor;
            }
            None => search = start + 1,
        }
    }
    if cursor < text.len() || pieces.is_empty() {
        pieces.push(Piece::Text(&text[cursor..]));
    }
    Ok(pieces)
}

/// One piece of a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inline<'a> {
    Text(&'a str),
    /// Between single backticks: shown as code, never annotated.
    Code(&'a str),
    Reference {
        id: &'a str,
        display: &'a str,
    },
}

/// A definition: one line of plain text with inline code spans between single
/// backticks (not empty) and explicit references `[[id|display]]`, read left to
/// right: whichever starts first is consumed whole, so a code span may hold `[[`
/// and a reference's display may hold code spans (balanced). An unclosed
/// backtick refuses; brackets that start no reference are text.
pub fn inlines(text: &str) -> Result<Vec<Inline<'_>>> {
    fn flush<'a>(pieces: &mut Vec<Inline<'a>>, piece: &'a str) {
        if !piece.is_empty() {
            pieces.push(Inline::Text(piece));
        }
    }
    let mut pieces = Vec::new();
    let (mut start, mut at) = (0, 0);
    while at < text.len() {
        let rest = &text[at..];
        if let Some(code) = rest.strip_prefix('`') {
            let Some(length) = code.find('`') else {
                return Err(invalid(
                    "a backtick opens a code span that no backtick closes",
                ));
            };
            if length == 0 {
                return Err(invalid("a code span is empty"));
            }
            flush(&mut pieces, &text[start..at]);
            pieces.push(Inline::Code(&code[..length]));
            at += length + 2;
            start = at;
        } else if let Some((id, display, length)) = reference_at(rest)? {
            if display.matches('`').count() % 2 == 1 {
                return Err(invalid(format!(
                    "the display text of [[{id}|{display}]] opens a code span that no backtick closes"
                )));
            }
            flush(&mut pieces, &text[start..at]);
            pieces.push(Inline::Reference { id, display });
            at += length;
            start = at;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    flush(&mut pieces, &text[start..]);
    Ok(pieces)
}

/// Text in which balanced backticks mark code: a reference's display text.
pub(super) fn code_text(html: &mut String, text: &str) {
    if text.matches('`').count() % 2 == 1 {
        escape_text(html, text);
        return;
    }
    for (index, part) in text.split('`').enumerate() {
        if index % 2 == 1 {
            html.push_str("<code>");
            escape_text(html, part);
            html.push_str("</code>");
        } else {
            escape_text(html, part);
        }
    }
}

/// The link of one explicit reference.
pub(super) fn reference(html: &mut String, links: &Links<'_>, id: &str, display: &str) {
    html.push_str("<a class=\"regen-term-ref\" data-term=\"");
    html.push_str(id);
    html.push_str("\" href=\"");
    escape_attribute(html, &links.entry(id));
    html.push_str("\">");
    escape_text(html, display);
    html.push_str("</a>");
}

/// Where explicit references and links of a page lead.
#[derive(Clone, Copy, Debug)]
pub struct Links<'a> {
    /// The glossary page relative to the current page, empty on the glossary
    /// page itself; an entry is `{glossary}#{id}`.
    pub glossary: &'a str,
}
impl Links<'_> {
    pub fn entry(&self, id: &str) -> String {
        format!("{}#{id}", self.glossary)
    }
}

/// What annotation did on one page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Recognised forms marked.
    pub terms: u64,
    /// Explicit references made links.
    pub references: u64,
    /// Protected phrases met.
    pub protected: u64,
    /// The entries marked or referenced.
    pub entries: BTreeSet<String>,
    /// Unmarked ambiguous forms: their text and claiming entries, and how often.
    pub ambiguous: BTreeMap<(String, Vec<String>), u64>,
}
impl Record {
    pub fn add(&mut self, other: &Self) {
        self.terms += other.terms;
        self.references += other.references;
        self.protected += other.protected;
        self.entries.extend(other.entries.iter().cloned());
        for (key, count) in &other.ambiguous {
            *self.ambiguous.entry(key.clone()).or_default() += count;
        }
    }
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::json!({"terms":self.terms,"references":self.references,"protected":self.protected,
            "entries":self.entries,
            "ambiguous":self.ambiguous.iter().map(|((text, ids), count)| serde_json::json!({"text":text,"entries":ids,"occurrences":count})).collect::<Vec<_>>()})
    }
}

pub(super) fn annotate(
    page: &Page<'_>,
    text: &str,
    links: &Links<'_>,
    record: &mut Record,
    own: Option<usize>,
) -> Result<Option<String>> {
    let glossary = page.glossary;
    let mut html = String::with_capacity(text.len() + 64);
    let mut changed = false;
    for piece in references(text)? {
        match piece {
            Piece::Reference { id, display } => {
                if glossary.entry(id).is_none() {
                    return Err(invalid(format!(
                        "the explicit reference [[{id}|{display}]] names no glossary entry"
                    )));
                }
                changed = true;
                record.references += 1;
                record.entries.insert(id.to_owned());
                reference(&mut html, links, id, display);
            }
            Piece::Text(segment) => {
                let mut plain = |html: &mut String, segment: &str| {
                    let mut at = 0;
                    for found in scan(glossary, &page.applicable, segment, own) {
                        match found {
                            Found::Term { range, id, .. } => {
                                changed = true;
                                record.terms += 1;
                                record.entries.insert(id.to_owned());
                                escape_text(html, &segment[at..range.start]);
                                html.push_str("<span class=\"regen-term\" data-term=\"");
                                html.push_str(id);
                                html.push_str("\">");
                                escape_text(html, &segment[range.clone()]);
                                html.push_str("</span>");
                                at = range.end;
                            }
                            Found::Ambiguous { range, ids } => {
                                let words = segment[range]
                                    .split(space)
                                    .filter(|part| !part.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                let ids = ids.into_iter().map(str::to_owned).collect();
                                *record.ambiguous.entry((words, ids)).or_default() += 1;
                            }
                            Found::Protected { .. } => record.protected += 1,
                            Found::Own { .. } => (),
                        }
                    }
                    escape_text(html, &segment[at..]);
                    Ok(())
                };
                if let Some(ids) = page.identifiers
                    && ids.prose(segment, &mut html, &mut plain)?
                {
                    changed = true;
                } else {
                    plain(&mut html, segment)?;
                }
            }
        }
    }
    Ok(changed.then_some(html))
}
