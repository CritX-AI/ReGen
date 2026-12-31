// SPDX-License-Identifier: Apache-2.0
//! The records of one conversion in their two forms.
//!
//! The per-unit form states every unit in full: `DispositionRecord[]` and a `ProvenanceMap`, each
//! `UnitRef` with its identity, span and path. The compact form states each unit once, as a row of a
//! unit table (`regen.source-units.compact/2`, one table for the source and one for the output), and
//! refers to it by occurrence from the dispositions (`regen.dispositions.compact/2`) and the provenance
//! (`regen.provenance.compact/1`). Reasons, artifacts and the operation are stated once a record.
//!
//! The two forms say the same: [`expand_dispositions`], [`expand_provenance`] and [`expand_units`]
//! write, from the compact records alone, the bytes the per-unit form has. A reader that wants rows
//! reads either form with [`dispositions`] and [`provenance`], one row at a time.
//!
//! What a digest binds: the digest of a record binds the bytes of the form it was written in. A
//! per-unit record is a function of the compact dispositions (or provenance) and the two unit tables,
//! so those three digests together bind what one per-unit digest binds.
use crate::{
    ArtifactStorage, Error, Result,
    contracts::*,
    unit_identity::{self, OccurrenceRef},
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::io::Write;

pub const UNITS_FORMAT: &str = "regen.source-units.compact/2";
pub const DISPOSITIONS_FORMAT: &str = "regen.dispositions.compact/2";
pub const PROVENANCE_FORMAT: &str = "regen.provenance.compact/1";
/// The roles of the two unit tables a compact run declares beside its dispositions and provenance.
pub const SOURCE_UNITS_ROLE: &str = "source-unit-table";
pub const OUTPUT_UNITS_ROLE: &str = "output-unit-table";
/// The marker and dictionary rows before the unit rows of each carrier.
const UNITS_HEADER: usize = 3;
const DISPOSITIONS_HEADER: usize = 5;
const PROVENANCE_HEADER: usize = 7;

fn within_artifact(start: u64, end: u64, bytes: u64) -> bool {
    start <= end && end <= bytes
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(1)]
fn admitted_span_has_a_bounded_length() {
    let (start, end, bytes) = (kani::any(), kani::any(), kani::any());
    let admitted = within_artifact(start, end, bytes);
    assert!(
        admitted
            == end
                .checked_sub(start)
                .is_some_and(|len| { bytes.checked_sub(start).is_some_and(|room| len <= room) })
    );
    if admitted {
        assert!(start + (end - start) == end);
        kani::cover!(
            end == u64::MAX && start == end,
            "empty span at the boundary"
        );
    }
    kani::cover!(bytes < u64::MAX && end == bytes + 1, "first byte outside");
}

fn bad(message: impl Into<String>) -> Error {
    Error::invalid("compact_record", message)
}
fn decode<'a, T: Deserialize<'a>>(raw: &'a RawValue, what: &str) -> Result<T> {
    serde_json::from_str(raw.get()).map_err(|error| bad(format!("{what}: {error}")))
}
fn write(out: &mut dyn Write, bytes: &[u8]) -> Result<()> {
    out.write_all(bytes)
        .map_err(|error| Error::limit(format!("expanded record sink: {error}")))
}
fn json(out: &mut dyn Write, value: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer(out, value)
        .map_err(|error| Error::limit(format!("expanded record sink: {error}")))
}
// Check the wire cardinality before collecting another element.
pub(crate) struct Limited<T, const N: usize>(pub(crate) Vec<T>);
impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for Limited<T, N> {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Seq<T, const N: usize>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> serde::de::Visitor<'de> for Seq<T, N> {
            type Value = Limited<T, N>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "at most {N} items")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while values.len() < N {
                    if let Some(v) = seq.next_element()? {
                        values.push(v);
                    } else {
                        return Ok(Limited(values));
                    }
                }
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(format_args!(
                        "more than {N} items"
                    )));
                }
                Ok(Limited(values))
            }
        }
        de.deserialize_seq(Seq::<T, N>(std::marker::PhantomData))
    }
}
impl<T, const N: usize> IntoIterator for Limited<T, N> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
/// The rows of a record that is one JSON array, each still as it was written. One row states
/// one unit and a carrier adds its header rows; a record with more is a limit refusal that
/// names the role, the rows it has, the limit and the remedy.
fn rows<'a>(bytes: &'a [u8], limits: &Limits, what: &str) -> Result<Vec<&'a RawValue>> {
    struct BoundedRows<'c>(u64, &'c std::cell::Cell<Option<u64>>);
    impl<'de> serde::de::Visitor<'de> for BoundedRows<'_> {
        type Value = Vec<&'de RawValue>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a bounded array of record rows")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = seq.next_element()? {
                if rows.len() as u64 == self.0 {
                    // Count the rest without keeping it, so that the refusal states the size.
                    let mut attempted = self.0 + 1;
                    while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                        attempted += 1;
                    }
                    self.1.set(Some(attempted));
                    return Err(serde::de::Error::custom("record row limit exceeded"));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }
    if bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit(format!("{what} record bytes")));
    }
    let header = match what {
        "dispositions" => DISPOSITIONS_HEADER,
        "provenance" => PROVENANCE_HEADER,
        _ => UNITS_HEADER,
    } as u64;
    let maximum = limits.units.saturating_add(header);
    let exceeded = std::cell::Cell::new(None);
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let rows = serde::Deserializer::deserialize_seq(&mut de, BoundedRows(maximum, &exceeded))
        .map_err(|e| match exceeded.get() {
            Some(attempted) => Error::limit(format!(
                "{what} has {attempted} rows; limit {maximum} ({} units and {header} header rows); {}",
                limits.units,
                crate::capacity::admitting_format_population(limits,attempted-header,true)
            )),
            None => bad(format!("{what}: {e}")),
        })?;
    de.end().map_err(|e| bad(format!("{what}: {e}")))?;
    Ok(rows)
}
/// Whether a dispositions or provenance record is in the compact form: an array that opens with its marker.
pub fn is_compact(bytes: &[u8]) -> bool {
    let mut rest = bytes.iter().filter(|byte| !byte.is_ascii_whitespace());
    rest.next() == Some(&b'[') && rest.next() == Some(&b'"')
}
fn marker(rows: &[&RawValue], header: usize, format: &str, what: &str) -> Result<()> {
    if rows.len() < header || decode::<&str>(rows[0], what).ok() != Some(format) {
        return Err(bad(format!("{what} is not a complete {format} record")));
    }
    Ok(())
}

