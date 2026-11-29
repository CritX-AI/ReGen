// SPDX-License-Identifier: Apache-2.0
//! Explicit native control-stylesheet policy. This is not launcher provenance,
//! a font/image decoder, browser readiness, or authority to install CSS.
use super::*;

pub const PROFILE: &str = "trusted-control-stylesheet/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Stylesheet,
    Woff,
    Woff2,
    Png,
    Jpeg,
    Webp,
}
impl ResourceKind {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Stylesheet => "text/css",
            Self::Woff => "font/woff",
            Self::Woff2 => "font/woff2",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
    fn font(self) -> bool {
        matches!(self, Self::Woff | Self::Woff2)
    }
    fn image(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Webp)
    }
}
/// Immutable explicit resource bytes. Identity is checked, not synthesized.
#[derive(Debug)]
pub struct Resource<'a> {
    pub id: &'a str,
    pub path: &'a str,
    pub kind: ResourceKind,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
    pub byte_length: u64,
    pub sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyKind {
    Import,
    Url,
    Font,
}
#[derive(Debug)]
pub struct DependencyDeclaration<'a> {
    pub from: &'a str,
    /// Exact parser-decoded request, not a resolved alias.
    pub request: &'a str,
    pub to: &'a str,
    pub kind: DependencyKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceRange {
    pub start: usize,
    pub end: usize,
}
#[derive(Debug)]
pub struct Dependency<'a> {
    pub from: &'a Resource<'a>,
    pub to: &'a Resource<'a>,
    pub request: &'a str,
    pub kind: DependencyKind,
    /// Native import-record extent in original UTF8 bytes.
    pub span: SourceRange,
    /// Exact original @import rule, including layer/supports/media conditions.
    pub import_rule: Option<SourceRange>,
    pub font_face: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}
