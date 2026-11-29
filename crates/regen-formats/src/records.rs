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
use regen_core::{
    ArtifactStorage, Error, Result,
    contracts::*,
    unit_identity::{self, OccurrenceRef},
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::io::Write;

/// The largest source artifact whose records are written per unit when the caller selects no form: 128 KiB.
///
/// Why this size: every tracked example, fixture and documentation input stays per unit with a margin (the
/// largest is 63,306 bytes; a test holds the margin), so the records that exist keep their bytes, and the
/// per-unit records of a requirements file of this size fit both capacities. Above it a run writes the compact
/// form, and a format recorded token by token is recorded with its lexical leaves and syntax units as groups.
pub const PER_UNIT_SOURCE_BYTES: usize = 131_072;
/// Whether a profile's typed values have addresses a compact record can refer to: the profiles with a
/// typed-value address model. The others (CommonMark and the two front-matter profiles) are recorded per
/// unit at any size, as before, and refuse an explicit selection of the compact form.
pub const fn addressed(profile: crate::Profile) -> bool {
    matches!(
        profile,
        crate::Profile::Json
            | crate::Profile::Yaml
            | crate::Profile::Toml
            | crate::Profile::Jsonl
            | crate::Profile::Csv
            | crate::Profile::Xml
            | crate::Profile::Xhtml
    ) || crate::is_requirements(profile)
}
/// The form `auto` selects: compact for a source above [`PER_UNIT_SOURCE_BYTES`] where both profiles are
/// [`addressed`]; per unit otherwise. The form is a function of the two profiles and the size of the source
/// alone, never of the capacity: a per-unit record that does not fit is refused, not rewritten.
pub const fn compact_by_default(
    source: crate::Profile,
    target: crate::Profile,
    source_bytes: usize,
) -> bool {
    source_bytes > PER_UNIT_SOURCE_BYTES && addressed(source) && addressed(target)
}
/// The result schema of a provider that may write the compact form: the per-unit results and the three carriers.
pub const COMPACT_RESULT_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/compact-results.schema.json");
pub const COMPACT_RESULT_SCHEMA_ID: &str = "urn:regen:formats:compact-results:1";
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
/// The rows of a record that is one JSON array, each still as it was written.
fn rows<'a>(bytes: &'a [u8], limits: &Limits, what: &str) -> Result<Vec<&'a RawValue>> {
    if bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit(format!("{what} record bytes")));
    }
    let rows: Vec<&'a RawValue> =
        serde_json::from_slice(bytes).map_err(|error| bad(format!("{what}: {error}")))?;
    // One row states one unit; a carrier adds its header rows.
    if rows.len() as u64 > limits.units.saturating_add(PROVENANCE_HEADER as u64) {
        return Err(Error::limit(format!("{what} record rows")));
    }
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
type UnitRow = (u8, u64, Option<[u64; 2]>, Vec<String>);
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
    /// Row by universe and occurrence, for a table whose rows are not its occurrences in order.
    sparse: Option<std::collections::BTreeMap<(u8, u64), usize>>,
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
        let mut table = Self {
            owner,
            version,
            identity,
            rows,
            sparse: None,
        };
        // The rows of a table this build wrote are its occurrences in order; any other table is indexed once.
        let dense = [0, table.rows.len() / 2, table.rows.len().saturating_sub(1)]
            .into_iter()
            .all(|at| {
                table.rows.get(at).is_none_or(|row| {
                    decode::<UnitRow>(row, "unit row").is_ok_and(|row| row.1 == at as u64)
                })
            });
        if !dense {
            let mut index = std::collections::BTreeMap::new();
            for (at, row) in table.rows.iter().enumerate() {
                let row: UnitRow = decode(row, "unit row")?;
                if index.insert((row.0, row.1), at).is_some() {
                    return Err(bad("a unit table states one occurrence twice"));
                }
            }
            table.sparse = Some(index);
        }
        Ok(table)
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
        let (code, occurrence, span, path): UnitRow = decode(self.rows[at], "unit row")?;
        let universe =
            unit_identity::universe_from_code(code).ok_or_else(|| bad("unknown universe code"))?;
        if span.is_some_and(|[start, end]| start > end || end > self.owner.len()) || path.len() > 64
        {
            return Err(bad("a unit row lies outside its artifact"));
        }
        Ok(Unit {
            universe,
            occurrence,
            span: span.map(|[start, end]| (start, end)),
            path,
        })
    }
    /// Every unit in the order of the table.
    pub fn units(&self) -> impl Iterator<Item = Result<Unit>> + '_ {
        (0..self.rows.len()).map(|at| self.decoded(at))
    }
    /// The unit a reference names.
    pub fn unit(&self, universe: Universe, occurrence: u64) -> Result<Unit> {
        let at = match &self.sparse {
            Some(index) => index
                .get(&(unit_identity::universe_code(universe), occurrence))
                .copied(),
            None => usize::try_from(occurrence)
                .ok()
                .filter(|at| *at < self.rows.len()),
        }
        .ok_or_else(|| bad("a record refers to a unit its table does not state"))?;
        let unit = self.decoded(at)?;
        if unit.universe != universe || unit.occurrence != occurrence {
            return Err(bad("a record refers to a unit its table does not state"));
        }
        Ok(unit)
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
pub struct Tables<'a> {
    pub source: UnitTable<'a>,
    pub output: UnitTable<'a>,
}
impl<'a> Tables<'a> {
    pub fn parse(source: &'a [u8], output: &'a [u8], limits: &Limits) -> Result<Self> {
        Ok(Self {
            source: UnitTable::parse(source, limits)?,
            output: UnitTable::parse(output, limits)?,
        })
    }
}
/// The table of each artifact a record's dictionary names, in dictionary order.
fn owners<'t, 'a>(
    dictionary: &RawValue,
    tables: &[&'t UnitTable<'a>],
    version: &str,
) -> Result<Vec<&'t UnitTable<'a>>> {
    let named: Vec<ArtifactStorage> = decode(dictionary, "artifact dictionary")?;
    named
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
    Vec<OccurrenceRef>,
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
    Vec<&'a RawValue>,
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
            if start > end || end > table.owner.len() {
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
