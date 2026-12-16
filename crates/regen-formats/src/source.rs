// SPDX-License-Identifier: Apache-2.0
//! Format-owned storage for the frozen UnitRef contract, never a data IR.
use regen_core::unit_identity::{UnitId, artifact_identity, unit_id};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::ops::Range;

pub const UNIVERSE_VERSION: &str = "1.0.0";
/// Quote a source value for a diagnostic without copying or printing an unbounded token.
#[cfg(feature = "json")]
pub(crate) fn sample(value: &str) -> String {
    match value.char_indices().nth(40) {
        Some((end, _)) => format!("{:?}… ({} bytes)", value.split_at(end).0, value.len()),
        None => format!("{value:?}"),
    }
}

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
    limits.validate_parser_budget()?;
    check_cancel(cancel)?;
    let length = bytes.len() as u64;
    if !admits(length, factor, limits.memory_bytes, input_ceiling(limits)) {
        refused(length, Some(factor), limits);
        return Err(Error::limit("format parser memory/input admission"));
    }
    Ok(())
}

/// Whether a parser that reserves `factor` bytes a byte admits `length` bytes under a memory budget and an
/// input ceiling: `length × factor + 4096` within the budget, the length within the ceiling.
fn admits(length: u64, factor: u64, memory_bytes: u64, ceiling: u64) -> bool {
    length <= ceiling
        && length
            .checked_mul(factor)
            .and_then(|n| n.checked_add(4096))
            .is_some_and(|n| n <= memory_bytes)
}
fn input_ceiling(limits: &Limits) -> u64 {
    limits.stream_bytes.min(limits.input_resource_bytes)
}

/// An admission this thread refused, kept so that the command can name a remedy that holds for it: the
/// refused length, the bytes a byte its parser reserves (none where the refused storage is not a function of
/// the length) and the budget the length was measured against. It is never written into a record.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefusedAdmission {
    pub length: u64,
    pub factor: Option<u64>,
    pub memory_bytes: u64,
    pub ceiling: u64,
    /// The refusal came from a parse that the run makes only for its record or summary.
    pub for_record: bool,
}
impl RefusedAdmission {
    /// Whether the same admission fits a budget `memory_bytes`; `None` where its demand is unknown.
    #[must_use]
    pub fn fits(self, memory_bytes: u64) -> Option<bool> {
        self.factor
            .map(|factor| admits(self.length, factor, memory_bytes, self.ceiling))
    }
}
thread_local! {
    static REFUSED: std::cell::Cell<Option<RefusedAdmission>> = const { std::cell::Cell::new(None) };
    static RECORD_STEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REFUSAL: std::cell::Cell<Option<Refusal>> = const { std::cell::Cell::new(None) };
}
#[cfg(debug_assertions)]
thread_local! {
    static COLLECTORS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
pub(crate) fn refused(length: u64, factor: Option<u64>, limits: &Limits) {
    let admission = RefusedAdmission {
        length,
        factor,
        memory_bytes: limits.memory_bytes,
        ceiling: input_ceiling(limits),
        for_record: RECORD_STEP.get(),
    };
    REFUSED.set(Some(admission));
    // The four parts: above the input ceiling the length itself; otherwise the reservation, exact where it is a
    // function of the length.
    let refusal = if length > admission.ceiling {
        let ceiling = Holding::Tree.ceilings(RunPath::Evidence, limits).input;
        Refusal {
            limit: ceiling.map_or("stream_bytes", |ceiling| ceiling.limit),
            what: "format parser memory/input admission",
            observed: length,
            allowed: admission.ceiling,
            quantity: Quantity::Bytes,
            exact: true,
        }
    } else {
        Refusal {
            limit: "memory_bytes",
            what: "format parser memory/input admission",
            // Without a factor the demand is known only to exceed the budget.
            observed: factor.map_or(limits.memory_bytes.saturating_add(1), |factor| {
                length.saturating_mul(factor).saturating_add(4096)
            }),
            allowed: limits.memory_bytes,
            quantity: Quantity::Bytes,
            exact: factor.is_some(),
        }
    };
    REFUSAL.set(Some(refusal));
}
/// The last admission this thread refused since the previous call, and forget it.
#[doc(hidden)]
#[must_use]
pub fn take_refused_admission() -> Option<RefusedAdmission> {
    REFUSED.take()
}
/// Marks the parses a run makes only for its record or summary, until dropped.
#[cfg(feature = "json")]
pub(crate) struct RecordStep(bool);
#[cfg(feature = "json")]
impl RecordStep {
    pub(crate) fn enter() -> Self {
        Self(RECORD_STEP.replace(true))
    }
}
#[cfg(feature = "json")]
impl Drop for RecordStep {
    fn drop(&mut self) {
        RECORD_STEP.set(self.0);
    }
}

/// The two paths of a conversion.
///
/// A plain conversion reads, converts and writes: it builds no inventory, no unit reference, no record and no
/// address index, and no ceiling on source units applies to it ([`Limits::without_unit_ceiling`]). What
/// protects it is the [`Budget`]: accounted memory, nesting depth, one scalar's size, the expansion ceilings, the
/// fields of one record and cancellation, each refused with a [`Refusal`] of four parts. The evidence path is
/// every run that produces element-level evidence (`measure`, `trace`, evidence `summary` and `complete`): it
/// keeps the ceiling on source units and everything it costs today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunPath {
    /// `convert` and `normalize` at evidence `none`.
    Plain,
    /// Every run that produces element-level evidence.
    #[default]
    Evidence,
}
impl RunPath {
    /// The limits a reader and a writer run under on this path: on the plain path without the ceiling on source
    /// units, on the evidence path unchanged.
    #[must_use]
    pub const fn limits(self, limits: &Limits) -> Limits {
        match self {
            Self::Plain => limits.without_unit_ceiling(),
            Self::Evidence => *limits,
        }
    }
}

/// The fields one record of a row format may have, at every capacity and on both paths: a named limit
/// (`fields_per_record`), not a function of memory.
pub const MAX_FIELDS_PER_RECORD: u64 = 4096;