/// One unit as a record states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub universe: Universe,
    pub occurrence: u64,
    pub span: Option<(u64, u64)>,
    pub path: Vec<String>,
}
type UnitRow = (u8, u64, Option<[u64; 2]>, Limited<String, 64>);
type CheckedUnitRow = (u8, u64, Option<[u64; 2]>, PathBounds);
/// Validate discarded path text without retaining its decoded strings.
struct PathBounds(bool);
struct PathPart(bool);
impl<'de> Deserialize<'de> for PathPart {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct TextBound;
        impl serde::de::Visitor<'_> for TextBound {
            type Value = PathPart;
            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("unit path text")
            }
            fn visit_str<E: serde::de::Error>(
                self,
                value: &str,
            ) -> std::result::Result<Self::Value, E> {
                Ok(PathPart(
                    value.len() <= 16_384 || value.chars().count() <= 16_384,
                ))
            }
        }
        de.deserialize_str(TextBound)
    }
}
impl<'de> serde::de::Visitor<'de> for PathBounds {
    type Value = Self;
    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("at most 64 items")
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut valid = true;
        for _ in 0..64 {
            let Some(PathPart(within)) = seq.next_element()? else {
                return Ok(Self(valid));
            };
            valid &= within;
        }
        if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
            return Err(serde::de::Error::custom("more than 64 items"));
        }
        Ok(Self(valid))
    }
}
impl<'de> Deserialize<'de> for PathBounds {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        de.deserialize_seq(Self(true))
    }
}
/// The row of a unit table that states `unit`.
pub fn unit_row<'a>(unit: &'a UnitRef<'a>) -> impl serde::Serialize + 'a {
    struct Path<'a>(&'a [&'a Text<'a>]);
    impl serde::Serialize for Path<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            serializer.collect_seq(self.0.iter().map(|part| part.0))
        }
    }
    (
        unit_identity::universe_code(*unit.universe),
        unit.occurrence.0,
        unit.span.map(|span| [span.start, span.end]),
        Path(unit.path),
    )
}
/// The reference to `unit` from a record whose artifact dictionary holds one artifact.
pub fn reference(unit: &UnitRef<'_>) -> OccurrenceRef {
    OccurrenceRef {
        owner: 0,
        universe: *unit.universe,
        occurrence: unit.occurrence.0,
    }
}