#[derive(Debug)]
pub struct FontFace<'a> {
    pub stylesheet: &'a Resource<'a>,
    /// Native per-stylesheet occurrence, including inactive branches.
    pub index: usize,
    pub family: &'a str,
    pub style: FontStyle,
    pub weight: u16,
    pub stretch: u16,
    /// Exact full native rule; other descriptors remain in these source bytes.
    pub span: SourceRange,
}
#[derive(Debug)]
struct Edge {
    from: usize,
    to: usize,
    result: usize,
    event: usize,
    kind: DependencyKind,
    rule: Option<SourceRange>,
    face: Option<usize>,
}
#[derive(Debug)]
struct Face {
    resource: usize,
    result: usize,
    event: usize,
    index: usize,
    style: FontStyle,
    weight: u16,
    stretch: u16,
}
/// Only `admit` constructs this value. There is intentionally no Deserialize,
/// public constructor, mutable observation accessor or caller-engine trait.
#[derive(Debug)]
pub struct AdmittedStylesheets<'a> {
    resources: &'a [Resource<'a>],
    roots: &'a [&'a str],
    engine_identity: &'a str,
    results: Vec<NativeResult>,
    edges: Vec<Edge>,
    faces: Vec<Face>,
    execution: Vec<u8>,
}
impl<'a> AdmittedStylesheets<'a> {
    pub fn profile(&self) -> &'static str {
        PROFILE
    }
    pub fn resources(&self) -> &'a [Resource<'a>] {
        self.resources
    }
    pub fn roots(&self) -> &'a [&'a str] {
        self.roots
    }
    pub fn engine_identity(&self) -> &'a str {
        self.engine_identity
    }
    pub fn native_results(&self) -> &[NativeResult] {
        &self.results
    }
    /// Existing RawInvocation custody/process evidence, not a new registry.
    pub fn execution_evidence(&self) -> &[u8] {
        &self.execution
    }
    pub fn dependencies(&self) -> impl Iterator<Item = Dependency<'_>> {
        self.edges.iter().map(|edge| {
            let event = &self.results[edge.result].events[edge.event];
            Dependency {
                from: &self.resources[edge.from],
                to: &self.resources[edge.to],
                request: &event.value,
                kind: edge.kind,
                span: SourceRange {
                    start: event.start.expect("admitted span"),
                    end: event.end.expect("admitted span"),
                },
                import_rule: edge.rule,
                font_face: edge.face,
            }
        })
    }
    pub fn font_faces(&self) -> impl Iterator<Item = FontFace<'_>> {
        self.faces.iter().map(|face| {
            let event = &self.results[face.result].events[face.event];
            FontFace {
                stylesheet: &self.resources[face.resource],
                index: face.index,
                family: &event.path[1],
                style: face.style,
                weight: face.weight,
                stretch: face.stretch,
                span: SourceRange {
                    start: event.start.expect("admitted span"),
                    end: event.end.expect("admitted span"),
                },
            }
        })
    }
}
/// Caller-owned failure evidence, separate from the primary returned `Error`.
/// `admit` clears prior evidence before any validation. On failure it moves
/// decoded native prefixes here and records the bounded execution-evidence
/// drain separately. On success this stays empty: the admitted value owns them.
#[derive(Debug, Default)]
pub struct AdmissionEvidence {
    pub native_results: Vec<NativeResult>,
    pub execution: Option<Vec<u8>>,
    /// A drain failure never replaces or changes the primary admission error.
    pub evidence_error: Option<Error>,
}
fn invalid(message: &'static str) -> Error {
    Error::invalid("control_css", message)
}
fn missing(message: &'static str) -> Error {
    Error::missing(message)
}
fn provider() -> Error {
    Error::new(
        Disposition::ProviderError,
        "control_css_observer",
        "required complete native control CSS observation is absent or inconsistent",
    )
}
fn span(event: &Event, source: &str) -> Result<SourceRange> {
    let (Some(start), Some(end)) = (event.start, event.end) else {
        return Err(provider());
    };
    if start > end
        || !source.is_char_boundary(start)
        || !source.is_char_boundary(end)
        || end > source.len()
    {
        return Err(provider());
    }
    Ok(SourceRange { start, end })
}
fn text_event(event: &Event) -> Result<()> {
    if event.value_encoding != "text"
        || event.path.len() != event.path_encodings.len()
        || event
            .path_encodings
            .iter()
            .any(|encoding| encoding != "text")
    {
        return Err(provider());
    }
    Ok(())
}
fn validate(
    resources: &[Resource<'_>],
    roots: &[&str],
    declarations: &[DependencyDeclaration<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    started: Instant,
) -> Result<()> {
    check_deadline(limits, cancel, started)?;
    if resources.is_empty()
        || resources.len() as u64 > limits.resources.min(limits.dag_nodes).min(1024)
        || roots.is_empty()
        || roots.len() > 256
        || declarations.len() as u64 > limits.dag_edges.min(4096)
    {
        return Err(Error::limit("control CSS resource/root/edge population"));
    }
    let mut bytes = 0u64;
    for (i, resource) in resources.iter().enumerate() {
        check_deadline(limits, cancel, started)?;
        bytes = bytes
            .checked_add(resource.bytes.len() as u64)
            .filter(|n| *n <= limits.input_resource_bytes)
            .ok_or_else(|| Error::limit("control CSS aggregate source bytes"))?;
        if !regen_core::valid_id(resource.id)
            || resource.id.len() > 512
            || resource.path.len() > 512
            || !crate::inventory::safe(resource.path)
            || resource.media_type != resource.kind.media_type()
            || resource.byte_length != resource.bytes.len() as u64
            || resource.sha256.len() != 64
            || !resource
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || resources[..i].iter().any(|other| {
                other.id == resource.id || other.path.eq_ignore_ascii_case(resource.path)
            })
            || regen_core::sha256(resource.bytes) != resource.sha256
        {
            return Err(invalid(
                "resource identity, MIME, portable path or byte binding differs",
            ));
        }
        if resource.kind == ResourceKind::Stylesheet {
            std::str::from_utf8(resource.bytes).map_err(|_| invalid("stylesheet must be UTF8"))?;
        }
    }
    for (i, root) in roots.iter().enumerate() {
        if roots[..i].contains(root)
            || !resources
                .iter()
                .any(|r| r.id == *root && r.kind == ResourceKind::Stylesheet)
        {
            return Err(invalid("duplicate, missing or non-stylesheet root"));
        }
    }
    for (i, declaration) in declarations.iter().enumerate() {
        cancelled(cancel)?;
        if declaration.request.is_empty()
            || declaration.request.len() > 512
            || !resources
                .iter()
                .any(|r| r.id == declaration.from && r.kind == ResourceKind::Stylesheet)
            || !resources.iter().any(|r| r.id == declaration.to)
            || declarations[..i].iter().any(|d| {
                d.from == declaration.from
                    && d.request == declaration.request
                    && d.kind == declaration.kind
            })
        {
            return Err(invalid("invalid, missing or duplicate declared dependency"));
        }
    }
    Ok(())
}
fn resolve(path: &str, request: &str, budget: &Retention) -> Result<String> {
    if request.is_empty()
        || request.len() > 512
        || request.starts_with('/')
        || request.ends_with('/')
        || request
            .bytes()
            .any(|b| b <= b' ' || b == 127 || matches!(b, b':' | b'\\' | b'%' | b'?' | b'#'))
        || request.contains("//")
    {
        return Err(invalid(
            "external, encoded, query, fragment or ambiguous URL",
        ));
    }
    let capacity = path
        .len()
        .checked_add(request.len())
        .filter(|n| *n <= 1024)
        .ok_or_else(|| Error::limit("control CSS resolution bytes"))?;
    budget.admit(capacity as u64)?;
    let mut resolved = String::new();
    resolved
        .try_reserve_exact(capacity)
        .map_err(|_| Error::limit("control CSS resolution allocation"))?;
    if let Some((parent, _)) = path.rsplit_once('/') {
        resolved.push_str(parent);
    }
    for component in request.split('/') {
        match component {
            "" => return Err(invalid("empty URL path component")),
            "." => {}
            ".." => {
                if resolved.is_empty() {
                    return Err(invalid("resource-set root escape"));
                }
                if let Some(slash) = resolved.rfind('/') {
                    resolved.truncate(slash);
                } else {
                    resolved.clear();
                }
            }
            part => {
                if !resolved.is_empty() {
                    resolved.push('/');
                }
                resolved.push_str(part);
            }
        }
    }
    if !crate::inventory::safe(&resolved) || resolved.len() > 512 {
        return Err(invalid("nonportable resolved resource path"));
    }
    Ok(resolved)
}
struct Observations<'a, 'b> {
    resources: &'a [Resource<'a>],
    declarations: &'a [DependencyDeclaration<'a>],
    results: &'b [NativeResult],
    edges: &'b mut Vec<Edge>,
    faces: &'b mut Vec<Face>,
    used: &'b mut [bool],
    budget: &'b Retention,
    limits: &'b Limits,
    cancel: &'b dyn Cancellation,
}
impl Observations<'_, '_> {
    fn collect(&mut self, resource: usize, result_index: usize) -> Result<()> {
        let input = &self.resources[resource];
        let source =
            std::str::from_utf8(input.bytes).map_err(|_| invalid("stylesheet must be UTF8"))?;
        let result = &self.results[result_index];
        if result.disposition != Disposition::Completed {
            return Err(Error::new(
                result.disposition,
                "control_css_native",
                "native parser or control CSS extraction rejected; observations retained",
            ));
        }
        if !result.output.is_empty()
            || !result.diagnostics.is_empty()
            || !result.dependency_fragments.is_empty()
        {
            return Err(provider());
        }
        let (mut edge_count, mut face_count) = (0usize, 0usize);
        for event in &result.events {
            cancelled(self.cancel)?;
            edge_count += usize::from(event.kind == "control-css/dependency");
            face_count += usize::from(event.kind == "control-css/font-face");
        }
        if self
            .edges
            .len()
            .checked_add(edge_count)
            .is_none_or(|n| n as u64 > self.limits.dag_edges.min(4096))
        {
            return Err(Error::limit("control CSS parsed edge population"));
        }
        if self
            .faces
            .len()
            .checked_add(face_count)
            .is_none_or(|n| n > 256)
        {
            return Err(Error::limit("control CSS font face population"));
        }
        self.budget.vector(self.edges, edge_count)?;
        self.budget.vector(self.faces, face_count)?;
        let mut complete = 0;
        let face_start = self.faces.len();
        for (event_index, event) in result.events.iter().enumerate() {
            cancelled(self.cancel)?;
            if !event.kind.starts_with("control-css/") {
                continue;
            }
            text_event(event)?;
            if event.artifact.as_deref() != Some(input.path) {
                return Err(provider());
            }
            let extent = span(event, source)?;
            match event.kind.as_str() {
                "control-css/complete" => {
                    if event.path.len() != 1
                        || event.path[0] != PROFILE
                        || extent
                            != (SourceRange {
                                start: 0,
                                end: source.len(),
                            })
                    {
                        return Err(provider());
                    }
                    complete += 1;
                }
                "control-css/font-face" => {
                    if event.path.len() != 5
                        || event.path[1].is_empty()
                        || event.path[1].len() > 128
                    {
                        return Err(provider());
                    }
                    let index = event.path[0].parse::<usize>().map_err(|_| provider())?;
                    let style = match event.path[2].as_str() {
                        "normal" => FontStyle::Normal,
                        "italic" => FontStyle::Italic,
                        "oblique" => FontStyle::Oblique,
                        _ => return Err(provider()),
                    };
                    let weight = event.path[3].parse::<u16>().map_err(|_| provider())?;
                    let stretch = event.path[4].parse::<u16>().map_err(|_| provider())?;
                    if index != self.faces.len() - face_start
                        || !(1..=1000).contains(&weight)
                        || !(50..=200).contains(&stretch)
                    {
                        return Err(provider());
                    }
                    self.faces.push(Face {
                        resource,
                        result: result_index,
                        event: event_index,
                        index,
                        style,
                        weight,
                        stretch,
                    });
                }
                "control-css/dependency" | "control-css/import-rule" => {}
                _ => return Err(provider()),
            }
        }
        if complete != 1 {
            return Err(provider());
        }
        for (event_index, event) in result
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == "control-css/dependency")
        {
            cancelled(self.cancel)?;
            if event.path.len() != 2 {
                return Err(provider());
            }
            let kind = match event.path[0].as_str() {
                "import" => DependencyKind::Import,
                "url" => DependencyKind::Url,
                "font" => DependencyKind::Font,
                _ => return Err(provider()),
            };
            let extent = span(event, source)?;
            // Reject CSS-escape spelling tricks as well as percent encodings.
            if source.as_bytes()[extent.start..extent.end].contains(&b'\\') {
                return Err(invalid(
                    "escaped resource request is outside control CSS policy",
                ));
            }
            let resolved = resolve(input.path, &event.value, self.budget)?;
            let target = self
                .resources
                .iter()
                .position(|r| r.path == resolved)
                .ok_or_else(|| missing("native CSS candidate has no exact explicit resource"))?;
            let target_kind = self.resources[target].kind;
            if !match kind {
                DependencyKind::Import => target_kind == ResourceKind::Stylesheet,
                DependencyKind::Font => target_kind.font(),
                DependencyKind::Url => target_kind.image(),
            } {
                return Err(invalid("CSS dependency target role differs"));
            }
            let declared = self
                .declarations
                .iter()
                .position(|d| {
                    d.from == input.id
                        && d.to == self.resources[target].id
                        && d.request == event.value
                        && d.kind == kind
                })
                .ok_or_else(|| missing("native CSS candidate is undeclared"))?;
            self.used[declared] = true;
            let face = if kind == DependencyKind::Font {
                let index = event.path[1].parse::<usize>().map_err(|_| provider())?;
                if !self.faces[face_start..].iter().any(|f| f.index == index) {
                    return Err(provider());
                }
                Some(index)
            } else {
                if !event.path[1].is_empty() {
                    return Err(provider());
                }
                None
            };
            let rule = if kind == DependencyKind::Import {
                let mut rules = result.events.iter().filter(|e| {
                    e.kind == "control-css/import-rule"
                        && e.path.len() == 1
                        && e.path[0].parse::<usize>().ok() == Some(extent.start)
                });
                let rule = span(rules.next().ok_or_else(provider)?, source)?;
                if rules.next().is_some() || rule.start > extent.start || rule.end < extent.end {
                    return Err(provider());
                }
                Some(rule)
            } else {
                None
            };
            self.edges.push(Edge {
                from: resource,
                to: target,
                result: result_index,
                event: event_index,
                kind,
                rule,
                face,
            });
        }
        // Every actual native import record must match an extracted candidate,
        // including original snapshots and the post-parse record population.
        for import in &result.imports {
            cancelled(self.cancel)?;
            if import.request_encoding != "text"
                || !self.edges.iter().any(|e| {
                    e.result == result_index && {
                        let event = &result.events[e.event];
                        event.value == import.request
                            && event.start == import.start
                            && event.end == import.end
                    }
                })
            {
                return Err(provider());
            }
        }
        for face in &self.faces[face_start..] {
            if !self
                .edges
                .iter()
                .any(|e| e.from == resource && e.face == Some(face.index))
            {
                return Err(provider());
            }
        }
        Ok(())
    }
}
fn closure(
    resources: &[Resource<'_>],
    roots: &[&str],
    edges: &[Edge],
    budget: &Retention,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    // Iterative three-colour DFS bounds stack before use and rejects cycles.
    let mut states = Vec::new();
    budget.vector(&mut states, resources.len())?;
    states.resize(resources.len(), 0u8);
    let mut stack = Vec::new();
    budget.vector(&mut stack, resources.len())?;
    for root in roots {
        let index = resources
            .iter()
            .position(|r| r.id == *root)
            .ok_or_else(provider)?;
        if states[index] == 2 {
            continue;
        }
        states[index] = 1;
        stack.push((index, 0usize));
        while let Some((node, next)) = stack.last_mut() {
            cancelled(cancel)?;
            let edge = edges
                .iter()
                .enumerate()
                .skip(*next)
                .find(|(_, e)| e.from == *node);
            if let Some((position, edge)) = edge {
                *next = position + 1;
                match states[edge.to] {
                    1 => return Err(invalid("cyclic CSS resource closure")),
                    0 => {
                        if stack.len() as u64 >= limits.depth {
                            return Err(Error::limit("control CSS closure depth"));
                        }
                        states[edge.to] = 1;
                        stack.push((edge.to, 0));
                    }
                    _ => {}
                }
            } else {
                states[*node] = 2;
                stack.pop();
            }
        }
    }
    if states.contains(&0) {
        return Err(missing(
            "supplied resource is outside the complete root closure",
        ));
    }
    Ok(())
}
/// Parse every supplied stylesheet through the actual registered native engine,
/// validate every candidate against exact declarations, then admit the acyclic
/// root closure. Input bytes are borrowed and never rewritten/transformed.
/// Fonts/images are byte-bound opaque resources, NOT decoder-qualified assets.
pub fn admit<'a>(
    engine: &'a NativeEngine,
    resources: &'a [Resource<'a>],
    roots: &'a [&'a str],
    declarations: &'a [DependencyDeclaration<'a>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    evidence: &mut AdmissionEvidence,
) -> Result<AdmittedStylesheets<'a>> {
    *evidence = AdmissionEvidence::default();
    let mut results = Vec::new();
    if engine.family != Language::Css {
        return Err(invalid(
            "control CSS requires explicitly selected CSS NativeEngine",
        ));
    }
    let started = Instant::now();
    validate(resources, roots, declarations, limits, cancel, started)?;
    let budget = Retention::new(limits.memory_bytes / 8);
    let mut edges = Vec::new();
    let mut faces = Vec::new();
    let mut used = Vec::new();
    let count = resources
        .iter()
        .filter(|r| r.kind == ResourceKind::Stylesheet)
        .count();
    budget.vector(&mut results, count)?;
    budget.vector(&mut used, declarations.len())?;
    used.resize(declarations.len(), false);
    check_deadline(limits, cancel, started)?;
    let mut native_limits = *limits;
    native_limits.wall_ms = limits
        .wall_ms
        .saturating_sub(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64);
    let mut session = engine.start(&native_limits, cancel)?;
    let outcome = (|| -> Result<Vec<u8>> {
        let mut units = 0u64;
        for (resource_index, resource) in resources
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == ResourceKind::Stylesheet)
        {
            check_deadline(limits, cancel, started)?;
            let available = limits
                .units
                .checked_sub(units)
                .filter(|n| *n > 0)
                .ok_or_else(|| Error::limit("control CSS aggregate observation units"))?;
            let result = session.evaluate(&NativeRequest {
                format: "regen.asset-native/1",
                language: Language::Css,
                mode: PROFILE,
                path: resource.path,
                source: std::str::from_utf8(resource.bytes)
                    .map_err(|_| invalid("stylesheet must be UTF8"))?,
                transform: false,
                minify: false,
                maximum_units: available.min(1_000_000),
                resources: &[],
            })?;
            let count = result.events.len() as u64;
            results.push(result);
            units = units
                .checked_add(count)
                .filter(|n| *n <= limits.units)
                .ok_or_else(|| Error::limit("control CSS aggregate observation units"))?;
            if let Some(error) = session.failure() {
                return Err(copy_error(error));
            }
            Observations {
                resources,
                declarations,
                results: &results,
                edges: &mut edges,
                faces: &mut faces,
                used: &mut used,
                budget: &budget,
                limits,
                cancel,
            }
            .collect(resource_index, results.len() - 1)?;
        }
        if used.contains(&false) {
            return Err(invalid(
                "declared dependency has no actual native candidate",
            ));
        }
        closure(resources, roots, &edges, &budget, limits, cancel)?;
        check_deadline(limits, cancel, started)?;
        let execution = session.evidence(limits.report_bytes, cancel)?;
        check_deadline(limits, cancel, started)?;
        Ok(execution)
    })();
    match outcome {
        Ok(execution) => Ok(AdmittedStylesheets {
            resources,
            roots,
            engine_identity: engine.closure_sha256(),
            results,
            edges,
            faces,
            execution,
        }),
        Err(error) => {
            evidence.native_results = results;
            match session.evidence(limits.report_bytes, cancel) {
                Ok(bytes) => evidence.execution = Some(bytes),
                Err(drain_error) => evidence.evidence_error = Some(drain_error),
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Never;
    impl Cancellation for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    struct Stop;
    impl Cancellation for Stop {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    fn css<'a>(id: &'a str, path: &'a str, bytes: &'a [u8], digest: &'a str) -> Resource<'a> {
        Resource {
            id,
            path,
            kind: ResourceKind::Stylesheet,
            media_type: "text/css",
            bytes,
            byte_length: bytes.len() as u64,
            sha256: digest,
        }
    }
    #[test]
    fn resolution_rejects_network_aliases_encoding_and_root_escapes() {
        let budget = Retention::new(65536);
        for candidate in [
            "https://example.test/a",
            "//example.test/a",
            "/a",
            "../../a",
            "%2e%2e/a",
            "a%2fb",
            "a?x",
            "a#x",
            "data:image/png,x",
            "a\\b",
            "a//b",
            "a/",
            " a",
            "NUL",
            "a.",
        ] {
            assert!(
                resolve("css/main.css", candidate, &budget).is_err(),
                "{candidate}"
            );
        }
        assert_eq!(
            resolve("css/main.css", "../fonts/a.woff2", &budget).unwrap(),
            "fonts/a.woff2"
        );
        assert_eq!(
            resolve("css/main.css", "./nested/a.css", &budget).unwrap(),
            "css/nested/a.css"
        );
        assert!(resolve("main.css", "a.css", &Retention::new(0)).is_err());
    }
    #[test]
    fn identity_mime_collisions_population_and_cancellation_fail_before_launch() {
        let digest = regen_core::sha256(b"a{}");
        let limits = Limits::bounded();
        let sources = [css("root", "main.css", b"a{}", &digest)];
        validate(&sources, &["root"], &[], &limits, &Never, Instant::now()).unwrap();
        assert_eq!(
            validate(&sources, &["root"], &[], &limits, &Stop, Instant::now())
                .unwrap_err()
                .disposition,
            Disposition::Cancelled
        );
        let mut limited = limits;
        limited.input_resource_bytes = 2;
        assert_eq!(
            validate(&sources, &["root"], &[], &limited, &Never, Instant::now())
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        let wrong = [css("root", "main.css", b"b{}", &digest)];
        assert!(validate(&wrong, &["root"], &[], &limits, &Never, Instant::now()).is_err());
        let colliding = [
            css("root", "Main.css", b"a{}", &digest),
            css("other", "main.css", b"a{}", &digest),
        ];
        assert!(validate(&colliding, &["root"], &[], &limits, &Never, Instant::now()).is_err());
        let mut wrong_mime = css("root", "main.css", b"a{}", &digest);
        wrong_mime.media_type = "text/css;charset=utf-8";
        assert!(
            validate(
                &[wrong_mime],
                &["root"],
                &[],
                &limits,
                &Never,
                Instant::now()
            )
            .is_err()
        );
    }
    #[test]
    fn generic_native_success_cannot_stand_in_for_required_observer() {
        let digest = regen_core::sha256(b"");
        let sources = [css("root", "main.css", b"", &digest)];
        let results = [NativeResult {
            format: "regen.asset-native-result/1".into(),
            disposition: Disposition::Completed,
            output: String::new(),
            output_encoding: "text".into(),
            events: Vec::new(),
            imports: Vec::new(),
            diagnostics: Vec::new(),
            dependency_fragments: Vec::new(),
        }];
        let mut edges = Vec::new();
        let mut faces = Vec::new();
        let mut observations = Observations {
            resources: &sources,
            declarations: &[],
            results: &results,
            edges: &mut edges,
            faces: &mut faces,
            used: &mut [],
            budget: &Retention::new(65536),
            limits: &Limits::bounded(),
            cancel: &Never,
        };
        assert_eq!(
            observations.collect(0, 0).unwrap_err().code,
            "control_css_observer"
        );
    }
    #[test]
    fn closure_rejects_cycles_missing_roots_unreachable_resources_and_depth() {
        let digest = regen_core::sha256(b"");
        let resources = [
            css("a", "a.css", b"", &digest),
            css("b", "b.css", b"", &digest),
        ];
        let edge = |from, to| Edge {
            from,
            to,
            result: 0,
            event: 0,
            kind: DependencyKind::Import,
            rule: None,
            face: None,
        };
        let limits = Limits::bounded();
        let budget = Retention::new(65536);
        closure(&resources, &["a"], &[edge(0, 1)], &budget, &limits, &Never).unwrap();
        assert!(
            closure(
                &resources,
                &["a"],
                &[edge(0, 1), edge(1, 0)],
                &budget,
                &limits,
                &Never
            )
            .is_err()
        );
        assert!(closure(&resources, &["a"], &[], &budget, &limits, &Never).is_err());
        let mut shallow = limits;
        shallow.depth = 1;
        assert_eq!(
            closure(&resources, &["a"], &[edge(0, 1)], &budget, &shallow, &Never)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(
            closure(&resources, &["a"], &[edge(0, 1)], &budget, &limits, &Stop)
                .unwrap_err()
                .disposition,
            Disposition::Cancelled
        );
    }
}
