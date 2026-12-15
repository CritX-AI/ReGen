// SPDX-License-Identifier: Apache-2.0
//! Pre-execution, operation-local JSON Schema custody. IDs never authorize I/O.
use super::*;
use control::NamedSchema;

const MAX_DOCUMENTS: usize = 128;
const DOCUMENT_OVERHEAD: u64 = 4096;

/// Held before execution. Failure admission never reopens an expired reader.
pub(crate) struct ReportSchema {
    documents: Vec<NamedSchema>,
    common: Option<CommonContract>,
    pub(crate) retained_storage: u64,
}
impl ReportSchema {
    pub(crate) fn validate(
        &self,
        schemas: &control::Schemas,
        value: &serde_json::Value,
    ) -> Result<()> {
        match self.documents.first() {
            Some(root) => schemas.supplied(&root.value, value, &self.documents),
            None => self.common_schema()?.document(value),
        }
    }
    fn common_schema(&self) -> Result<control::Schemas> {
        control::Schemas::for_contract(
            self.common
                .ok_or_else(|| Error::missing("common result schema"))?,
        )
    }
    pub(crate) fn validate_bytes(
        &self,
        schemas: &control::Schemas,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        if let Some(root) = self.documents.first() {
            if schemas.supplied_array_bytes(&root.value, bytes, &self.documents, limits, cancel)?
                || schemas.supplied_provenance_bytes(
                    &root.value,
                    bytes,
                    &self.documents,
                    limits,
                    cancel,
                )?
                || schemas.supplied_object_bytes(
                    &root.value,
                    bytes,
                    &self.documents,
                    limits,
                    cancel,
                )?
            {
                return Ok(());
            }
        } else if self
            .common_schema()?
            .common_provenance_bytes(bytes, limits, cancel)?
        {
            return Ok(());
        }
        let value = control::parse(bytes, limits)?;
        self.validate(schemas, &value)
    }
    /// Reuse an already byte-verified config schema when result/config bindings
    /// are identical. None means the exact compiled common-schema bytes.
    pub(crate) fn from_parsed(
        binding: &Binding<'_>,
        root: Option<(serde_json::Value, u64)>,
        resources: &ResourceSet<'_>,
        reader: &dyn ArtifactReader,
        limits: &Limits,
        schemas: &control::Schemas,
    ) -> Result<Self> {
        crate::validate_binding(binding)?;
        let Some((value, storage)) = root else {
            let contract = CommonContract::from_binding(binding)?;
            return Ok(Self {
                documents: Vec::new(),
                common: Some(contract),
                retained_storage: 0,
            });
        };
        check_id(&value, binding.id.0)?;
        let retained_storage = storage
            .checked_add(DOCUMENT_OVERHEAD)
            .ok_or_else(|| Error::limit("result schema storage"))?;
        if retained_storage > limits.memory_bytes / 2 {
            return Err(Error::limit("result schema storage"));
        }
        let mut result = Self {
            documents: vec![NamedSchema {
                id: binding.id.0.into(),
                value,
            }],
            retained_storage,
            common: None,
        };
        let mut pending = BTreeSet::new();
        enqueue(&result.documents[0].value, &result.documents, &mut pending)?;
        // Self-contained schemas do not acquire unrelated resources. For a
        // cross-document reference, index only explicitly supplied JSON schemas.
        let mut headers = Vec::<(String, &ArtifactRef<'_>)>::new();
        if !pending.is_empty() {
            let candidates = resources.resources.iter().filter(|r| {
                r.kind == ResourceKind::Schema
                    && matches!(
                        r.artifact.media_type,
                        "application/json" | "application/schema+json"
                    )
            });
            let count = candidates.clone().count();
            if count > MAX_DOCUMENTS
                || (count as u64).saturating_mul(DOCUMENT_OVERHEAD) > limits.memory_bytes / 16
            {
                return Err(Error::limit("result schema resource index"));
            }
            for resource in candidates {
                let bytes = crate::read(
                    reader,
                    resource.artifact,
                    limits.control_bytes.min(limits.memory_bytes / 16),
                )?;
                #[derive(serde::Deserialize)]
                struct Header {
                    #[serde(rename = "$id")]
                    id: Option<String>,
                }
                // A schema manifest/profile registry without $id is not an
                // addressable document. Booleans cannot own named definitions.
                if bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
                    continue;
                }
                let header: Header = serde_json::from_slice(&bytes)
                    .map_err(|e| Error::invalid("schema_header", e.to_string()))?;
                let Some(id) = header.id else {
                    continue;
                };
                if !regen_core::valid_id(&id) {
                    return Err(Error::invalid(
                        "schema_binding",
                        "invalid offline schema ID",
                    ));
                }
                if let Some(contract) = control::common_contract(&id)? {
                    if bytes != contract.bytes() {
                        return Err(Error::invalid(
                            "schema_binding",
                            "shadowed canonical common schema",
                        ));
                    }
                    continue;
                }
                if let Some((_, existing)) = headers.iter().find(|(known, _)| known == &id) {
                    if existing.sha256.0 != resource.artifact.sha256.0
                        || existing.bytes != resource.artifact.bytes
                    {
                        return Err(Error::invalid(
                            "schema_binding",
                            "ambiguous offline schema ID",
                        ));
                    }
                } else {
                    headers.push((id, resource.artifact));
                }
            }
        }
        while let Some(id) = pending.pop_first() {
            if result.documents.iter().any(|document| document.id == id) {
                continue;
            }
            if result.documents.len() >= MAX_DOCUMENTS {
                return Err(Error::limit("result schema documents"));
            }
            let artifact = headers
                .iter()
                .find(|(known, _)| known == &id)
                .map(|(_, artifact)| *artifact)
                .ok_or_else(|| {
                    Error::missing(format!("offline result schema resource unavailable: {id}"))
                })?;
            let remaining = (limits.memory_bytes / 2)
                .checked_sub(result.retained_storage)
                .and_then(|n| n.checked_sub(DOCUMENT_OVERHEAD))
                .ok_or_else(|| Error::limit("result schema closure storage"))?;
            let mut selected = *limits;
            selected.memory_bytes = selected.memory_bytes.min(remaining.saturating_mul(2));
            selected.control_bytes = selected.control_bytes.min(remaining / 8);
            let bytes = crate::read(reader, artifact, selected.control_bytes)?;
            let (value, storage) = super::schema_value_with_storage(&bytes, &selected)?;
            check_id(&value, &id)?;
            result.retained_storage = result
                .retained_storage
                .checked_add(storage + DOCUMENT_OVERHEAD)
                .ok_or_else(|| Error::limit("result schema closure storage"))?;
            let index = result.documents.len();
            result.documents.push(NamedSchema { id, value });
            enqueue(
                &result.documents[index].value,
                &result.documents,
                &mut pending,
            )?;
        }
        schemas.references(&result.documents)?;
        Ok(result)
    }
}
fn check_id(value: &serde_json::Value, expected: &str) -> Result<()> {
    if control::common_contract(expected)?.is_some()
        || value
            .get("$id")
            .is_some_and(|id| id.as_str() != Some(expected))
    {
        return Err(Error::invalid(
            "schema_binding",
            "supplied result schema ID mismatch",
        ));
    }
    Ok(())
}
fn enqueue(
    value: &serde_json::Value,
    documents: &[NamedSchema],
    pending: &mut BTreeSet<String>,
) -> Result<()> {
    control::schema_references(value, 0, &mut |reference| {
        let (id, _) = control::schema_reference(reference)?;
        if id.is_empty()
            || control::common_contract(id)?.is_some()
            || documents.iter().any(|d| d.id == id)
            || pending.contains(id)
        {
            return Ok(());
        }
        if !regen_core::valid_id(id) {
            return Err(Error::invalid(
                "schema_binding",
                "invalid referenced schema ID",
            ));
        }
        if documents.len() + pending.len() >= MAX_DOCUMENTS {
            return Err(Error::limit("result schema dependency population"));
        }
        pending.insert(id.into());
        Ok(())
    })
}
pub(crate) fn report_schema_resource<'a>(
    binding: &Binding<'_>,
    resources: &ResourceSet<'a>,
) -> Result<&'a ArtifactRef<'a>> {
    resources
        .resources
        .iter()
        .find(|resource| {
            resource.kind == ResourceKind::Schema && resource.artifact.sha256.0 == binding.sha256.0
        })
        .map(|resource| resource.artifact)
        .ok_or_else(|| Error::missing("result schema unavailable"))
}
pub(crate) fn load_report_schema(
    binding: &Binding<'_>,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    schemas: &control::Schemas,
) -> Result<ReportSchema> {
    let resource = report_schema_resource(binding, resources)?;
    let bytes = crate::read(
        reader,
        resource,
        limits.control_bytes.min(limits.memory_bytes / 16),
    )?;
    let root = if let Some(contract) = control::common_contract(binding.id.0)? {
        if bytes != contract.bytes() {
            return Err(Error::invalid(
                "schema_binding",
                "shadowed canonical common schema",
            ));
        }
        None
    } else {
        Some(super::schema_value_with_storage(&bytes, limits)?)
    };
    ReportSchema::from_parsed(binding, root, resources, reader, limits, schemas)
}
/// Cache identity includes the selected root binding and the complete declared
/// schema-resource set, never only a root digest shared by different closures.
pub(crate) fn report_schema_key(binding: &Binding<'_>, resources: &ResourceSet<'_>) -> String {
    fn field(hash: &mut StreamHasher, bytes: &[u8]) {
        hash.update(&(bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    let mut hash = StreamHasher::default();
    hash.update(b"regen.report-schema-closure/1\n");
    for value in [binding.id.0, binding.version.0, binding.sha256.0] {
        field(&mut hash, value.as_bytes());
    }
    // Common documents use only the package-owned frozen definitions.
    if binding.sha256.0 != crate::COMMON_SCHEMA_SHA256
        && binding.sha256.0 != CommonContract::V2.digest()
    {
        for resource in resources
            .resources
            .iter()
            .filter(|r| r.kind == ResourceKind::Schema)
        {
            let a = resource.artifact;
            for value in [
                a.id.0,
                a.role.0,
                a.media_type,
                a.profile.id.0,
                a.profile.version.0,
                a.profile.sha256.0,
                a.sha256.0,
            ] {
                field(&mut hash, value.as_bytes());
            }
            hash.update(&a.bytes.to_be_bytes());
            match a.display_name {
                Some(name) => {
                    hash.update(&[1]);
                    field(&mut hash, name.as_bytes());
                }
                None => hash.update(&[0]),
            }
        }
    }
    hash.finish()
}
pub(crate) fn admit_report_evidence(
    reports: &[AcceptedArtifact],
    schema: Option<&ReportSchema>,
    limits: &Limits,
    schemas: &control::Schemas,
) -> Result<()> {
    let mut reports = reports.iter().filter(|report| report.kind == "report");
    let Some(first) = reports.next() else {
        return Ok(());
    };
    let schema =
        schema.ok_or_else(|| Error::missing("report schema was not bound before execution"))?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    for report in std::iter::once(first).chain(reports) {
        let bytes = report.read_bytes(limits.report_bytes, &regen_core::NeverCancel)?;
        schema
            .validate_bytes(schemas, &bytes, &report_limits, &regen_core::NeverCancel)
            .map_err(|mut error| {
                if error.count_depth_limit.is_some()
                    && matches!(report.metadata.role(), "dispositions" | "provenance")
                {
                    error.count_depth_limit =
                        Some(regen_core::CountDepthLimit::DispositionsOrProvenance);
                }
                error
            })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, contracts::Disposition};

    #[test]
    fn only_a_record_role_with_a_count_failure_carries_the_retry_signal() -> Result<()> {
        use regen_core::CountDepthLimit::{DispositionsOrProvenance, Metadata};
        let limits = Limits {
            units: 2,
            ..Limits::bounded()
        };
        let store = crate::PayloadStore::memory_bounded(&limits);
        let schemas = control::Schemas::new()?;
        let schema = ReportSchema {
            documents: Vec::new(),
            common: Some(CommonContract::V1),
            retained_storage: 0,
        };
        for (role, bytes, expected) in [
            ("output-inventory", "[0,0]", Some(Metadata)),
            ("dispositions", "[0,0]", Some(DispositionsOrProvenance)),
            ("provenance", "[0,0]", Some(DispositionsOrProvenance)),
            ("dispositions", "[?", None),
        ] {
            let report = evidence("record", role, bytes.as_bytes().to_vec(), &store)?;
            let failure = admit_report_evidence(&[report], Some(&schema), &limits, &schemas)
                .err()
                .ok_or_else(|| Error::missing("expected a refused report"))?;
            assert_eq!(failure.disposition, Disposition::ProtocolError);
            assert_eq!(failure.count_depth_limit, expected, "{role}: {bytes}");
        }
        Ok(())
    }

    #[test]
    fn large_report_preserves_late_row_constraints_without_whole_value_storage() {
        // A generic report union keeps this crate's tests self-contained in a
        // published package. Real renderer-schema coverage uses the CLI consumer.
        let value = serde_json::json!({"oneOf":[{"type":"array"},{"$ref":"#/$defs/report"}],"$defs":{
        "report":{"type":"object","additionalProperties":false,
            "required":["implementation","dependencies","observations","static_branches_are_runtime_coverage"],
            "properties":{"implementation":{"const":"test-observer"},"dependencies":{"type":"array","maxItems":0},
                "observations":{"type":"array","maxItems":100000,"items":{"$ref":"#/$defs/row"}},
                "static_branches_are_runtime_coverage":{"const":false}}},
        "row":{"oneOf":[
            {"type":"object","additionalProperties":false,"required":["event","enter"],
                "properties":{"event":{"const":"exit"},"enter":{"type":"integer","minimum":0}}},
            {"type":"object","additionalProperties":false,"required":["event","contributor_events"],
                "properties":{"event":{"const":"assignment"},"contributor_events":{"type":"array",
                    "uniqueItems":true,"items":{"type":"integer","minimum":0}}}}
        ]}}});
        let report_schema = ReportSchema {
            documents: vec![NamedSchema {
                id: "urn:test:report".into(),
                value,
            }],
            common: None,
            retained_storage: 0,
        };
        let schemas = control::Schemas::new().unwrap();
        let mut limits = Limits::bounded();
        limits.control_bytes = limits.report_bytes; // Existing output-phase byte authority.
        let mut bytes =
            br#"{"implementation":"test-observer","dependencies":[],"observations":["#.to_vec();
        for _ in 0..99_999 {
            bytes.extend_from_slice(br#"{"event":"exit","enter":0},"#);
        }
        let final_row = bytes.len();
        bytes.extend_from_slice(
            br#"{"event":"exit","enter":0}],"static_branches_are_runtime_coverage":false}"#,
        );
        assert_eq!(
            control::parse(&bytes, &limits).unwrap_err().disposition,
            Disposition::LimitExceeded
        );
        report_schema
            .validate_bytes(&schemas, &bytes, &limits, &NeverCancel)
            .unwrap();
        bytes.truncate(final_row);
        bytes.extend_from_slice(
            br#"{"event":"exit","enter":-1}],"static_branches_are_runtime_coverage":false}"#,
        );
        assert_eq!(
            report_schema
                .validate_bytes(&schemas, &bytes, &limits, &NeverCancel)
                .unwrap_err()
                .disposition,
            Disposition::ProtocolError
        );
        bytes.truncate(final_row);
        bytes.extend_from_slice(br#"{"event":"assignment","contributor_events":[1,1]}],"static_branches_are_runtime_coverage":false}"#);
        assert_eq!(
            report_schema
                .validate_bytes(&schemas, &bytes, &limits, &NeverCancel)
                .unwrap_err()
                .disposition,
            Disposition::ProtocolError
        );
    }
}
