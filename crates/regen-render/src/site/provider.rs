// SPDX-License-Identifier: Apache-2.0
//! Site assembly uses the ordinary operation/reader/sink seam, not RenderConfig.
use super::*;
use regen_core::{
    InvocationContext, OperationProvider, OutputSink,
    contracts::{
        AdapterDescriptor, AdapterDescriptorContractMajor, AdapterDescriptorFormat,
        AdapterDescriptorMinorMax, AdapterDescriptorMinorMin, Bool, Diagnostic, DiagnosticSeverity,
        Digest, Disposition, Id, MediaProfile, Operation, OperationDescriptor,
        OperationDescriptorDeterminism, OutputDeclaration, OutputDeclarationKind, Text, Version,
    },
};
#[cfg(test)]
mod tests;

type SelectDestination<'a> = dyn Fn(&str, &ArtifactStorage) -> Result<()> + 'a;
type StageSitemap<'a> = dyn Fn(Product) -> Result<()> + 'a;

pub struct SiteProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    undelivered: std::cell::RefCell<Option<String>>,
    copies: Option<&'a Copies<'a>>,
    checked: std::cell::RefCell<Option<PageChecks>>,
    disk_products: Option<&'a SelectDestination<'a>>,
    sitemap: Option<&'a StageSitemap<'a>>,
    record_capacity: Option<SiteCapacity>,
    processing: std::cell::RefCell<processing::Processing>,
}
impl std::fmt::Debug for SiteProvider<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("SiteProvider")
            .field("id", &self.descriptor.id.0)
            .finish_non_exhaustive()
    }
}
impl<'a> SiteProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>) -> Result<Self> {
        let operation = descriptor
            .operations
            .iter()
            .find(|op| *op.operation == Operation::Render)
            .ok_or_else(|| invalid("site provider requires its declared Render operation"))?;
        if descriptor
            .operations
            .iter()
            .any(|op| !matches!(*op.operation, Operation::Render | Operation::Parse))
        {
            return Err(invalid(
                "site provider supports only Render and zero-output format validation",
            ));
        }
        if operation.config_schema.id.0 != CONFIG_ID
            || operation.config_schema.version.0 != "1.0.0"
            || operation.config_schema.sha256.0 != regen_core::sha256(CONFIG_SCHEMA)
            || operation.result_schema.id.0 != RESULT_ID
            || operation.result_schema.version.0 != "1.0.0"
            || operation.result_schema.sha256.0 != regen_core::sha256(RESULT_SCHEMA)
        {
            return Err(invalid(
                "site descriptor must bind exact auxiliary schema bytes",
            ));
        }
        if descriptor
            .operations
            .iter()
            .filter(|op| *op.operation == Operation::Render)
            .count()
            != 1
            || descriptor
                .operations
                .iter()
                .filter(|op| *op.operation == Operation::Parse)
                .count()
                > 1
        {
            return Err(invalid("duplicate site operation descriptor"));
        }
        for parser in descriptor
            .operations
            .iter()
            .filter(|op| *op.operation == Operation::Parse)
        {
            if parser.config_schema.id.0 != "urn:regen:render:config:1"
                || parser.config_schema.version.0 != "1.0.0"
                || parser.config_schema.sha256.0
                    != regen_core::sha256(crate::provider::CONFIG_SCHEMA)
                || parser.result_schema.id.0 != "urn:regen:render:results:1"
                || parser.result_schema.version.0 != "1.0.0"
                || parser.result_schema.sha256.0
                    != regen_core::sha256(crate::provider::RESULT_SCHEMA)
            {
                return Err(invalid(
                    "site validation must bind the existing document schemas",
                ));
            }
        }
        Ok(Self {
            descriptor,
            undelivered: std::cell::RefCell::default(),
            copies: None,
            disk_products: None,
            sitemap: None,
            record_capacity: None,
            checked: std::cell::RefCell::default(),
            processing: std::cell::RefCell::default(),
        })
    }
    /// Render with the assets and exact files the caller stages and installs
    /// itself: the site's pages see their destinations, never their bytes.
    #[must_use]
    pub fn with_copies(mut self, copies: &'a Copies<'a>) -> Self {
        self.copies = Some(copies);
        self
    }
    pub fn take_processing(&self) -> processing::Processing {
        self.processing.take()
    }
    /// Products delivered to this sink are staged on disk, not retained in memory.
    #[must_use]
    pub fn with_disk_products(mut self, select: &'a SelectDestination<'a>) -> Self {
        self.disk_products = Some(select);
        self
    }
    /// Deliver the fixed sitemap control through host custody, outside the page sink.
    #[must_use]
    pub fn with_hosted_sitemap(
        mut self,
        stage: &'a StageSitemap<'a>,
        capacity: Option<SiteCapacity>,
    ) -> Self {
        self.sitemap = Some(stage);
        self.record_capacity = capacity;
        self
    }
    /// A rejected sink can also refuse the diagnostic describing its refusal.
    pub fn take_undelivered_diagnostic(&self) -> Option<String> {
        self.undelivered.take()
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        limits.validate()?;
        check(context.cancellation)?;
        let declared = self
            .descriptor
            .operations
            .iter()
            .find(|op| *op.operation == *invocation.operation.operation)
            .ok_or_else(|| invalid("operation is not declared by this site provider"))?;
        let schema = invocation.operation.config.schema;
        if schema.id.0 != declared.config_schema.id.0
            || schema.version.0 != declared.config_schema.version.0
            || schema.sha256.0 != declared.config_schema.sha256.0
        {
            return Err(invalid(
                "site invocation config schema differs from the exact descriptor binding",
            ));
        }
        if *invocation.operation.operation == Operation::Parse {
            return validate_output(context, self.checked.borrow().as_ref());
        }
        self.checked.take();
        let selected = profile()?;
        if *invocation.operation.operation != Operation::Render
            || invocation.operation.profile.id.0 != selected.id()
            || invocation.operation.profile.version.0 != selected.version()
            || invocation.operation.profile.sha256.0 != selected.digest()
        {
            return Err(invalid("wrong exact site operation/profile binding"));
        }
        crate::provider::require_schema(context, CONFIG_SCHEMA)?;
        crate::provider::require_schema(context, RESULT_SCHEMA)?;
        crate::provider::require_schema(context, STATIC_INVENTORY_SCHEMA)?;
        let config_artifact = invocation.operation.config.artifact;
        let max = site_accounting::configuration_bytes(limits);
        let config_bytes = read_source(context, config_artifact, 0, max)?;
        let config_metadata = ArtifactStorage::from_view(config_artifact)?;
        let mut captured = Vec::new();
        // Every output declaration, read once and indexed by output identity.
        let mut declarations: BTreeMap<String, Declaration> = BTreeMap::new();
        let mut roles = BTreeSet::new();
        let mut declaration_kind = None;
        let mut declaration_storage = 0u64;
        // Absent: a complete build. Present: one exact closure-bound selection.
        let mut mode = None;
        let mut delivery = None;
        let mut preview = false;
        let mut total = config_bytes.len() as u64;
        let source_maximum = site_accounting::captured_source_bytes(limits);
        for input in invocation.inputs {
            let bytes = read_source(context, input, total, source_maximum)?;
            total += bytes.len() as u64;
            captured.push((
                input.id.0.to_owned(),
                ResourceKind::Data,
                ArtifactStorage::from_view(input)?,
                bytes,
            ));
        }
        for resource in invocation.resources.resources {
            if resource.base.is_some() {
                return Err(invalid(
                    "site resources require explicit logical closure names, not ambient bases",
                ));
            }
            let role = resource.artifact.role.0;
            let table = role == "output-declaration-table";
            let is_declaration = table || role == "output-declaration";
            if is_declaration {
                if declaration_kind
                    .replace(table)
                    .is_some_and(|previous| previous || table)
                {
                    return Err(invalid(
                        "supply one output-declaration-table or individual output-declaration resources, never both",
                    ));
                }
                let maximum = if table {
                    site_accounting::declaration_table_bytes(limits)
                } else {
                    limits.control_bytes
                };
                let a = resource.artifact;
                if resource.kind != regen_core::contracts::ResourceKind::Data
                    || a.media_type
                        != if table {
                            "application/x-ndjson"
                        } else {
                            "application/json"
                        }
                {
                    return Err(invalid(
                        "site output declarations must be common-schema data",
                    ));
                }
                regen_core::CommonContract::from_binding(a.profile)?;
                if a.bytes > maximum {
                    return Err(Error::limit(format!(
                        "site {role}: {} bytes; maximum {maximum}",
                        a.bytes
                    )));
                }
            }
            if resource.kind == regen_core::contracts::ResourceKind::Schema {
                continue;
            }
            let bytes = if is_declaration {
                crate::provider::read(context, resource.artifact, limits.stream_bytes)?
            } else {
                read_source(context, resource.artifact, total, source_maximum)?
            };
            if is_declaration {
                declaration_entries(&bytes, table, limits, |entry| {
                    site_accounting::admit_count(
                        "site output declarations",
                        declarations.len() as u64 + 1,
                        limits,
                        |l| l.outputs,
                    )?;
                    let declaration = Declaration::parse(entry, limits, context.cancellation)?;
                    declaration_storage = declaration_storage.saturating_add(declaration.charge());
                    let maximum = site_accounting::declaration_share(limits);
                    if declaration_storage > maximum {
                        return Err(Error::limit(format!(
                            "site output declarations retain {declaration_storage} bytes; the budget allows {maximum} bytes; reduce declarations or split the site; {}",
                            regen_core::capacity::admitting(limits, |l| declaration_storage
                                <= site_accounting::declaration_share(l)),
                        )));
                    }
                    if !roles.insert(declaration.role.clone())
                        || declarations
                            .insert(declaration.id.clone(), declaration)
                            .is_some()
                    {
                        return Err(invalid("duplicate site output declaration"));
                    }
                    Ok(())
                })?;
                continue;
            }
            if matches!(role, "site-evidence" | "site-preview") {
                preview = role == "site-preview";
                if preview && bytes.as_slice() != b"\"none\"" {
                    return Err(invalid("a preview does not produce a publication record"));
                }
                let selected = collects(&bytes)?;
                if delivery.replace(selected).is_some() {
                    return Err(invalid("duplicate site evidence selection"));
                }
                continue;
            }
            if resource.artifact.role.0 == GENERATION_ROLE {
                let document = Document::parse_with_cancel(&bytes, limits, context.cancellation)?;
                document.root().closed(&["format", "mode"])?;
                document
                    .root()
                    .field("format")?
                    .constant(GENERATION_FORMAT)?;
                let selected = GenerationMode::from_name(document.root().field("mode")?.string()?)?;
                // A full build is the absence of this control, never a second spelling.
                if !selected.tailored() || mode.replace(selected).is_some() {
                    return Err(invalid("duplicate or redundant site generation selection"));
                }
                continue;
            }
            total += bytes.len() as u64;
            let kind = match resource.kind {
                regen_core::contracts::ResourceKind::Template
                | regen_core::contracts::ResourceKind::Include
                | regen_core::contracts::ResourceKind::Import
                | regen_core::contracts::ResourceKind::Partial => ResourceKind::Template,
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-original" =>
                {
                    ResourceKind::Original
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-generated-data" =>
                {
                    ResourceKind::GeneratedData
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-static-inventory" =>
                {
                    ResourceKind::StaticInventory
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-asset" =>
                {
                    ResourceKind::Asset
                }
                regen_core::contracts::ResourceKind::Data => ResourceKind::Data,
                _ => {
                    return Err(invalid(
                        "unsupported resource kind in explicit site closure",
                    ));
                }
            };
            captured.push((
                resource.logical_id.0.to_owned(),
                kind,
                ArtifactStorage::from_view(resource.artifact)?,
                bytes,
            ));
        }
        let resources: Vec<_> = captured
            .iter()
            .map(|(name, kind, artifact, bytes)| Resource {
                name,
                kind: *kind,
                artifact,
                bytes,
            })
            .collect();
        let source = Resource {
            name: "site-config.json",
            kind: ResourceKind::Data,
            artifact: &config_metadata,
            bytes: &config_bytes,
        };
        if delivery.is_some() && mode.is_some() {
            return Err(invalid("conflicting site generation selections"));
        }
        // Each checked product enters the host's stage as soon as it is
        // formed. A later refusal (a cross-page fragment, an output total, a
        // record) fails this invocation, and the host installs nothing of it.
        let mut delivered = 0usize;
        let mut spooled = 0u64;
        let mut stream = |product: Product| -> Result<()> {
            check(context.cancellation)?;
            if delivery == Some(true) {
                let observed = spooled.saturating_add(product.bytes.len() as u64);
                if observed > limits.spool_bytes {
                    return Err(evidence_limit("spool_bytes", observed, limits.spool_bytes));
                }
                spooled = observed;
            }
            let declaration = declarations.get(product.artifact.id()).ok_or_else(|| {
                Error::missing(format!(
                    "missing site declaration for {}",
                    product.destination
                ))
            })?;
            if product.bytes.len() as u64 > declaration.maximum_bytes {
                return Err(Error::limit(format!(
                    "site output {} is {} bytes; its declaration allows {} bytes; reduce the output or increase the declared maximum",
                    product.destination,
                    product.bytes.len(),
                    declaration.maximum_bytes
                )));
            }
            if declaration.role != product.artifact.role()
                || declaration.media_type != product.artifact.media_type()
                || &declaration.profile != product.artifact.profile()
                || (declaration.kind == "report") != (product.artifact.profile() == &selected)
            {
                return Err(invalid("site output differs from its exact declaration"));
            }
            if let Some(select) = self.disk_products {
                select(&product.destination, &product.artifact)?;
            }
            let handle = declaration
                .with_view(|d| sink.begin(d))
                .map_err(|error| sink_error("begin", &product.destination, error))?;
            for bytes in product.bytes.chunks(65_536) {
                check(context.cancellation)?;
                sink.write(handle, bytes)
                    .map_err(|error| {
                        let mut cause = sink_error("write", &product.destination, error);
                        if matches!(error, regen_core::SinkError::LimitExceeded) {
                            cause.message = format!("{} while staging a {}-byte product; reduce the product or the total staged bytes", cause.message, product.bytes.len());
                        }
                        cause
                    })?;
            }
            sink.end(handle)
                .map_err(|error| sink_error("end", &product.destination, error))?;
            delivered += 1;
            Ok(())
        };
        let checked = mode.is_none().then(|| PageChecks::new(invocation));
        if let Some(mode) = mode {
            if self.copies.is_some() {
                return Err(invalid(
                    "a tailored generation renders assets itself; build without copied files",
                ));
            }
            for product in inspect(
                source,
                &resources,
                &Generation::inspection(limits, mode),
                context.cancellation,
            )?
            .products
            {
                stream(product)?;
            }
        } else {
            let mut generation = Generation::site(limits, delivery.unwrap_or(false));
            generation.disk_products = self.disk_products.is_some();
            generation.preview = preview;
            if self.record_capacity.is_some() {
                generation.record_capacity = self.record_capacity;
            }
            let site = render_copied_inner(
                source,
                &resources,
                &generation,
                self.copies,
                context.cancellation,
                &mut stream,
                checked
                    .as_ref()
                    .map(|checks| checks as &dyn template::PageParser),
                self.sitemap,
            )?;
            self.processing.replace(site.processing);
            for member in site.members {
                stream(member)?;
            }
        }
        // Distinct destinations give distinct identities, so the count shows
        // that every declaration was produced.
        if delivered != declarations.len() {
            return Err(invalid(
                "site declarations do not cover the complete final payload/report inventory",
            ));
        }
        self.checked.replace(checked);
        Ok(())
    }
}
impl OperationProvider for SiteProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(()) => Disposition::Completed,
            Err(error) => self.report_failure(sink, error),
        }
    }
}
impl SiteProvider<'_> {
    fn report_failure(&self, sink: &mut dyn OutputSink, mut error: Error) -> Disposition {
        if let Some(hint) = error.hint
            && !matches!(hint, SUMMARY_HINT | INSPECTION_HINT)
        {
            error.message.push_str("; ");
            error.message.push_str(hint);
        }
        if sink
            .diagnostic(&Diagnostic {
                code: &Id(error.code),
                severity: DiagnosticSeverity::Error,
                message: &Text(&error.message),
                phase: error.phase,
                related_ids: &[],
                spans: &[],
                units: &[],
            })
            .is_err()
        {
            self.undelivered.replace(Some(error.message));
        }
        error.disposition
    }
}