/// The units of one artifact (`regen.source-units.compact/2`), found by occurrence.
pub struct UnitTable<'a> {
    owner: ArtifactStorage,
    version: String,
    identity: String,
    rows: Vec<&'a RawValue>,
    /// Validated universe per row, so a lookup need not decode the path again.
    codes: Vec<u8>,
    /// Row by universe and occurrence, for a table whose rows are not its occurrences in order.
    sparse: Option<std::collections::BTreeMap<(u8, u64), usize>>,
}
impl std::fmt::Debug for UnitTable<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("UnitTable")
            .field("owner", &self.owner.id())
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}
impl<'a> UnitTable<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        let mut rows = rows(bytes, limits, "unit table")?;
        marker(&rows, UNITS_HEADER, UNITS_FORMAT, "unit table")?;
        let owner: ArtifactStorage = decode(rows[1], "unit table owner")?;
        owner.validate()?;
        let version: String = decode(rows[2], "unit table universe version")?;
        let identity = unit_identity::artifact_identity(owner.id(), owner.digest(), &version);
        rows.drain(..UNITS_HEADER);
        if !crate::valid_version(&version) {
            return Err(bad("unit table universe version"));
        }
        let mut codes = Vec::with_capacity(rows.len());
        let mut sparse = None;
        for (at, row) in rows.iter().enumerate() {
            let (code, occurrence, span, PathBounds(path_ok)): CheckedUnitRow =
                decode(row, "unit row")?;
            if unit_identity::universe_from_code(code).is_none() {
                return Err(bad("unknown universe code"));
            }
            if span.is_some_and(|[start, end]| !within_artifact(start, end, owner.len()))
                || occurrence > 9_007_199_254_740_991
                || !path_ok
            {
                return Err(bad("a unit row lies outside its artifact"));
            }
            // Generated rows are dense. Only allocate an index when the first row
            // breaks that ordering; the earlier rows already state their keys.
            if occurrence != at as u64 && sparse.is_none() {
                sparse = Some(
                    codes
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(i, code)| ((code, i as u64), i))
                        .collect::<std::collections::BTreeMap<_, _>>(),
                );
            }
            if let Some(index) = &mut sparse
                && index.insert((code, occurrence), at).is_some()
            {
                return Err(bad("a unit table states one occurrence twice"));
            }
            codes.push(code);
        }
        Ok(Self {
            owner,
            version,
            identity,
            rows,
            codes,
            sparse,
        })
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn owner(&self) -> &ArtifactStorage {
        &self.owner
    }
    fn decoded(&self, at: usize) -> Result<Unit> {
        let raw = self.rows.get(at).ok_or_else(|| bad("unit table index"))?;
        let (code, occurrence, span, path): UnitRow = decode(raw, "unit row")?;
        let universe =
            unit_identity::universe_from_code(code).ok_or_else(|| bad("unknown universe code"))?;
        Ok(Unit {
            universe,
            occurrence,
            span: span.map(|[start, end]| (start, end)),
            path: path.0,
        })
    }
    /// Every unit in the order of the table.
    pub fn units(&self) -> impl Iterator<Item = Result<Unit>> + '_ {
        (0..self.rows.len()).map(|at| self.decoded(at))
    }
    fn index_of(&self, universe: Universe, occurrence: u64) -> Option<usize> {
        let code = unit_identity::universe_code(universe);
        match &self.sparse {
            Some(index) => index.get(&(code, occurrence)).copied(),
            None => usize::try_from(occurrence)
                .ok()
                .filter(|&at| self.codes.get(at) == Some(&code)),
        }
    }
    /// The unit a reference names.
    pub fn unit(&self, universe: Universe, occurrence: u64) -> Result<Unit> {
        let at = self
            .index_of(universe, occurrence)
            .ok_or_else(|| bad("a record refers to a unit its table does not state"))?;
        self.decoded(at)
    }
    /// The whole artifact as a span: the selector of a unit that owns no interval.
    fn whole(&self) -> (u64, u64) {
        (0, self.owner.len())
    }
    /// `unit` as the `UnitRef` the per-unit form states, with its recomputed identity.
    fn write_unit(&self, unit: &Unit, out: &mut dyn Write) -> Result<()> {
        let id = unit_identity::unit_id(
            &self.identity,
            unit.universe,
            unit.occurrence,
            unit.span,
            unit.path.iter().map(String::as_str),
        );
        let (artifact, digest) = (Id(self.owner.id()), Digest(self.owner.digest()));
        let span = unit.span.map(|(start, end)| Span {
            artifact_id: &artifact,
            sha256: &digest,
            start,
            end,
        });
        let texts: Vec<Text<'_>> = unit.path.iter().map(|part| Text(part)).collect();
        let path: Vec<&Text<'_>> = texts.iter().collect();
        unit_identity::referenced();
        json(
            out,
            &UnitRef {
                id: &Id(id.as_str()),
                universe: &unit.universe,
                universe_version: &Version(&self.version),
                span: span.as_ref(),
                occurrence: &Count(unit.occurrence),
                path: &path,
            },
        )
    }
    fn write_span(&self, (start, end): (u64, u64), out: &mut dyn Write) -> Result<()> {
        json(
            out,
            &Span {
                artifact_id: &Id(self.owner.id()),
                sha256: &Digest(self.owner.digest()),
                start,
                end,
            },
        )
    }
}
/// The unit tables of the two artifacts of one conversion.
#[derive(Debug)]
pub struct Tables<'a> {
    pub source: UnitTable<'a>,
    pub output: UnitTable<'a>,
}
impl<'a> Tables<'a> {
    pub fn parse(source: &'a [u8], output: &'a [u8], limits: &Limits) -> Result<Self> {
        // A limit refusal names the table's role.
        let parse = |bytes, role: &str| {
            UnitTable::parse(bytes, limits).map_err(|mut e| {
                if e.code == "limit_exceeded" {
                    e.message = e.message.replacen("unit table", role, 1);
                }
                e
            })
        };
        Ok(Self {
            source: parse(source, SOURCE_UNITS_ROLE)?,
            output: parse(output, OUTPUT_UNITS_ROLE)?,
        })
    }
}
/// The table of each artifact a record's dictionary names, in dictionary order.
fn owners<'t, 'a>(
    dictionary: &RawValue,
    tables: &[&'t UnitTable<'a>],
    version: &str,
) -> Result<Vec<&'t UnitTable<'a>>> {
    let named: Limited<ArtifactStorage, 1024> = decode(dictionary, "artifact dictionary")?;
    named
        .0
        .iter()
        .map(|artifact| {
            artifact.validate()?;
            tables
                .iter()
                .copied()
                .find(|table| {
                    table.version == version && artifact.with_view(|view| table.owner.matches(view))
                })
                .ok_or_else(|| {
                    bad(format!(
                        "no unit table of {} accompanies the record",
                        artifact.id()
                    ))
                })
        })
        .collect()
}
fn referred<'t>(
    reference: OccurrenceRef,
    owners: &[&'t UnitTable<'_>],
) -> Result<(&'t UnitTable<'t>, Unit)> {
    let table = owners
        .get(reference.owner)
        .copied()
        .ok_or_else(|| bad("a reference names an artifact outside its dictionary"))?;
    Ok((table, table.unit(reference.universe, reference.occurrence)?))
}

