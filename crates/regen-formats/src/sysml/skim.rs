// SPDX-License-Identifier: Apache-2.0
//! The member skimmer: where one member of a body ends, and which member of the profile it is.
//!
//! A member ends at the first `;` or at the end of the first `{ }` body outside every bracket; an
//! annotating element (`doc`, `comment`, `rep`, a bare comment) ends at its REGULAR_COMMENT (SysML
//! 8.2.2.4). The last element of a case body may be a result expression with no terminator (SysML
//! 8.2.2.22, `CaseBody`): it ends at the body's closing brace. A member of the subset grammar is read;
//! every other member is delimited and carried as source text, never parsed. Where the grammar lets a
//! member continue after a `{ }` (`if … else …`, a body expression inside a value), the rest is its own
//! opaque unit directly after it; the writer keeps opaque units of one body in order and adjacent.
use super::lex::{Kind, Lexed};
use regen_core::{Error, Result};

/// The body a member stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ctx {
    Root,
    Package,
    Item(ItemKind),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Requirement,
    RequirementDef,
    Part,
    PartDef,
    Verification,
    VerificationDef,
}
impl ItemKind {
    pub const ALL: [Self; 6] = [
        Self::Requirement,
        Self::RequirementDef,
        Self::Part,
        Self::PartDef,
        Self::Verification,
        Self::VerificationDef,
    ];
    /// The item's type name in the view, which is its keywords.
    pub fn name(self) -> &'static str {
        match self {
            Self::Requirement => "requirement",
            Self::RequirementDef => "requirement def",
            Self::Part => "part",
            Self::PartDef => "part def",
            Self::Verification => "verification",
            Self::VerificationDef => "verification def",
        }
    }
    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
    pub fn part(self) -> bool {
        matches!(self, Self::Part | Self::PartDef)
    }
    pub fn verification(self) -> bool {
        matches!(self, Self::Verification | Self::VerificationDef)
    }
}
/// A half-open range of token indices.
pub(crate) type Tokens = (usize, usize);
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Head {
    pub visibility: Option<usize>,
    pub is_abstract: Option<usize>,
    pub short: Option<usize>,
    pub name: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Literal {
    String,
    Integer,
    Real,
    Boolean(bool),
}
/// A validated, nonempty list of references, still in the token table.
#[derive(Clone, Debug)]
pub(crate) struct References {
    body: Tokens,
    pub len: usize,
    derivation: bool,
}
impl References {
    pub fn iter(&self, lexed: &Lexed<'_>) -> impl Iterator<Item = (usize, Tokens)> {
        let (mut at, close) = self.body;
        std::iter::from_fn(move || {
            while at < close {
                let (keyword, from) = if self.derivation {
                    (at + 2, at + 4)
                } else {
                    (at, at + 1)
                };
                let to = qualified(lexed, from, close)?;
                at = to + 1;
                if !self.derivation || lexed.text(keyword) == "derive" {
                    return Some((keyword, (from, to)));
                }
            }
            None
        })
    }
}
#[derive(Clone, Debug)]
pub(crate) enum Class {
    Package {
        head: Head,
        body: Option<Tokens>,
    },
    Import,
    /// `doc` directly followed by its comment: the text of the item it stands in.
    Doc {
        comment: usize,
    },
    Item {
        kind: ItemKind,
        keywords: Tokens,
        head: Head,
        tail: Option<Tokens>,
        body: Option<Tokens>,
    },
    Attribute {
        name: usize,
        declared: Option<Tokens>,
        value: Tokens,
        literal: Literal,
    },
    Satisfy {
        keyword: usize,
        target: Tokens,
        by: Option<Tokens>,
    },
    Objective {
        verifies: References,
    },
    Derivation {
        original: Tokens,
        derived: References,
    },
    Dependency {
        refinement: bool,
        keyword: usize,
        client: Tokens,
        supplier: Tokens,
    },
    /// Carried as source text. `blocking`: the member may declare a name, so a lookup that does not
    /// find its name among the read members of the body cannot go on to an enclosing namespace.
    Opaque {
        blocking: bool,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Term {
    Semicolon,
    Body(usize),
    Comment,
    /// The enclosing body or the input ended first.
    Open,
}
fn syntax(message: &str, lexed: &Lexed<'_>, token: usize) -> Error {
    Error::invalid("sysml_syntax", message.to_owned()).at(lexed
        .tokens
        .get(token)
        .map_or(lexed.source.len(), |token| token.start as usize))
}
fn keyword_in(lexed: &Lexed<'_>, index: usize, words: &[&str]) -> bool {
    lexed
        .tokens
        .get(index)
        .is_some_and(|token| token.kind == Kind::Keyword)
        && words.contains(&lexed.text(index))
}
/// Where the member that starts at `from` ends (exclusive) and by what.
fn extent(lexed: &Lexed<'_>, from: usize, limit: usize) -> (usize, Term) {
    if lexed.tokens[from].kind == Kind::Comment {
        return (from + 1, Term::Comment);
    }
    let head = from + usize::from(keyword_in(lexed, from, &["public", "private", "protected"]));
    let annotation = keyword_in(
        lexed,
        head,
        &["doc", "comment", "rep", "language", "locale"],
    );
    let mut at = from;
    while at < limit {
        let token = lexed.tokens[at];
        match token.kind {
            Kind::Comment if annotation => return (at + 1, Term::Comment),
            Kind::Symbol => match lexed.text(at) {
                ";" => return (at + 1, Term::Semicolon),
                "{" => return (lexed.pair[at] as usize + 1, Term::Body(at)),
                "(" | "[" => at = lexed.pair[at] as usize,
                _ => {}
            },
            _ => {}
        }
        at += 1;
    }
    (limit, Term::Open)
}
/// `NAME ( '::' NAME )*` from `at`: the index after it (KerML 8.2.3.4.1 without the global scope qualifier).
pub(crate) fn qualified(lexed: &Lexed<'_>, mut at: usize, limit: usize) -> Option<usize> {
    if at >= limit || !lexed.name(at) {
        return None;
    }
    at += 1;
    while at + 1 < limit && lexed.symbol(at, "::") && lexed.name(at + 1) {
        at += 2;
    }
    Some(at)
}
/// `( '<' NAME '>' )? NAME?` (SysML 8.2.2.2, `Identification`).
fn identification(lexed: &Lexed<'_>, at: &mut usize, limit: usize, head: &mut Head) -> Result<()> {
    if *at < limit && lexed.symbol(*at, "<") {
        if !(*at + 2 < limit && lexed.name(*at + 1) && lexed.symbol(*at + 2, ">")) {
            return Err(syntax("a short name is written < NAME >", lexed, *at));
        }
        head.short = Some(*at + 1);
        *at += 3;
    }
    if *at < limit && lexed.name(*at) {
        head.name = Some(*at);
        *at += 1;
    }
    Ok(())
}
/// A literal value (KerML 8.2.5.8.4), with an optional `-` before a number: the tokens `from..to`.
/// A number is read only where its lexeme is also a JSON number, so that no conversion respells one:
/// `.5` and `007` are valid SysML and stay value expressions this profile carries opaque.
fn literal(lexed: &Lexed<'_>, from: usize, to: usize) -> Option<Literal> {
    let kind = |index: usize| lexed.tokens[index].kind;
    if to == from + 1 {
        match kind(from) {
            Kind::String => return Some(Literal::String),
            Kind::Keyword if lexed.text(from) == "true" => return Some(Literal::Boolean(true)),
            Kind::Keyword if lexed.text(from) == "false" => return Some(Literal::Boolean(false)),
            _ => {}
        }
    }
    let start = from + usize::from(from < to && lexed.symbol(from, "-"));
    let shape = match to.checked_sub(start)? {
        1 if kind(start) == Kind::Decimal => 1,
        1 if kind(start) == Kind::Exponential => 2,
        3 if kind(start) == Kind::Decimal
            && lexed.symbol(start + 1, ".")
            && matches!(kind(start + 2), Kind::Decimal | Kind::Exponential) =>
        {
            2
        }
        _ => return None,
    };
    // The lexer already checked the digits and exponent; JSON also forbids a leading zero.
    let whole = lexed.text(start).as_bytes();
    if matches!(whole, [b'0', second, ..] if second.is_ascii_digit()) {
        return None;
    }
    Some(if shape == 1 {
        Literal::Integer
    } else {
        Literal::Real
    })
}
/// The member that starts at token `from` of a body that ends before token `limit`.
pub(crate) fn member(
    lexed: &Lexed<'_>,
    from: usize,
    limit: usize,
    ctx: Ctx,
) -> Result<(usize, Class)> {
    let (end, term) = extent(lexed, from, limit);
    // The tokens before the terminator, and the body where there is one.
    let (stop, body) = match term {
        Term::Semicolon => (end - 1, None),
        Term::Body(open) => (open, Some((open + 1, end - 1))),
        Term::Comment => (end - 1, None),
        Term::Open => (end, None),
    };
    let opaque = |blocking: bool| Ok((end, Class::Opaque { blocking }));
    let declared = |message: &str| {
        if term == Term::Open {
            Err(syntax(message, lexed, from))
        } else {
            opaque(true)
        }
    };
    if lexed.tokens[from].kind == Kind::Comment {
        return opaque(false);
    }
    let mut head = Head::default();
    let mut at = from;
    if keyword_in(lexed, at, &["public", "private", "protected"]) {
        head.visibility = Some(at);
        at += 1;
    }
    let prefixed = head.visibility.is_some();
    if at >= stop {
        return if term == Term::Open {
            Err(syntax("a member ends in ; or a body", lexed, from))
        } else {
            opaque(true)
        };
    }
    let word = if lexed.tokens[at].kind == Kind::Keyword {
        lexed.text(at)
    } else {
        ""
    };
    match word {
        "import" => {
            if !matches!(term, Term::Semicolon | Term::Body(_)) {
                return Err(syntax("an import ends in ; or a body", lexed, from));
            }
            return Ok((end, Class::Import));
        }
        "package" => {
            at += 1;
            identification(lexed, &mut at, stop, &mut head)?;
            if at != stop || !matches!(term, Term::Semicolon | Term::Body(_)) {
                return Err(syntax(
                    "a package is declared as package < SHORT > NAME, then ; or a body",
                    lexed,
                    at.min(end - 1),
                ));
            }
            return if matches!(ctx, Ctx::Item(_)) {
                opaque(true)
            } else {
                Ok((end, Class::Package { head, body }))
            };
        }
        "doc" => {
            if term != Term::Comment {
                return Err(syntax("doc is followed by its comment", lexed, from));
            }
            let plain = !prefixed && at + 1 == stop;
            return if plain && matches!(ctx, Ctx::Item(_)) {
                Ok((end, Class::Doc { comment: stop }))
            } else {
                opaque(!plain)
            };
        }
        "comment" | "rep" | "language" | "locale" => {
            if term != Term::Comment {
                return Err(syntax(
                    "a comment or a textual representation ends in its comment body",
                    lexed,
                    from,
                ));
            }
            return opaque(true);
        }
        _ => {}
    }
    if word == "abstract" && keyword_in(lexed, at + 1, &["requirement", "part", "verification"]) {
        head.is_abstract = Some(at);
        at += 1;
    }
    let word = if lexed.tokens[at].kind == Kind::Keyword {
        lexed.text(at)
    } else {
        ""
    };
    match word {
        "requirement" | "part" | "verification" => {
            let keywords = at;
            at += 1;
            let definition = at < stop && lexed.keyword(at, "def");
            at += usize::from(definition);
            let kind = match (word, definition) {
                ("requirement", false) => ItemKind::Requirement,
                ("requirement", true) => ItemKind::RequirementDef,
                ("part", false) => ItemKind::Part,
                ("part", true) => ItemKind::PartDef,
                (_, false) => ItemKind::Verification,
                (_, true) => ItemKind::VerificationDef,
            };
            let keywords = (keywords, at);
            identification(lexed, &mut at, stop, &mut head)?;
            if !matches!(term, Term::Semicolon | Term::Body(_)) {
                return Err(syntax("a declaration ends in ; or a body", lexed, from));
            }
            // What stands between the identification and the body: specializations and a multiplicity are
            // carried as written; a value makes the member one this profile does not read.
            let mut scan = at;
            while scan < stop {
                match lexed.tokens[scan].kind {
                    Kind::Comment => {
                        return Err(syntax("a comment stands inside a declaration", lexed, scan));
                    }
                    Kind::Symbol if matches!(lexed.text(scan), "=" | ":=") => return opaque(true),
                    Kind::Keyword if lexed.text(scan) == "default" => return opaque(true),
                    Kind::Symbol if matches!(lexed.text(scan), "(" | "[") => {
                        scan = lexed.pair[scan] as usize
                    }
                    _ => {}
                }
                scan += 1;
            }
            let tail = (at < stop).then_some((at, stop));
            return Ok((
                end,
                Class::Item {
                    kind,
                    keywords,
                    head,
                    tail,
                    body,
                },
            ));
        }
        _ if head.is_abstract.is_some() => return declared("a member ends in ; or a body"),
        "attribute" => {
            // attribute NAME ( DEFINED_BY QualifiedName )? = LiteralExpression ;  (SysML 8.2.2.7, 8.2.2.6.2)
            let read = (|| {
                if prefixed
                    || term != Term::Semicolon
                    || !matches!(ctx, Ctx::Item(_))
                    || !lexed.name(at + 1)
                {
                    return None;
                }
                let (name, mut next) = (at + 1, at + 2);
                let mut declared = None;
                let typed = if next < stop && lexed.symbol(next, ":") {
                    Some(next + 1)
                } else if next + 1 < stop
                    && lexed.keyword(next, "defined")
                    && lexed.keyword(next + 1, "by")
                {
                    Some(next + 2)
                } else {
                    None
                };
                if let Some(start) = typed {
                    next = qualified(lexed, start, stop)?;
                    declared = Some((start, next));
                }
                if !(next < stop && lexed.symbol(next, "=")) {
                    return None;
                }
                Some(Class::Attribute {
                    name,
                    declared,
                    value: (next + 1, stop),
                    literal: literal(lexed, next + 1, stop)?,
                })
            })();
            return match read {
                Some(class) => Ok((end, class)),
                None => declared("an attribute ends in ; or a body"),
            };
        }
        "assert" | "satisfy" => {
            // satisfy QualifiedName ( by QualifiedName )? ;  SysML 7.21.4 writes it without `assert`; the
            // production of 8.2.2.21.2 as published reads 'assert' ( 'not' ) 'satisfy', which 7.21.4 contradicts.
            let read = (|| {
                let keyword = at + usize::from(word == "assert");
                if prefixed || term != Term::Semicolon || !lexed.keyword(keyword, "satisfy") {
                    return None;
                }
                let target = (keyword + 1, qualified(lexed, keyword + 1, stop)?);
                if target.1 == stop {
                    return Some(Class::Satisfy {
                        keyword,
                        target,
                        by: None,
                    });
                }
                if !lexed.keyword(target.1, "by") {
                    return None;
                }
                let by = (target.1 + 1, qualified(lexed, target.1 + 1, stop)?);
                (by.1 == stop).then_some(Class::Satisfy {
                    keyword,
                    target,
                    by: Some(by),
                })
            })();
            return match read {
                Some(class) => Ok((end, class)),
                None => declared("satisfy ends in ; or a body"),
            };
        }
        "objective" => {
            // objective { ( verify QualifiedName ; )+ }  (SysML 8.2.2.22, 8.2.2.24)
            let read = (|| {
                let (start, close) = body?;
                if prefixed
                    || at + 1 != stop
                    || !matches!(ctx, Ctx::Item(kind) if kind.verification())
                {
                    return None;
                }
                let (mut next, mut len) = (start, 0);
                while next < close {
                    if !lexed.keyword(next, "verify") {
                        return None;
                    }
                    let reference = (next + 1, qualified(lexed, next + 1, close)?);
                    if !(reference.1 < close && lexed.symbol(reference.1, ";")) {
                        return None;
                    }
                    len += 1;
                    next = reference.1 + 1;
                }
                (len != 0).then_some(Class::Objective {
                    verifies: References {
                        body: (start, close),
                        len,
                        derivation: false,
                    },
                })
            })();
            return match read {
                Some(class) => Ok((end, class)),
                None => declared("an objective ends in ; or a body"),
            };
        }
        "dependency" => {
            return match dependency(lexed, at, stop, term, false) {
                Some(class) if !prefixed => Ok((end, class)),
                _ => declared("a dependency ends in ; or a body"),
            };
        }
        _ => {}
    }
    if lexed.symbol(at, "#")
        && !prefixed
        && at + 2 < stop
        && lexed.tokens[at + 1].kind == Kind::Name
    {
        // The metadata keywords of the two domain libraries: #refinement (SysML 9.3.2.2.3) and #derivation with
        // #original and #derive (SysML 9.6.2, 9.6.3).
        if lexed.text(at + 1) == "refinement"
            && lexed.keyword(at + 2, "dependency")
            && let Some(class) = dependency(lexed, at + 2, stop, term, true)
        {
            return Ok((end, class));
        }
        if lexed.text(at + 1) == "derivation"
            && lexed.keyword(at + 2, "connection")
            && at + 3 == stop
            && let Some(class) = body.and_then(|body| derivation(lexed, body))
        {
            return Ok((end, class));
        }
    }
    // Everything else: delimited, not parsed. Without a terminator only as the result expression of a case body.
    if term == Term::Open && !matches!(ctx, Ctx::Item(kind) if kind.verification()) {
        return Err(syntax("a member ends in ; or a body", lexed, from));
    }
    if term == Term::Open
        && lexed.tokens[from].kind == Kind::Keyword
        && matches!(
            lexed.text(from),
            "public" | "private" | "protected" | "package" | "import" | "doc" | "comment"
        )
    {
        return Err(syntax("a member ends in ; or a body", lexed, from));
    }
    opaque(true)
}
/// `dependency QualifiedName to QualifiedName ;` with one client and one supplier and no name (SysML 8.2.2.3).
fn dependency(
    lexed: &Lexed<'_>,
    keyword: usize,
    stop: usize,
    term: Term,
    refinement: bool,
) -> Option<Class> {
    if term != Term::Semicolon {
        return None;
    }
    let client = (keyword + 1, qualified(lexed, keyword + 1, stop)?);
    if !lexed.keyword(client.1, "to") {
        return None;
    }
    let supplier = (client.1 + 1, qualified(lexed, client.1 + 1, stop)?);
    (supplier.1 == stop).then_some(Class::Dependency {
        refinement,
        keyword: if refinement { keyword - 1 } else { keyword },
        client,
        supplier,
    })
}
/// `{ ( end #original ::> QualifiedName ; | end #derive ::> QualifiedName ; )* }` with one original
/// requirement and at least one derived requirement (SysML 9.6.2.2.1).
fn derivation(lexed: &Lexed<'_>, (start, close): Tokens) -> Option<Class> {
    let (mut at, mut original, mut len) = (start, None, 0);
    while at < close {
        if !(at + 3 < close
            && lexed.keyword(at, "end")
            && lexed.symbol(at + 1, "#")
            && lexed.tokens[at + 2].kind == Kind::Name)
        {
            return None;
        }
        if !(lexed.symbol(at + 3, "::>") || lexed.keyword(at + 3, "references")) {
            return None;
        }
        let reference = (at + 4, qualified(lexed, at + 4, close)?);
        if !(reference.1 < close && lexed.symbol(reference.1, ";")) {
            return None;
        }
        match lexed.text(at + 2) {
            "original" if original.is_none() => original = Some(reference),
            "derive" => len += 1,
            _ => return None,
        }
        at = reference.1 + 1;
    }
    (len != 0).then_some(Class::Derivation {
        original: original?,
        derived: References {
            body: (start, close),
            len,
            derivation: true,
        },
    })
}
