// SPDX-License-Identifier: Apache-2.0
//! Format-owned storage for the frozen UnitRef contract, never a data IR.
use regen_core::unit_identity::{UnitId, artifact_identity, unit_id};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::ops::Range;

pub const UNIVERSE_VERSION: &str = "1.0.0";

pub fn check_cancel(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "format operation cancelled",
        ))
    } else {
        Ok(())
    }
}

/// Admission reserves a conservative upper bound for dependency-owned storage
/// before entering a parser which cannot consult the host allocator.
pub fn admit<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    factor: u64,
    cancel: &dyn Cancellation,
) -> Result<&'a str> {
    admit_input(bytes, limits, factor, cancel)?;
    std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))
}

pub(crate) fn admit_input(
    bytes: &[u8],
    limits: &Limits,
    factor: u64,
    cancel: &dyn Cancellation,
) -> Result<()> {
    limits.validate()?;
    check_cancel(cancel)?;
    if bytes.len() as u64 > limits.stream_bytes
        || bytes.len() as u64 > limits.input_resource_bytes
        || (bytes.len() as u64)
            .checked_mul(factor)
            .and_then(|n| n.checked_add(4096))
            .is_none_or(|n| n > limits.memory_bytes)
    {
        return Err(Error::limit("format parser memory/input admission"));
    }
    Ok(())
}

pub struct Budget<'a> {
    pub limits: &'a Limits,
    pub cancel: &'a dyn Cancellation,
    memory: u64,
    units: u64,
}
impl<'a> Budget<'a> {
    pub fn new(limits: &'a Limits, cancel: &'a dyn Cancellation, reserved: u64) -> Result<Self> {
        limits.validate()?;
        check_cancel(cancel)?;
        if reserved > limits.memory_bytes {
            return Err(Error::limit("format storage admission"));
        }
        Ok(Self {
            limits,
            cancel,
            memory: reserved,
            units: 0,
        })
    }
    pub fn charge(&mut self, bytes: usize) -> Result<()> {
        self.charge_named(bytes, "format storage")
    }
    pub(crate) fn charge_named(&mut self, bytes: usize, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        self.memory = self
            .memory
            .checked_add(bytes as u64)
            .filter(|n| *n <= self.limits.memory_bytes)
            .ok_or_else(|| Error::limit(what))?;
        Ok(())
    }
    pub fn unit(&mut self) -> Result<u64> {
        check_cancel(self.cancel)?;
        let ordinal = self.units;
        self.units = self
            .units
            .checked_add(1)
            .filter(|n| *n <= self.limits.units)
            .ok_or_else(|| Error::limit("source unit population"))?;
        Ok(ordinal)
    }
    pub fn push<T>(&mut self, values: &mut Vec<T>, value: T) -> Result<()> {
        if values.len() == values.capacity() {
            let capacity = values.capacity().saturating_mul(2).max(4);
            self.charge(
                capacity
                    .checked_mul(std::mem::size_of::<T>())
                    .ok_or_else(|| Error::limit("format capacity"))?,
            )?;
            values
                .try_reserve_exact(capacity - values.len())
                .map_err(|_| Error::limit("format allocation"))?;
            if values.capacity() > capacity {
                self.charge((values.capacity() - capacity) * std::mem::size_of::<T>())?;
            }
        }
        values.push(value);
        Ok(())
    }
}