#[cfg(test)]
#[test]
fn rejected_sink_diagnostic_retains_the_failing_destination() -> Result<()> {
    with_descriptor(
        &regen_core::sha256(b"site test"),
        &[],
        |descriptor| -> Result<()> {
            let provider = SiteProvider::new(descriptor)?;
            let limits = Limits::bounded();
            let mut sink = regen_build::StagingSink::new(&[], &limits)?;
            let cause = sink
                .end(regen_core::StreamHandle(0))
                .err()
                .ok_or_else(|| invalid("missing sink refusal"))?;
            provider.report_failure(&mut sink, sink_error("end", "assets/data.bin", cause));
            assert_eq!(
                provider.take_undelivered_diagnostic().as_deref(),
                Some("site sink end for assets/data.bin: InvalidState")
            );
            Ok(())
        },
    )?
}
fn declaration_entries(
    bytes: &[u8],
    table: bool,
    limits: &Limits,
    mut visit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    if !table {
        return visit(bytes);
    }
    if bytes.is_empty() {
        return Ok(());
    }
    for (index, line) in bytes
        .strip_suffix(b"\n")
        .unwrap_or(bytes)
        .split(|b| *b == b'\n')
        .enumerate()
    {
        site_accounting::admit_count(
            "output declaration table entries",
            index as u64 + 1,
            limits,
            |l| l.outputs,
        )?;
        let maximum = limits
            .control_bytes
            .min(site_accounting::DECLARATION_ENTRY_BYTES);
        if line.is_empty() || line.len() as u64 > maximum {
            return Err(Error::limit(format!(
                "output declaration table entry {}: {} bytes; allowed range 1 to {maximum} bytes; provide one declaration per line",
                index + 1,
                line.len(),
            )));
        }
        visit(line).map_err(|mut error| {
            error.message = format!(
                "output declaration table entry {}: {}",
                index + 1,
                error.message
            );
            error
        })?;
    }
    Ok(())
}

