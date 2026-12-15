// SPDX-License-Identifier: Apache-2.0
//! Compaction of stylesheets and scripts that keeps every token.
//!
//! [`css::compact`] and [`js::compact`] remove comments and whitespace that
//! cannot change what a browser reads, and shorten other whitespace runs. They
//! return the edits with the compacted bytes, or [`Unchanged`] with the reason
//! the file is to be delivered as it is. [`css::check`] and [`js::check`]
//! decide independently whether an output stands in the stated relation to its
//! input; a caller delivers an output only when its check holds.
//!
//! Every replacement is shorter than what it replaces, so an output is never
//! longer than its input. Compaction and its check each read the input once,
//! never panic, and charge memory before allocating it: the input is admitted
//! up to `memory_bytes / 8`, the working set of a compaction (the edit list,
//! the bracket stack and the output) stays within `memory_bytes / 4`, and a
//! check's working set within `memory_bytes / 8`.
pub mod css;
pub mod js;

use regen_core::contracts::Limits;
use std::{fmt, ops::Range};

/// The two languages compacted here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// Stylesheets (CSS Syntax Level 3).
    Css,
    /// Scripts (the ECMAScript lexical grammar, read so that the output is
    /// right under both the script and the module goal).
    Js,
}

impl Language {
    /// Compacts `input` under the rules of this language.
    #[must_use]
    pub fn compact(self, input: &[u8], limits: &Limits) -> Outcome {
        match self {
            Self::Css => css::compact(input, limits),
            Self::Js => js::compact(input, limits),
        }
    }

    /// Decides whether `output` stands in this language's relation to `input`.
    ///
    /// # Errors
    ///
    /// The first difference that the relation does not allow, or that the
    /// check could not be completed within its memory bound.
    pub fn check(self, input: &[u8], output: &[u8], limits: &Limits) -> Result<(), Difference> {
        match self {
            Self::Css => css::check(input, output, limits),
            Self::Js => js::check(input, output, limits),
        }
    }
}

/// What replaces the bytes of one edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// The range is removed.
    Nothing,
    /// The range becomes one space.
    Space,
    /// The range becomes one line feed.
    LineFeed,
}

impl Replacement {
    /// The bytes written in place of the range.
    #[must_use]
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Nothing => b"",
            Self::Space => b" ",
            Self::LineFeed => b"\n",
        }
    }
}

/// One edit: an input range and the shorter bytes that replace it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    start: u32,
    end: u32,
    replacement: Replacement,
}

impl Edit {
    /// The input range replaced.
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
    /// What replaces the range.
    #[must_use]
    pub const fn replacement(&self) -> Replacement {
        self.replacement
    }
}

/// Compacted bytes and the edits that produce them from the input.
#[derive(Debug)]
pub struct Compacted {
    bytes: Vec<u8>,
    edits: Vec<Edit>,
}

impl Compacted {
    /// The compacted bytes, shorter than the input.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    /// The edits in input order; ranges do not overlap.
    #[must_use]
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }
    /// The compacted bytes and the edits.
    #[must_use]
    pub fn into_parts(self) -> (Vec<u8>, Vec<Edit>) {
        (self.bytes, self.edits)
    }
}

/// The result of one compaction.
#[derive(Debug)]
pub enum Outcome {
    /// Shorter bytes, to be delivered once their check holds.
    Compacted(Compacted),
    /// The input is to be delivered as it is, for this reason.
    Unchanged(Unchanged),
}

/// A construct that ended with the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construct {
    Comment,
    String,
    Url,
    Template,
    RegularExpression,
}

impl Construct {
    const fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::String => "string",
            Self::Url => "url",
            Self::Template => "template literal",
            Self::RegularExpression => "regular expression",
        }
    }
}