#[derive(serde::Serialize)]
pub struct ReboundSpan<'a> {
    pub artifact_id: &'a str,
    pub sha256: &'a str,
    pub start: u64,
    pub end: u64,
}
/// Frozen UnitRef-shaped borrowed metadata, not evidence of preservation.
#[derive(serde::Serialize)]
pub struct ReboundUnit<'a> {
    pub id: UnitId,
    pub universe: &'a Universe,
    pub universe_version: &'a Version<'a>,
    pub span: Option<ReboundSpan<'a>>,
    pub occurrence: &'a Count,
    pub path: &'a [&'a Text<'a>],
}
impl ReboundUnit<'_> {
    pub fn with_view<T>(&self, visit: impl FnOnce(&UnitRef<'_>) -> T) -> T {
        let id = Id(self.id.as_str());
        let view = |span| {
            visit(&UnitRef {
                id: &id,
                universe: self.universe,
                universe_version: self.universe_version,
                span,
                occurrence: self.occurrence,
                path: self.path,
            })
        };
        if let Some(source) = &self.span {
            let artifact = Id(source.artifact_id);
            let digest = Digest(source.sha256);
            let span = Span {
                artifact_id: &artifact,
                sha256: &digest,
                start: source.start,
                end: source.end,
            };
            view(Some(&span))
        } else {
            view(None)
        }
    }
}
/// Preserve a unit's actual occurrence fields under an explicitly new artifact
/// namespace. The caller must establish the output range/context correspondence.
pub fn rebind_unit<'a>(
    unit: &'a UnitRef<'a>,
    artifact: &'a str,
    digest: &'a str,
    identity: &str,
) -> ReboundUnit<'a> {
    ReboundUnit {
        id: unit_id(
            identity,
            *unit.universe,
            unit.occurrence.0,
            unit.span.map(|s| (s.start, s.end)),
            unit.path.iter().map(|p| p.0),
        ),
        universe: unit.universe,
        universe_version: unit.universe_version,
        span: unit.span.map(|s| ReboundSpan {
            artifact_id: artifact,
            sha256: digest,
            start: s.start,
            end: s.end,
        }),
        occurrence: unit.occurrence,
        path: unit.path,
    }
}

