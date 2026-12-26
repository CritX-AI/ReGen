// SPDX-License-Identifier: Apache-2.0
//! The selected Tera grammar/evaluator, instrumented at its native parser and
//! call-stack boundaries. No output-string matching or alternate evaluation.
use crate::{SourceSpan, admit, check};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Limits, Universe},
};
use regen_formats::{
    json::{Document, Kind, Node},
    source::Inventory,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    io::Write,
};
use tera::{
    Context, Tera, Value, ast,
    observation::{Event, Observer},
};

pub const IMPLEMENTATION: &str = "tera/1.20.1-regen.2";
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutputContext {
    HtmlText,
    PlainText,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttributePolicy {
    Deny,
    SafeQuotedSite,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub context: OutputContext,
    /// This is an explicit trust grant over BOTH template and supplied values.
    /// It is not sanitization; omit/false for untrusted values.
    pub trusted_safe: bool,
    pub environment: BTreeMap<String, String>,
    pub attributes: AttributePolicy,
}
pub struct Resource<'a> {
    pub name: &'a str,
    pub artifact: &'a str,
    pub bytes: &'a [u8],
}
impl fmt::Debug for Resource<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resource")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// Exact context bytes and their explicit source-artifact owner.
#[derive(Clone, Copy)]
pub struct ContextInput<'a> {
    pub bytes: &'a [u8],
    pub artifact: &'a str,
}
impl fmt::Debug for ContextInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextInput")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Dependency {
    pub template: String,
    pub from: SourceSpan,
    pub target: String,
    pub present: bool,
    pub kind: &'static str,
    pub group: usize,
    pub candidate: usize,
    pub ignore_missing: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct ValueOrigin {
    pub pointer: Option<String>,
    pub span: SourceSpan,
}
#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Observation {
    Enter {
        span: SourceSpan,
        kind: &'static str,
        parent: Option<usize>,
    },
    Exit {
        enter: usize,
    },
    Lookup {
        #[serde(serialize_with = "crate::serialize_text")]
        key: String,
        frame: Option<usize>,
        kind: String,
        iteration: Option<usize>,
        #[serde(serialize_with = "crate::serialize_optional_text")]
        loop_key: Option<String>,
        found: bool,
        direct: Option<ValueOrigin>,
        binding: Option<usize>,
        consumer: Option<usize>,
    },
    Assignment {
        key: String,
        global: bool,
        frame: usize,
        declaration: Option<SourceSpan>,
        contributor_events: Vec<usize>,
    },
    Argument {
        key: String,
        defaulted: bool,
        declaration: Option<SourceSpan>,
        contributor_events: Vec<usize>,
    },
    Evaluate {
        span: SourceSpan,
        consumer: Option<usize>,
        executed: bool,
    },
    Function {
        name: String,
        direct: Option<ValueOrigin>,
        origin_unknown: bool,
        consumer: Option<usize>,
    },
    LoopBinding {
        frame: usize,
        value_name: String,
        contributor_events: Vec<usize>,
    },
    Frame {
        id: usize,
        kind: String,
        name: String,
        template: String,
        parent: usize,
    },
    Pop {
        frame: usize,
    },
    Iteration {
        frame: usize,
    },
    Safe {
        trusted: bool,
        consumer: Option<usize>,
    },
    Emit {
        start: usize,
        end: usize,
        occurrences: Vec<usize>,
        contributor_events: Vec<usize>,
    },
}
#[derive(Debug, Serialize)]
pub struct Rendered {
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// Strictly parsed final tree, consumed immediately by the site's link check.
    #[cfg(feature = "site")]
    #[serde(skip)]
    pub(crate) checked_tree: Option<crate::html::DomNode>,
    pub implementation: &'static str,
    pub dependencies: Vec<Dependency>,
    pub observations: Vec<Observation>,
    pub static_branches_are_runtime_coverage: bool,
}

pub fn source_units(
    bytes: &[u8],
    artifact: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&regen_core::contracts::UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let text = admit(bytes, limits, cancel)?;
    let guard = ParseBudget::new(bytes.len(), limits, cancel);
    let occurrences = guard.finish(tera::observation::occurrences_bounded(
        text,
        limits.units.min(limits.memory_bytes / 512) as usize,
        limits.depth.saturating_mul(16) as usize,
        Some(&guard),
    ))?;
    if occurrences.len() as u64 > limits.units {
        return Err(Error::limit("template occurrences"));
    }
    let mut inventory = Inventory::new(artifact, bytes, limits, cancel, visitor)?;
    inventory.emit(Universe::SourceBytes, Some(0..bytes.len()), &["original"])?;
    inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..bytes.len()), &[])?;
    if bytes.is_empty() {
        inventory.emit(Universe::LexicalTrivia, Some(0..0), &[])?;
    }
    let mut boundaries = BTreeSet::from([0, bytes.len()]);
    for (id, occurrence) in occurrences.iter().enumerate() {
        check(cancel)?;
        boundaries.insert(occurrence.start);
        boundaries.insert(occurrence.end);
        let index = id.to_string();
        inventory.emit(
            Universe::Syntax,
            Some(occurrence.start..occurrence.end),
            &[&occurrence.rule, &index],
        )?;
        if matches!(
            occurrence.rule.as_str(),
            "if_tag" | "elif_tag" | "else_tag" | "for_tag" | "macro_definition" | "block"
        ) {
            inventory.emit(
                Universe::ProgramBranches,
                Some(occurrence.start..occurrence.end),
                &[&occurrence.rule, &index],
            )?;
        }
        if matches!(
            occurrence.rule.as_str(),
            "int" | "float" | "boolean" | "string"
        ) {
            inventory.emit(
                Universe::TypedValues,
                Some(occurrence.start..occurrence.end),
                &[&occurrence.rule, &index],
            )?;
        }
    }
    // Disjoint original lexical/trivia leaves, not overlapping parent spans.
    let mut previous = 0;
    for end in boundaries {
        if end > previous {
            let ordinal = previous.to_string();
            inventory.emit(
                Universe::LexicalTrivia,
                Some(previous..end),
                &["original-leaf", &ordinal],
            )?;
        }
        previous = end;
    }
    inventory.emit(Universe::DomainObligations, None, &["resource-closure"])?;
    inventory.emit(Universe::DomainObligations, None, &["context-policy"])
}

/// Validate the actual native AST as well as the sole selected grammar, with
/// the same invocation-local parser limits used by rendering and extraction.
pub fn validate_source(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    let text = admit(bytes, limits, cancel)?;
    let guard = ParseBudget::new(bytes.len(), limits, cancel);
    guard
        .finish(tera::Template::new_bounded(
            "source",
            None,
            text,
            limits.units.min(limits.memory_bytes / 512) as usize,
            limits.depth.saturating_mul(16) as usize,
            Some(&guard),
            Some(&guard),
        ))
        .map(|_| ())
}

#[cfg(feature = "site")]
mod checked;

/// An HTML parser used by the renderer's insertion check. The host still
/// invokes the registered format operation on the staged product.
#[cfg(feature = "site")]
pub trait PageParser: Sync {
    /// The parse of these bytes under this identity and admission.
    /// # Errors
    /// The parse's own refusals, as [`crate::html::page_parse`] gives them.
    fn html<'a>(
        &self,
        bytes: &'a [u8],
        artifact: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<crate::html::HtmlDocument<'a>>;

    /// Strictly parse candidate bytes and publish their verdict only if `accept`
    /// confirms the relation. A refusal leaves the original verdict in place.
    ///
    /// # Errors
    /// Refuses a candidate the strict parser cannot accept.
    fn compacted<'a>(
        &self,
        bytes: &'a [u8],
        artifact: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        accept: &mut dyn FnMut(&crate::html::HtmlDocument<'_>) -> bool,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        let document = parse_compacted(bytes, artifact, limits, cancel)?;
        accept(&document);
        Ok(document)
    }
}