/// What became of one unit, as either form of a dispositions record states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disposed {
    pub unit: Unit,
    pub disposition: String,
    pub outputs: Vec<Unit>,
    /// The id of the policy the disposition was taken under.
    pub policy: Option<String>,
    pub reason: String,
}
#[derive(Deserialize)]
struct WireSpan {
    start: u64,
    end: u64,
}
#[derive(Deserialize)]
struct WireUnit {
    universe: Universe,
    #[serde(default)]
    span: Option<WireSpan>,
    #[serde(default)]
    occurrence: u64,
    #[serde(default)]
    path: Vec<String>,
}
impl From<WireUnit> for Unit {
    fn from(unit: WireUnit) -> Self {
        Self {
            universe: unit.universe,
            occurrence: unit.occurrence,
            span: unit.span.map(|span| (span.start, span.end)),
            path: unit.path,
        }
    }
}
#[derive(Deserialize)]
struct WirePolicy {
    id: String,
}
#[derive(Deserialize)]
struct WireDisposed {
    unit: WireUnit,
    disposition: String,
    #[serde(default)]
    outputs: Vec<WireUnit>,
    #[serde(default)]
    policy: Option<WirePolicy>,
    #[serde(default)]
    reason: String,
}
type DispositionRow<'a> = (
    OccurrenceRef,
    String,
    Limited<OccurrenceRef, 1024>,
    Option<&'a RawValue>,
    usize,
);

/// Read a dispositions record in either form, one row at a time; the count of rows is returned. A
/// compact record is read with the unit tables that accompany it.
pub fn dispositions(
    bytes: &[u8],
    tables: Option<&Tables<'_>>,
    limits: &Limits,
    mut visit: impl FnMut(Disposed) -> Result<()>,
) -> Result<u64> {
    let rows = rows(bytes, limits, "dispositions")?;
    if !is_compact(bytes) {
        for row in &rows {
            let row: WireDisposed = decode(row, "disposition record")?;
            visit(Disposed {
                unit: row.unit.into(),
                disposition: row.disposition,
                outputs: row.outputs.into_iter().map(Unit::from).collect(),
                policy: row.policy.map(|policy| policy.id),
                reason: row.reason,
            })?;
        }
        return Ok(rows.len() as u64);
    }
    let tables = tables
        .ok_or_else(|| bad("a compact dispositions record is read with its two unit tables"))?;
    marker(
        &rows,
        DISPOSITIONS_HEADER,
        DISPOSITIONS_FORMAT,
        "dispositions",
    )?;
    let version: String = decode(rows[1], "universe version")?;
    let (sources, outputs) = (
        owners(rows[2], &[&tables.source], &version)?,
        owners(rows[3], &[&tables.output], &version)?,
    );
    let reasons: Vec<String> = decode(rows[4], "reasons")?;
    for row in &rows[DISPOSITIONS_HEADER..] {
        let (source, disposition, targets, policy, reason): DispositionRow<'_> =
            decode(row, "disposition row")?;
        let policy = policy
            .filter(|policy| policy.get() != "null")
            .map(|policy| decode::<WirePolicy>(policy, "policy"))
            .transpose()?;
        visit(Disposed {
            unit: referred(source, &sources)?.1,
            disposition,
            outputs: targets
                .into_iter()
                .map(|target| referred(target, &outputs).map(|(_, unit)| unit))
                .collect::<Result<_>>()?,
            policy: policy.map(|policy| policy.id),
            reason: reasons
                .get(reason)
                .cloned()
                .ok_or_else(|| bad("a reason index lies outside its dictionary"))?,
        })?;
    }
    Ok((rows.len() - DISPOSITIONS_HEADER) as u64)
}
/// Write the per-unit form (`DispositionRecord[]`) of a compact dispositions record.
pub fn expand_dispositions(
    bytes: &[u8],
    tables: &Tables<'_>,
    limits: &Limits,
    out: &mut dyn Write,
) -> Result<()> {
    let rows = rows(bytes, limits, "dispositions")?;
    marker(
        &rows,
        DISPOSITIONS_HEADER,
        DISPOSITIONS_FORMAT,
        "dispositions",
    )?;
    let version: String = decode(rows[1], "universe version")?;
    let (sources, outputs) = (
        owners(rows[2], &[&tables.source], &version)?,
        owners(rows[3], &[&tables.output], &version)?,
    );
    let reasons: Vec<&RawValue> = decode(rows[4], "reasons")?;
    write(out, b"[")?;
    for (at, row) in rows[DISPOSITIONS_HEADER..].iter().enumerate() {
        let (source, disposition, targets, policy, reason): DispositionRow<'_> =
            decode(row, "disposition row")?;
        if at > 0 {
            write(out, b",")?;
        }
        write(out, b"{\"unit\":")?;
        let (table, unit) = referred(source, &sources)?;
        table.write_unit(&unit, out)?;
        write(out, b",\"disposition\":")?;
        json(out, &disposition)?;
        write(out, b",\"outputs\":[")?;
        for (index, target) in targets.into_iter().enumerate() {
            if index > 0 {
                write(out, b",")?;
            }
            let (table, unit) = referred(target, &outputs)?;
            table.write_unit(&unit, out)?;
        }
        write(out, b"],\"policy\":")?;
        write(out, policy.map_or("null", RawValue::get).as_bytes())?;
        write(out, b",\"reason\":")?;
        write(
            out,
            reasons
                .get(reason)
                .ok_or_else(|| bad("a reason index lies outside its dictionary"))?
                .get()
                .as_bytes(),
        )?;
        write(out, b"}")?;
    }
    write(out, b"]")
}
/// Write the per-unit form (`UnitRef[]`) of a unit table.
pub fn expand_units(table: &UnitTable<'_>, out: &mut dyn Write) -> Result<()> {
    write(out, b"[")?;
    for (at, unit) in table.units().enumerate() {
        if at > 0 {
            write(out, b",")?;
        }
        table.write_unit(&unit?, out)?;
    }
    write(out, b"]")
}