#[test]
fn declarations_preserve_single_documents_and_refuse_empty_or_oversized_rows() -> Result<()> {
    let limits = Limits::bounded();
    let single = b"{\n  \"id\": \"one\"\n}";
    declaration_entries(single, false, &limits, |doc| {
        assert_eq!(doc, single);
        Ok(())
    })?;
    for invalid in [b"{}\n\n{}".as_slice(), b"\n", &vec![b' '; 2049]] {
        assert!(declaration_entries(invalid, true, &limits, |_| Ok(())).is_err());
    }
    Ok(())
}
pub(super) fn collects(level: &[u8]) -> Result<bool> {
    match level {
        b"\"none\"" | b"\"summary\"" => Ok(false),
        b"\"complete\"" => Ok(true),
        _ => Err(invalid("unknown site evidence level")),
    }
}

/// Role and format of the explicit control selecting a tailored generation mode.
pub const GENERATION_ROLE: &str = "site-generation";
pub const GENERATION_FORMAT: &str = "regen.site-generation/1";
/// Exact control bytes for a tailored mode; a full build declares no control.
pub fn generation_control(mode: GenerationMode) -> Option<Vec<u8>> {
    mode.tailored().then(|| {
        format!(
            "{{\"format\":\"{GENERATION_FORMAT}\",\"mode\":\"{}\"}}",
            mode.name()
        )
        .into_bytes()
    })
}
fn sink_error(phase: &str, destination: &str, error: regen_core::SinkError) -> Error {
    Error::new(
        if matches!(error, regen_core::SinkError::LimitExceeded) {
            Disposition::LimitExceeded
        } else {
            Disposition::ProviderError
        },
        "site_sink",
        format!("site sink {phase} for {destination}: {error:?}"),
    )
}