/// What a refused quantity counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    /// Bytes: accounted memory, one scalar, input, output or staging.
    Bytes,
    /// Nesting levels: containers, elements, aliases.
    Levels,
    /// Nodes an alias or entity expansion produces.
    Nodes,
    /// Fields of one record.
    Fields,
    /// Records of a row or line format, or source units on the evidence path.
    Records,
}
/// The word a refusal writes after a number of this quantity.
impl std::fmt::Display for Quantity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Bytes => "bytes",
            Self::Levels => "levels",
            Self::Nodes => "nodes",
            Self::Fields => "fields",
            Self::Records => "records",
        })
    }
}

/// A conversion refusal in four parts: the limit's name, the observed and the allowed
/// quantity, and, composed by the command from these, a remedy that works. The reader that refuses records it
/// (through the [`Budget`] or [`Ceiling::admit`]) and returns `Error::limit(what)` as before, so its diagnostic is
/// unchanged; the command takes the last refusal of the thread ([`take_refusal`]) and states it. It is never
/// written into a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The limit's name as a person selects or reads it: `memory_bytes`, `depth`, `scalar_bytes`,
    /// `expansion_nodes`, `alias_depth`, `fields_per_record`, `stream_bytes`, `input_resource_bytes`,
    /// `output_bytes`, `spool_bytes`, `units`.
    pub limit: &'static str,
    /// What was being stored or read when the limit was reached: the diagnostic's own words
    /// (`JSON view storage`, `format storage`, `XML element depth`).
    pub what: &'static str,
    /// The quantity observed: for memory the bytes charged with the refused charge, for depth the level
    /// reached, for a ceiling on bytes the bytes at hand.
    pub observed: u64,
    /// The quantity the limit allows.
    pub allowed: u64,
    pub quantity: Quantity,
    /// Whether `observed` is the whole demand (a length, a depth, a field count, or a parser's reservation
    /// as a function of the length) and not the part reached before the refusal. A lower bound can
    /// rule out a capacity, but cannot establish that it admits the whole document.
    pub exact: bool,
}
impl Refusal {
    /// Record this refusal as the thread's last and return the error a reader returns for it, with `what` as
    /// its message.
    #[must_use]
    pub fn record(self) -> Error {
        REFUSAL.set(Some(self));
        Error::limit(self.what)
    }
    /// The capacity advice for a source-unit population refusal, if this is one.
    #[must_use]
    pub fn population_remedy(self, limits: &Limits) -> Option<String> {
        (self.limit == "units").then(|| {
            regen_core::capacity::admitting_format_population(limits, self.observed, self.exact)
        })
    }

    /// Whether the same demand fits under `allowed`; `None` where the demand is not known whole.
    #[must_use]
    pub fn fits(self, allowed: u64) -> Option<bool> {
        self.exact.then_some(self.observed <= allowed)
    }
}
/// The last refusal this thread recorded since the previous call, and forget it.
#[must_use]
pub fn take_refusal() -> Option<Refusal> {
    REFUSAL.take()
}

/// Translate a writer's local ceiling back to the chain's binding limit and
/// include bytes charged before this step. Leave tighter codec budgets alone.
#[cfg(feature = "json")]
pub(crate) fn bind_output(error: &Error, limit: &'static str, allowed: u64, remaining: u64) {
    if let Some(mut refusal) = REFUSAL.get()
        && refusal.limit == "output_bytes"
        && refusal.allowed == remaining
        && refusal.what == error.message
    {
        refusal.limit = limit;
        refusal.observed = refusal.observed.saturating_add(allowed - remaining);
        refusal.allowed = allowed;
        REFUSAL.set(Some(refusal));
    }
}

/// Attribute a live-memory refusal to retained records only if removing those
/// records would admit the requested allocation. Keep the actual demand.
#[cfg(feature = "jsonl")]
pub(crate) fn retained_records_error(
    mut error: Error,
    previous: u64,
    length: u64,
    limits: &Limits,
) -> Error {
    if let Some(mut r) = REFUSAL.get()
        && r.limit == "memory_bytes"
        && r.what == error.message
        && r.observed.saturating_sub(previous) <= r.allowed
        && error.disposition == Disposition::LimitExceeded
    {
        refused(length, None, limits);
        r.what = "JSONL aggregate storage";
        REFUSAL.set(Some(r));
        r.what.clone_into(&mut error.message);
    }
    error
}

/// A ceiling on bytes or records that applies to a conversion, by its name and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ceiling {
    /// The field of [`Limits`] it comes from: `stream_bytes`, `input_resource_bytes`, `output_bytes`,
    /// `spool_bytes`, `units`.
    pub limit: &'static str,
    pub allowed: u64,
    pub quantity: Quantity,
}
impl Ceiling {
    /// Admit `observed` under this ceiling, or refuse it in four parts, `what` naming what was measured.
    ///
    /// # Errors
    ///
    /// `limit_exceeded` with `what` as its message, the refusal recorded for [`take_refusal`].
    pub fn admit(self, observed: u64, what: &'static str) -> Result<()> {
        if observed <= self.allowed {
            return Ok(());
        }
        Err(Refusal {
            limit: self.limit,
            what,
            observed,
            allowed: self.allowed,
            quantity: self.quantity,
            exact: true,
        }
        .record())
    }
}