#[cfg(feature = "site")]
pub(crate) fn parse_compacted<'a>(
    bytes: &'a [u8],
    artifact: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<crate::html::HtmlDocument<'a>> {
    let mut policy = crate::html::ParsePolicy::document_recovery();
    policy.recovery = crate::html::Recovery::Strict;
    crate::html::parse_ranges(bytes, artifact, &policy, limits, cancel)
}

#[cfg(feature = "site")]
pub(crate) type PageFinish<'a> =
    dyn FnMut(crate::html::HtmlDocument<'_>, &mut [Observation]) -> Result<PageOutput> + 'a;

#[cfg(feature = "site")]
pub(crate) struct PageOutput {
    pub(crate) replacement: Option<Vec<u8>>,
    pub(crate) tree: Option<crate::html::DomNode>,
}

#[cfg(feature = "site")]
pub(crate) struct PageCheck<'a> {
    pub(crate) site: bool,
    pub(crate) artifact: &'a str,
    pub(crate) parser: Option<&'a dyn PageParser>,
    pub(crate) finish: Option<&'a mut PageFinish<'a>>,
}

#[cfg(feature = "site")]
impl PageCheck<'_> {
    fn parse<'a>(
        &self,
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        match self.parser {
            Some(parser) => parser.html(bytes, self.artifact, limits, cancel),
            None => crate::html::page_parse(bytes, self.artifact, limits, cancel),
        }
    }

    fn finish(
        self,
        document: crate::html::HtmlDocument<'_>,
        observations: &mut [Observation],
    ) -> Result<PageOutput> {
        if let Some(first) = document.diagnostics.first() {
            return Err(Error::invalid(
                "html_parse",
                "Rendered HTML contains parse errors under strict selected policy",
            )
            .at(first.observed_interval.start));
        }
        match self.finish {
            Some(finish) => finish(document, observations),
            None => Ok(PageOutput {
                replacement: None,
                tree: Some(document.into_tree()),
            }),
        }
    }
}

#[cfg(feature = "html")]
struct InsertionChecks {
    forbidden: Vec<std::ops::Range<usize>>,
    raw: Vec<std::ops::Range<usize>>,
    attributes: Vec<std::ops::Range<usize>>,
}
#[cfg(feature = "html")]
impl InsertionChecks {
    fn new(
        html: &crate::html::HtmlDocument<'_>,
        policy: &Policy,
        limits: &Limits,
        cancel: &dyn Cancellation,
        scripts: Option<&Value>,
    ) -> Self {
        Self {
            forbidden: html.insertion_forbidden_ranges(),
            raw: html.raw_insertion_forbidden_ranges(),
            attributes: if policy.attributes == AttributePolicy::SafeQuotedSite {
                html.safe_site_attribute_ranges(policy.trusted_safe, limits, cancel, scripts)
            } else {
                Vec::new()
            },
        }
    }

    fn forbidden(
        &self,
        html: &crate::html::HtmlDocument<'_>,
        bytes: std::ops::Range<usize>,
        direct: bool,
        enclosing: Option<std::ops::Range<usize>>,
        safe: bool,
    ) -> bool {
        if !direct
            && !enclosing.is_some_and(|outer| {
                !html.self_contained_expansion(bytes.clone(), outer, &self.raw)
            })
        {
            return false;
        }
        if safe {
            return !html.self_contained_expansion(bytes.clone(), bytes, &self.raw);
        }
        let candidate = self
            .attributes
            .partition_point(|range| range.start <= bytes.start);
        if candidate
            .checked_sub(1)
            .and_then(|i| self.attributes.get(i))
            .is_some_and(|range| bytes.end <= range.end)
        {
            return false;
        }
        self.forbidden
            .iter()
            .any(|range| bytes.start < range.end && range.start < bytes.end)
    }
}

/// Render a site product without constructing a trace. HTML output is checked
/// under the strict site parsing policy; text retains its supplied context.
/// # Errors
/// Refuses invalid templates, contexts, unsafe insertions and exhausted execution budgets.
#[cfg(feature = "site")]
pub fn render_product(
    resources: &[Resource<'_>],
    entry: &str,
    context: ContextInput<'_>,
    policy: &Policy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    compile(resources, policy, limits, cancel)?
        .render(entry, context, None, cancel, false, None)
        .map(|p| p.bytes)
}

pub fn render(
    resources: &[Resource<'_>],
    entry: &str,
    context: ContextInput<'_>,
    policy: &Policy,
    policy_source: Option<Resource<'_>>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Rendered> {
    let engine = compile(resources, policy, limits, cancel)?;
    engine.render(
        entry,
        context,
        policy_source,
        cancel,
        true,
        #[cfg(feature = "site")]
        None,
    )
}

/// One admitted template closure with its immutable escaping and environment policy.
pub(crate) struct Environment<'a> {
    tera: Tera,
    sources: BTreeMap<&'a str, Original<'a>>,
    dependencies: Vec<Dependency>,
    policy: &'a Policy,
    limits: &'a Limits,
    template_bytes: u64,
    values_bytes: u64,
    values_memory: u64,
}

pub(crate) fn compile<'a>(
    resources: &[Resource<'a>],
    policy: &'a Policy,
    limits: &'a Limits,
    cancel: &dyn Cancellation,
) -> Result<Environment<'a>> {
    #[cfg(all(test, feature = "site"))]
    crate::site::collection_tests::COUNTS.with_borrow_mut(|n| n.compilations += 1);
    limits.validate()?;
    check(cancel)?;
    if resources.len() as u64 > limits.resources {
        return Err(Error::limit("template resource population"));
    }
    if policy.context == OutputContext::HtmlText && !cfg!(feature = "html") {
        return Err(Error::missing(
            "HTML-text template rendering requires the selected HTML parser for insertion-context validation",
        ));
    }
    // The direct API may have no source artifact. Provenance optionality must
    // never make the retained environment optional in resource accounting.
    if policy.environment.len() as u64 > limits.units {
        return Err(Error::limit("environment population"));
    }
    let environment_storage = (policy.environment.len() as u64)
        .checked_mul(size_of::<(String, String)>() as u64)
        .ok_or_else(|| Error::limit("environment storage"))?;
    let mut environment_bytes = 0u64;
    for (key, value) in &policy.environment {
        check(cancel)?;
        environment_bytes = environment_bytes
            .checked_add(key.len() as u64)
            .and_then(|bytes| bytes.checked_add(value.len() as u64))
            .ok_or_else(|| Error::limit("environment bytes"))?;
    }
    let environment_memory = environment_storage
        .checked_add(environment_bytes)
        .ok_or_else(|| Error::limit("environment storage"))?;
    let mut total = 0u64;
    let mut sources = BTreeMap::new();
    let mut templates = Vec::new();
    let mut template_memory = 0u64;
    for resource in resources {
        total = total
            .checked_add(resource.bytes.len() as u64)
            .ok_or_else(|| Error::limit("resource bytes"))?;
        if total
            .checked_add(environment_bytes)
            .is_none_or(|bytes| bytes > limits.input_resource_bytes)
            || total
                .checked_add(environment_memory)
                .is_none_or(|bytes| bytes > limits.memory_bytes / 8)
        {
            return Err(Error::limit("template closure memory admission"));
        }
        if !regen_core::portable_path(resource.name) || sources.contains_key(resource.name) {
            return Err(Error::invalid(
                "template_resource",
                "duplicate or nonportable explicit template name",
            ));
        }
        let text = admit(resource.bytes, limits, cancel)?;
        sources.insert(
            resource.name,
            Original::new(resource.artifact, resource.bytes)?,
        );
        let mut guard = ParseBudget::new(resource.bytes.len(), limits, cancel);
        guard.retained = template_memory;
        // Native constructors reserve typed allocation layouts before growth;
        // grammar stack depth is not a retained AST multiplier.
        let template = guard.finish(tera::Template::new_bounded(
            resource.name,
            None,
            text,
            usize::try_from(limits.units.min(limits.memory_bytes / 512)).unwrap_or(usize::MAX),
            usize::try_from(limits.depth.saturating_mul(16)).unwrap_or(usize::MAX),
            Some(&guard),
            Some(&guard),
        ))?;
        template_memory = template_memory
            .checked_add(template.storage_bytes().map_err(tera_error)? as u64)
            .ok_or_else(|| Error::limit("template retained AST storage"))?;
        templates.push(template);
    }
    let mut dependencies = Vec::new();
    for template in &templates {
        collect_dependencies(&template.ast, &sources, &mut dependencies, false, limits)?;
    }
    reject_cycles(&dependencies, limits)?;
    if environment_memory > limits.memory_bytes || environment_bytes > limits.input_resource_bytes {
        return Err(Error::limit(
            "template context/policy/environment admission",
        ));
    }
    let tera = link_templates(templates, template_memory, policy, limits, cancel)?;
    Ok(Environment {
        tera,
        sources,
        dependencies,
        policy,
        limits,
        template_bytes: total,
        values_bytes: environment_bytes,
        values_memory: environment_memory,
    })
}