fn read_source(
    context: &InvocationContext<'_>,
    artifact: &regen_core::contracts::ArtifactRef<'_>,
    retained: u64,
    maximum: u64,
) -> Result<Vec<u8>> {
    let limits = context.invocation.limits;
    let observed = retained.saturating_add(artifact.bytes);
    if observed > maximum {
        return Err(Error::limit(format!(
            "site captured source {} requires {observed} bytes; allowed {maximum} bytes; reduce captured source bytes or split the site; {}",
            artifact.id.0,
            regen_core::capacity::admitting(limits, |candidate| observed
                <= site_accounting::captured_source_bytes(candidate)),
        )));
    }
    crate::provider::read(
        context,
        artifact,
        limits.stream_bytes.min(maximum - retained),
    )
}
struct Declaration {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    kind: String,
    maximum_bytes: u64,
}
impl Declaration {
    fn charge(&self) -> u64 {
        let strings = [
            self.id.capacity(),
            self.id.len(),
            self.role.capacity(),
            self.role.len(),
            self.media_type.capacity(),
            self.kind.capacity(),
            self.profile.id().len(),
            self.profile.version().len(),
            self.profile.digest().len(),
        ]
        .into_iter()
        .map(|n| n as u64)
        .sum();
        site_accounting::declaration_charge(
            (size_of::<Self>() + 2 * size_of::<String>()) as u64,
            strings,
        )
    }
    /// One strict parse of a declaration: unique keys, closed fields.
    fn parse(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let document = Document::parse_with_cancel(bytes, limits, cancel)?;
        let root = document.root();
        root.closed(&[
            "id",
            "role",
            "media_type",
            "profile",
            "kind",
            "maximum_bytes",
        ])?;
        let profile = root.field("profile")?;
        profile.closed(&["id", "version", "sha256"])?;
        let declaration = Self {
            id: root.field("id")?.string()?.to_owned(),
            role: root.field("role")?.string()?.to_owned(),
            media_type: root.field("media_type")?.string()?.to_owned(),
            profile: BindingStorage::new(
                profile.field("id")?.string()?,
                profile.field("version")?.string()?,
                profile.field("sha256")?.string()?,
            )?,
            kind: root.field("kind")?.string()?.to_owned(),
            maximum_bytes: root.field("maximum_bytes")?.integer(u64::MAX)?,
        };
        declaration.validate(limits)?;
        Ok(declaration)
    }
    fn validate(&self, limits: &Limits) -> Result<()> {
        self.profile.validate()?;
        if !regen_core::valid_id(&self.id)
            || !regen_core::valid_id(&self.role)
            || !matches!(self.kind.as_str(), "primary_required" | "report")
            || self.maximum_bytes > limits.output_bytes
        {
            return Err(invalid("invalid site output declaration"));
        }
        Ok(())
    }
    fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                kind: if self.kind == "report" {
                    OutputDeclarationKind::Report
                } else {
                    OutputDeclarationKind::PrimaryRequired
                },
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
}
/// Private to one successful Render on this provider instance. Workers can
/// record only the outcome of the native strict parser, never a caller's flag.
struct PageChecks {
    request: String,
    closure: String,
    limits: Limits,
    pages: std::sync::Mutex<BTreeMap<String, (usize, String)>>,
}
impl PageChecks {
    fn new(invocation: &regen_core::contracts::Invocation<'_>) -> Self {
        Self {
            request: invocation.request_id.0.into(),
            closure: invocation.resources.closure_sha256.0.into(),
            limits: *invocation.limits,
            pages: std::sync::Mutex::default(),
        }
    }