/// How a conversion holds its document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Holding {
    /// The whole document is resident while it converts: every tree format, and every row or line format until
    /// its reader streams. The byte ceilings on total input, output and staging apply at every capacity.
    #[default]
    Tree,
    /// A row or line format whose reader and writer hold a bounded number of records (CSV, JSON Lines, SQL
    /// inserts, once they stream). On the plain path the byte ceilings on input, output and staging and the
    /// ceiling on records do not apply to it: input and staged output are bounded by one record's size and by
    /// free disk space, checked while staging.
    Records,
}
/// The ceilings on total size that apply to one conversion; `None` where none applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ceilings {
    /// Total input: the smaller of `stream_bytes` and `input_resource_bytes`.
    pub input: Option<Ceiling>,
    /// Total output: `output_bytes`.
    pub output: Option<Ceiling>,
    /// Staged output before installation: `spool_bytes`.
    pub staging: Option<Ceiling>,
    /// Records or source units: `units`, on the evidence path only.
    pub records: Option<Ceiling>,
}
impl Holding {
    /// The ceilings on total size a conversion that holds its document so runs under on `path`.
    #[must_use]
    pub fn ceilings(self, path: RunPath, limits: &Limits) -> Ceilings {
        let streamed = self == Self::Records && path == RunPath::Plain;
        let ceiling = |limit, allowed, quantity| {
            (!streamed).then_some(Ceiling {
                limit,
                allowed,
                quantity,
            })
        };
        let (limit, allowed) = if limits.input_resource_bytes < limits.stream_bytes {
            ("input_resource_bytes", limits.input_resource_bytes)
        } else {
            ("stream_bytes", limits.stream_bytes)
        };
        Ceilings {
            input: ceiling(limit, allowed, Quantity::Bytes),
            output: ceiling("output_bytes", limits.output_bytes, Quantity::Bytes),
            staging: ceiling("spool_bytes", limits.spool_bytes, Quantity::Bytes),
            records: path
                .limits(limits)
                .unit_ceiling()
                .filter(|_| !streamed)
                .map(|units| Ceiling {
                    limit: "units",
                    allowed: units,
                    quantity: Quantity::Records,
                }),
        }
    }
}

/// Check the depth of a JSON array as a writer wraps already-checked records.
/// Only structural bytes outside strings can change depth.
#[cfg(feature = "jsonl")]
pub(crate) struct JsonOutputDepth<W> {
    output: W,
    allowed: u64,
    depth: u64,
    string: bool,
    escaped: bool,
    exceeded: bool,
}

#[cfg(feature = "jsonl")]
impl<W> JsonOutputDepth<W> {
    pub(crate) const fn new(output: W, allowed: u64) -> Self {
        Self {
            output,
            allowed,
            depth: 0,
            string: false,
            escaped: false,
            exceeded: false,
        }
    }

    pub(crate) fn observe(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.string {
                if self.escaped {
                    self.escaped = false;
                } else if byte == b'\\' {
                    self.escaped = true;
                } else if byte == b'"' {
                    self.string = false;
                }
            } else {
                match byte {
                    b']' | b'}' => self.depth -= 1,
                    b' ' | b'\n' | b'\r' | b'\t' => (),
                    _ if self.depth > self.allowed => {
                        self.exceeded = true;
                        break;
                    }
                    b'[' | b'{' => self.depth += 1,
                    b'"' => self.string = true,
                    _ => (),
                }
            }
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        if self.exceeded {
            return Err(Refusal {
                limit: "depth",
                what: "JSON depth",
                observed: self.allowed + 1,
                allowed: self.allowed,
                quantity: Quantity::Levels,
                exact: false,
            }
            .record()
            .in_phase(DiagnosticPhase::Output));
        }
        Ok(())
    }
}

#[cfg(feature = "jsonl")]
impl<W: std::io::Write> std::io::Write for JsonOutputDepth<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.exceeded {
            self.observe(bytes);
            if !self.exceeded {
                self.output.write_all(bytes)?;
            }
        }
        // Let the reader finish: an invalid later row is the refusal, not the
        // output depth reported for an otherwise valid document.
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if !self.exceeded {
            self.output.flush()?;
        }
        Ok(())
    }
}

/// The evidence collectors this thread has begun: inventories of units, record and unit-table streams, the
/// typed-value models and address indexes built for records, and counted summaries. A plain conversion begins
/// none. Counted in builds with debug assertions only, for the tests that show it.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn evidence_collectors() -> u64 {
    COLLECTORS.get()
}
/// Count one evidence collector begun on this thread (debug builds only).
pub(crate) fn collector() {
    #[cfg(debug_assertions)]
    COLLECTORS.set(COLLECTORS.get() + 1);
}