/// A streaming inventory. No cloned source, decoded tree, or stored UnitRef list.
/// `path` contains grammar roles and occurrence ordinals; each call has its own
/// occurrence even when its span or contents equal another call's.
pub struct Inventory<'a, F: FnMut(&UnitRef<'_>) -> Result<()>> {
    artifact: &'a str,
    digest: String,
    identity: String,
    length: usize,
    pub budget: Budget<'a>,
    visitor: F,
    /// False while a format runs whose typed values are emitted for it from its view.
    typed: bool,
    /// Lexical leaves and syntax units held back to be emitted as groups; `None` emits each as it comes.
    groups: Option<Groups>,
}
/// What a grouped inventory holds back. A report then costs bytes in proportion to the typed values of an
/// artifact, not to its characters: the lexical leaves become one unit a contiguous run, the syntax units one
/// unit a type path, each stating exactly how many units it stands for and the bytes they cover.
#[derive(Default)]
struct Groups {
    /// Contiguous runs of lexical leaves: first byte, end, leaves.
    runs: Vec<(usize, usize, u64)>,
    /// Syntax units by type path, in order of first occurrence: path, units, covered range.
    syntax: Vec<SyntaxGroup>,
    by_path: std::collections::BTreeMap<Vec<String>, usize>,
}
/// Syntax units of one type path: path, units, covered range.
type SyntaxGroup = (Vec<String>, u64, Option<(usize, usize)>);
/// The most syntax type paths one grouped inventory holds; a format has a few dozen.
const MAX_GROUPS: usize = 4096;
/// The roles under which a format numbers the syntax units of one type: the items of a JSON or TOML array, the
/// tables of a TOML array of tables, the records of a JSON Lines stream and the delimiters between them. A
/// grouped inventory states the units of such a role as one group with their exact count; a long array has one
/// type of item, not one a position. The list is closed: no other path loses its last component.
const NUMBERING_ROLES: [&str; 4] = ["ordinal", "table-ordinal", "record", "delimiter"];
impl<'a, F: FnMut(&UnitRef<'_>) -> Result<()>> Inventory<'a, F> {
    pub fn new(
        artifact: &'a str,
        bytes: &[u8],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
    ) -> Result<Self> {
        limits.validate()?;
        check_cancel(cancel)?;
        if bytes.len() as u64 > limits.stream_bytes
            || bytes.len() as u64 > limits.input_resource_bytes
            || bytes.len() as u64 > limits.memory_bytes
        {
            return Err(Error::limit("source inventory input admission"));
        }
        if !regen_core::valid_id(artifact) {
            return Err(Error::invalid(
                "artifact_id",
                "invalid inventory artifact ID",
            ));
        }
        let digest = regen_core::sha256(bytes);
        let identity = artifact_identity(artifact, &digest, UNIVERSE_VERSION);
        Ok(Self {
            artifact,
            digest,
            identity,
            length: bytes.len(),
            budget: Budget::new(limits, cancel, bytes.len() as u64)?,
            visitor,
            typed: true,
            groups: None,
        })
    }
    /// Streamed source inventory over a declared binding. The owner MUST verify
    /// complete raw length/digest/EOF before publishing any visitor result.
    /// No declared input byte is charged as resident memory; the owner reserves
    /// its actual rolling buffers and parser storage separately.
    pub fn for_artifact(
        artifact: &ArtifactRef<'a>,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
    ) -> Result<Self> {
        limits.validate()?;
        check_cancel(cancel)?;
        regen_core::validate_artifact(artifact)?;
        if artifact.bytes > limits.stream_bytes || artifact.bytes > limits.input_resource_bytes {
            return Err(Error::limit("source inventory stream admission"));
        }
        let digest = artifact.sha256.0.to_owned();
        let identity = artifact_identity(artifact.id.0, &digest, UNIVERSE_VERSION);
        Ok(Self {
            artifact: artifact.id.0,
            digest,
            identity,
            length: usize::try_from(artifact.bytes)
                .map_err(|_| Error::limit("source inventory address range"))?,
            budget: Budget::new(limits, cancel, 0)?,
            visitor,
            typed: true,
            groups: None,
        })
    }
    pub fn emit(
        &mut self,
        universe: Universe,
        span: Option<Range<usize>>,
        path: &[&str],
    ) -> Result<()> {
        self.emit_bound(universe, span, path, |_| Ok(()))
    }
    pub(crate) fn emit_bound(
        &mut self,
        universe: Universe,
        span: Option<Range<usize>>,
        path: &[&str],
        bind: impl FnOnce(&UnitRef<'_>) -> Result<()>,
    ) -> Result<()> {
        if path.len() > 64 {
            return Err(Error::limit("source unit path depth"));
        }
        if universe == Universe::TypedValues && !self.typed {
            return Err(Error::invalid(
                "semantic_tree",
                "a requirements format states its typed values in its view; it emits lexical leaves and syntax units",
            ));
        }
        if let Some(groups) = &mut self.groups {
            match universe {
                // An ordinary leaf joins the run it continues; a marked one (invalid UTF-8, an empty source) is emitted as it is.
                Universe::LexicalTrivia if path.first() == Some(&"leaf") => {
                    if let Some(span) = &span {
                        check_cancel(self.budget.cancel)?;
                        match groups.runs.last_mut() {
                            Some(run) if run.1 == span.start => {
                                run.1 = span.end;
                                run.2 += 1;
                            }
                            _ => {
                                let run = (span.start, span.end, 1);
                                self.budget.push(&mut groups.runs, run)?;
                            }
                        }
                        return Ok(());
                    }
                }
                Universe::Syntax => {
                    check_cancel(self.budget.cancel)?;
                    // A numbering role numbers one unit among its siblings: `[.., "ordinal", "<n>"]` is of the type
                    // `[.., "ordinal"]`, whatever its number. Any other path is its own type, digits included.
                    let typed = match path {
                        [rest @ .., role, number]
                            if NUMBERING_ROLES.contains(role)
                                && !number.is_empty()
                                && number.bytes().all(|byte| byte.is_ascii_digit()) =>
                        {
                            &path[..rest.len() + 1]
                        }
                        _ => path,
                    };
                    let key: Vec<String> = typed.iter().map(|part| (*part).to_owned()).collect();
                    let at = match groups.by_path.get(&key) {
                        Some(at) => *at,
                        None => {
                            if groups.syntax.len() >= MAX_GROUPS {
                                return Err(Error::limit(
                                    "syntax unit types of one grouped inventory",
                                ));
                            }
                            self.budget.charge(
                                2 * key.iter().map(|part| part.len() + 24).sum::<usize>() + 96,
                            )?;
                            groups.by_path.insert(key.clone(), groups.syntax.len());
                            groups.syntax.push((key, 0, None));
                            groups.syntax.len() - 1
                        }
                    };
                    let group = &mut groups.syntax[at];
                    group.1 += 1;
                    if let Some(span) = &span {
                        group.2 = Some(group.2.map_or((span.start, span.end), |(start, end)| {
                            (start.min(span.start), end.max(span.end))
                        }));
                    }
                    return Ok(());
                }
                _ => (),
            }
        }
        if span
            .as_ref()
            .is_some_and(|s| s.start > s.end || s.end > self.length)
        {
            return Err(Error::invalid(
                "span",
                "source unit outside original artifact",
            ));
        }
        let occurrence = Count(self.budget.unit()?);
        let identity = unit_id(
            &self.identity,
            universe,
            occurrence.0,
            span.as_ref()
                .map(|span| (span.start as u64, span.end as u64)),
            path.iter().copied(),
        );
        let id = Id(identity.as_str());
        let artifact_id = Id(self.artifact);
        let digest = Digest(&self.digest);
        let span = span.map(|s| Span {
            artifact_id: &artifact_id,
            sha256: &digest,
            start: s.start as u64,
            end: s.end as u64,
        });
        let text: [Text<'_>; 64] =
            std::array::from_fn(|index| Text(path.get(index).copied().unwrap_or("")));
        let refs: [&Text<'_>; 64] = std::array::from_fn(|index| &text[index]);
        let unit = UnitRef {
            id: &id,
            universe: &universe,
            universe_version: &Version(UNIVERSE_VERSION),
            span: span.as_ref(),
            occurrence: &occurrence,
            path: &refs[..path.len()],
        };
        (self.visitor)(&unit)?;
        bind(&unit)
    }
    /// Hold back the lexical leaves and syntax units that follow, until [`Inventory::end_groups`] emits them as
    /// groups. Typed values are never grouped: each stays a unit of its own.
    pub(crate) fn begin_groups(&mut self) {
        if self.groups.is_none() {
            self.groups = Some(Groups::default());
        }
    }
    /// Emit what was held back: one lexical unit a contiguous run (`leaves`, count) and one syntax unit a type
    /// path (the path, `units`, count), each over the bytes its members cover. Nothing where no grouping is open.
    pub(crate) fn end_groups(&mut self) -> Result<()> {
        let Some(groups) = self.groups.take() else {
            return Ok(());
        };
        for (start, end, leaves) in groups.runs {
            self.emit(
                Universe::LexicalTrivia,
                Some(start..end),
                &["leaves", CounterText::new(leaves).as_str()],
            )?;
        }
        for (path, units, span) in groups.syntax {
            let count = CounterText::new(units);
            let mut parts: Vec<&str> = path.iter().map(String::as_str).collect();
            parts.extend(["units", count.as_str()]);
            self.emit(
                Universe::Syntax,
                span.map(|(start, end)| start..end),
                &parts,
            )?;
        }
        Ok(())
    }
    /// Run `emit` with its lexical leaves and syntax units grouped; what was read before a failure is still emitted.
    #[cfg(feature = "requirements")]
    pub(crate) fn grouped<T>(&mut self, emit: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.groups.is_some() {
            return emit(self);
        }
        self.begin_groups();
        let result = emit(self);
        let flushed = self.end_groups();
        let value = result?;
        flushed.map(|()| value)
    }
    /// Open or close the typed-value universe for the units that follow.
    #[cfg(feature = "requirements")]
    pub(crate) fn typed_values(&mut self, open: bool) {
        self.typed = open;
    }
    pub fn root(&mut self, role: &str) -> Result<()> {
        self.emit(Universe::SourceBytes, Some(0..self.length), &[role])
    }
}

/// Independent lossless lexical partition. It splits presentation into Unicode
/// scalar/escape/delimiter/line-ending tokens; no byte is dropped or double-owned.
/// Syntax parsers separately classify grammar nodes; these leaves make no syntax
/// completeness claim. CRLF remains one leaf; multi-byte scalars remain aligned.
pub fn lexical<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    source: &str,
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    lexical_ranges(source, |range, role| {
        inventory.emit(
            Universe::LexicalTrivia,
            Some(base + range.start..base + range.end),
            role,
        )
    })
}

#[cfg(feature = "markdown")]
/// Retain a complete byte partition even when this UTF-8 region cannot be decoded.
/// This emits lexical evidence only; the selected parser still reports rejection.
pub(crate) fn lexical_bytes<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    bytes: &[u8],
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    match std::str::from_utf8(bytes) {
        Ok(source) => lexical(source, base, inventory),
        Err(_) => inventory.emit(
            Universe::LexicalTrivia,
            Some(base..base + bytes.len()),
            &["invalid-utf8", "unknown-original-interval"],
        ),
    }
}