fn link_templates(
    templates: Vec<tera::Template>,
    template_memory: u64,
    policy: &Policy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Tera> {
    // Preserve the actual ancestor population/dependency boundary. Allocation
    // and block-definition cloning are admitted inside the sole native builder.
    let by_name: BTreeMap<_, _> = templates.iter().map(|t| (t.name.as_str(), t)).collect();
    let mut inheritance_steps = 0u64;
    for template in &templates {
        let mut ancestor = Some(template);
        while let Some(current) = ancestor {
            inheritance_steps = inheritance_steps
                .checked_add(1)
                .ok_or_else(|| Error::limit("template inheritance population"))?;
            if inheritance_steps > limits.units {
                return Err(Error::limit("template inheritance population"));
            }
            ancestor = match current.parent.as_deref() {
                Some(name) => Some(*by_name.get(name).ok_or_else(|| {
                    Error::missing("parent template is outside declared closure")
                })?),
                None => None,
            };
        }
    }
    let mut tera = Tera::default();
    // Native templates were already parsed with exact retained occurrences.
    for template in templates {
        tera.templates.insert(template.name.clone(), template);
    }
    let mut inheritance_guard = ParseBudget::new(0, limits, cancel);
    inheritance_guard.retained = template_memory;
    inheritance_guard.finish(tera.build_inheritance_chains_bounded(Some(&inheritance_guard)))?;
    tera.check_macro_files().map_err(tera_error)?;
    tera.autoescape_on(if policy.context == OutputContext::HtmlText {
        vec![""]
    } else {
        vec![]
    });
    // Exact-capacity sorted vector: count * tuple storage plus actual key/value
    // bytes was admitted above, before any clone or function registration. No
    // BTree node-capacity estimate or source-dependent accounting is involved.
    let mut environment = Vec::new();
    environment
        .try_reserve_exact(policy.environment.len())
        .map_err(|error| Error::limit(format!("environment allocation: {error}")))?;
    for (key, value) in &policy.environment {
        check(cancel)?;
        environment.push((key.clone(), value.clone()));
    }
    let temporary_limit = limits.output_bytes.min(limits.memory_bytes / 128);
    tera.register_function("get_env", move |args: &HashMap<String, Value>| {
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| tera::Error::msg("get_env requires a string name"))?;
        if let Ok(index) = environment.binary_search_by(|(key, _)| key.as_str().cmp(name))
            && let Some((_, value)) = environment.get(index)
        {
            if (value.len() as u64)
                .checked_add(size_of::<Value>() as u64)
                .is_none_or(|bytes| bytes > temporary_limit)
            {
                return Err(tera::Error::resource_limit(
                    "environment return value bytes",
                ));
            }
            return Ok(Value::String(value.clone()));
        }
        args.get("default")
            .cloned()
            .ok_or_else(|| tera::Error::msg("environment resource not declared"))
    });
    Ok(tera)
}