    fn take(
        &self,
        request: &str,
        closure: &str,
        limits: &Limits,
        input: &regen_core::contracts::ArtifactRef<'_>,
    ) -> bool {
        self.request == request
            && self.closure == closure
            && self.limits.memory_bytes == limits.memory_bytes
            && self.limits.output_bytes == limits.output_bytes
            && self.admits_parse(limits)
            && self
                .pages
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(input.id.0)
                .is_some_and(|(len, digest)| len as u64 == input.bytes && digest == input.sha256.0)
    }

    fn publish(&self, artifact: &str, bytes: &[u8], limits: &Limits) {
        if self.admits_parse(limits) {
            self.pages
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(artifact.into(), (bytes.len(), regen_core::sha256(bytes)));
        }
    }

    fn admits_parse(&self, limits: &Limits) -> bool {
        // Destructure exhaustively so a new limit cannot silently be ignored.
        macro_rules! compare {
            ($($field:ident),+) => {{
                let Limits { memory_bytes, output_bytes, $($field),+ } = limits;
                *memory_bytes <= self.limits.memory_bytes && *output_bytes <= self.limits.output_bytes
                    $(&& *$field == self.limits.$field)+
            }};
        }
        compare!(
            control_bytes,
            frame_bytes,
            stream_bytes,
            input_resource_bytes,
            report_bytes,
            stderr_bytes,
            spool_bytes,
            artifacts,
            resources,
            outputs,
            streams,
            open_streams,
            frames,
            units,
            diagnostics,
            depth,
            dag_nodes,
            dag_edges,
            wall_ms,
            cpu_ms,
            cancel_grace_ms,
            kill_grace_ms,
            handshake_ms,
            credit_bytes,
            queue_bytes,
            expansion_nodes,
            alias_depth
        )
    }
}
impl template::PageParser for PageChecks {
    fn html<'a>(
        &self,
        bytes: &'a [u8],
        artifact: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        match template::parse_compacted(bytes, artifact, limits, cancel) {
            Ok(doc) => {
                self.publish(artifact, bytes, limits);
                Ok(doc)
            }
            // Insertion diagnostics precede syntax diagnostics in the renderer.
            Err(error) if error.code == "html_parse" => {
                crate::html::page_parse(bytes, artifact, limits, cancel)
            }
            Err(error) => Err(error),
        }
    }

    fn compacted<'a>(
        &self,
        bytes: &'a [u8],
        artifact: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        accept: &mut dyn FnMut(&crate::html::HtmlDocument<'_>) -> bool,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        let document = template::parse_compacted(bytes, artifact, limits, cancel)?;
        if accept(&document) {
            self.publish(artifact, bytes, limits);
        }
        Ok(document)
    }
}
#[test]
fn page_check_reuses_only_an_exact_native_strict_parse_once() -> Result<()> {
    use template::PageParser;
    let limits = Limits::bounded();
    let checks = PageChecks {
        request: "request".into(),
        closure: "closure".into(),
        limits,
        pages: std::sync::Mutex::default(),
    };
    let page = b"<!doctype html><html><head><title>x</title></head><body></body></html>";
    let media = page_profile(HTML)?;
    let capture =
        |id, bytes: &[u8]| ArtifactStorage::capture(id, "page", HTML, media.clone(), bytes);
    let accepted =
        |id, bytes: &[u8], request: &str, closure: &str, limits: &Limits| -> Result<bool> {
            Ok(capture(id, bytes)?.with_view(|a| checks.take(request, closure, limits, a)))
        };
    let strict = |limits: &Limits| {
        checks
            .html(page, "page", limits, &regen_core::NeverCancel)
            .map(drop)
    };
    strict(&limits)?;
    assert!(!accepted("other", page, "request", "closure", &limits)?);
    assert!(!accepted("page", page, "other", "closure", &limits)?);
    assert!(!accepted("page", page, "request", "other", &limits)?);
    assert!(!accepted(
        "page",
        page,
        "request",
        "closure",
        &Limits::native_documentation()
    )?);
    let mut changed = page.to_vec();
    changed.push(b' ');
    assert!(!accepted("page", &changed, "request", "closure", &limits)?);
    strict(&Limits::native_documentation())?;
    assert!(!accepted("page", page, "request", "closure", &limits)?);
    checks.html(b"<p>no doctype", "page", &limits, &regen_core::NeverCancel)?;
    assert!(!accepted(
        "page",
        b"<p>no doctype",
        "request",
        "closure",
        &limits
    )?);
    strict(&limits)?;
    assert!(accepted("page", page, "request", "closure", &limits)?);
    assert!(!accepted("page", page, "request", "closure", &limits)?);
    strict(&limits)?;
    checks.compacted(
        &changed,
        "page",
        &limits,
        &regen_core::NeverCancel,
        &mut |_| false,
    )?;
    assert!(accepted("page", page, "request", "closure", &limits)?);
    strict(&limits)?;
    assert!(
        checks
            .compacted(
                b"<p>no doctype",
                "page",
                &limits,
                &regen_core::NeverCancel,
                &mut |_| true
            )
            .is_err()
    );
    assert!(accepted("page", page, "request", "closure", &limits)?);
    strict(&limits)?;
    checks.compacted(
        &changed,
        "page",
        &limits,
        &regen_core::NeverCancel,
        &mut |_| true,
    )?;
    assert!(accepted("page", &changed, "request", "closure", &limits)?);
    Ok(())
}
/// Reuse the existing native HTML/JSON parsers for zero-output validation.
/// Opaque assets, including XML, promise byte custody, not grammar validation.
fn validate_output(context: &InvocationContext<'_>, checked: Option<&PageChecks>) -> Result<()> {
    let invocation = context.invocation;
    if invocation.inputs.len() != 1 || invocation.expected_outputs.iter().any(|e| e.maximum != 0) {
        return Err(invalid(
            "site format validation requires one operand and no outputs",
        ));
    }
    crate::provider::require_schema(context, crate::provider::CONFIG_SCHEMA)?;
    crate::provider::require_schema(context, crate::provider::RESULT_SCHEMA)?;
    let input = invocation.inputs[0];
    let config = crate::provider::read(
        context,
        invocation.operation.config.artifact,
        invocation.limits.control_bytes,
    )?;
    let document = Document::parse_with_cancel(&config, invocation.limits, context.cancellation)?;
    let root = document.root();
    root.closed(&[
        "format",
        "profile",
        "mode",
        "frontmatter",
        "unicode",
        "lossless_source",
    ])?;
    root.field("format")?.constant("regen.parse-config/1")?;
    root.field("frontmatter")?.constant("none")?;
    root.field("unicode")?.constant("scalar_exact")?;
    root.field("lossless_source")?.constant("not_requested")?;
    let mode = root.field("mode")?.string()?;
    if !matches!(mode, "strict" | "recovery_preview") {
        return Err(invalid("unknown parse mode"));
    }
    let binding = root.field("profile")?;
    binding.closed(&["id", "version", "sha256"])?;
    if binding.field("id")?.string()? != input.profile.id.0
        || binding.field("version")?.string()? != input.profile.version.0
        || binding.field("sha256")?.string()? != input.profile.sha256.0
        || invocation.operation.profile.id.0 != input.profile.id.0
        || invocation.operation.profile.version.0 != input.profile.version.0
        || invocation.operation.profile.sha256.0 != input.profile.sha256.0
    {
        return Err(invalid("site parser profile differs from actual operand"));
    }
    let bytes = crate::provider::read(context, input, invocation.limits.stream_bytes)?;
    if input.profile.version.0 != "1.0.0" || input.profile.sha256.0 != profiles_digest() {
        return Err(invalid("unbound site payload profile"));
    }
    match input.profile.id.0 {
        "html-pinned-tree-construction" => {
            if mode == "strict"
                && input.media_type == HTML
                && checked.is_some_and(|pages| {
                    pages.take(
                        invocation.request_id.0,
                        invocation.resources.closure_sha256.0,
                        invocation.limits,
                        input,
                    )
                })
            {
                return check(context.cancellation);
            }
            // The same parse a page's insertion check uses (`html::page_parse`),
            // strict or in recovery as configured.
            #[cfg(test)]
            collection_tests::COUNTS.with_borrow_mut(|n| n.html_reparses += 1);
            crate::html::validate_page(
                &bytes,
                input.id.0,
                &crate::html::ParsePolicy {
                    recovery: if mode == "strict" {
                        crate::html::Recovery::Strict
                    } else {
                        crate::html::Recovery::DeclaredRecovery
                    },
                    fragment: None,
                    scripting: false,
                },
                invocation.limits,
                context.cancellation,
            )?;
        }
        "json-rfc8259-unique-utf8" => {
            Document::parse_with_cancel(&bytes, invocation.limits, context.cancellation)?;
        }
        "asset-inventory-and-opaque-copy" => (),
        _ => return Err(invalid("unsupported site payload parser profile")),
    }
    Ok(())
}
/// Canonical compiled descriptor; package digest is supplied from observed
/// executable/package bytes by the host. No identity is synthesized from a version.
pub fn with_descriptor<T>(
    package_sha256: &str,
    asset_media: &[&str],
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    with_descriptor_for(&Limits::bounded(), package_sha256, asset_media, f)
}
/// As `with_descriptor`, declaring the limits of an explicitly selected capacity.
pub fn with_descriptor_for<T>(
    selected: &Limits,
    package_sha256: &str,
    asset_media: &[&str],
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    selected.validate()?;
    if !regen_core::valid_digest(package_sha256) {
        return Err(invalid("invalid observed site package digest"));
    }
    let asset_media: BTreeSet<_> = asset_media
        .iter()
        .copied()
        .filter(|m| *m != "application/xml")
        .collect();
    if asset_media.len() > 60 {
        return Err(Error::limit(format!(
            "site descriptor media alternatives: observed {}, allowed 60; reduce the number of different output media types",
            asset_media.len(),
        )));
    }
    let config = BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?;
    let results = BindingStorage::new(RESULT_ID, "1.0.0", regen_core::sha256(RESULT_SCHEMA))?;
    let site_profile = profile()?;
    let json = json_profile()?;
    let html = BindingStorage::new("html-pinned-tree-construction", "1.0.0", profiles_digest())?;
    let opaque = BindingStorage::new(
        "asset-inventory-and-opaque-copy",
        "1.0.0",
        profiles_digest(),
    )?;
    let parser_config = BindingStorage::new(
        "urn:regen:render:config:1",
        "1.0.0",
        regen_core::sha256(crate::provider::CONFIG_SCHEMA),
    )?;
    let parser_results = BindingStorage::new(
        "urn:regen:render:results:1",
        "1.0.0",
        regen_core::sha256(crate::provider::RESULT_SCHEMA),
    )?;
    Ok(site_profile.with_view(|site_profile| {
        config.with_view(|config| {
            results.with_view(|results| {
                json.with_view(|json| {
                    html.with_view(|html| {
                        opaque.with_view(|opaque| {
                            parser_config.with_view(|parser_config| {
                                parser_results.with_view(|parser_results| {
                                    let json_media = MediaProfile {
                                        media_type: "application/json",
                                        profile: json,
                                    };
                                    let html_media = MediaProfile {
                                        media_type: "text/html",
                                        profile: html,
                                    };
                                    let report_media = MediaProfile {
                                        media_type: "application/json",
                                        profile: site_profile,
                                    };
                                    let xml_media = MediaProfile {
                                        media_type: "application/xml",
                                        profile: opaque,
                                    };
                                    let assets: Vec<_> = asset_media
                                        .iter()
                                        .map(|media_type| MediaProfile {
                                            media_type,
                                            profile: opaque,
                                        })
                                        .collect();
                                    let mut outputs =
                                        vec![&html_media, &json_media, &report_media, &xml_media];
                                    outputs.extend(assets.iter());
                                    let parser_inputs: Vec<_> = outputs
                                        .iter()
                                        .copied()
                                        .filter(|media| media.profile.id.0 != PROFILE_ID)
                                        .collect();
                                    let limits = *selected;
                                    let streaming = Bool(false);
                                    let operation = OperationDescriptor {
                                        operation: &Operation::Render,
                                        inputs: &[&json_media],
                                        outputs: &outputs,
                                        config_schema: config,
                                        result_schema: results,
                                        determinism:
                                            OperationDescriptorDeterminism::PureDeterministic,
                                        inverse_relations: &[],
                                        limits: &limits,
                                        required_capabilities: &[],
                                        streaming: &streaming,
                                    };
                                    let parser = OperationDescriptor {
                                        operation: &Operation::Parse,
                                        inputs: &parser_inputs,
                                        outputs: &[&json_media],
                                        config_schema: parser_config,
                                        result_schema: parser_results,
                                        determinism:
                                            OperationDescriptorDeterminism::PureDeterministic,
                                        inverse_relations: &[],
                                        limits: &limits,
                                        required_capabilities: &[],
                                        streaming: &streaming,
                                    };
                                    f(&AdapterDescriptor {
                                        format: AdapterDescriptorFormat,
                                        id: &Id("regen-site"),
                                        version: &Version(env!("CARGO_PKG_VERSION")),
                                        package_sha256: &Digest(package_sha256),
                                        contract_major: AdapterDescriptorContractMajor::new(
                                            regen_core::CommonContract::V2,
                                        ),
                                        minor_min: AdapterDescriptorMinorMin,
                                        minor_max: AdapterDescriptorMinorMax,
                                        operations: &[&operation, &parser],
                                        license_expression: "Apache-2.0",
                                        notices: &[],
                                        dependencies: &[],
                                        targets: &[&Id("compiled-pure")],
                                    })
                                })
                            })
                        })
                    })
                })
            })
        })
    }))
}