pub(crate) fn lexical_ranges(
    source: &str,
    mut emit: impl FnMut(Range<usize>, &[&str]) -> Result<()>,
) -> Result<()> {
    if source.is_empty() {
        return emit(0..0, &["empty-source"]);
    }
    let mut at = 0;
    while at < source.len() {
        let start = at;
        let tail = &source[at..];
        let c = tail.chars().next().expect("nonempty tail");
        let role = if tail.starts_with("\r\n") {
            at += 2;
            "crlf"
        } else if c == '\n' || c == '\r' {
            at += 1;
            "line-ending"
        } else if c == ' ' || c == '\t' {
            at += c.len_utf8();
            while source
                .as_bytes()
                .get(at)
                .is_some_and(|b| *b == b' ' || *b == b'\t')
            {
                at += 1;
            }
            "indent-or-space"
        } else if c == '\\' {
            at += 1;
            if let Some(c) = source[at..]
                .chars()
                .next()
                .filter(|c| !matches!(c, '\r' | '\n'))
            {
                at += c.len_utf8();
            }
            "escape-or-backslash"
        } else if c.is_ascii_punctuation() {
            at += 1;
            "punctuation"
        } else {
            at += c.len_utf8();
            "scalar"
        };
        emit(start..at, &["leaf", role])?;
    }
    Ok(())
}