impl Environment<'_> {
    pub(crate) fn render(
        &self,
        entry: &str,
        context: ContextInput<'_>,
        policy_source: Option<Resource<'_>>,
        cancel: &dyn Cancellation,
        record: bool,
        #[cfg(feature = "site")] page: Option<PageCheck<'_>>,
    ) -> Result<Rendered> {
        let ContextInput {
            bytes: context_bytes,
            artifact: context_artifact,
        } = context;
        let sources = &self.sources;
        let limits = self.limits;
        let environment_memory = self.values_memory;
        check(cancel)?;
        if !regen_core::valid_id(context_artifact) {
            return Err(Error::invalid(
                "source_identity",
                "original artifact identity is invalid",
            ));
        }
        if !sources.contains_key(entry) {
            return Err(Error::missing("entry template is outside declared closure"));
        }
        let mut total = self
            .template_bytes
            .checked_add(context_bytes.len() as u64)
            .and_then(|n| n.checked_add(policy_source.as_ref().map_or(0, |r| r.bytes.len() as u64)))
            .ok_or_else(|| Error::limit("template context/policy/environment admission"))?;
        if total
            .checked_add(self.values_bytes)
            .is_none_or(|n| n > limits.input_resource_bytes)
            || total
                .checked_add(environment_memory)
                .is_none_or(|n| n > limits.memory_bytes / 8)
        {
            return Err(Error::limit("template closure memory admission"));
        }
        // All enabled expanding builtins pass the invocation-local observer's
        // checked admission before allocation, including range and join.
        let mut context_limits = *limits;
        // The parser limits one scalar to a quarter of its budget, matching
        // the retained context limit (before accounting for the environment).
        context_limits.memory_bytes = limits.memory_bytes / 16;
        let document = Document::parse_with_cancel(context_bytes, &context_limits, cancel)?;
        if document
            .storage_bytes()
            .checked_mul(8)
            .and_then(|n| n.checked_add(environment_memory))
            .is_none_or(|n| n > limits.memory_bytes / 8)
        {
            return Err(Error::limit("template context shape storage"));
        }
        let root = document.root();
        root.object()?;
        let value = to_tera(root, cancel)?;
        let context = Context::from_value(value).map_err(tera_error)?;
        #[cfg(feature = "site")]
        if !record {
            let (bytes, checked_tree) = checked::render(
                self,
                entry,
                &context,
                cancel,
                PageCheck {
                    site: false,
                    artifact: "rendered",
                    parser: None,
                    finish: None,
                },
            )?;
            return Ok(Rendered {
                bytes,
                checked_tree,
                implementation: IMPLEMENTATION,
                dependencies: Vec::new(),
                observations: Vec::new(),
                static_branches_are_runtime_coverage: false,
            });
        }
        #[cfg(not(feature = "site"))]
        debug_assert!(record);
        let mut origins = BTreeMap::new();
        let original_context = Original::new(context_artifact, context_bytes)?;
        for member in root.object()? {
            let value = context.get(&member.key).ok_or_else(|| {
                Error::invalid("context_binding", "converted context member vanished")
            })?;
            bind_origins(
                value,
                &member.value,
                &format!("/{}", escape_pointer(&member.key)),
                &original_context,
                &mut origins,
            )?;
        }
        total = total
            .checked_add(environment_memory)
            .ok_or_else(|| Error::limit("environment retention"))?;
        let environment_origins = self.environment_origins(policy_source, cancel)?;
        self.record(
            entry,
            &context,
            (origins, environment_origins),
            total,
            cancel,
            #[cfg(feature = "site")]
            page,
        )
    }

    /// The invocation bounds context expansion; a worker also has to fit it
    /// and the environment in its own reservation.
    #[cfg(feature = "site")]
    pub(crate) fn context_storage_limit(&self, selected: &Limits) -> u64 {
        (selected.memory_bytes / 8)
            .min(self.limits.memory_bytes)
            .saturating_sub(self.values_memory)
            / 8
    }

    /// Render an artifact-only page from a context the caller assembled as
    /// values, after admission under `context_storage_limit`.
    #[cfg(feature = "site")]
    pub(crate) fn render_values(
        &self,
        entry: &str,
        context: &Context,
        context_bytes: u64,
        cancel: &dyn Cancellation,
        page: PageCheck<'_>,
    ) -> Result<Rendered> {
        let limits = self.limits;
        check(cancel)?;
        if !self.sources.contains_key(entry) {
            return Err(Error::missing("entry template is outside declared closure"));
        }
        let total = self
            .template_bytes
            .checked_add(context_bytes)
            .ok_or_else(|| Error::limit("template context/policy/environment admission"))?;
        if total
            .checked_add(self.values_bytes)
            .is_none_or(|n| n > limits.input_resource_bytes)
            || total
                .checked_add(self.values_memory)
                .is_none_or(|n| n > limits.memory_bytes / 8)
        {
            return Err(Error::limit("template closure memory admission"));
        }
        let (bytes, checked_tree) = checked::render(self, entry, context, cancel, page)?;
        Ok(Rendered {
            bytes,
            checked_tree,
            implementation: IMPLEMENTATION,
            dependencies: Vec::new(),
            observations: Vec::new(),
            static_branches_are_runtime_coverage: false,
        })
    }

    fn environment_origins(
        &self,
        policy_source: Option<Resource<'_>>,
        cancel: &dyn Cancellation,
    ) -> Result<BTreeMap<String, ValueOrigin>> {
        let (policy, limits) = (self.policy, self.limits);
        let mut environment_origins = BTreeMap::new();
        if let Some(resource) = policy_source {
            let document = Document::parse_with_cancel(resource.bytes, limits, cancel)?;
            let original = Original::new(resource.artifact, resource.bytes)?;
            let environment = document.root().field("environment")?.object()?;
            if environment.len() != policy.environment.len() {
                return Err(Error::invalid(
                    "environment_binding",
                    "policy source environment population differs",
                ));
            }
            for member in environment {
                if policy
                    .environment
                    .get(member.key.as_ref())
                    .map(String::as_str)
                    != Some(member.value.string()?)
                {
                    return Err(Error::invalid(
                        "environment_binding",
                        "policy source is not the selected environment",
                    ));
                }
                environment_origins.insert(
                    member.key.to_string(),
                    ValueOrigin {
                        pointer: navigation_pointer(format!(
                            "/environment/{}",
                            escape_pointer(&member.key)
                        )),
                        span: original.span(member.value.span.clone())?,
                    },
                );
            }
        }
        Ok(environment_origins)
    }

    fn record(
        &self,
        entry: &str,
        context: &Context,
        (origins, environment_origins): (
            BTreeMap<usize, ValueOrigin>,
            BTreeMap<String, ValueOrigin>,
        ),
        total: u64,
        cancel: &dyn Cancellation,
        #[cfg(feature = "site")] page: Option<PageCheck<'_>>,
    ) -> Result<Rendered> {
        let (tera, sources, policy, limits) = (&self.tera, &self.sources, self.policy, self.limits);
        #[cfg(all(test, feature = "site"))]
        crate::site::collection_tests::COUNTS.with_borrow_mut(|n| n.recorders += 1);
        let recorder = Recorder {
            state: RefCell::new(State {
                events: Vec::new(),
                active: Vec::new(),
                frames: vec![0],
                macro_frames: BTreeSet::new(),
                bindings: BTreeMap::new(),
                error: None,
                memory: total,
                next_frame: 1,
                arguments: Vec::new(),
                loops: BTreeMap::new(),
            }),
            sources,
            origins,
            environment_origins,
            policy,
            limits,
            cancel,
        };
        let mut output = Output {
            bytes: Vec::new(),
            recorder: &recorder,
        };
        let selected = tera.get_template(entry).map_err(tera_error)?;
        let result =
            tera::Renderer::new(selected, tera, context).render_observed(&recorder, &mut output);
        recorder.check_core()?;
        result.map_err(|native| {
            let mut error = tera_error(native);
            if let Some(span) = recorder
                .state
                .borrow()
                .events
                .iter()
                .rev()
                .find_map(|event| match event {
                    Observation::Enter { span, .. } => Some(span),
                    _ => None,
                })
                && let Some((name, _)) = sources
                    .iter()
                    .find(|(_, src)| src.artifact == span.artifact_id)
            {
                error.message = format!(
                    "{} (last evaluated {name}, bytes {}..{})",
                    error.message, span.start, span.end
                );
            }
            error
        })?;
        #[cfg(feature = "site")]
        let replacement = if policy.context == OutputContext::HtmlText {
            let document = match &page {
                Some(page) => page.parse(&output.bytes, limits, cancel)?,
                None => crate::html::page_parse(&output.bytes, "rendered", limits, cancel)?,
            };
            recorder.check_insertions(
                &document,
                page.as_ref()
                    .filter(|p| p.site)
                    .and_then(|_| context.get("library_scripts")),
            )?;
            match page {
                Some(page) => {
                    page.finish(document, &mut recorder.state.borrow_mut().events)?
                        .replacement
                }
                None => None,
            }
        } else {
            None
        };
        #[cfg(all(feature = "html", not(feature = "site")))]
        if policy.context == OutputContext::HtmlText {
            let document = crate::html::parse_ranges(
                &output.bytes,
                "rendered",
                &crate::html::ParsePolicy::document_recovery(),
                limits,
                cancel,
            )?;
            recorder.check_insertions(&document, None)?;
        }
        let bytes = output.bytes;
        #[cfg(feature = "site")]
        let bytes = replacement.unwrap_or(bytes);
        let events = recorder.state.into_inner().events;
        Ok(Rendered {
            bytes,
            #[cfg(feature = "site")]
            checked_tree: None,
            implementation: IMPLEMENTATION,
            dependencies: self.dependencies.clone(),
            observations: events,
            static_branches_are_runtime_coverage: false,
        })
    }
}