/// A location of a compact provenance record: a unit, a bare span with its pointer, or an unknown with its reason.
enum Place {
    Unit(OccurrenceRef),
    Span(usize, u64, u64, Option<String>),
    Unknown(usize, usize),
}
impl Place {
    /// A string is a unit reference, four members a span, two an unknown.
    fn read(raw: &RawValue) -> Result<Self> {
        if raw.get().starts_with('"') {
            return Ok(Self::Unit(decode(raw, "location")?));
        }
        match raw.get().bytes().filter(|byte| *byte == b',').count() {
            1 => decode::<(usize, usize)>(raw, "unknown location")
                .map(|(owner, reason)| Self::Unknown(owner, reason)),
            _ => decode::<(usize, u64, u64, Option<String>)>(raw, "span location")
                .map(|(owner, start, end, pointer)| Self::Span(owner, start, end, pointer)),
        }
    }
}
type EdgeRow<'a> = (
    &'a RawValue,
    Limited<&'a RawValue, 1024>,
    ProvenanceEdgeRelation,
    usize,
    usize,
);
/// The implementation an operation binding names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Implementation {
    pub adapter_id: String,
    pub version: String,
    pub package_sha256: String,
}
#[derive(Deserialize)]
struct WireOperation {
    implementation: Implementation,
}
#[derive(Deserialize)]
struct WireEdgeUnit {
    universe: Universe,
}
#[derive(Deserialize)]
struct WireEdgeOutput {
    #[serde(default)]
    unit: Option<WireEdgeUnit>,
}
#[derive(Deserialize)]
struct WireEdge {
    output: WireEdgeOutput,
    operation: WireOperation,
}
#[derive(Deserialize)]
struct WireProvenance<'a> {
    #[serde(borrow)]
    edges: Vec<&'a RawValue>,
}

