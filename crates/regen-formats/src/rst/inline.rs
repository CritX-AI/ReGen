// SPDX-License-Identifier: Apache-2.0
//! Inline markup under the recognition rules of the reStructuredText Markup Specification (Docutils 0.23,
//! `docs/ref/rst/restructuredtext.rst`, "Inline markup recognition rules", rules 1 to 7 with
//! `character_level_inline_markup` off, and "Escaping Mechanism"), in the order Docutils tries the
//! constructs (`parsers/rst/states.py`, `Inliner.init_customizations`): at the leftmost position a
//! start-string (`**`, `*`, ` `` `, `` _` ``, `|`), then a whole construct (a simple reference `name_`, a
//! footnote or citation reference `[label]_`), then interpreted text or a phrase reference with an optional
//! role before it.
//!
//! Rules 5 to 7 classify the character beside a start-string or an end-string by Unicode category. ReGen
//! carries no Unicode tables: where that neighbour is a non-ASCII character other than white space, and the
//! rest of the construct is in place, the text is refused (`rst_inline_ambiguous`), and so is a reference
//! name, role name or label that would hold a non-ASCII character. A start-string without its end-string,
//! which Docutils reports and renders as text, is refused (`rst_syntax_unsupported`). Standalone hyperlinks
//! stay text.
//!
//! Text runs are decoded: a backslash escape gives its character, escaped white space gives nothing, and a
//! line break inside a block is one space (the profile's white-space rule, design 3.4). Inline literals and
//! role contents are carried as written.
use super::lines::push;
use super::lines::{space, unsupported};
use crate::{
    requirements::view::{Footprint, Spanned, TextNode},
    source::Budget,
};
use regen_core::{Error, Result};
use std::ops::Range;