#[cfg(debug_assertions)]
std::thread_local! {
    static LAST_CHARGE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Last reservation made or released by a format budget on this thread. Debug
/// allocator tests sample this while a single reader is running.
#[cfg(all(debug_assertions, not(test)))]
#[doc(hidden)]
#[must_use]
pub fn last_budget_charge() -> u64 {
    LAST_CHARGE.get()
}

/// One budget a reader charges as it allocates.
///
/// A reader creates one with [`Budget::new`] from the limits it was given (on the plain path those of
/// [`RunPath::limits`]) and the bytes it already holds, then, before every allocation it keeps, calls
/// [`Budget::charge`] (or [`Budget::push`] for a growing vector) and, when it frees storage it charged,
/// [`Budget::release`]. Before it descends a level it calls [`Budget::depth`]; before it decodes or copies one
/// scalar, [`Budget::scalar`]; for each node an alias or entity expansion produces, [`Budget::expand`], and for
/// each level of such an expansion, [`Budget::alias`]; for each record of a row format, [`Budget::fields`] with
/// its field count. Each of these checks cancellation. A refusal is recorded in four parts ([`Refusal`]) and
/// returned as `limit_exceeded` with the reader's own words.
pub struct Budget<'a> {
    pub limits: &'a Limits,
    pub cancel: &'a dyn Cancellation,
    memory: u64,
    peak: u64,
    units: u64,
    expanded: u64,
}
impl std::fmt::Debug for Budget<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("memory", &self.memory)
            .field("peak", &self.peak)
            .field("units", &self.units)
            .field("expanded", &self.expanded)
            .finish_non_exhaustive()
    }
}
impl<'a> Budget<'a> {
    pub fn new(limits: &'a Limits, cancel: &'a dyn Cancellation, reserved: u64) -> Result<Self> {
        limits.validate_parser_budget()?;
        check_cancel(cancel)?;
        if reserved > limits.memory_bytes {
            return Err(Refusal {
                limit: "memory_bytes",
                what: "format storage admission",
                observed: reserved,
                allowed: limits.memory_bytes,
                quantity: Quantity::Bytes,
                exact: false,
            }
            .record());
        }
        #[cfg(debug_assertions)]
        LAST_CHARGE.set(reserved);
        Ok(Self {
            limits,
            cancel,
            memory: reserved,
            peak: reserved,
            units: 0,
            expanded: 0,
        })
    }
    /// Charge `bytes` of storage before it is allocated.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` (`format storage`) where the charge would exceed `memory_bytes`.
    pub fn charge(&mut self, bytes: usize) -> Result<()> {
        self.charge_named(bytes, "format storage")
    }
    /// [`Budget::charge`] with the reader's own words for what it stores (`CSV field storage`).
    ///
    /// # Errors
    ///
    /// As [`Budget::charge`], with `what` as the message.
    pub fn charge_named(&mut self, bytes: usize, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        let total = self.memory.saturating_add(bytes as u64);
        if total > self.limits.memory_bytes {
            return Err(Refusal {
                limit: "memory_bytes",
                what,
                observed: total,
                allowed: self.limits.memory_bytes,
                quantity: Quantity::Bytes,
                exact: false,
            }
            .record());
        }
        self.memory = total;
        self.peak = self.peak.max(total);
        #[cfg(debug_assertions)]
        LAST_CHARGE.set(total);
        Ok(())
    }
    /// Grow an already charged byte buffer. Keep its old charge until the allocation succeeds.
    pub(crate) fn reserve_buffer(
        &mut self,
        buffer: &mut Vec<u8>,
        wanted: usize,
        what: &'static str,
        allocation: &'static str,
    ) -> Result<()> {
        let old = buffer.capacity();
        if wanted <= old {
            return Ok(());
        }
        self.charge_named(wanted, what)?;
        if buffer.try_reserve_exact(wanted - buffer.len()).is_err() {
            self.release(wanted);
            return Err(Error::limit(allocation));
        }
        if buffer.capacity() > wanted
            && let Err(error) = self.charge_named(buffer.capacity() - wanted, what)
        {
            *buffer = Vec::new();
            self.release(wanted.saturating_add(old));
            return Err(error);
        }
        self.release(old);
        Ok(())
    }
    /// Return `bytes` of charged storage that was freed: a streaming reader releases each record it has
    /// written, so that its charge stays the size of the records it holds.
    pub fn release(&mut self, bytes: usize) {
        self.memory = self.memory.saturating_sub(bytes as u64);
        #[cfg(debug_assertions)]
        LAST_CHARGE.set(self.memory);
    }
    /// The bytes charged now.
    #[must_use]
    pub fn charged(&self) -> u64 {
        self.memory
    }
    /// The most bytes charged at once so far.
    #[must_use]
    pub fn peak(&self) -> u64 {
        self.peak
    }
    /// Admit nesting `level` (the root is level 0) under `depth`.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` with `what` as its message above `depth`.
    pub fn depth(&self, level: u64, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        if level > self.limits.depth {
            return Err(Refusal {
                limit: "depth",
                what,
                observed: level,
                allowed: self.limits.depth,
                quantity: Quantity::Levels,
                exact: false,
            }
            .record());
        }
        Ok(())
    }
    /// The size one scalar (a string, a number's spelling, a CSV field, an XML text node) may have: a quarter
    /// of the memory budget, so that a document of one huge value is refused by its own limit.
    #[must_use]
    pub fn scalar_bytes(&self) -> u64 {
        self.limits.memory_bytes / 4
    }
    /// Admit one scalar of `bytes` before it is decoded or copied. It is still to be charged.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` with `what` as its message above [`Budget::scalar_bytes`].
    pub fn scalar(&self, bytes: usize, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        if bytes as u64 > self.scalar_bytes() {
            return Err(Refusal {
                limit: "scalar_bytes",
                what,
                observed: bytes as u64,
                allowed: self.scalar_bytes(),
                quantity: Quantity::Bytes,
                exact: true,
            }
            .record());
        }
        Ok(())
    }
    /// Count `nodes` more nodes that an alias or entity expansion produces, against `expansion_nodes`.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` with `what` as its message above `expansion_nodes`.
    pub fn expand(&mut self, nodes: u64, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        let total = self.expanded.saturating_add(nodes);
        if total > self.limits.expansion_nodes {
            return Err(Refusal {
                limit: "expansion_nodes",
                what,
                observed: total,
                allowed: self.limits.expansion_nodes,
                quantity: Quantity::Nodes,
                exact: false,
            }
            .record());
        }
        self.expanded = total;
        Ok(())
    }
    /// Admit an alias or entity expansion `level` deep, against `alias_depth`.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` with `what` as its message above `alias_depth`.
    pub fn alias(&self, level: u64, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        if level > self.limits.alias_depth {
            return Err(Refusal {
                limit: "alias_depth",
                what,
                observed: level,
                allowed: self.limits.alias_depth,
                quantity: Quantity::Levels,
                exact: false,
            }
            .record());
        }
        Ok(())
    }
    /// Admit one record of `count` fields, against [`MAX_FIELDS_PER_RECORD`].
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` with `what` as its message above it.
    pub fn fields(&self, count: u64, what: &'static str) -> Result<()> {
        check_cancel(self.cancel)?;
        if count > MAX_FIELDS_PER_RECORD {
            return Err(Refusal {
                limit: "fields_per_record",
                what,
                observed: count,
                allowed: MAX_FIELDS_PER_RECORD,
                quantity: Quantity::Fields,
                exact: false,
            }
            .record());
        }
        Ok(())
    }
    /// Check cancellation alone, where a reader does long work without charging.
    ///
    /// # Errors
    ///
    /// `cancelled`.
    pub fn cancelled(&self) -> Result<()> {
        check_cancel(self.cancel)
    }
    /// Count one source unit and return its ordinal. On the evidence path the count is refused above `units`;
    /// on the plain path ([`RunPath::limits`]) it is not refused.
    ///
    /// # Errors
    ///
    /// Cancellation, or `limit_exceeded` (`source unit population`) above the ceiling where one applies.
    pub fn unit(&mut self) -> Result<u64> {
        check_cancel(self.cancel)?;
        let ordinal = self.units;
        let next = self.units.saturating_add(1);
        if let Some(ceiling) = self.limits.unit_ceiling()
            && next > ceiling
        {
            return Err(Refusal {
                limit: "units",
                what: "source unit population",
                observed: next,
                allowed: ceiling,
                quantity: Quantity::Records,
                exact: false,
            }
            .record());
        }
        self.units = next;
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
        referenced();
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
    referenced();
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
    mode: InventoryMode,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InventoryMode {
    /// Check spans and count units without calling the visitor.
    Count,
    /// Visit rows by occurrence without computing a `UnitRef` identity.
    #[cfg(any(feature = "json", test))]
    Rows,
    /// Visit complete `UnitRef` values with their identities.
    References,
}
impl<F: FnMut(&UnitRef<'_>) -> Result<()>> std::fmt::Debug for Inventory<'_, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inventory")
            .field("artifact", &self.artifact)
            .field("length", &self.length)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}
/// Count one unit reference built here, with the workspace's one counter.
pub(crate) fn referenced() {
    regen_core::unit_identity::referenced();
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
    /// Indices into `syntax` sorted by path. Lookup borrows the path; emission keeps occurrence order.
    by_path: Vec<usize>,
}
impl Groups {
    fn extend_run(
        &mut self,
        span: Range<usize>,
        leaves: u64,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        if let Some(run) = self.runs.last_mut()
            && run.1 == span.start
        {
            run.1 = span.end;
            run.2 += leaves;
            Ok(())
        } else {
            budget.push(&mut self.runs, (span.start, span.end, leaves))
        }
    }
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
        Self::new_with(
            artifact,
            bytes,
            limits,
            cancel,
            visitor,
            InventoryMode::References,
        )
    }

    /// Visit the occurrence, span, universe and path without hashing a unit ID.
    /// The visitor gets an empty `id`; it must not use it or serialize the row as a `UnitRef`.
    #[cfg(any(feature = "json", test))]
    pub(crate) fn rows(
        artifact: &'a str,
        bytes: &[u8],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
    ) -> Result<Self> {
        Self::new_with(
            artifact,
            bytes,
            limits,
            cancel,
            visitor,
            InventoryMode::Rows,
        )
    }

    fn new_with(
        artifact: &'a str,
        bytes: &[u8],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
        mode: InventoryMode,
    ) -> Result<Self> {
        limits.validate()?;
        check_cancel(cancel)?;
        collector();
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
        let digest = if mode == InventoryMode::Count {
            String::new()
        } else {
            regen_core::sha256(bytes)
        };
        let identity = if mode == InventoryMode::References {
            artifact_identity(artifact, &digest, UNIVERSE_VERSION)
        } else {
            String::new()
        };
        Ok(Self {
            artifact,
            digest,
            identity,
            length: bytes.len(),
            budget: Budget::new(limits, cancel, bytes.len() as u64)?,
            visitor,
            typed: true,
            groups: None,
            mode,
        })
    }
    /// [`Inventory::counting`] where `counting`, else [`Inventory::new`].
    pub(crate) fn with(
        counting: bool,
        artifact: &'a str,
        bytes: &[u8],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
    ) -> Result<Self> {
        if counting {
            Self::counting(artifact, bytes, limits, cancel, visitor)
        } else {
            Self::new(artifact, bytes, limits, cancel, visitor)
        }
    }
    /// An inventory that only checks the artifact: it counts every unit against the unit limit and checks its
    /// span, as [`Inventory::new`] does, but hashes neither the artifact nor a unit and calls no visitor.
    ///
    /// # Errors
    ///
    /// As [`Inventory::new`]: the artifact exceeds a byte limit.
    pub fn counting(
        artifact: &'a str,
        bytes: &[u8],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        visitor: F,
    ) -> Result<Self> {
        Self::new_with(
            artifact,
            bytes,
            limits,
            cancel,
            visitor,
            InventoryMode::Count,
        )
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
        collector();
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
            mode: InventoryMode::References,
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
                        return groups.extend_run(span.clone(), 1, &mut self.budget);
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
                    #[expect(
                        clippy::indexing_slicing,
                        reason = "J-PERFORMANCE: by_path contains only appended syntax indices; binary search returns an existing slot or an insertion point before the appended slot"
                    )]
                    let at = match groups.by_path.binary_search_by(|&index| {
                        groups.syntax[index]
                            .0
                            .iter()
                            .map(String::as_str)
                            .cmp(typed.iter().copied())
                    }) {
                        Ok(index) => groups.by_path[index],
                        Err(index) => {
                            let at = groups.syntax.len();
                            if at >= MAX_GROUPS {
                                return Err(Error::limit(
                                    "syntax unit types of one grouped inventory",
                                ));
                            }
                            let bytes = typed.iter().fold(0usize, |bytes, part| {
                                bytes
                                    .saturating_add(size_of::<String>())
                                    .saturating_add(part.len())
                            });
                            self.budget.charge(bytes)?;
                            let key = typed.iter().map(|part| (*part).to_owned()).collect();
                            self.budget.push(&mut groups.syntax, (key, 0, None))?;
                            if let Err(error) = self.budget.push(&mut groups.by_path, at) {
                                groups.syntax.truncate(at);
                                return Err(error);
                            }
                            groups.by_path[index..].rotate_right(1);
                            at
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
        if self.mode == InventoryMode::Count {
            return Ok(());
        }
        let identity = (self.mode == InventoryMode::References).then(|| {
            referenced();
            unit_id(
                &self.identity,
                universe,
                occurrence.0,
                span.as_ref()
                    .map(|span| (span.start as u64, span.end as u64)),
                path.iter().copied(),
            )
        });
        let id = Id(identity.as_ref().map_or("", UnitId::as_str));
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
    if !source.is_empty()
        && let Some(groups) = &mut inventory.groups
    {
        let count = grouped_leaves(source, inventory.budget.cancel)?;
        let end = base
            .checked_add(source.len())
            .ok_or_else(|| Error::limit("lexical span"))?;
        return groups.extend_run(base..end, count, &mut inventory.budget);
    }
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

/// Count the contiguous partition without sending every scalar through the collector.
/// A backslash consumes one following scalar except at a line ending. Escaped
/// spaces do not start a space run. Carry the preceding byte across chunk boundaries.
pub(crate) fn grouped_leaves(text: &str, cancel: &dyn Cancellation) -> Result<u64> {
    let mut total = text.chars().count() as u64;
    let mut prev = 0;
    for chunk in text.as_bytes().chunks(64 * 1024) {
        check_cancel(cancel)?;
        // Without escapes each merge depends only on adjacent bytes. Count
        // those pairs independently, including the pair across chunks.
        if prev != b'\\' && !chunk.contains(&b'\\') {
            let merged = |left, right| {
                (matches!(left, b' ' | b'\t') && matches!(right, b' ' | b'\t'))
                    || (left == b'\r' && right == b'\n')
            };
            if let Some((&first, rest)) = chunk.split_first() {
                total -= u64::from(merged(prev, first));
                total -= chunk
                    .iter()
                    .zip(rest)
                    .filter(|&(&left, &right)| merged(left, right))
                    .count() as u64;
                prev = chunk.last().copied().unwrap_or(first);
            }
            continue;
        }
        for &byte in chunk {
            if prev == b'\\' && !matches!(byte, b'\r' | b'\n') {
                total -= 1;
                prev = 0;
                continue;
            }
            if (matches!(byte, b' ' | b'\t') && matches!(prev, b' ' | b'\t'))
                || (byte == b'\n' && prev == b'\r')
            {
                total -= 1;
            }
            prev = byte;
        }
    }
    Ok(total)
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

/// A writer stopped at this prefix; the complete product may be longer.
pub(crate) fn output_exceeded(observed: u64, allowed: u64) -> Error {
    Refusal {
        limit: "output_bytes",
        what: "serialized output bytes",
        observed,
        allowed,
        quantity: Quantity::Bytes,
        exact: false,
    }
    .record()
}

pub fn append(out: &mut Vec<u8>, bytes: &[u8], maximum: u64) -> Result<()> {
    let len = out
        .len()
        .checked_add(bytes.len())
        .filter(|n| *n as u64 <= maximum)
        .ok_or_else(|| {
            output_exceeded(
                (out.len() as u64).saturating_add(bytes.len() as u64),
                maximum,
            )
        })?;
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

#[cfg(all(test, debug_assertions, feature = "json"))]
mod reference_tests {
    use crate::{Context, Profile};
    use regen_core::unit_identity::unit_references;
    use regen_core::{NeverCancel, Result, contracts::Limits};

    /// A check of the artifact counts its units and builds no unit reference; a visit builds one for each.
    #[test]
    fn a_check_builds_no_unit_reference_and_a_visit_builds_one_for_each_unit() -> Result<()> {
        let (bytes, limits) = (br#"{"a":[1,2,"x"]}"#, Limits::bounded());
        let before = unit_references();
        crate::source_units_checked(
            Profile::Json,
            bytes,
            &Context::default(),
            false,
            "input",
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(unit_references(), before);
        let mut visited = 0;
        crate::source_units(Profile::Json, bytes, "input", &limits, &NeverCancel, |_| {
            visited += 1;
            Ok(())
        })?;
        assert!(visited > 0);
        assert_eq!(unit_references() - before, visited);
        Ok(())
    }
}

#[cfg(test)]
mod plain_path_tests {
    use super::*;
    use regen_core::NeverCancel;

    /// Every refusal of the budget is `limit_exceeded` with the reader's own words, and the thread's last
    /// refusal states the limit's name, the observed and the allowed quantity.
    #[test]
    fn each_budget_refusal_names_its_limit_and_both_quantities() -> Result<()> {
        let limits = Limits {
            memory_bytes: 1 << 20,
            ..Limits::bounded()
        };
        let plain = RunPath::Plain.limits(&limits);
        let mut budget = Budget::new(&plain, &NeverCancel, 1000)?;
        let _ = take_refusal();
        budget.charge_named(4096, "test storage")?;
        assert_eq!((budget.charged(), budget.peak()), (5096, 5096));
        budget.release(4096);
        assert_eq!((budget.charged(), budget.peak()), (1000, 5096));
        // The refusal a call returned: its error and the thread's recorded four parts.
        let refused = |result: Result<()>, what: &str| -> Result<Refusal> {
            let Err(error) = result else {
                return Err(Error::missing("an expected refusal"));
            };
            assert_eq!(
                (error.disposition, error.message.as_str()),
                (Disposition::LimitExceeded, what)
            );
            take_refusal().ok_or_else(|| Error::missing("a recorded refusal"))
        };
        let memory = refused(budget.charge_named(1 << 20, "test storage"), "test storage")?;
        assert_eq!(
            (memory.limit, memory.observed, memory.allowed, memory.exact),
            ("memory_bytes", 1000 + (1 << 20), 1 << 20, false)
        );
        // A refused charge is not kept.
        assert_eq!(budget.charged(), 1000);
        let depth = refused(budget.depth(65, "test depth"), "test depth")?;
        assert_eq!(
            (depth.limit, depth.observed, depth.allowed),
            ("depth", 65, 64)
        );
        budget.depth(64, "test depth")?;
        let scalar = refused(budget.scalar((1 << 18) + 1, "test scalar"), "test scalar")?;
        assert_eq!(
            (scalar.limit, scalar.allowed, scalar.fits(1 << 20)),
            ("scalar_bytes", 1 << 18, Some(true))
        );
        budget.expand(limits.expansion_nodes, "test expansion")?;
        let nodes = refused(budget.expand(1, "test expansion"), "test expansion")?;
        assert_eq!(
            (nodes.limit, nodes.quantity),
            ("expansion_nodes", Quantity::Nodes)
        );
        let alias = refused(budget.alias(33, "test alias"), "test alias")?;
        assert_eq!((alias.limit, alias.allowed), ("alias_depth", 32));
        let fields = refused(
            budget.fields(MAX_FIELDS_PER_RECORD + 1, "test fields"),
            "test fields",
        )?;
        assert_eq!((fields.limit, fields.observed), ("fields_per_record", 4097));
        budget.fields(MAX_FIELDS_PER_RECORD, "test fields")?;
        Ok(())
    }

    /// The ceiling on source units applies on the evidence path and not on the plain path; the limits of the plain
    /// path are parser budgets, never authored plan limits.
    #[test]
    fn units_are_counted_against_the_ceiling_on_the_evidence_path_only() -> Result<()> {
        let limits = Limits {
            units: 3,
            ..Limits::bounded()
        };
        let plain = RunPath::Plain.limits(&limits);
        assert!(plain.validate().is_err());
        plain.validate_parser_budget()?;
        assert_eq!(plain.unit_ceiling(), None);
        assert_eq!(
            Limits {
                units: limits.units,
                ..plain
            }
            .memory_bytes,
            limits.memory_bytes
        );
        let mut evidence = Budget::new(&limits, &NeverCancel, 0)?;
        let mut unbounded = Budget::new(&plain, &NeverCancel, 0)?;
        for ordinal in 0..3 {
            assert_eq!(evidence.unit()?, ordinal);
        }
        assert!(evidence.unit().is_err());
        for ordinal in 0..10 {
            assert_eq!(unbounded.unit()?, ordinal);
        }
        let maximum = regen_core::CommonContract::V2.max_limits().units;
        for units in [1_000_001, maximum] {
            let limits = Limits { units, ..limits };
            limits.validate()?;
            let mut budget = Budget::new(&limits, &NeverCancel, 0)?;
            budget.units = units - 1;
            assert_eq!(budget.unit()?, units - 1);
            assert!(budget.unit().is_err());
        }
        let above_contract = Limits {
            units: maximum + 1,
            ..limits
        };
        assert!(above_contract.validate().is_err());
        assert!(above_contract.validate_parser_budget().is_err());
        Ok(())
    }

    #[test]
    fn evidence_population_refuses_the_first_excess_unit_at_each_capacity() -> Result<()> {
        use regen_core::capacity::SiteCapacity;
        for (capacity, remedy) in [
            (SiteCapacity::BoundedV1, "--capacity large"),
            (SiteCapacity::LargeV1, "no named capacity admits it"),
        ] {
            let limits = capacity.format_limits();
            let evidence = RunPath::Evidence.limits(&limits);
            let mut budget = Budget::new(&evidence, &NeverCancel, 0)?;
            budget.units = limits.units - 1;
            assert_eq!(budget.unit()?, limits.units - 1);
            let error = budget
                .unit()
                .err()
                .ok_or_else(|| Error::missing("population refusal"))?;
            assert_eq!(error.disposition, Disposition::LimitExceeded);
            assert_eq!(error.message, "source unit population");
            let refusal = take_refusal().ok_or_else(|| Error::missing("a recorded refusal"))?;
            assert_eq!(
                (
                    refusal.limit,
                    refusal.observed,
                    refusal.allowed,
                    refusal.exact
                ),
                ("units", limits.units + 1, limits.units, false)
            );
            assert!(
                refusal
                    .population_remedy(&limits)
                    .is_some_and(|advice| advice.contains(remedy))
            );
        }
        Ok(())
    }

    #[test]
    fn grouped_counts_match_lexical_ranges_across_escapes_and_chunk_boundaries() -> Result<()> {
        let prefix = "x".repeat(64 * 1024 - 1);
        for suffix in [
            "\\\r\n", "\\\n", "\\Δ", "\\ \t ", " \t\t", "\r\n", "\\\\  ", "\\", "Δ\\é",
        ] {
            let text = format!("{prefix}{suffix}");
            let mut leaves = 0;
            lexical_ranges(&text, |_, _| {
                leaves += 1;
                Ok(())
            })?;
            assert_eq!(grouped_leaves(&text, &NeverCancel)?, leaves, "{suffix:?}");
        }
        Ok(())
    }

    #[test]
    fn occurrence_rows_preserve_locations_without_unit_identities() -> Result<()> {
        let limits = Limits::bounded();
        let bytes = b"abc";
        let digest = regen_core::sha256(bytes);
        let mut visited = Vec::new();
        #[cfg(debug_assertions)]
        let before = regen_core::unit_identity::unit_references();
        let mut inventory = Inventory::rows("input", bytes, &limits, &NeverCancel, |row| {
            assert_eq!(row.id.0, "");
            assert_eq!(row.path.first().map(|part| part.0), Some("part"));
            assert_eq!(row.universe, &Universe::TypedValues);
            let span = row.span.ok_or_else(|| Error::missing("source row span"))?;
            assert_eq!(span.artifact_id.0, "input");
            assert_eq!(span.sha256.0, digest);
            visited.push((row.occurrence.0, span.start, span.end));
            Ok(())
        })?;
        inventory.emit(Universe::TypedValues, Some(1..2), &["part"])?;
        inventory.emit(Universe::TypedValues, Some(1..2), &["part"])?;
        assert_eq!(visited, [(0, 1, 2), (1, 1, 2)]);
        #[cfg(debug_assertions)]
        assert_eq!(regen_core::unit_identity::unit_references(), before);
        Ok(())
    }

    #[test]
    fn grouped_syntax_coalesces_numbered_paths_in_first_occurrence_order() -> Result<()> {
        let limits = Limits::bounded();
        let mut groups = Vec::new();
        let mut inventory = Inventory::new("input", b"abc", &limits, &NeverCancel, |unit| {
            let path: Vec<_> = unit.path.iter().map(|part| part.0.to_owned()).collect();
            let span = unit.span.ok_or_else(|| Error::missing("group span"))?;
            groups.push((path.join("/"), span.start, span.end));
            Ok(())
        })?;
        inventory.begin_groups();
        inventory.emit(Universe::Syntax, Some(0..1), &["z", "ordinal", "0"])?;
        inventory.emit(Universe::Syntax, Some(1..2), &["a", "ordinal", "0"])?;
        inventory.emit(Universe::Syntax, Some(2..3), &["z", "ordinal", "1"])?;
        inventory.end_groups()?;
        assert_eq!(
            groups,
            [
                ("z/ordinal/units/2".to_owned(), 0, 3),
                ("a/ordinal/units/1".to_owned(), 1, 2),
            ]
        );
        Ok(())
    }

    /// A plain check reads with the format's reader alone, under the plain limits, and every conversion holds
    /// its document whole until a row format declares otherwise.
    #[cfg(feature = "json")]
    #[test]
    fn a_plain_check_counts_no_units_but_the_provider_holds_complete_artifacts() -> Result<()> {
        let limits = Limits {
            units: 2,
            ..Limits::bounded()
        };
        let context = crate::Context::default();
        let plain = RunPath::Plain.limits(&limits);
        #[cfg(debug_assertions)]
        let collectors = evidence_collectors();
        crate::check(
            crate::Profile::Json,
            b"[1,2,3,4]",
            &context,
            &plain,
            &NeverCancel,
        )?;
        #[cfg(debug_assertions)]
        assert_eq!(evidence_collectors(), collectors);
        // The same document is refused for its value count where the ceiling applies.
        assert!(
            crate::check(
                crate::Profile::Json,
                b"[1,2,3,4]",
                &context,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
        assert!(
            crate::check(crate::Profile::Json, b"[1,", &context, &plain, &NeverCancel).is_err()
        );
        // A row reader can stream even though the provider still holds both artifacts.
        for (mode, source, target, holding) in [
            (
                "csv-to-jsonl-checked",
                crate::Profile::Csv,
                crate::Profile::Jsonl,
                Holding::Tree,
            ),
            (
                "jsonl-to-csv-checked",
                crate::Profile::Jsonl,
                crate::Profile::Csv,
                Holding::Tree,
            ),
            (
                "csv-to-json-checked",
                crate::Profile::Csv,
                crate::Profile::Json,
                Holding::Tree,
            ),
            (
                "same-profile",
                crate::Profile::Json,
                crate::Profile::Json,
                Holding::Tree,
            ),
        ] {
            assert_eq!(crate::holding(mode, source, target), holding, "{mode}");
        }
        Ok(())
    }

    /// A parser's admission refused for its reservation keeps the length and the factor, so the command can say
    /// whether a larger budget admits the document; it is stated in four parts as well.
    #[test]
    fn a_refused_admission_says_whether_a_larger_budget_admits_it() -> Result<()> {
        let limits = Limits {
            memory_bytes: 1 << 20,
            ..Limits::bounded()
        };
        let _ = take_refused_admission();
        let bytes = vec![b'x'; 8192];
        assert!(admit(&bytes, &limits, 256, &NeverCancel).is_err());
        let refused =
            take_refused_admission().ok_or_else(|| Error::missing("a refused admission"))?;
        assert_eq!(
            (refused.fits(1 << 20), refused.fits(4 << 20)),
            (Some(false), Some(true))
        );
        let refusal = take_refusal().ok_or_else(|| Error::missing("a recorded refusal"))?;
        assert_eq!(
            (refusal.limit, refusal.observed, refusal.exact),
            ("memory_bytes", 8192 * 256 + 4096, true)
        );
        Ok(())
    }

    /// A stand-in for a streaming reader of a row format: it declares that it holds records, charges one record
    /// at a time and releases it once written, so its charge is one record whatever the row count.
    struct StandIn;
    impl StandIn {
        const HOLDING: Holding = Holding::Records;
        fn convert(rows: u64, row: usize, limits: &Limits) -> Result<u64> {
            let mut budget = Budget::new(limits, &NeverCancel, 0)?;
            for _ in 0..rows {
                budget.fields(24, "stand-in fields")?;
                budget.charge_named(row, "stand-in record")?;
                budget.unit()?;
                budget.release(row);
            }
            Ok(budget.peak())
        }
    }

    /// A row format that streams declares it: on the plain path the ceilings on total input, output, staging and
    /// records do not apply to it, and its charge stays one record; on the evidence path, and for a tree format
    /// on either path, every ceiling applies and is named.
    #[test]
    fn a_streaming_reader_declares_that_the_byte_and_record_ceilings_do_not_apply() -> Result<()> {
        let limits = Limits::bounded();
        let streamed = StandIn::HOLDING.ceilings(RunPath::Plain, &limits);
        assert_eq!(
            streamed,
            Ceilings {
                input: None,
                output: None,
                staging: None,
                records: None
            }
        );
        // More rows than the unit ceiling, in a budget of one record, and no evidence collector begun.
        let plain = RunPath::Plain.limits(&Limits {
            memory_bytes: 4096,
            ..limits
        });
        #[cfg(debug_assertions)]
        let collectors = evidence_collectors();
        assert_eq!(StandIn::convert(limits.units + 1, 4096, &plain)?, 4096);
        #[cfg(debug_assertions)]
        assert_eq!(evidence_collectors(), collectors);
        assert!(
            StandIn::convert(
                limits.units + 1,
                4096,
                &Limits {
                    memory_bytes: 4096,
                    ..limits
                }
            )
            .is_err()
        );
        for (holding, path) in [
            (Holding::Records, RunPath::Evidence),
            (Holding::Tree, RunPath::Plain),
            (Holding::Tree, RunPath::Evidence),
        ] {
            let ceilings = holding.ceilings(path, &limits);
            let named = |ceiling: Option<Ceiling>| ceiling.map(|c| (c.limit, c.allowed));
            assert_eq!(
                named(ceilings.input),
                Some(("stream_bytes", limits.stream_bytes))
            );
            assert_eq!(
                named(ceilings.output),
                Some(("output_bytes", limits.output_bytes))
            );
            assert_eq!(
                named(ceilings.staging),
                Some(("spool_bytes", limits.spool_bytes))
            );
            assert_eq!(
                named(ceilings.records),
                (path == RunPath::Evidence).then_some(("units", limits.units))
            );
        }
        let input = Holding::Tree
            .ceilings(RunPath::Plain, &limits)
            .input
            .ok_or_else(|| Error::missing("the input ceiling"))?;
        let _ = take_refusal();
        assert!(input.admit(limits.stream_bytes, "test input").is_ok());
        assert!(input.admit(limits.stream_bytes + 1, "test input").is_err());
        assert_eq!(
            take_refusal().map(|r| (r.limit, r.observed, r.allowed, r.exact)),
            Some((
                "stream_bytes",
                limits.stream_bytes + 1,
                limits.stream_bytes,
                true
            ))
        );
        Ok(())
    }
}