pub fn unsupported(code: &'static str, message: impl Into<String>, offset: usize) -> Error {
    Error::new(Disposition::Unsupported, code, message).at(offset)
}

pub fn append(out: &mut Vec<u8>, bytes: &[u8], maximum: u64) -> Result<()> {
    let len = out
        .len()
        .checked_add(bytes.len())
        .filter(|n| *n as u64 <= maximum)
        .ok_or_else(|| Error::limit("serialized output bytes"))?;
    if len > out.capacity() {
        let capacity = out
            .capacity()
            .saturating_mul(2)
            .max(len)
            .min(usize::try_from(maximum).unwrap_or(usize::MAX));
        out.try_reserve_exact(capacity - out.len())
            .map_err(|_| Error::limit("serializer allocation"))?;
    }
    out.extend_from_slice(bytes);
    Ok(())
}
fn short_escape(character: char) -> Option<&'static [u8]> {
    match character {
        '"' => Some(b"\\\""),
        '\\' => Some(b"\\\\"),
        '\u{08}' => Some(b"\\b"),
        '\u{0c}' => Some(b"\\f"),
        '\n' => Some(b"\\n"),
        '\r' => Some(b"\\r"),
        '\t' => Some(b"\\t"),
        _ => None,
    }
}
fn unicode_escape(character: char) -> bool {
    matches!(character,
    '\u{00}'..='\u{1f}' | '\u{7f}'..='\u{9f}' |
    '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}')
}
/// Write a flow mapping key; YAML limits the entire quoted implicit key to 1024 characters.
#[cfg(any(feature = "yaml", feature = "toml"))]
pub(crate) fn yaml_key(out: &mut Vec<u8>, key: &str, maximum: u64) -> Result<()> {
    let width: usize = key
        .chars()
        .take(1023)
        .map(|c| {
            if short_escape(c).is_some() {
                2
            } else if unicode_escape(c) {
                6
            } else {
                1
            }
        })
        .sum();
    let explicit = width > 1022;
    if explicit {
        append(out, b"? ", maximum)?;
    }
    quoted(out, key, maximum)?;
    append(out, if explicit { b" : " } else { b": " }, maximum)
}

/// Double-quoted scalar syntax shared by JSON, YAML and TOML. Escape controls
/// for YAML readability and TOML validity; keep line-break-sensitive characters,
/// BOMs and noncharacters explicit without changing their decoded scalar values.
pub fn quoted(out: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    append(out, b"\"", maximum)?;
    let mut start = 0;
    for (at, character) in text.char_indices() {
        let escape = short_escape(character);
        let unicode = unicode_escape(character);
        if escape.is_none() && !unicode {
            continue;
        }
        append(out, &text.as_bytes()[start..at], maximum)?;
        if let Some(escape) = escape {
            append(out, escape, maximum)?;
        } else {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let value = character as usize;
            let bytes = [
                b'\\',
                b'u',
                HEX[(value >> 12) & 15],
                HEX[(value >> 8) & 15],
                HEX[(value >> 4) & 15],
                HEX[value & 15],
            ];
            append(out, &bytes, maximum)?;
        }
        start = at + character.len_utf8();
    }
    append(out, &text.as_bytes()[start..], maximum)?;
    append(out, b"\"", maximum)
}

/// Stack-backed occurrence formatting for short-lived borrowed unit paths.
#[derive(Debug)]
pub struct CounterText {
    bytes: [u8; 20],
    start: usize,
}
impl CounterText {
    pub fn new(mut value: u64) -> Self {
        let mut bytes = [0; 20];
        let mut start = bytes.len();
        loop {
            start -= 1;
            bytes[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        Self { bytes, start }
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[self.start..]).expect("ASCII occurrence")
    }
}