#[derive(Clone, Copy)]
struct Token {
    ch: char,
    /// Written after a backslash.
    escaped: bool,
    /// Bytes of the block's text, the backslash included.
    low: usize,
    high: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    Yes,
    No,
    Unknown,
}
enum Step {
    Node(TextNode, usize),
    /// The tokens up to this one are text after all (rule 5).
    Text(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    /// `(?<![\s\x00])`: emphasis, strong, target, substitution.
    Plain,
    /// `(?<!(?<!\x00)[\s\x00])`: interpreted text and phrase references.
    Interpreted,
    /// `(?<!\s)`: inline literal, whose end-string a backslash may precede (rule 4).
    Literal,
}
struct Parser<'a> {
    tokens: Vec<Token>,
    offsets: &'a [usize],
}
pub(crate) fn element(
    tag: &str,
    attributes: Vec<(&str, String)>,
    children: Vec<TextNode>,
    span: Range<usize>,
) -> TextNode {
    TextNode::Element {
        tag: Spanned::derived(tag.to_owned()),
        attributes: attributes
            .into_iter()
            .map(|(name, value)| (Spanned::derived(name.to_owned()), Spanned::derived(value)))
            .collect(),
        children,
        span: Some(span),
    }
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || !c.is_ascii() && !space(c)
}
/// Read the inline markup of one text block. `offsets[i]` is the byte of the artifact behind byte `i` of `text`.
pub(crate) fn parse(
    text: &str,
    offsets: &[usize],
    budget: &mut Budget<'_>,
) -> Result<Vec<TextNode>> {
    let tokens_bytes = text.len().saturating_mul(size_of::<Token>());
    budget.charge_named(tokens_bytes, "reStructuredText text block")?;
    let mut tokens = Vec::with_capacity(text.len());
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == '\\' {
            // Docutils marks the escape and drops a backslash that ends the text; the profile does not guess what was meant.
            let Some((next, escaped)) = chars.next() else {
                return Err(unsupported("a backslash ends a text block", offsets[at]));
            };
            tokens.push(Token {
                ch: escaped,
                escaped: true,
                low: at,
                high: next + escaped.len_utf8(),
            });
        } else {
            tokens.push(Token {
                ch: c,
                escaped: false,
                low: at,
                high: at + c.len_utf8(),
            });
        }
    }
    let result = Parser { tokens, offsets }.run(budget);
    budget.release(tokens_bytes);
    result
}
impl Parser<'_> {
    fn is(&self, at: usize, c: char) -> bool {
        self.tokens
            .get(at)
            .is_some_and(|token| !token.escaped && token.ch == c)
    }
    fn white(&self, at: usize) -> bool {
        self.tokens.get(at).is_some_and(|token| space(token.ch))
    }
    fn source(&self, at: usize) -> usize {
        self.tokens.get(at).map_or_else(
            || self.offsets[self.offsets.len() - 1],
            |token| self.offsets[token.low],
        )
    }
    fn span(&self, from: usize, to: usize) -> Range<usize> {
        self.source(from)..self.offsets[self.tokens[to - 1].high - 1] + 1
    }
    fn ambiguous(&self, at: usize) -> Error {
        Error::invalid("rst_inline_ambiguous", "inline markup stands beside a non-ASCII character whose Unicode category decides whether it is markup; separate it with white space or escape it").at(self.source(at))
    }
    fn unterminated(&self, at: usize, what: &str) -> Error {
        unsupported(
            format!("{what} start-string without end-string"),
            self.source(at),
        )
    }
    /// Rule 6: what may stand before a start-string.
    fn prefix(&self, at: usize) -> Tri {
        let Some(before) = at.checked_sub(1).map(|at| self.tokens[at].ch) else {
            return Tri::Yes;
        };
        if space(before) || "'\"([{<-/:".contains(before) {
            Tri::Yes
        } else if before.is_ascii() {
            Tri::No
        } else {
            Tri::Unknown
        }
    }
    /// Rule 7: what may stand after an end-string. An escape counts (Docutils' `\x00`).
    fn suffix(&self, at: usize) -> Tri {
        let Some(after) = self.tokens.get(at) else {
            return Tri::Yes;
        };
        if after.escaped || space(after.ch) || "'\")]}>-/:.,;!?".contains(after.ch) {
            Tri::Yes
        } else if after.ch.is_ascii() {
            Tri::No
        } else {
            Tri::Unknown
        }
    }
    /// Rule 5: a start-string between a matching pair of ASCII quotes or brackets is text.
    fn quoted(&self, start: usize, after: usize) -> bool {
        let (Some(before), Some(next)) = (
            start.checked_sub(1).map(|at| self.tokens[at].ch),
            self.tokens.get(after).filter(|token| !token.escaped),
        ) else {
            return false;
        };
        matches!(
            (before, next.ch),
            ('"', '"') | ('\'', '\'') | ('(', ')') | ('<', '>') | ('[', ']') | ('{', '}')
        )
    }
    fn extent(&self, from: usize, to: usize) -> usize {
        self.tokens
            .get(from..to)
            .and_then(|tokens| Some(tokens.last()?.high - tokens.first()?.low))
            .unwrap_or(0)
    }

    // One recognized inline construct owns one child and up to two attributes.
    // Include both attribute representations during element(), the possible second
    // spelling of an embedded target, and growth of the decoder's strings.
    fn admit_node(
        &self,
        from: usize,
        to: usize,
        attrs: usize,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        let slots = 4 * size_of::<TextNode>()
            + attrs
                * 4
                * (size_of::<(&str, String)>()
                    + size_of::<(Spanned<String>, Spanned<String>)>()
                    + 32);
        budget.charge_named(
            slots + 64 + self.extent(from, to).saturating_mul(6),
            "reStructuredText inline storage",
        )
    }

    fn pending(
        &self,
        from: usize,
        to: usize,
        nodes: &mut Vec<TextNode>,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        let bytes = self.extent(from, to).saturating_mul(3).max(8);
        budget.charge_named(bytes, "reStructuredText inline storage")?;
        let run = self.run_node(from, to);
        if let Some(run) = run {
            budget.release(bytes - run.footprint());
            push(budget, nodes, run, "reStructuredText inline storage")?;
        } else {
            budget.release(bytes);
        }
        Ok(())
    }
    fn decoded(&self, from: usize, to: usize) -> String {
        self.tokens[from..to]
            .iter()
            .filter(|token| !(token.escaped && space(token.ch)))
            .map(|token| if token.ch == '\n' { ' ' } else { token.ch })
            .collect()
    }
    fn written(&self, from: usize, to: usize) -> String {
        let mut text = String::new();
        for token in &self.tokens[from..to] {
            if token.escaped {
                text.push('\\');
            }
            text.push(if token.ch == '\n' { ' ' } else { token.ch });
        }
        text
    }
    fn run_node(&self, from: usize, to: usize) -> Option<TextNode> {
        let text = self.decoded(from, to);
        (!text.is_empty()).then(|| TextNode::Run(Spanned::new(text, self.span(from, to))))
    }
    /// Whether an end-string may start at `at` (rules 2 and 4).
    fn before(&self, at: usize, rule: Before) -> bool {
        let (token, previous) = (self.tokens[at], self.tokens[at - 1]);
        match rule {
            Before::Plain => !token.escaped && !space(previous.ch),
            Before::Interpreted => !token.escaped && (!space(previous.ch) || previous.escaped),
            Before::Literal => token.escaped || !space(previous.ch),
        }
    }
    /// The first end-string after `from` with at least one character between (rule 3).
    fn end(&self, from: usize, delimiter: &[char], rule: Before) -> Result<Option<usize>> {
        for at in from..self.tokens.len() {
            // Rule 3 wants a character between; for a literal the backslash before its end-string is one (``` ``\`` ```).
            if at == from && !(rule == Before::Literal && self.tokens[at].escaped) {
                continue;
            }
            if self.tokens[at].ch != delimiter[0]
                || !self.before(at, rule)
                || (1..delimiter.len()).any(|k| !self.is(at + k, delimiter[k]))
            {
                continue;
            }
            match self.suffix(at + delimiter.len()) {
                Tri::Yes => return Ok(Some(at)),
                Tri::Unknown => return Err(self.ambiguous(at)),
                Tri::No => {}
            }
        }
        Ok(None)
    }
    fn run(self, budget: &mut Budget<'_>) -> Result<Vec<TextNode>> {
        let (mut nodes, mut pending, mut at) = (Vec::new(), None::<(usize, usize)>, 0);
        while at < self.tokens.len() {
            let held = budget.charged();
            let step = if self.tokens[at].escaped {
                None
            } else {
                self.construct(at, budget)?
            };
            match step {
                Some(Step::Node(node, next)) => {
                    let admitted = usize::try_from(budget.charged() - held).unwrap_or(usize::MAX);
                    budget.release(admitted - node.footprint());
                    if let Some((from, to)) = pending.take() {
                        self.pending(from, to, &mut nodes, budget)?;
                    }
                    push(budget, &mut nodes, node, "reStructuredText inline storage")?;
                    at = next;
                }
                Some(Step::Text(next)) => {
                    pending = Some((pending.map_or(at, |run| run.0), next));
                    at = next;
                }
                None => {
                    pending = Some((pending.map_or(at, |run| run.0), at + 1));
                    at += 1;
                }
            }
        }
        if let Some((from, to)) = pending {
            self.pending(from, to, &mut nodes, budget)?;
        }
        Ok(nodes)
    }
    fn construct(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let prefix = self.prefix(at);
        if prefix == Tri::No {
            return Ok(None);
        }
        let found = match self.tokens[at].ch {
            '*' if self.is(at + 1, '*') => {
                self.delimited(at, 2, &['*', '*'], "strong", "inline strong", budget)?
            }
            '*' => self.delimited(at, 1, &['*'], "em", "inline emphasis", budget)?,
            '`' if self.is(at + 1, '`') => self.literal(at, budget)?,
            '`' => self.interpreted(at, at, None, budget)?,
            '_' if self.is(at + 1, '`') => {
                self.delimited(at, 2, &['`'], "target", "inline target", budget)?
            }
            '|' if !self.is(at + 1, '|') => self.substitution(at, budget)?,
            '[' => self.footnote(at, budget)?,
            ':' => self.role(at, budget)?,
            c if word(c) => self.reference(at, budget)?,
            _ => None,
        };
        if found.is_some() && prefix == Tri::Unknown {
            return Err(self.ambiguous(at));
        }
        Ok(found)
    }
    /// Emphasis, strong and inline target: a start-string, decoded text, an end-string.
    fn delimited(
        &self,
        at: usize,
        width: usize,
        end: &[char],
        tag: &str,
        what: &str,
        budget: &mut Budget<'_>,
    ) -> Result<Option<Step>> {
        let after = at + width;
        // Rule 1.
        if self.white(after) {
            return Ok(None);
        }
        if self.quoted(at, after) {
            return Ok(Some(Step::Text(after)));
        }
        let Some(close) = self.end(after, end, Before::Plain)? else {
            return Err(self.unterminated(at, what));
        };
        let next = close + end.len();
        self.admit_node(at, next, 0, budget)?;
        let children: Vec<TextNode> = self.run_node(after, close).into_iter().collect();
        if children.is_empty() {
            return Err(unsupported(format!("{what} without text"), self.source(at)));
        }
        Ok(Some(Step::Node(
            element(tag, Vec::new(), children, self.span(at, next)),
            next,
        )))
    }
    fn literal(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let after = at + 2;
        if self.white(after) {
            return Ok(None);
        }
        if self.quoted(at, after) {
            return Ok(Some(Step::Text(after)));
        }
        let Some(close) = self.end(after, &['`', '`'], Before::Literal)? else {
            return Err(self.unterminated(at, "inline literal"));
        };
        // Backslashes are text inside a literal, the one before the end-string included.
        self.admit_node(at, close + 2, 0, budget)?;
        let mut text = self.written(after, close);
        if self.tokens[close].escaped {
            text.push('\\');
        }
        let run = TextNode::Run(Spanned::new(text, self.span(after, close + 1)));
        Ok(Some(Step::Node(
            element("code", Vec::new(), vec![run], self.span(at, close + 2)),
            close + 2,
        )))
    }
    fn substitution(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let after = at + 1;
        if self.white(after) {
            return Ok(None);
        }
        if self.quoted(at, after) {
            return Ok(Some(Step::Text(after)));
        }
        for close in after + 1..self.tokens.len() {
            if !self.is(close, '|') || !self.before(close, Before::Plain) {
                continue;
            }
            // `\|_{0,2}`: the longest reference suffix that the text after it allows.
            let underscores = (1..=2).take_while(|k| self.is(close + k, '_')).count();
            for kept in (0..=underscores).rev() {
                match self.suffix(close + 1 + kept) {
                    Tri::No => continue,
                    Tri::Unknown => return Err(self.ambiguous(close)),
                    Tri::Yes => {
                        self.admit_node(at, close + 1 + kept, usize::from(kept != 0), budget)?;
                        let children: Vec<TextNode> =
                            self.run_node(after, close).into_iter().collect();
                        let attributes = match kept {
                            0 => Vec::new(),
                            1 => vec![("ref", "named".to_owned())],
                            _ => vec![("ref", "anonymous".to_owned())],
                        };
                        return Ok(Some(Step::Node(
                            element(
                                "substitution-ref",
                                attributes,
                                children,
                                self.span(at, close + 1 + kept),
                            ),
                            close + 1 + kept,
                        )));
                    }
                }
            }
        }
        Err(self.unterminated(at, "substitution reference"))
    }
    /// Candidate end offsets in a simple name. A `_` or `:` inside this range
    /// is a separator after a word, so the caller need not allocate an index.
    fn name(&self, at: usize) -> (Range<usize>, bool) {
        let (mut foreign, mut cursor) = (false, at);
        loop {
            let start = cursor;
            while let Some(token) = self
                .tokens
                .get(cursor)
                .filter(|token| !token.escaped && word(token.ch))
            {
                foreign |= !token.ch.is_ascii();
                cursor += 1;
            }
            if cursor == start {
                break;
            }
            if !self
                .tokens
                .get(cursor)
                .is_some_and(|token| !token.escaped && "-._+:".contains(token.ch))
                || !self
                    .tokens
                    .get(cursor + 1)
                    .is_some_and(|token| !token.escaped && word(token.ch))
            {
                break;
            }
            cursor += 1;
        }
        (at + 1..cursor + 1, foreign)
    }
    /// A simple reference: `name_` or `name__`.
    fn reference(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let (ends, foreign) = self.name(at);
        for end in ends.rev() {
            if !self.is(end, '_') {
                continue;
            }
            for width in [2, 1] {
                if width == 2 && !self.is(end + 1, '_') {
                    continue;
                }
                match self.suffix(end + width) {
                    Tri::No => continue,
                    Tri::Unknown => return Err(self.ambiguous(end)),
                    Tri::Yes => {
                        if foreign {
                            return Err(self.ambiguous(at));
                        }
                        self.admit_node(at, end + width, usize::from(width == 2), budget)?;
                        let attributes = if width == 2 {
                            vec![("anonymous", "true".to_owned())]
                        } else {
                            Vec::new()
                        };
                        let children: Vec<TextNode> = self.run_node(at, end).into_iter().collect();
                        return Ok(Some(Step::Node(
                            element("a", attributes, children, self.span(at, end + width)),
                            end + width,
                        )));
                    }
                }
            }
        }
        Ok(None)
    }
    /// A footnote reference `[1]_`, `[#]_`, `[#label]_`, `[*]_` or a citation reference `[label]_`.
    fn footnote(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let start = at + 1;
        let (end, tag, foreign) = if self.is(start, '*') {
            (start + 1, "footnote-ref", false)
        } else if self.is(start, '#') {
            let (ends, foreign) = self.name(start + 1);
            (ends.last().unwrap_or(start + 1), "footnote-ref", foreign)
        } else {
            let (ends, foreign) = self.name(start);
            let Some(end) = ends.last() else {
                return Ok(None);
            };
            (
                end,
                if self.tokens[start..end]
                    .iter()
                    .all(|token| token.ch.is_ascii_digit())
                {
                    "footnote-ref"
                } else {
                    "citation-ref"
                },
                foreign,
            )
        };
        if !self.is(end, ']') || !self.is(end + 1, '_') {
            return Ok(None);
        }
        match self.suffix(end + 2) {
            Tri::No => Ok(None),
            Tri::Unknown => Err(self.ambiguous(end)),
            Tri::Yes if foreign => Err(self.ambiguous(at)),
            Tri::Yes => {
                self.admit_node(at, end + 2, 0, budget)?;
                Ok(Some(Step::Node(
                    element(
                        tag,
                        Vec::new(),
                        self.run_node(start, end).into_iter().collect(),
                        self.span(at, end + 2),
                    ),
                    end + 2,
                )))
            }
        }
    }
    /// `:role:` directly before a backquote.
    fn role(&self, at: usize, budget: &mut Budget<'_>) -> Result<Option<Step>> {
        let (ends, foreign) = self.name(at + 1);
        for end in ends.rev() {
            if self.is(end, ':') && self.is(end + 1, '`') {
                let found = self.interpreted(at, end + 1, Some((at + 1, end)), budget)?;
                if found.is_some() && foreign {
                    return Err(self.ambiguous(at));
                }
                return Ok(found);
            }
        }
        Ok(None)
    }
    /// Interpreted text or a phrase reference: `start` is where the construct begins, `tick` its backquote.
    fn interpreted(
        &self,
        start: usize,
        tick: usize,
        before: Option<(usize, usize)>,
        budget: &mut Budget<'_>,
    ) -> Result<Option<Step>> {
        let after = tick + 1;
        if self.is(after, '`') || self.white(after) {
            return Ok(None);
        }
        if self.quoted(start, after) {
            return Ok(Some(Step::Text(after)));
        }
        for close in after + 1..self.tokens.len() {
            if !self.is(close, '`') || !self.before(close, Before::Interpreted) {
                continue;
            }
            // `(?P<role>:name:)?(?P<refend>__?)?`, greedy, then what may follow an end-string.
            let (ends, foreign) = if self.is(close + 1, ':') {
                self.name(close + 2)
            } else {
                (0..0, false)
            };
            let roles = ends
                .rev()
                .filter(|end| self.is(*end, ':'))
                .map(|end| Some((close + 2, end)))
                .chain(std::iter::once(None));
            for role in roles {
                let base = role.map_or(close + 1, |(_, end)| end + 1);
                let underscores = (0..2).take_while(|k| self.is(base + k, '_')).count();
                for kept in (0..=underscores).rev() {
                    match self.suffix(base + kept) {
                        Tri::No => continue,
                        Tri::Unknown => return Err(self.ambiguous(close)),
                        Tri::Yes => {
                            if role.is_some() && foreign {
                                return Err(self.ambiguous(close));
                            }
                            self.admit_node(start, base + kept, 2, budget)?;
                            return self
                                .interpreted_node(
                                    start,
                                    after,
                                    close,
                                    base + kept,
                                    before,
                                    role,
                                    kept,
                                )
                                .map(Some);
                        }
                    }
                }
            }
        }
        Err(self.unterminated(start, "interpreted text or phrase reference"))
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
    )]
    fn interpreted_node(
        &self,
        start: usize,
        after: usize,
        close: usize,
        next: usize,
        before: Option<(usize, usize)>,
        behind: Option<(usize, usize)>,
        underscores: usize,
    ) -> Result<Step> {
        let span = self.span(start, next);
        let role = match (before, behind) {
            (Some(_), Some(_)) => {
                return Err(unsupported(
                    "interpreted text with a role before and after it",
                    self.source(start),
                ));
            }
            (role, None) | (None, role) => role,
        };
        if underscores == 0 {
            let name = role.map(|(from, to)| self.decoded(from, to));
            // Subscript and superscript are constructs every format shares (design 3.2); every other role keeps its content as written.
            let node = match name.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("sub" | "subscript") => element(
                    "sub",
                    Vec::new(),
                    self.run_node(after, close).into_iter().collect(),
                    span,
                ),
                Some("sup" | "superscript") => element(
                    "sup",
                    Vec::new(),
                    self.run_node(after, close).into_iter().collect(),
                    span,
                ),
                _ => element(
                    "role",
                    name.into_iter().map(|name| ("name", name)).collect(),
                    vec![TextNode::Run(Spanned::new(
                        self.written(after, close),
                        self.span(after, close),
                    ))],
                    span,
                ),
            };
            return Ok(Step::Node(node, next));
        }
        if role.is_some() {
            return Err(unsupported(
                "a role on a phrase reference",
                self.source(start),
            ));
        }
        let mut attributes = Vec::new();
        let mut text = (after, close);
        // An embedded URI or alias: `text <target>` at the end (Docutils `Inliner.patterns.embedded_link`).
        if self.is(close - 1, '>') && close - 1 > after && !space(self.tokens[close - 2].ch) {
            let mut open = close - 2;
            let found = loop {
                let token = self.tokens[open];
                if !token.escaped && token.ch == '>' {
                    break false;
                }
                if !token.escaped && token.ch == '<' {
                    break true;
                }
                if open == after {
                    break false;
                }
                open -= 1;
            };
            if found
                && open + 1 < close - 1
                && !self.white(open + 1)
                && (open == after || matches!(self.tokens[open - 1].ch, ' ' | '\n'))
            {
                // Docutils keeps escaped white space before the bracket in the reference text: rare, and not guessed.
                if open > after && self.tokens[open - 1].escaped {
                    return Err(unsupported(
                        "escaped white space before an embedded target",
                        self.source(open),
                    ));
                }
                let mut end = open;
                while end > after
                    && matches!(
                        self.tokens[end - 1],
                        Token {
                            ch: ' ' | '\n',
                            escaped: false,
                            ..
                        }
                    )
                {
                    end -= 1;
                }
                text = (after, end);
                let (from, to) = (open + 1, close - 1);
                if self.is(to - 1, '_') {
                    // An alias is a reference name unless it is a URI, which Docutils decides with its URI pattern.
                    if to - 1 == from
                        || self.tokens[from..to]
                            .iter()
                            .any(|token| matches!(token.ch, ':' | '@'))
                    {
                        return Err(unsupported(
                            "an embedded target that ends in an underscore and holds a colon or an at sign: a reference name or a URI",
                            self.source(from),
                        ));
                    }
                    attributes.push(("refname", self.decoded(from, to - 1)));
                    if text.0 == text.1 {
                        text = (from, to - 1);
                    }
                } else {
                    // White space is dropped from a URI unless escaped.
                    let uri: String = self.tokens[from..to]
                        .iter()
                        .filter(|token| token.escaped || !space(token.ch))
                        .map(|token| if space(token.ch) { ' ' } else { token.ch })
                        .collect();
                    // Docutils completes an address without a scheme to a `mailto:` URI (`Inliner.adjust_uri`): a value the file does not state.
                    if uri.contains('@') && !uri.contains(':') {
                        return Err(unsupported(
                            "an embedded address without a scheme, which Docutils completes to a mailto URI: state the scheme",
                            self.source(from),
                        ));
                    }
                    attributes.push(("href", uri));
                    if text.0 == text.1 {
                        text = (from, to);
                    }
                }
            }
        }
        if underscores == 2 {
            attributes.push(("anonymous", "true".to_owned()));
        }
        Ok(Step::Node(
            element(
                "a",
                attributes,
                self.run_node(text.0, text.1).into_iter().collect(),
                span,
            ),
            next,
        ))
    }
}
