// SPDX-License-Identifier: Apache-2.0
use crate::{
    Budget, LAYOUT, Result,
    cell::{self, Losses},
    invalid,
    json::Json,
    limit,
    schema::Schema,
    sort::{Scratch, external_sort},
};
use regen_core::{ArtifactReader, ArtifactStorage, StreamHasher};
use std::io::{BufRead, Read};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDigest {
    pub id: String,
    pub rows: u64,
    pub bytes: u64,
    pub sha256: String,
    pub losses: Losses,
}
impl TableDigest {
    pub fn inventory(&self) -> Result<Json> {
        Ok(Json::object([
            ("id", Json::string(&self.id)),
            ("rows", number(self.rows)?),
            ("bytes", number(self.bytes)?),
            ("sha256", Json::string(&self.sha256)),
        ]))
    }
}
pub fn number(n: u64) -> Result<Json> {
    Ok(Json::Integer(i64::try_from(n).map_err(|_| limit())?))
}
/// Reads one record without read_line's unbounded allocation. LF is mandatory;
/// CRLF, blank records and a missing last LF reject rather than normalize.
pub fn read_row(reader: &mut dyn BufRead, budget: &Budget<'_>) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    if read_row_into(reader, budget, &mut out)? {
        Ok(Some(out))
    } else {
        Ok(None)
    }
}
/// Reuse caller-owned row capacity without weakening the complete LF/bound checks.
pub fn read_row_into(
    reader: &mut dyn BufRead,
    budget: &Budget<'_>,
    out: &mut Vec<u8>,
) -> Result<bool> {
    out.clear();
    loop {
        budget.check()?;
        let bytes = reader.fill_buf().map_err(crate::io)?;
        if bytes.is_empty() {
            if out.is_empty() {
                return Ok(false);
            }
            return Err(invalid("canonicalization_mismatch", "missing final LF"));
        }
        let count = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i + 1);
        let total = out.len().checked_add(count).ok_or_else(limit)?;
        if total as u64 > budget.limits.encoded_row_bytes
            || total as u64 > budget.working_bytes()?
        {
            return Err(limit());
        }
        out.try_reserve_exact(count).map_err(|_| limit())?;
        out.extend_from_slice(&bytes[..count]);
        let ended = bytes[count - 1] == b'\n';
        reader.consume(count);
        if ended {
            if out.as_slice() == b"\n" {
                return Err(invalid("canonicalization_mismatch", "blank row"));
            }
            return Ok(true);
        }
    }
}
pub fn encode_table(
    reader: &mut dyn BufRead,
    table: &Json,
    profile: &str,
    scratch: &mut Scratch,
    budget: &Budget<'_>,
    mut emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<TableDigest> {
    crate::semantic_profile(profile)?;
    let local = budget.with_reserved(table.memory_bytes() + 8192)?;
    let budget = &local;
    let mut losses = Losses::default();
    let mut input = 0u64;
    let mut bytes = 0u64;
    let mut hash = StreamHasher::new();
    let rows = external_sort(
        || {
            let Some(raw) = read_row(reader, budget)? else {
                return Ok(None);
            };
            input = input.checked_add(raw.len() as u64).ok_or_else(limit)?;
            if input > budget.limits.input_resource_bytes {
                return Err(limit());
            }
            let mut row = crate::json::parse_row(&raw, budget, false)?;
            drop(raw);
            losses.merge(cell::row(&mut row, table, profile, budget, false)?);
            Ok(Some(row.canonical_row_bounded(
                budget,
                budget.limits.encoded_row_bytes,
            )?))
        },
        scratch,
        budget,
        |row| {
            bytes = bytes.checked_add(row.len() as u64).ok_or_else(limit)?;
            if bytes > budget.limits.output_bytes {
                return Err(limit());
            }
            hash.update(row);
            emit(row)
        },
    )?;
    Ok(TableDigest {
        id: table.get("id")?.as_str()?.into(),
        rows,
        bytes,
        sha256: hash.finish(),
        losses,
    })
}
/// Strict inverse: canonical spelling, full sorted row bytes, multiplicity and
/// native types are checked before passing each typed row to the consumer.
pub fn decode_table(
    reader: &mut dyn BufRead,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    mut consume: impl FnMut(&Json) -> Result<()>,
) -> Result<TableDigest> {
    decode_table_inner(reader, table, profile, budget, |row, _| consume(row))
}
pub fn decode_borrowed_table(
    reader: &mut dyn BufRead,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    mut consume: impl FnMut(&regen_core::contracts::DbRow<'_>) -> Result<()>,
) -> Result<TableDigest> {
    decode_table_inner(reader, table, profile, budget, |row, budget| {
        crate::views::with_admitted_row(row, budget, &mut consume)
    })
}
fn decode_table_inner(
    reader: &mut dyn BufRead,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    mut consume: impl FnMut(&Json, &Budget<'_>) -> Result<()>,
) -> Result<TableDigest> {
    crate::semantic_profile(profile)?;
    let local = budget.with_reserved(table.memory_bytes() + 8192)?;
    let budget = &local;
    let mut previous: Option<Vec<u8>> = None;
    let mut rows = 0u64;
    let mut bytes = 0u64;
    let mut hash = StreamHasher::new();
    let mut losses = Losses::default();
    loop {
        let reading = budget.with_reserved(previous.as_ref().map_or(0, |p| p.capacity() as u64))?;
        let Some(raw) = read_row(reader, &reading)? else {
            break;
        };
        rows = rows.checked_add(1).ok_or_else(limit)?;
        bytes = bytes.checked_add(raw.len() as u64).ok_or_else(limit)?;
        if rows > budget.limits.rows || bytes > budget.limits.input_resource_bytes {
            return Err(limit());
        }
        if previous.as_ref().is_some_and(|p| p > &raw) {
            return Err(invalid(
                "canonicalization_mismatch",
                "table rows not in complete canonical-byte order",
            ));
        }
        drop(previous.take());
        let row = crate::json::parse_row(&raw, budget, true)?;
        losses.merge(cell::validate_row(&row, table, profile, budget)?);
        consume(&row, &budget.with_reserved(raw.capacity() as u64)?)?;
        drop(row);
        hash.update(&raw);
        previous = Some(raw);
    }
    Ok(TableDigest {
        id: table.get("id")?.as_str()?.into(),
        rows,
        bytes,
        sha256: hash.finish(),
        losses,
    })
}
pub fn logical_inventory(
    schema: &Schema,
    schema_bytes: &[u8],
    tables: &[TableDigest],
) -> Result<Json> {
    logical_inventory_binding(
        schema,
        &regen_core::sha256(schema_bytes),
        schema_bytes.len() as u64,
        tables,
    )
}
fn logical_inventory_binding(
    schema: &Schema,
    schema_digest: &str,
    schema_bytes: u64,
    tables: &[TableDigest],
) -> Result<Json> {
    if tables.len() != schema.tables()?.len() {
        return Err(invalid("inconsistent_snapshot", "table inventory arity"));
    }
    for (table, digest) in schema.tables()?.iter().zip(tables) {
        if table.get("id")?.as_str()? != digest.id {
            return Err(invalid("inconsistent_snapshot", "table inventory order"));
        }
    }
    Ok(Json::object([
        ("format", Json::string("regen.db.logical-inventory/1")),
        ("profile", Json::string(schema.profile()?)),
        (
            "schema",
            Json::object([
                ("sha256", Json::string(schema_digest)),
                ("bytes", number(schema_bytes)?),
            ]),
        ),
        (
            "tables",
            Json::Array(
                tables
                    .iter()
                    .map(TableDigest::inventory)
                    .collect::<Result<_>>()?,
            ),
        ),
    ]))
}
/// Immutable ordinary artifact reader bridge: bounded blocks, streamed SHA-256,
/// exact declared length, and a final probe to detect overlong/changing handles.
pub struct ArtifactStream<'a, 'b> {
    reader: &'a dyn ArtifactReader,
    artifact: &'a regen_core::contracts::ArtifactRef<'b>,
    offset: u64,
    hash: Option<StreamHasher>,
    done: bool,
    budget: &'a Budget<'a>,
}
impl std::fmt::Debug for ArtifactStream<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactStream")
            .field("artifact", &self.artifact)
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}
impl<'a, 'b> ArtifactStream<'a, 'b> {
    pub fn new(
        reader: &'a dyn ArtifactReader,
        artifact: &'a regen_core::contracts::ArtifactRef<'b>,
        budget: &'a Budget<'a>,
    ) -> Result<Self> {
        if artifact.bytes > budget.limits.input_resource_bytes
            || !regen_core::valid_digest(artifact.sha256.0)
        {
            return Err(limit());
        }
        Ok(Self {
            reader,
            artifact,
            offset: 0,
            hash: Some(StreamHasher::new()),
            done: false,
            budget,
        })
    }
    pub fn finish(&mut self) -> Result<()> {
        let mut buf = [0; 8192];
        while !self.done {
            self.read_checked(&mut buf)?;
        }
        Ok(())
    }
    pub(crate) fn read_checked(&mut self, buffer: &mut [u8]) -> Result<usize> {
        self.budget.check()?;
        if buffer.is_empty() || self.done {
            return Ok(0);
        }
        if self.offset == self.artifact.bytes {
            // ArtifactReader may reject the exact-end probe as OutOfBounds.
            match self
                .reader
                .read_at(self.artifact, self.offset, &mut buffer[..1])
            {
                Ok(0) | Err(regen_core::ReadError::OutOfBounds) => {}
                _ => return Err(invalid("inconsistent_snapshot", "artifact length changed")),
            }
            let hash = self
                .hash
                .take()
                .ok_or_else(|| invalid("inconsistent_snapshot", "artifact hash already completed"))?
                .finish();
            if hash != self.artifact.sha256.0 {
                return Err(invalid("inconsistent_snapshot", "artifact digest changed"));
            }
            self.done = true;
            return Ok(0);
        }
        let cap = (self.artifact.bytes - self.offset)
            .min(buffer.len() as u64)
            .min(self.budget.limits.frame_bytes) as usize;
        let n = self
            .reader
            .read_at(self.artifact, self.offset, &mut buffer[..cap])
            .map_err(|e| match e {
                regen_core::ReadError::Cancelled => regen_core::Error::new(
                    regen_core::contracts::Disposition::Cancelled,
                    "cancelled",
                    "artifact read cancelled",
                ),
                regen_core::ReadError::LimitExceeded => limit(),
                _ => invalid("inconsistent_snapshot", "artifact read unavailable/changed"),
            })?;
        if n == 0 || n > cap {
            return Err(invalid(
                "inconsistent_snapshot",
                "short/overlong artifact read",
            ));
        }
        self.offset = self.offset.checked_add(n as u64).ok_or_else(limit)?;
        if let Some(hash) = &mut self.hash {
            hash.update(&buffer[..n]);
        }
        Ok(n)
    }
}
impl Read for ArtifactStream<'_, '_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.read_checked(b).map_err(std::io::Error::other)
    }
}
pub fn read_artifact(
    reader: &dyn ArtifactReader,
    artifact: &regen_core::contracts::ArtifactRef<'_>,
    budget: &Budget<'_>,
    maximum: u64,
) -> Result<Vec<u8>> {
    if artifact.bytes > maximum || artifact.bytes > budget.working_bytes()? / 3 {
        return Err(limit());
    }
    let mut stream = ArtifactStream::new(reader, artifact, budget)?;
    let n = usize::try_from(artifact.bytes).map_err(|_| limit())?;
    let mut result = Vec::new();
    result.try_reserve_exact(n).map_err(|_| limit())?;
    result.resize(n, 0);
    let mut offset = 0;
    while offset < n {
        offset += stream.read_checked(&mut result[offset..])?;
    }
    stream.finish()?;
    Ok(result)
}
pub fn artifact(value: &Json) -> Result<ArtifactStorage> {
    // ArtifactStorage is the ordinary shared closed artifact storage, not a DB alias.
    let bytes = value.canonical(1 << 20)?;
    let artifact: ArtifactStorage = serde_json::from_slice(&bytes)
        .map_err(|_| invalid("canonicalization_mismatch", "invalid artifact reference"))?;
    artifact.validate()?;
    Ok(artifact)
}
pub fn validate_table_binding(value: &Json, table: &Json) -> Result<ArtifactStorage> {
    value.fields(&["id", "schema_name", "table_name", "rows", "artifact"])?;
    for key in ["id", "schema_name", "table_name"] {
        if value.get(key)? != table.get(key)? {
            return Err(invalid(
                "inconsistent_snapshot",
                "table artifact/schema mismatch",
            ));
        }
    }
    let a = artifact(value.get("artifact")?)?;
    a.with_view(|a| {
        if a.profile.id.0 != LAYOUT
            || a.profile.version.0 != "1.0.0"
            || a.profile.sha256.0 != regen_core::sha256(crate::provider::PROFILES_BYTES)
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "table artifact must bind exact typed-text layout",
            ));
        }
        Ok(())
    })?;
    Ok(a)
}
/// Verifies the complete sealed package, with no extra/missing files or circular
/// receipt binding. Returns the logical inventory only after all streams close.
pub fn verify_package(
    snapshot: &Json,
    inputs: &[&regen_core::contracts::ArtifactRef<'_>],
    reader: &dyn ArtifactReader,
    budget: &Budget<'_>,
) -> Result<(Schema, Json, Losses)> {
    snapshot.fields(&[
        "format",
        "profile",
        "layout",
        "codec_policy",
        "schema",
        "tables",
        "logical_digest",
        "omissions",
        "capture_receipt",
    ])?;
    if snapshot.get("format")?.as_str()? != "regen.db.snapshot/1"
        || snapshot.get("layout")?.as_str()? != LAYOUT
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot format/layout",
        ));
    }
    let schema_ref = artifact(snapshot.get("schema")?)?;
    let schema_bytes =
        schema_ref.with_view(|a| read_artifact(reader, a, budget, budget.limits.schema_bytes))?;
    let schema = Schema::decode(&schema_bytes, budget, true)?;
    let schema_digest = schema_ref.digest().to_owned();
    let schema_length = schema_ref.len();
    drop(schema_bytes);
    if snapshot.get("profile")?.as_str()? != schema.profile()? {
        return Err(invalid("inconsistent_snapshot", "snapshot/schema profile"));
    }
    let table_refs = snapshot.get("tables")?.as_array()?;
    if table_refs.len() != schema.tables()?.len() {
        return Err(invalid("inconsistent_snapshot", "snapshot/table closure"));
    }
    let receipt_ref = artifact(snapshot.get("capture_receipt")?)?;
    let receipt_bytes =
        receipt_ref.with_view(|a| read_artifact(reader, a, budget, budget.limits.control_bytes))?;
    let receipt = crate::json::parse(&receipt_bytes, budget, false)?;
    let evidence = crate::records::receipt(&receipt, budget)?;
    crate::records::verify_evidence(&evidence, reader, budget)?;
    crate::records::omissions(snapshot.get("omissions")?, budget)?;
    let mut refs = vec![schema_ref, receipt_ref.clone()];
    let mut digests = Vec::new();
    let mut losses = Losses::default();
    let mut total_rows = 0u64;
    let row_budget = budget.with_reserved(
        schema.value.memory_bytes()
            + snapshot.memory_bytes()
            + receipt.memory_bytes()
            + receipt_bytes.capacity() as u64
            + (inputs.len() as u64) * 1024,
    )?;
    for (entry, table) in table_refs.iter().zip(schema.tables()?) {
        let reference = validate_table_binding(entry, table)?;
        let digest = reference.with_view(|a| {
            let stream = ArtifactStream::new(reader, a, &row_budget)?;
            let mut buffered = std::io::BufReader::with_capacity(8192, stream);
            let digest =
                decode_table(&mut buffered, table, schema.profile()?, &row_budget, |_| {
                    Ok(())
                })?;
            buffered.get_mut().finish()?;
            Ok(digest)
        })?;
        if entry.get("rows")?.as_i64()? != i64::try_from(digest.rows).map_err(|_| limit())? {
            return Err(invalid("inconsistent_snapshot", "captured row count"));
        }
        total_rows = total_rows.checked_add(digest.rows).ok_or_else(limit)?;
        if total_rows > budget.limits.rows {
            return Err(limit());
        }
        losses.merge(digest.losses);
        digests.push(digest);
        refs.push(reference);
    }
    refs.extend(evidence);
    let mut ids = std::collections::BTreeSet::new();
    let mut total = 0u64;
    for reference in &refs {
        if !ids.insert(reference.id()) {
            return Err(invalid("duplicate_identity", "package artifact ID"));
        }
        total = total
            .checked_add(reference.with_view(|a| a.bytes))
            .ok_or_else(limit)?;
        if total > budget.limits.input_resource_bytes {
            return Err(limit());
        }
        let found = inputs
            .iter()
            .find(|a| a.id.0 == reference.id())
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing sealed package artifact"))?;
        if !reference.matches(found) {
            return Err(invalid(
                "inconsistent_snapshot",
                "package reference differs from sealed inventory",
            ));
        }
    }
    if inputs.len() != refs.len() {
        return Err(invalid(
            "inconsistent_snapshot",
            "extra sealed package artifacts",
        ));
    }
    if receipt.get("format")?.as_str()? != "regen.db.capture-receipt/1"
        || receipt.get("profile")? != snapshot.get("profile")?
        || receipt.get("schema_sha256")?.as_str()? != schema_digest
    {
        return Err(invalid("inconsistent_snapshot", "capture receipt bindings"));
    }
    let captured = receipt.get("captured_inventory")?;
    captured.fields(&["schema", "tables"])?;
    if captured.get("schema")? != snapshot.get("schema")?
        || captured.get("tables")? != snapshot.get("tables")?
    {
        return Err(invalid(
            "inconsistent_snapshot",
            "receipt captured inventory mismatch",
        ));
    }
    let inventory = logical_inventory_binding(&schema, &schema_digest, schema_length, &digests)?;
    if receipt.get("relation_counts")? != inventory.get("tables")? {
        return Err(invalid("inconsistent_snapshot", "receipt relation counts"));
    }
    if crate::logical_digest(&inventory, budget.limits.control_bytes)?
        != snapshot.get("logical_digest")?.as_str()?
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "logical digest tampering",
        ));
    }
    if losses.nan_payload
        && !snapshot.get("omissions")?.as_array()?.iter().any(|o| {
            o.get("kind")
                .and_then(Json::as_str)
                .is_ok_and(|s| s == "nan_payload")
        })
    {
        return Err(invalid(
            "inconsistent_snapshot",
            "missing explicit NaN payload loss disclosure",
        ));
    }
    Ok((schema, inventory, losses))
}