/// Why an input is delivered unchanged. The list is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchanged {
    /// Nothing can be removed: the output would equal the input. The caller
    /// keeps a plain copy.
    NothingToRemove,
    /// The input is larger than the compactors admit (`memory_bytes / 8`).
    TooLarge { observed: u64, allowed: u64 },
    /// The working set would exceed `memory_bytes / 4`.
    MemoryBound { allowed: u64 },
    /// The input is not UTF-8 from this offset.
    NotUtf8 { offset: usize },
    /// A comment at this offset names a source map, which would no longer
    /// match the delivered bytes.
    SourceMap { offset: usize },
    /// The lexical goal of a slash, or the end of a template in an opaque
    /// suffix, cannot be established without parsing the script.
    UncertainReading { offset: usize },
    /// A construct opened at this offset is not closed before the end.
    Unterminated { offset: usize, construct: Construct },
    /// A string at this offset contains an unescaped line end (CSS bad-string).
    BadString { offset: usize },
    /// A `url(` at this offset is malformed (CSS bad-url).
    BadUrl { offset: usize },
    /// Bytes at this offset start no token of the language (scripts only):
    /// an unknown character, a number joined to a name, or an escape that
    /// is not a Unicode escape.
    Unrecognized { offset: usize },
    /// A closing bracket at this offset has no matching opening bracket
    /// (scripts only).
    Unbalanced { offset: usize },
}

impl Unchanged {
    /// What a person can do about it, where anything can be done.
    #[must_use]
    pub fn remedy(&self, limits: &Limits) -> Option<String> {
        match *self {
            Self::TooLarge { observed, .. } => {
                Some(regen_core::capacity::admitting(limits, |other| {
                    observed <= admission(other)
                }))
            }
            Self::MemoryBound { .. } => Some(regen_core::capacity::admitting(limits, |other| {
                other.memory_bytes > limits.memory_bytes
            })),
            _ => None,
        }
    }
}

impl fmt::Display for Unchanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NothingToRemove => f.write_str("nothing to remove"),
            Self::TooLarge { observed, allowed } => {
                write!(
                    f,
                    "{observed} bytes, above the {allowed} bytes admitted for compaction"
                )
            }
            Self::MemoryBound { allowed } => {
                write!(
                    f,
                    "compaction would need more than {allowed} bytes of working memory"
                )
            }
            Self::NotUtf8 { offset } => write!(f, "not UTF-8 at byte {offset}"),
            Self::SourceMap { offset } => write!(f, "source map reference at byte {offset}"),
            Self::UncertainReading { offset } => {
                write!(f, "uncertain script reading at byte {offset}")
            }
            Self::Unterminated { offset, construct } => {
                write!(f, "{} at byte {offset} is not closed", construct.name())
            }
            Self::BadString { offset } => write!(f, "string at byte {offset} breaks at a line end"),
            Self::BadUrl { offset } => write!(f, "malformed url at byte {offset}"),
            Self::Unrecognized { offset } => write!(f, "no token starts at byte {offset}"),
            Self::Unbalanced { offset } => {
                write!(f, "closing bracket at byte {offset} has no opening bracket")
            }
        }
    }
}

/// What a check found different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DifferenceKind {
    /// A token differs in kind or bytes, or one side has more tokens.
    Token,
    /// Whitespace was removed or added where the relation does not allow it.
    Whitespace,
    /// A line terminator was removed or added where the relation does not allow it.
    LineTerminator,
    /// A comment that has to stay, or a region that has to stay byte for byte,
    /// differs.
    Verbatim,
    /// The output is longer than the input.
    Longer,
    /// One side does not tokenize under the rules.
    Unreadable,
    /// The check would exceed its memory bound (`memory_bytes / 8`).
    MemoryBound,
}

/// The first place where an output leaves the relation to its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difference {
    /// Byte offset in the input.
    pub input: usize,
    /// Byte offset in the output.
    pub output: usize,
    /// What differs there.
    pub kind: DifferenceKind,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            DifferenceKind::Token => "token differs",
            DifferenceKind::Whitespace => "whitespace differs",
            DifferenceKind::LineTerminator => "line terminator differs",
            DifferenceKind::Verbatim => "kept bytes differ",
            DifferenceKind::Longer => "output is longer than input",
            DifferenceKind::Unreadable => "does not tokenize",
            DifferenceKind::MemoryBound => "check exceeds its memory bound",
        };
        write!(
            f,
            "{what} at input byte {} (output byte {})",
            self.input, self.output
        )
    }
}