#[cfg(feature = "html")]
impl Recorder<'_> {
    fn check_insertions(
        &self,
        html: &crate::html::HtmlDocument<'_>,
        scripts: Option<&Value>,
    ) -> Result<()> {
        let checks = InsertionChecks::new(html, self.policy, self.limits, self.cancel, scripts);
        let state = self.state.borrow();
        let safe_consumers: BTreeSet<_> = state
            .events
            .iter()
            .filter_map(|event| match event {
                Observation::Safe {
                    trusted: true,
                    consumer,
                } => *consumer,
                _ => None,
            })
            .collect();
        let mut expansions = BTreeMap::<usize, (usize, usize)>::new();
        for observation in &state.events {
            if let Observation::Emit {
                start,
                end,
                occurrences,
                ..
            } = observation
            {
                for id in occurrences {
                    if matches!(
                        state.events.get(*id),
                        Some(Observation::Enter {
                            kind: "interpolation",
                            ..
                        })
                    ) {
                        expansions
                            .entry(*id)
                            .and_modify(|range| {
                                range.0 = range.0.min(*start);
                                range.1 = range.1.max(*end);
                            })
                            .or_insert((*start, *end));
                    }
                }
            }
        }
        for observation in &state.events {
            if let Observation::Emit {
                start,
                end,
                occurrences,
                ..
            } = observation
            {
                let interpolation = occurrences.last().is_some_and(|id| {
                    matches!(
                        state.events.get(*id),
                        Some(Observation::Enter {
                            kind: "interpolation" | "filter",
                            ..
                        })
                    )
                });
                let enclosing = occurrences
                    .iter()
                    .rev()
                    .find_map(|id| expansions.get(id))
                    .map(|r| r.0..r.1);
                let trusted_safe = occurrences.iter().any(|id| safe_consumers.contains(id));
                if checks.forbidden(html, *start..*end, interpolation, enclosing, trusted_safe) {
                    let origin =
                        occurrences
                            .iter()
                            .rev()
                            .find_map(|id| match state.events.get(*id) {
                                Some(Observation::Enter { span, .. }) => Some(span),
                                _ => None,
                            });
                    return Err(Error::invalid(
                        "unsafe_html_context",
                        format!(
                            "interpolation at output UTF-8 bytes {start}..{end}, source {origin:?}, requires HTML text or an explicitly selected safe quoted site attribute"
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}
fn tera_error(error: tera::Error) -> Error {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    let mut io_failure = false;
    let mut missing_condition = false;
    let mut limit = false;
    let mut message = String::new();
    while let Some(current) = cause {
        use std::fmt::Write as _;
        if !message.is_empty() {
            message.push_str(": ");
        }
        let _ = write!(message, "{current}");
        if let Some(native) = current.downcast_ref::<tera::Error>() {
            match &native.kind {
                tera::ErrorKind::ResourceLimit(_) => limit = true,
                tera::ErrorKind::MissingVariable {
                    in_condition: true, ..
                } => missing_condition = true,
                tera::ErrorKind::Io(_) => {
                    // Keep traversing: a nested native resource failure may be
                    // wrapped in an I/O error by an admission writer.
                    io_failure = true;
                }
                _ => {}
            }
        }
        cause = current.source();
    }
    if limit {
        Error::limit(message)
    } else if io_failure {
        Error::new(
            regen_core::contracts::Disposition::ProviderError,
            "render_sink",
            message,
        )
    } else if missing_condition {
        Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "tera",
            message,
        )
    } else {
        Error::invalid("tera", message)
    }
}
fn escape_pointer(value: &str) -> String {
    value.replace('~', "~0").replace('/', "~1")
}
fn navigation_pointer(value: String) -> Option<String> {
    if value.contains('\0') {
        None
    } else {
        Some(value)
    }
}
pub(crate) fn to_tera(node: &Node<'_>, cancel: &dyn Cancellation) -> Result<Value> {
    check(cancel)?;
    Ok(match &node.kind {
        Kind::Null => Value::Null,
        Kind::Bool(v) => Value::Bool(*v),
        Kind::String(v) => Value::String(v.to_string()),
        Kind::Number(token) => {
            if let Ok(value) = token.parse::<i64>() {
                Value::from(value)
            } else if let Ok(value) = token.parse::<u64>() {
                Value::from(value)
            } else if !token.contains(['.', 'e', 'E']) {
                return Err(Error::invalid(
                    "tera_number",
                    "JSON integer outside Tera range (-9223372036854775808 through 18446744073709551615)",
                )
                .at(node.span.start));
            } else {
                let value: f64 = token.parse().map_err(|_| {
                    Error::invalid(
                        "tera_number",
                        "number outside selected exact Tera value domain",
                    )
                    .at(node.span.start)
                })?;
                // Fixed-point formatting exposes the exact binary value, rather
                // than shortest-roundtrip spelling (which would hide 0.1 loss).
                let exact = format!("{value:.1074}");
                if !value.is_finite()
                    || regen_formats::json::Decimal::from_token(token)
                        != regen_formats::json::Decimal::from_token(&exact)
                {
                    return Err(Error::invalid(
                        "tera_number",
                        "exact JSON number is not exactly representable by selected Tera binary64",
                    )
                    .at(node.span.start));
                }
                Value::Number(
                    serde_json::Number::from_f64(value)
                        .ok_or_else(|| Error::invalid("tera_number", "nonfinite conversion"))?,
                )
            }
        }
        Kind::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| to_tera(value, cancel))
                .collect::<Result<_>>()?,
        ),
        Kind::Object(members) => Value::Object(
            members
                .iter()
                .map(|member| Ok((member.key.to_string(), to_tera(&member.value, cancel)?)))
                .collect::<Result<_>>()?,
        ),
    })
}
struct Original<'a> {
    artifact: &'a str,
    bytes: &'a [u8],
    digest: String,
}
impl<'a> Original<'a> {
    fn new(artifact: &'a str, bytes: &'a [u8]) -> Result<Self> {
        if !regen_core::valid_id(artifact) {
            return Err(Error::invalid(
                "source_identity",
                "original artifact identity is invalid",
            ));
        }
        Ok(Self {
            artifact,
            bytes,
            digest: regen_core::sha256(bytes),
        })
    }
    fn span(&self, range: std::ops::Range<usize>) -> Result<SourceSpan> {
        if range.start > range.end || range.end > self.bytes.len() {
            return Err(Error::invalid(
                "source_span",
                "native occurrence is outside original source",
            ));
        }
        Ok(SourceSpan {
            artifact_id: self.artifact.into(),
            sha256: self.digest.clone(),
            start: range.start,
            end: range.end,
        })
    }
}
fn bind_origins(
    value: &Value,
    node: &Node<'_>,
    pointer: &str,
    original: &Original<'_>,
    out: &mut BTreeMap<usize, ValueOrigin>,
) -> Result<()> {
    #[cfg(all(test, feature = "site"))]
    crate::site::collection_tests::COUNTS.with_borrow_mut(|n| n.origins += 1);
    out.insert(
        value as *const Value as usize,
        ValueOrigin {
            pointer: navigation_pointer(pointer.into()),
            span: original.span(node.span.clone())?,
        },
    );
    match (&node.kind, value) {
        (Kind::Array(nodes), Value::Array(values)) => {
            for (i, (node, value)) in nodes.iter().zip(values).enumerate() {
                bind_origins(value, node, &format!("{pointer}/{i}"), original, out)?;
            }
        }
        (Kind::Object(nodes), Value::Object(values)) => {
            for member in nodes {
                bind_origins(
                    &values[member.key.as_ref()],
                    &member.value,
                    &format!("{pointer}/{}", escape_pointer(&member.key)),
                    original,
                    out,
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}
/// Static template imports, includes and parents, before linking the selected closure.
///
/// # Errors
/// Refuses malformed templates or exhausted parse and edge budgets.
pub fn dependencies(
    name: &str,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<String>> {
    let text = admit(bytes, limits, cancel)?;
    let guard = ParseBudget::new(bytes.len(), limits, cancel);
    let template = guard.finish(tera::Template::new_bounded(
        name,
        None,
        text,
        usize::try_from(limits.units.min(limits.memory_bytes / 512)).unwrap_or(usize::MAX),
        usize::try_from(limits.depth.saturating_mul(16)).unwrap_or(usize::MAX),
        Some(&guard),
        Some(&guard),
    ))?;
    let sources = BTreeMap::from([(name, Original::new(name, bytes)?)]);
    let mut edges = Vec::new();
    collect_dependencies(&template.ast, &sources, &mut edges, true, limits)?;
    Ok(edges.into_iter().map(|edge| edge.target).collect())
}
fn collect_dependencies(
    nodes: &[ast::Node],
    sources: &BTreeMap<&str, Original<'_>>,
    out: &mut Vec<Dependency>,
    discovering: bool,
    limits: &Limits,
) -> Result<()> {
    for node in nodes {
        if let ast::Node::Located(location, inner) = node {
            let original = sources.get(location.source.as_ref()).ok_or_else(|| {
                Error::invalid(
                    "source_identity",
                    "template occurrence has no original source",
                )
            })?;
            let group = out.len();
            let mut edge = |target: &str, kind, candidate, ignore_missing| -> Result<()> {
                if out.len() as u64 >= limits.dag_edges {
                    return Err(Error::limit("template dependency edges"));
                }
                out.push(Dependency {
                    template: location.source.to_string(),
                    from: original.span(location.start..location.end)?,
                    target: target.into(),
                    present: sources.contains_key(target),
                    kind,
                    group,
                    candidate,
                    ignore_missing,
                });
                Ok(())
            };
            match inner.semantic() {
                ast::Node::Include(_, targets, ignore_missing) => {
                    for (candidate, target) in targets.iter().enumerate() {
                        edge(target, "include", candidate, *ignore_missing)?;
                    }
                    if !discovering
                        && !*ignore_missing
                        && !targets
                            .iter()
                            .any(|target| sources.contains_key(target.as_str()))
                    {
                        return Err(Error::missing(format!(
                            "{} bytes {}..{}: required static include has no declared candidate: {targets:?}",
                            location.source, location.start, location.end
                        )));
                    }
                }
                ast::Node::Extends(_, target) | ast::Node::ImportMacro(_, target, _) => {
                    let kind = if matches!(inner.semantic(), ast::Node::Extends(..)) {
                        "extends"
                    } else {
                        "import"
                    };
                    edge(target, kind, 0, false)?;
                    if !discovering && !sources.contains_key(target.as_str()) {
                        return Err(Error::missing(format!(
                            "{} bytes {}..{}: required static {kind} template {target:?} is outside the declared closure",
                            location.source, location.start, location.end
                        )));
                    }
                }
                _ => {}
            }
        }
        match node.semantic() {
            ast::Node::If(value, _) => {
                for (_, _, body) in &value.conditions {
                    collect_dependencies(body, sources, out, discovering, limits)?;
                }
                if let Some((_, body)) = &value.otherwise {
                    collect_dependencies(body, sources, out, discovering, limits)?;
                }
            }
            ast::Node::Forloop(_, value, _) => {
                collect_dependencies(&value.body, sources, out, discovering, limits)?;
                if let Some(body) = &value.empty_body {
                    collect_dependencies(body, sources, out, discovering, limits)?;
                }
            }
            ast::Node::MacroDefinition(_, value, _) => {
                collect_dependencies(&value.body, sources, out, discovering, limits)?;
            }
            ast::Node::Block(_, value, _) => {
                collect_dependencies(&value.body, sources, out, discovering, limits)?;
            }
            ast::Node::FilterSection(_, value, _) => {
                collect_dependencies(&value.body, sources, out, discovering, limits)?;
            }
            _ => {}
        }
    }
    Ok(())
}
fn reject_cycles(edges: &[Dependency], limits: &Limits) -> Result<()> {
    // Inheritance/import cycles cannot be resolved by the native preprocessor.
    // Include recursion remains grammatical and is bounded by runtime frames.
    fn visit<'a>(
        name: &'a str,
        edges: &'a [Dependency],
        active: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
        depth: u64,
        max: u64,
    ) -> Result<()> {
        if done.contains(name) {
            return Ok(());
        }
        if depth > max || !active.insert(name) {
            return Err(Error::invalid(
                "template_cycle",
                "cyclic or over-depth inheritance/import closure",
            ));
        }
        for edge in edges
            .iter()
            .filter(|edge| edge.template == name && edge.kind != "include" && edge.present)
        {
            visit(&edge.target, edges, active, done, depth + 1, max)?;
        }
        active.remove(name);
        done.insert(name);
        Ok(())
    }
    let mut active = BTreeSet::new();
    let mut done = BTreeSet::new();
    for edge in edges {
        visit(
            &edge.template,
            edges,
            &mut active,
            &mut done,
            0,
            limits.alias_depth.min(32),
        )?;
    }
    Ok(())
}
struct Active {
    event: usize,
    contributors: BTreeSet<usize>,
    inherit_children: bool,
}
struct State {
    events: Vec<Observation>,
    active: Vec<Active>,
    frames: Vec<usize>,
    bindings: BTreeMap<(usize, String), usize>,
    error: Option<Error>,
    memory: u64,
    next_frame: usize,
    arguments: Vec<Arguments>,
    loops: BTreeMap<usize, usize>,
    macro_frames: BTreeSet<usize>,
}
struct Arguments {
    bindings: Vec<(String, usize)>,
    starts: Vec<usize>,
}
struct Recorder<'a> {
    state: RefCell<State>,
    sources: &'a BTreeMap<&'a str, Original<'a>>,
    origins: BTreeMap<usize, ValueOrigin>,
    environment_origins: BTreeMap<String, ValueOrigin>,
    policy: &'a Policy,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
}
impl fmt::Debug for Recorder<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("BoundedTeraObserver")
    }
}
impl Recorder<'_> {
    fn check_core(&self) -> Result<()> {
        if let Some(error) = self.state.borrow_mut().error.take() {
            return Err(error);
        }
        check(self.cancel)?;
        Ok(())
    }
    fn push(&self, state: &mut State, event: Observation) {
        if state.error.is_some() {
            return;
        }
        let bytes = match crate::json(&event, self.limits.report_bytes) {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => {
                state.error = Some(error);
                return;
            }
        };
        state.memory = state.memory.saturating_add(bytes.saturating_mul(4));
        if state.events.len() as u64 >= self.limits.units
            || state.memory > self.limits.memory_bytes
            || state.active.len() as u64 > self.limits.depth
            || state.frames.len().saturating_sub(1) as u64 > self.limits.alias_depth
            || state.macro_frames.len() > 32
        {
            state.error = Some(Error::limit("template observation/recursion budget"));
            return;
        }
        state.events.push(event);
    }
}
impl Observer for Recorder<'_> {
    fn checkpoint(&self) -> tera::Result<()> {
        let mut state = self.state.borrow_mut();
        if state.error.is_none() && self.cancel.is_cancelled() {
            state.error = Some(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "cancelled",
                "template observation cancelled",
            ));
        }
        if state.error.is_some() {
            Err(tera::Error::msg("bounded observation interrupted"))
        } else {
            Ok(())
        }
    }
    fn temporary_limit(&self) -> u64 {
        self.limits.output_bytes.min(self.limits.memory_bytes / 128)
    }
    fn expansion_limit(&self) -> u64 {
        self.limits
            .expansion_nodes
            .min(self.limits.memory_bytes / 128)
    }
    fn budget(&self, bytes: u64) -> tera::Result<()> {
        self.checkpoint()?;
        if bytes > self.temporary_limit() {
            self.state.borrow_mut().error.get_or_insert_with(|| {
                Error::limit("native Tera temporary value/expansion budget")
            });
        }
        self.checkpoint()
    }
    fn event(&self, event: Event<'_>) {
        let mut state = self.state.borrow_mut();
        if state.error.is_some() {
            return;
        }
        match event {
            Event::Enter(location, node) => {
                let Some(original) = self.sources.get(location.source.as_ref()) else {
                    state.error = Some(Error::invalid(
                        "source_identity",
                        "runtime occurrence has no declared source",
                    ));
                    return;
                };
                let span = match original.span(location.start..location.end) {
                    Ok(span) => span,
                    Err(error) => {
                        state.error = Some(error);
                        return;
                    }
                };
                let parent = state.active.last().map(|active| active.event);
                let id = state.events.len();
                self.push(
                    &mut state,
                    Observation::Enter {
                        span,
                        kind: node_kind(node),
                        parent,
                    },
                );
                let lexical = matches!(node, ast::Node::Text(_) | ast::Node::Raw(..));
                if lexical {
                    for active in &mut state.active {
                        if active.inherit_children {
                            active.contributors.insert(id);
                        }
                    }
                }
                let inherit_children = match node {
                    ast::Node::VariableBlock(_, expression) => {
                        !(matches!(expression.val, ast::ExprVal::MacroCall(_))
                            && expression.filters.is_empty()
                            && !expression.negated)
                    }
                    ast::Node::FilterSection(..) | ast::Node::Set(..) => true,
                    _ => false,
                };
                state.active.push(Active {
                    event: id,
                    contributors: if lexical {
                        BTreeSet::from([id])
                    } else {
                        BTreeSet::new()
                    },
                    inherit_children,
                });
                if let ast::Node::FilterSection(_, filter, _) = node
                    && filter.filter.name == "safe"
                    && !self.policy.trusted_safe
                {
                    state.error = Some(Error::invalid(
                        "untrusted_safe",
                        "safe filter section requires explicit template-and-value trust",
                    ));
                }
            }
            Event::Exit => {
                if let Some(active) = state.active.pop() {
                    if let Some(parent) = state.active.last_mut()
                        && parent.inherit_children
                    {
                        parent.contributors.extend(&active.contributors);
                    }
                    self.push(
                        &mut state,
                        Observation::Exit {
                            enter: active.event,
                        },
                    );
                }
            }
            Event::Lookup {
                key,
                whole_key,
                frame,
                kind,
                iteration,
                loop_key,
                value_id,
                found,
            } => {
                let id = state.events.len();
                let consumer = state.active.last().map(|active| active.event);
                let direct = value_id.and_then(|id| self.origins.get(&id)).cloned();
                let frame = frame.and_then(|index| state.frames.get(index).copied());
                let binding_key = if whole_key {
                    key
                } else {
                    key.split('.').next().unwrap_or(key)
                };
                let binding = frame.and_then(|frame| {
                    state
                        .bindings
                        .get(&(frame, binding_key.into()))
                        .copied()
                        .or_else(|| {
                            if kind == "loop" {
                                state.loops.get(&frame).copied()
                            } else {
                                None
                            }
                        })
                });
                self.push(
                    &mut state,
                    Observation::Lookup {
                        key: key.into(),
                        frame,
                        kind: kind.into(),
                        iteration,
                        loop_key,
                        found,
                        direct,
                        binding,
                        consumer,
                    },
                );
                if let Some(active) = state.active.last_mut() {
                    active.contributors.insert(id);
                }
            }
            Event::Assignment { key, global, frame } => {
                let frame = state.frames[frame];
                let contributors = state
                    .active
                    .last()
                    .map(|active| active.contributors.iter().copied().collect())
                    .unwrap_or_default();
                let declaration =
                    state
                        .active
                        .last()
                        .and_then(|active| match state.events.get(active.event) {
                            Some(Observation::Enter { span, .. }) => Some(span.clone()),
                            _ => None,
                        });
                let id = state.events.len();
                self.push(
                    &mut state,
                    Observation::Assignment {
                        key: key.into(),
                        global,
                        frame,
                        declaration,
                        contributor_events: contributors,
                    },
                );
                state.bindings.insert((frame, key.into()), id);
            }
            Event::Frame {
                kind,
                name,
                template,
            } => {
                let parent = *state.frames.last().unwrap_or(&0);
                let id = state.next_frame;
                state.next_frame += 1;
                self.push(
                    &mut state,
                    Observation::Frame {
                        id,
                        kind: kind.into(),
                        name: name.into(),
                        template: template.into(),
                        parent,
                    },
                );
                state.frames.push(id);
                if kind == "macro" {
                    state.macro_frames.insert(id);
                    if state.macro_frames.len() > 32 {
                        state.error = Some(Error::limit("selected Tera macro recursion depth 32"));
                        return;
                    }
                    if let Some(arguments) = state.arguments.pop() {
                        for (key, event) in arguments.bindings {
                            state.bindings.insert((id, key), event);
                        }
                    }
                }
                if kind == "loop" {
                    let contributors = state
                        .active
                        .last()
                        .map(|active| active.contributors.iter().copied().collect())
                        .unwrap_or_default();
                    let event = state.events.len();
                    self.push(
                        &mut state,
                        Observation::LoopBinding {
                            frame: id,
                            value_name: name.into(),
                            contributor_events: contributors,
                        },
                    );
                    state.loops.insert(id, event);
                }
            }
            Event::Pop => {
                if state.frames.len() > 1 {
                    let frame = state.frames.pop().unwrap();
                    state.bindings.retain(|(id, _), _| *id != frame);
                    state.loops.remove(&frame);
                    state.macro_frames.remove(&frame);
                    self.push(&mut state, Observation::Pop { frame });
                }
            }
            Event::Iteration { frame } => {
                let frame = state.frames[frame];
                state.bindings.retain(|(id, _), _| *id != frame);
                self.push(&mut state, Observation::Iteration { frame });
            }
            Event::MacroArguments => state.arguments.push(Arguments {
                bindings: Vec::new(),
                starts: Vec::new(),
            }),
            Event::ArgumentBegin => {
                let start = state.events.len();
                if let Some(arguments) = state.arguments.last_mut() {
                    arguments.starts.push(start);
                }
            }
            Event::ArgumentEnd {
                key,
                defaulted,
                location,
            } => {
                let Some(start) = state
                    .arguments
                    .last_mut()
                    .and_then(|arguments| arguments.starts.pop())
                else {
                    state.error = Some(Error::invalid(
                        "argument_identity",
                        "native macro argument begin/end mismatch",
                    ));
                    return;
                };
                let declaration = match location {
                    Some(location) => match self
                        .sources
                        .get(location.source.as_ref())
                        .ok_or_else(|| {
                            Error::invalid(
                                "source_identity",
                                "argument expression has no original source",
                            )
                        })
                        .and_then(|original| original.span(location.start..location.end))
                    {
                        Ok(span) => Some(span),
                        Err(error) => {
                            state.error = Some(error);
                            return;
                        }
                    },
                    None => None,
                };
                let contributors = (start..state.events.len())
                    .filter(|index| {
                        matches!(
                            state.events[*index],
                            Observation::Lookup { .. }
                                | Observation::Evaluate { .. }
                                | Observation::Function { .. }
                        )
                    })
                    .collect();
                let id = state.events.len();
                self.push(
                    &mut state,
                    Observation::Argument {
                        key: key.into(),
                        defaulted,
                        declaration,
                        contributor_events: contributors,
                    },
                );
                if let Some(arguments) = state.arguments.last_mut() {
                    arguments.bindings.push((key.into(), id));
                }
            }
            Event::Expression {
                safe,
                location,
                executed,
            } => {
                let consumer = state.active.last().map(|active| active.event);
                if let Some(location) = location {
                    let span = match self
                        .sources
                        .get(location.source.as_ref())
                        .ok_or_else(|| {
                            Error::invalid("source_identity", "expression has no original source")
                        })
                        .and_then(|original| original.span(location.start..location.end))
                    {
                        Ok(span) => span,
                        Err(error) => {
                            state.error = Some(error);
                            return;
                        }
                    };
                    let id = state.events.len();
                    self.push(
                        &mut state,
                        Observation::Evaluate {
                            span,
                            consumer,
                            executed,
                        },
                    );
                    if let Some(active) = state.active.last_mut() {
                        active.contributors.insert(id);
                    }
                }
                if safe {
                    self.push(
                        &mut state,
                        Observation::Safe {
                            trusted: self.policy.trusted_safe,
                            consumer,
                        },
                    );
                    if !self.policy.trusted_safe {
                        state.error = Some(Error::invalid(
                            "untrusted_safe",
                            "safe interpolation requires explicit template-and-value trust",
                        ));
                    }
                }
            }
            Event::Function { name, args } => {
                let consumer = state.active.last().map(|active| active.event);
                let environment = (name == "get_env")
                    .then(|| args.get("name").and_then(Value::as_str))
                    .flatten()
                    .filter(|name| self.policy.environment.contains_key(*name));
                let direct = environment
                    .and_then(|name| self.environment_origins.get(name))
                    .cloned();
                let origin_unknown = environment.is_some() && direct.is_none();
                let id = state.events.len();
                self.push(
                    &mut state,
                    Observation::Function {
                        name: name.into(),
                        direct,
                        origin_unknown,
                        consumer,
                    },
                );
                if let Some(active) = state.active.last_mut() {
                    active.contributors.insert(id);
                }
            }
        }
    }
}
/// What a template node writes of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Writes {
    /// Its own source bytes, unchanged.
    Template,
    /// The text of the value it reads, escaped for the policy's output context.
    Value,
    /// Nothing; any output comes from the nodes inside it.
    Nothing,
}
/// The general rule for one kind of template node: whether it reads context
/// values and what it writes itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct NodeRule {
    /// The node kind as [`Observation::Enter`] names it.
    pub kind: &'static str,
    pub reads: bool,
    pub writes: Writes,
}
/// The rules of the node kinds a data-to-report template is built from, as data.
/// `tests/template_rules.rs` holds this table to the engine's own observations:
/// every listed kind behaves as declared, in both output contexts.
pub const NODE_RULES: &[NodeRule] = &[
    NodeRule {
        kind: "text",
        reads: false,
        writes: Writes::Template,
    },
    NodeRule {
        kind: "interpolation",
        reads: true,
        writes: Writes::Value,
    },
    NodeRule {
        kind: "if",
        reads: true,
        writes: Writes::Nothing,
    },
    NodeRule {
        kind: "for",
        reads: true,
        writes: Writes::Nothing,
    },
    NodeRule {
        kind: "include",
        reads: false,
        writes: Writes::Nothing,
    },
];
fn node_kind(node: &ast::Node) -> &'static str {
    match node {
        ast::Node::Text(_) => "text",
        ast::Node::VariableBlock(..) => "interpolation",
        ast::Node::If(..) => "if",
        ast::Node::Forloop(..) => "for",
        ast::Node::MacroDefinition(..) => "macro",
        ast::Node::Include(..) => "include",
        ast::Node::ImportMacro(..) => "import",
        ast::Node::Extends(..) => "extends",
        ast::Node::Block(..) => "block",
        ast::Node::Raw(..) => "raw",
        ast::Node::Set(..) => "set",
        ast::Node::Super => "super",
        ast::Node::FilterSection(..) => "filter",
        ast::Node::Break(..) => "break",
        ast::Node::Continue(..) => "continue",
        ast::Node::Comment(..) => "comment",
        ast::Node::Located(_, inner) => node_kind(inner),
    }
}
struct Output<'a, 'b> {
    bytes: Vec<u8>,
    recorder: &'a Recorder<'b>,
}
impl Write for Output<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut state = self.recorder.state.borrow_mut();
        if state.error.is_some() {
            return Err(std::io::Error::other("bounded output interrupted"));
        }
        if self.recorder.cancel.is_cancelled() {
            state.error = Some(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "cancelled",
                "template output cancelled",
            ));
            return Err(std::io::Error::other("bounded output interrupted"));
        }
        let start = self.bytes.len();
        let Some(end) = start.checked_add(bytes.len()).filter(|end| {
            *end as u64
                <= self
                    .recorder
                    .limits
                    .output_bytes
                    .min(self.recorder.limits.memory_bytes / 4)
        }) else {
            state.error = Some(Error::limit("rendered output bytes"));
            return Err(std::io::Error::other("bounded output interrupted"));
        };
        let occurrences = state.active.iter().map(|active| active.event).collect();
        let contributor_events = state
            .active
            .iter()
            .flat_map(|active| active.contributors.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.recorder.push(
            &mut state,
            Observation::Emit {
                start,
                end,
                occurrences,
                contributor_events,
            },
        );
        if state.error.is_some() {
            return Err(std::io::Error::other("bounded observations interrupted"));
        }
        if self.bytes.try_reserve(bytes.len()).is_err() {
            state.error = Some(Error::limit("rendered output allocation"));
            return Err(std::io::Error::other("bounded output interrupted"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Exact invocation-local callbacks from the sole generated Pest parser.
struct ParseBudget<'a> {
    source_bytes: usize,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    error: RefCell<Option<Error>>,
    queue_peak: Cell<u64>,
    ast_peak: Cell<u64>,
    retained: u64,
}
impl fmt::Debug for ParseBudget<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("BoundedNativePestParse")
    }
}
impl<'a> ParseBudget<'a> {
    fn new(source_bytes: usize, limits: &'a Limits, cancel: &'a dyn Cancellation) -> Self {
        Self {
            source_bytes,
            limits,
            cancel,
            error: RefCell::new(None),
            queue_peak: Cell::new(0),
            ast_peak: Cell::new(0),
            retained: 0,
        }
    }
    fn finish<T>(&self, result: tera::Result<T>) -> Result<T> {
        if let Some(error) = self.error.borrow_mut().take() {
            return Err(error);
        }
        check(self.cancel)?;
        result.map_err(tera_error)
    }
    fn memory_error(&self, queue: u64, ast: u64) -> Option<Error> {
        self.retained
            .checked_add(self.source_bytes as u64)
            .and_then(|n| n.checked_add(queue))
            .and_then(|n| n.checked_add(ast))
            .filter(|n| *n <= self.limits.memory_bytes / 4)
            .is_none()
            .then(|| Error::limit("native parser/AST retained storage"))
    }
}
impl tera::observation::ParseGuard for ParseBudget<'_> {
    fn checkpoint(&self, offset: usize, entries: usize, queue_bytes: usize, depth: usize) -> bool {
        if self.error.borrow().is_some() {
            return false;
        }
        self.queue_peak
            .set(self.queue_peak.get().max(queue_bytes as u64));
        let error = if self.cancel.is_cancelled() {
            check(self.cancel).err()
        } else if offset > self.source_bytes {
            Some(Error::invalid(
                "native_cursor",
                "native parse cursor is outside original source",
            ))
        } else if entries as u64 > self.limits.expansion_nodes.saturating_mul(64) {
            Some(Error::limit("native parser cumulative guarded entries"))
        } else if let Some(error) = self.memory_error(queue_bytes as u64, self.ast_peak.get()) {
            Some(error)
        } else if depth as u64 > self.limits.depth.saturating_mul(16) {
            Some(Error::limit("native parser grammar depth"))
        } else {
            None
        };
        if let Some(error) = error {
            *self.error.borrow_mut() = Some(error.at(offset));
            return false;
        }
        true
    }
    fn failed(&self, offset: usize, reason: &'static str) {
        if self.error.borrow().is_none() {
            *self.error.borrow_mut() = Some(Error::limit(reason).at(offset));
        }
    }
}

impl tera::observation::StorageGuard for ParseBudget<'_> {
    fn admit(&self, bytes: usize) -> tera::Result<()> {
        if self.error.borrow().is_some() {
            return Err(tera::Error::resource_limit(
                "native AST admission interrupted",
            ));
        }
        let error = if self.cancel.is_cancelled() {
            check(self.cancel).err()
        } else {
            self.memory_error(self.queue_peak.get(), bytes as u64)
        };
        if let Some(error) = error {
            *self.error.borrow_mut() = Some(error);
            return Err(tera::Error::resource_limit(
                "native AST allocation admission",
            ));
        }
        self.ast_peak.set(self.ast_peak.get().max(bytes as u64));
        Ok(())
    }
}