/// Read a provenance record in either form: `visit` receives, for each edge, the universe of the unit its
/// output names (where it names one). The implementation of the first edge's operation is returned.
pub fn provenance(
    bytes: &[u8],
    tables: Option<&Tables<'_>>,
    limits: &Limits,
    mut visit: impl FnMut(Option<Universe>) -> Result<()>,
) -> Result<Option<Implementation>> {
    if bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit("provenance record bytes"));
    }
    if !is_compact(bytes) {
        let record: WireProvenance<'_> =
            serde_json::from_slice(bytes).map_err(|error| bad(format!("provenance: {error}")))?;
        let mut implementation = None;
        for (at, edge) in record.edges.iter().enumerate() {
            let edge: WireEdge = decode(edge, "provenance edge")?;
            if at == 0 {
                implementation = Some(edge.operation.implementation);
            }
            visit(edge.output.unit.map(|unit| unit.universe))?;
        }
        return Ok(implementation);
    }
    let tables = tables
        .ok_or_else(|| bad("a compact provenance record is read with its two unit tables"))?;
    let rows = rows(bytes, limits, "provenance")?;
    marker(&rows, PROVENANCE_HEADER, PROVENANCE_FORMAT, "provenance")?;
    let version: String = decode(rows[1], "universe version")?;
    let outputs = owners(rows[4], &[&tables.output], &version)?;
    let operations: Vec<WireOperation> = decode(rows[5], "operations")?;
    let mut implementation = None;
    for (at, row) in rows[PROVENANCE_HEADER..].iter().enumerate() {
        let (output, _, _, operation, _): EdgeRow<'_> = decode(row, "provenance row")?;
        if at == 0 {
            implementation = Some(
                operations
                    .get(operation)
                    .ok_or_else(|| bad("an operation index lies outside its dictionary"))?
                    .implementation
                    .clone(),
            );
        }
        visit(match Place::read(output)? {
            Place::Unit(reference) => Some(referred(reference, &outputs)?.1.universe),
            _ => None,
        })?;
    }
    Ok(implementation)
}
fn write_place(
    place: Place,
    owners: &[&UnitTable<'_>],
    reasons: &[&RawValue],
    out: &mut dyn Write,
) -> Result<()> {
    let owner = |at: usize| {
        owners
            .get(at)
            .copied()
            .ok_or_else(|| bad("a location names an artifact outside its dictionary"))
    };
    match place {
        Place::Unit(reference) => {
            let (table, unit) = referred(reference, owners)?;
            write(out, b"{\"kind\":\"known\",\"selector\":{\"span\":")?;
            table.write_span(unit.span.unwrap_or(table.whole()), out)?;
            write(out, b",\"json_pointer\":null},\"unit\":")?;
            table.write_unit(&unit, out)?;
            write(out, b"}")
        }
        Place::Span(at, start, end, pointer) => {
            let table = owner(at)?;
            if !within_artifact(start, end, table.owner.len()) {
                return Err(bad("a location lies outside its artifact"));
            }
            write(out, b"{\"kind\":\"known\",\"selector\":{\"span\":")?;
            table.write_span((start, end), out)?;
            write(out, b",\"json_pointer\":")?;
            json(out, &pointer)?;
            write(out, b"},\"unit\":null}")
        }
        Place::Unknown(at, reason) => {
            write(out, b"{\"kind\":\"unknown\",\"artifact_id\":")?;
            json(out, &owner(at)?.owner.id())?;
            write(out, b",\"reason\":")?;
            write(
                out,
                reasons
                    .get(reason)
                    .ok_or_else(|| bad("a reason index lies outside its dictionary"))?
                    .get()
                    .as_bytes(),
            )?;
            write(out, b"}")
        }
    }
}
/// Write the per-unit form (`ProvenanceMap`) of a compact provenance record.
pub fn expand_provenance(
    bytes: &[u8],
    tables: &Tables<'_>,
    limits: &Limits,
    out: &mut dyn Write,
) -> Result<()> {
    let rows = rows(bytes, limits, "provenance")?;
    marker(&rows, PROVENANCE_HEADER, PROVENANCE_FORMAT, "provenance")?;
    let version: String = decode(rows[1], "universe version")?;
    let (sources, outputs) = (
        owners(rows[3], &[&tables.source], &version)?,
        owners(rows[4], &[&tables.output], &version)?,
    );
    let (operations, reasons): (Vec<&RawValue>, Vec<&RawValue>) =
        (decode(rows[5], "operations")?, decode(rows[6], "reasons")?);
    write(
        out,
        b"{\"format\":\"regen.provenance/1\",\"invocation_sha256\":",
    )?;
    write(out, rows[2].get().as_bytes())?;
    write(out, b",\"edges\":[")?;
    for (at, row) in rows[PROVENANCE_HEADER..].iter().enumerate() {
        let (output, contributors, relation, operation, reason): EdgeRow<'_> =
            decode(row, "provenance row")?;
        if at > 0 {
            write(out, b",")?;
        }
        write(out, b"{\"output\":")?;
        write_place(Place::read(output)?, &outputs, &reasons, out)?;
        write(out, b",\"sources\":[")?;
        for (index, contributor) in contributors.into_iter().enumerate() {
            if index > 0 {
                write(out, b",")?;
            }
            write_place(Place::read(contributor)?, &sources, &reasons, out)?;
        }
        write(out, b"],\"relation\":")?;
        json(out, &relation)?;
        write(out, b",\"operation\":")?;
        write(
            out,
            operations
                .get(operation)
                .ok_or_else(|| bad("an operation index lies outside its dictionary"))?
                .get()
                .as_bytes(),
        )?;
        write(out, b",\"reason\":")?;
        write(
            out,
            reasons
                .get(reason)
                .ok_or_else(|| bad("a reason index lies outside its dictionary"))?
                .get()
                .as_bytes(),
        )?;
        write(out, b"}")?;
    }
    write(out, b"]}")
}

/// The row at `at`, or a refusal naming the record.
#[cfg(feature = "evidence-zip")]
fn row<'a>(rows: &[&'a RawValue], at: usize, what: &str) -> Result<&'a RawValue> {
    rows.get(at)
        .copied()
        .ok_or_else(|| bad(format!("{what} is not a complete record")))
}
/// The number of entries of a reason dictionary, refused if empty or a reason is too long.
#[cfg(feature = "evidence-zip")]
fn reason_count(raw: &RawValue) -> Result<usize> {
    let Limited(a): Limited<String, 4096> = decode(raw, "reasons")?;
    if a.is_empty() || a.iter().any(|s| s.chars().count() > 16_384) {
        return Err(bad("reason dictionary"));
    }
    Ok(a.len())
}
/// The row of the table a reference names, refused with `why` if it names none.
#[cfg(feature = "evidence-zip")]
fn row_of(r: OccurrenceRef, owners: &[&UnitTable<'_>], why: &str) -> Result<usize> {
    owners
        .get(r.owner)
        .and_then(|table| table.index_of(r.universe, r.occurrence))
        .ok_or_else(|| bad(why))
}
/// Every source unit has exactly one disposition row, each naming known reasons and targets.
#[cfg(feature = "evidence-zip")]
fn validate_dispositions(tables: &Tables<'_>, ds: &[&RawValue]) -> Result<()> {
    if ds.len() - DISPOSITIONS_HEADER != tables.source.len() {
        return Err(bad("disposition population"));
    }
    let version: String = decode(row(ds, 1, "dispositions")?, "universe version")?;
    let sources = owners(row(ds, 2, "dispositions")?, &[&tables.source], &version)?;
    let outputs = owners(row(ds, 3, "dispositions")?, &[&tables.output], &version)?;
    let reasons = reason_count(row(ds, 4, "dispositions")?)?;
    let mut seen = vec![false; tables.source.len()];
    for raw in ds.iter().skip(DISPOSITIONS_HEADER) {
        let (source, outcome, targets, policy, reason): DispositionRow<'_> =
            decode(raw, "disposition row")?;
        if !matches!(
            outcome.as_str(),
            "mapped" | "consumed" | "passthrough" | "excluded" | "failed" | "unknown"
        ) {
            return Err(bad("invalid disposition"));
        }
        if let Some(raw) = policy {
            let b: crate::BindingStorage = decode(raw, "policy")?;
            b.validate()?;
        }
        if reason >= reasons {
            return Err(bad("disposition reason"));
        }
        let at = row_of(source, &sources, "disposition owner")?;
        if seen
            .get_mut(at)
            .is_none_or(|seen| std::mem::replace(seen, true))
        {
            return Err(bad("disposition population"));
        }
        for target in targets {
            row_of(target, &outputs, "target index")?;
        }
    }
    Ok(())
}
/// Every output unit is the location of an edge of its own, or lies within the span of a single
/// edge on the stage's output (a grouped record covers deeper values with their container's or
/// the whole output's span). Spans of several edges are never combined. A unit without a span
/// is covered only by an edge spanning the whole output.
#[cfg(feature = "evidence-zip")]
fn validate_provenance(tables: &Tables<'_>, ps: &[&RawValue]) -> Result<String> {
    let version: String = decode(row(ps, 1, "provenance")?, "universe version")?;
    let invocation: String = decode(row(ps, 2, "provenance")?, "invocation")?;
    let src = owners(row(ps, 3, "provenance")?, &[&tables.source], &version)?;
    let dst = owners(row(ps, 4, "provenance")?, &[&tables.output], &version)?;
    let Limited(ops): Limited<WireOperation, 16> = decode(row(ps, 5, "provenance")?, "operations")?;
    if !crate::valid_digest(&invocation) || ops.is_empty() {
        return Err(bad("operation dictionary"));
    }
    let reasons = reason_count(row(ps, 6, "provenance")?)?;
    let place =
        |raw: &RawValue, owners: &[&UnitTable<'_>], why: &str| -> Result<(Place, Option<usize>)> {
            let place = Place::read(raw)?;
            let at = match &place {
                Place::Unit(r) => Some(row_of(*r, owners, why)?),
                Place::Span(owner, start, end, pointer) => {
                    if owners
                        .get(*owner)
                        .is_none_or(|t| !within_artifact(*start, *end, t.owner.len()))
                        || pointer.as_ref().is_some_and(|s| s.chars().count() > 4096)
                    {
                        return Err(bad("edge span"));
                    }
                    None
                }
                Place::Unknown(o, r) => {
                    if *o >= owners.len() || *r >= reasons {
                        return Err(bad("unknown origin or reason"));
                    }
                    None
                }
            };
            Ok((place, at))
        };
    let mut covered = vec![false; tables.output.len()];
    let mut spans = Vec::new();
    for raw in ps.iter().skip(PROVENANCE_HEADER) {
        let (output, inputs, _, op, reason): EdgeRow<'_> = decode(raw, "provenance edge row")?;
        if op >= ops.len() || reason >= reasons {
            return Err(bad("edge dictionary index"));
        }
        match place(output, &dst, "edge owner")? {
            (_, Some(at)) => *covered.get_mut(at).ok_or_else(|| bad("edge owner"))? = true,
            (Place::Span(_, start, end, _), None) => spans.push((start, end)),
            _ => (),
        }
        for i in inputs {
            place(i, &src, "edge source index")?;
        }
    }
    // Sorted by start, with the furthest end of any single edge starting at or before each:
    // a unit lies within one edge exactly when that edge's end reaches the unit's end.
    let whole = (0, tables.output.owner.len());
    if !spans.contains(&whole) {
        spans.sort_unstable();
        let mut reach = 0;
        for (_, end) in &mut spans {
            reach = reach.max(*end);
            *end = reach;
        }
        for (at, covered) in covered.into_iter().enumerate() {
            if covered {
                continue;
            }
            let (_, _, span, _): CheckedUnitRow =
                decode(row(&tables.output.rows, at, "unit row")?, "unit row")?;
            let (start, end) = span.map_or(whole, |[start, end]| (start, end));
            let at = spans.partition_point(|s| s.0 <= start);
            if at == 0 || spans.get(at - 1).is_none_or(|span| end > span.1) {
                return Err(bad("provenance output population"));
            }
        }
    }
    Ok(invocation)
}
/// Check the declared populations and all compact references without producing expanded bytes.
#[cfg(feature = "evidence-zip")]
pub(crate) fn validate_stage(
    tables: &Tables<'_>,
    dispositions: &[u8],
    provenance: &[u8],
    limits: &Limits,
) -> Result<String> {
    let ds = rows(dispositions, limits, "dispositions")?;
    marker(
        &ds,
        DISPOSITIONS_HEADER,
        DISPOSITIONS_FORMAT,
        "dispositions",
    )?;
    let ps = rows(provenance, limits, "provenance")?;
    marker(&ps, PROVENANCE_HEADER, PROVENANCE_FORMAT, "provenance")?;
    validate_dispositions(tables, &ds)?;
    validate_provenance(tables, &ps)
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    const FIXTURE: [&[u8]; 4] = [
        include_bytes!("../contracts/fixtures/compact/example.source-units.json"),
        include_bytes!("../contracts/fixtures/compact/example.output-units.json"),
        include_bytes!("../contracts/fixtures/compact/example.dispositions.json"),
        include_bytes!("../contracts/fixtures/compact/example.provenance.json"),
    ];
    /// One output unit loses its own edge and is covered by span edges instead: by two
    /// adjacent edges that cover it only together (refused), by one edge spanning it
    /// (accepted), and the unchanged fixture stays accepted.
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn a_covering_edge_covers_by_itself() -> Result<()> {
        let json = |e: serde_json::Error| bad(e.to_string());
        let [source, output, dispositions, provenance] = FIXTURE;
        let limits = Limits::bounded();
        let tables = Tables::parse(source, output, &limits)?;
        validate_stage(&tables, dispositions, provenance, &limits)?;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(provenance).map_err(json)?;
        let units: Vec<serde_json::Value> = serde_json::from_slice(output).map_err(json)?;
        // An output unit with a span of at least two bytes, and the edge that names it.
        let (at, start, end) = rows
            .iter()
            .enumerate()
            .skip(PROVENANCE_HEADER)
            .find_map(|(at, row)| {
                let name = row.get(0)?.as_str()?;
                let mut parts = name.split('/').skip(1).map(str::parse::<u64>);
                let (universe, occurrence) = (parts.next()?.ok()?, parts.next()?.ok()?);
                let unit = units.iter().skip(3).find(|u| {
                    u.get(0).and_then(serde_json::Value::as_u64) == Some(universe)
                        && u.get(1).and_then(serde_json::Value::as_u64) == Some(occurrence)
                })?;
                let span = unit.get(2)?;
                let (a, b) = (span.get(0)?.as_u64()?, span.get(1)?.as_u64()?);
                (b >= a + 2).then_some((at, a, b))
            })
            .ok_or_else(|| bad("no unit with a span of two bytes"))?;
        let with = |locations: &[(u64, u64)]| -> Result<Vec<u8>> {
            let mut rows = rows.clone();
            let edge = rows.remove(at);
            for &(a, b) in locations {
                let mut edge = edge.clone();
                if let Some(output) = edge.get_mut(0) {
                    *output = serde_json::json!([0, a, b, null]);
                }
                rows.push(edge);
            }
            serde_json::to_vec(&rows).map_err(json)
        };
        let middle = start + 1;
        let together = with(&[(start, middle), (middle, end)])?;
        let refused = validate_stage(&tables, dispositions, &together, &limits)
            .err()
            .ok_or_else(|| bad("two edges covering a unit only together were accepted"))?;
        assert_eq!(refused.message, "provenance output population");
        let alone = with(&[(start, end)])?;
        validate_stage(&tables, dispositions, &alone, &limits)?;
        Ok(())
    }
    #[test]
    fn sparse_unit_lookup_keeps_universes_separate_at_the_same_occurrence() -> Result<()> {
        use serde_json::{Value, json};
        let limits = Limits::bounded();
        let json_error = |e: serde_json::Error| bad(e.to_string());
        let mut rows: Vec<Value> = serde_json::from_slice(FIXTURE[0]).map_err(json_error)?;
        rows.truncate(UNITS_HEADER);
        rows.extend([
            json!([0, 0, null, ["source"]]),
            json!([3, 0, null, ["typed"]]),
        ]);
        let bytes = serde_json::to_vec(&rows).map_err(json_error)?;
        let table = UnitTable::parse(&bytes, &limits)?;
        assert_eq!(table.unit(Universe::SourceBytes, 0)?.path, ["source"]);
        assert_eq!(table.unit(Universe::TypedValues, 0)?.path, ["typed"]);
        assert!(table.unit(Universe::TypedValues, 1).is_err());
        rows.push(json!([0, 0, null, ["duplicate"]]));
        let bytes = serde_json::to_vec(&rows).map_err(json_error)?;
        assert_eq!(
            UnitTable::parse(&bytes, &limits)
                .err()
                .map(|error| error.message),
            Some("a unit table states one occurrence twice".into())
        );
        Ok(())
    }

    #[test]
    fn inclusive_unit_population_and_depth() -> Result<()> {
        let limits = Limits::bounded();
        let mut bytes = Vec::from(&b"[0,0,0"[..]);
        for _ in 0..limits.units {
            bytes.extend_from_slice(b",0");
        }
        bytes.push(b']');
        assert_eq!(
            rows(&bytes, &limits, "unit table")?.len() as u64,
            limits.units + 3
        );
        bytes.pop();
        bytes.extend_from_slice(b",0,0]");
        let e = rows(&bytes, &limits, "source-unit-table")
            .err()
            .ok_or_else(|| bad("accepted a unit table over the row limit"))?;
        assert_eq!(e.code, "limit_exceeded");
        assert!(
            e.message.contains("1000005 rows") && e.message.contains("--capacity large"),
            "{}",
            e.message
        );
        let large = crate::capacity::SiteCapacity::LargeV1.format_limits();
        assert_eq!(
            rows(&bytes, &large, "source-unit-table")?.len() as u64,
            limits.units + 5
        );
        for n in [64, 65] {
            let path = serde_json::to_string(&vec!["p"; n]).map_err(|e| bad(e.to_string()))?;
            let row = format!("[0,1,null,{path}]");
            assert_eq!(serde_json::from_str::<UnitRow>(&row).is_ok(), n == 64);
        }
        Ok(())
    }
}