/// Bytes of input admitted for compaction under `limits`.
pub(crate) fn admission(limits: &Limits) -> u64 {
    (limits.memory_bytes / 8).min(u64::from(u32::MAX))
}

/// Admission and UTF-8: the common start of both compactors.
pub(crate) fn admit(input: &[u8], limits: &Limits) -> Result<(), Unchanged> {
    let observed = input.len() as u64;
    let allowed = admission(limits);
    if observed > allowed {
        return Err(Unchanged::TooLarge { observed, allowed });
    }
    std::str::from_utf8(input)
        .map(|_| ())
        .map_err(|error| Unchanged::NotUtf8 {
            offset: error.valid_up_to(),
        })
}

/// The memory a compaction or check may still claim.
#[derive(Debug)]
pub(crate) struct Budget {
    left: u64,
    allowed: u64,
}

/// The budget is spent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Exhausted;

impl Budget {
    pub(crate) fn new(allowed: u64) -> Self {
        Self {
            left: allowed,
            allowed,
        }
    }
    pub(crate) const fn allowed(&self) -> u64 {
        self.allowed
    }
    pub(crate) fn charge(&mut self, bytes: u64) -> Result<(), Exhausted> {
        self.left = self.left.checked_sub(bytes).ok_or(Exhausted)?;
        Ok(())
    }
    /// Pushes onto `list`, charging any growth of its allocation first.
    pub(crate) fn push<T>(&mut self, list: &mut Vec<T>, item: T) -> Result<(), Exhausted> {
        if list.len() == list.capacity() {
            let more = list.capacity().max(8);
            self.charge((more * size_of::<T>()) as u64)?;
            list.try_reserve_exact(more)
                .map_err(|_overflow| Exhausted)?;
        }
        list.push(item);
        Ok(())
    }
}

/// Edit flags kept while an edit may still change.
const TENTATIVE: u8 = 1;
const VOID: u8 = 2;

/// The edit list under construction.
#[derive(Debug, Default)]
pub(crate) struct Edits {
    list: Vec<(Edit, u8)>,
}

impl Edits {
    /// An edit list with room for `hint` edits, charged first; without the
    /// room when the budget does not cover it (the list then grows as needed).
    pub(crate) fn with_capacity(budget: &mut Budget, hint: usize) -> Self {
        let mut list = Vec::new();
        if budget
            .charge((hint * size_of::<(Edit, u8)>()) as u64)
            .is_ok()
        {
            // An allocation refused here only leaves the list to grow later.
            let _room = list.try_reserve_exact(hint);
        }
        Self { list }
    }
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }
    /// Records that `range` becomes `replacement`. Ranges arrive in order and
    /// every replacement is shorter than its range.
    pub(crate) fn push(
        &mut self,
        budget: &mut Budget,
        range: Range<usize>,
        replacement: Replacement,
        tentative: bool,
    ) -> Result<(), Exhausted> {
        let (Ok(start), Ok(end)) = (u32::try_from(range.start), u32::try_from(range.end)) else {
            return Err(Exhausted);
        };
        let edit = Edit {
            start,
            end,
            replacement,
        };
        budget.push(
            &mut self.list,
            (edit, if tentative { TENTATIVE } else { 0 }),
        )
    }
    /// Turns the tentative removals from index `from` on into one space, or
    /// into no edit where the range is a single byte.
    pub(crate) fn settle_from(&mut self, from: usize) {
        for (edit, flags) in self.list.iter_mut().skip(from) {
            if *flags & TENTATIVE != 0 {
                *flags = if edit.end - edit.start <= 1 {
                    VOID
                } else {
                    edit.replacement = Replacement::Space;
                    0
                };
            }
        }
    }
    /// The final edits and output, or `None` when nothing is removed.
    pub(crate) fn finish(
        self,
        input: &[u8],
        budget: &mut Budget,
    ) -> Result<Option<Compacted>, Exhausted> {
        let mut removed = 0usize;
        let mut count = 0usize;
        for (edit, flags) in &self.list {
            if *flags & VOID == 0 {
                removed += (edit.end - edit.start) as usize - edit.replacement.bytes().len();
                count += 1;
            }
        }
        if removed == 0 {
            return Ok(None);
        }
        let length = input.len() - removed;
        budget.charge((length + count * size_of::<Edit>()) as u64)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_overflow| Exhausted)?;
        let mut edits = Vec::new();
        edits
            .try_reserve_exact(count)
            .map_err(|_overflow| Exhausted)?;
        let mut at = 0usize;
        for (edit, flags) in self.list {
            if flags & VOID != 0 {
                continue;
            }
            bytes.extend_from_slice(input.get(at..edit.start as usize).unwrap_or_default());
            bytes.extend_from_slice(edit.replacement.bytes());
            at = edit.end as usize;
            edits.push(edit);
        }
        bytes.extend_from_slice(input.get(at..).unwrap_or_default());
        Ok(Some(Compacted { bytes, edits }))
    }
}

/// Turns a finished compaction into its outcome.
pub(crate) fn outcome(input: &[u8], edits: Edits, mut budget: Budget) -> Outcome {
    let allowed = budget.allowed();
    match edits.finish(input, &mut budget) {
        Ok(Some(compacted)) => Outcome::Compacted(compacted),
        Ok(None) => Outcome::Unchanged(Unchanged::NothingToRemove),
        Err(Exhausted) => Outcome::Unchanged(Unchanged::MemoryBound { allowed }),
    }
}

/// Bytes of a source, possibly two slices read as one (for checking whether
/// two tokens stay apart when joined).
pub(crate) trait Source {
    fn at(&self, index: usize) -> Option<u8>;
    fn starts_with(&self, index: usize, prefix: &[u8]) -> bool {
        prefix
            .iter()
            .enumerate()
            .all(|(offset, byte)| self.at(index + offset) == Some(*byte))
    }
}

impl Source for [u8] {
    #[inline]
    fn at(&self, index: usize) -> Option<u8> {
        self.get(index).copied()
    }
    fn starts_with(&self, index: usize, prefix: &[u8]) -> bool {
        self.get(index..)
            .is_some_and(|rest| rest.starts_with(prefix))
    }
}

/// Two tokens read as if the bytes between them were removed.
pub(crate) struct Joined<'a> {
    pub(crate) first: &'a [u8],
    pub(crate) second: &'a [u8],
}

impl Source for Joined<'_> {
    #[inline]
    fn at(&self, index: usize) -> Option<u8> {
        match index.checked_sub(self.first.len()) {
            None => self.first.get(index).copied(),
            Some(rest) => self.second.get(rest).copied(),
        }
    }
}

/// Whether `haystack` contains `needle`.
pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    let Some(&first) = needle.first() else {
        return false;
    };
    haystack.iter().enumerate().any(|(at, byte)| {
        *byte == first
            && haystack
                .get(at..)
                .is_some_and(|rest| rest.starts_with(needle))
    })
}

/// What a comment says about itself, read in one pass.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Notes {
    /// It names a source map (`sourceMappingURL`).
    pub(crate) source_map: bool,
    /// It starts with `/*!` or holds `@license` or `@preserve`.
    pub(crate) licence: bool,
    /// It holds `@cc_on` or `sourceURL`, which scripts keep.
    pub(crate) script: bool,
}

pub(crate) fn notes(comment: &[u8]) -> Notes {
    let mut notes = Notes {
        licence: comment.starts_with(b"/*!"),
        ..Notes::default()
    };
    for (at, byte) in comment.iter().enumerate() {
        if matches!(byte, b'@' | b's') {
            notes.note(comment.get(at..).unwrap_or_default());
        }
    }
    notes
}

impl Notes {
    /// Notes what starts at `rest`, whose first byte is `@` or `s`.
    pub(crate) fn note(&mut self, rest: &[u8]) {
        self.licence |= rest.starts_with(b"@license") || rest.starts_with(b"@preserve");
        self.script |= rest.starts_with(b"@cc_on") || rest.starts_with(b"sourceURL");
        self.source_map |= rest.starts_with(b"sourceMappingURL");
    }
}
