// SPDX-License-Identifier: Apache-2.0
//! YAML 1.2.2 core, one document, string mapping keys. UTF-8 scalars borrow
//! source storage; transcoded input owns scalars. Aliases never clone trees.
use crate::{json_support, source::*};
use granit_parser::{Event, Parser, ScalarStyle, Tag};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::{borrow::Cow, ops::Range};
mod encoding;
pub mod saphyr;
pub(crate) use encoding::diagnostic_width;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    Integer,
    Float,
    PositiveInfinity,
    NegativeInfinity,
    Nan,
}
#[derive(Debug)]
pub enum Kind<'a> {
    Null,
    Bool(bool),
    String(Cow<'a, str>),
    Number {
        kind: NumberKind,
        value: Cow<'a, str>,
    },
    Sequence(Vec<usize>),
    Mapping(Vec<(usize, usize)>),
    Alias(usize),
}
#[derive(Debug)]
pub struct Node<'a> {
    pub kind: Kind<'a>,
    pub span: Range<usize>,
    pub occurrence: u64,
    pub style: Option<ScalarStyle>,
    pub anchor: usize,
    pub tag: Option<Cow<'a, Tag>>,
}
type NumberSpan = (usize, Range<usize>);
type ParsedNodes<'a> = (Vec<Node<'a>>, Vec<NumberSpan>, usize);
pub struct Document<'a> {
    source: Cow<'a, str>,
    offsets: encoding::Offsets,
    original_len: usize,
    nodes: Vec<Node<'a>>,
    // Only transcoded numeric lexemes need a second coordinate space.
    number_spans: Vec<NumberSpan>,
    root: usize,
}
struct Builder<'a, 'l, 'o> {
    parser: Parser<'a, granit_parser::StrInput<'a>>,
    offsets: &'o encoding::Offsets,
    nodes: Vec<Node<'a>>,
    number_spans: Vec<NumberSpan>,
    scalar_span: Option<granit_parser::Span>,
    anchors: Vec<(usize, usize)>,
    budget: Budget<'l>,
}
struct Traversal<'a> {
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    count: u64,
}
impl<'a> Traversal<'a> {
    fn new(limits: &'a Limits, cancel: &'a dyn Cancellation) -> Self {
        Self {
            limits,
            cancel,
            count: 0,
        }
    }
}
fn marker(marker: granit_parser::Marker) -> Result<usize> {
    marker.byte_offset().ok_or_else(|| {
        Error::invalid(
            "yaml_byte_offset",
            "pinned UTF-8 parser did not supply byte offsets",
        )
    })
}
fn parser_options(limits: &Limits) -> granit_parser::Options {
    let mut options = granit_parser::Options::default();
    options.strict_indentation = true;
    options.set_emit_comments(false);
    options.flow_nesting_limit = limits.depth as usize;
    options.block_nesting_limit = limits.depth as usize;
    options.max_directive_bytes = limits.control_bytes.min(limits.memory_bytes / 8) as usize;
    options
}
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        Self::from_source(encoding::decode(bytes, limits, cancel)?, limits, cancel)
    }
    fn from_source(
        source: encoding::Source<'a>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let storage = source.storage();
        let encoding::Source {
            text,
            offsets,
            original_len,
        } = source;
        let (nodes, number_spans, root) = match &text {
            Cow::Borrowed(text) => {
                Self::parse_nodes(text, &offsets, original_len, storage, limits, cancel)?
            }
            Cow::Owned(text) => {
                let (nodes, number_spans, root) = Document::parse_nodes(
                    text,
                    &offsets,
                    original_len,
                    storage + text.len(),
                    limits,
                    cancel,
                )?;
                // Only the transcoded path must detach scalar borrows from its owned backing.
                // Moving the arena iterator retains its allocation; collection children move too.
                (
                    nodes.into_iter().map(owned_node).collect(),
                    number_spans,
                    root,
                )
            }
        };
        let document = Self {
            source: text,
            offsets,
            original_len,
            nodes,
            number_spans,
            root,
        };
        document.walk_expanded(
            root,
            0,
            0,
            &mut [0; 32],
            &mut Traversal::new(limits, cancel),
            &mut |_, _, _| Ok(()),
        )?;
        Ok(document)
    }
    fn parse_nodes(
        source: &'a str,
        offsets: &encoding::Offsets,
        original_len: usize,
        storage: usize,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<ParsedNodes<'a>> {
        // YAML admits an initial BOM. Its original bytes remain lexical units.
        let parser = Parser::new_from_str_with_options(source, parser_options(limits));
        let mut builder = Builder {
            parser,
            offsets,
            nodes: Vec::new(),
            number_spans: Vec::new(),
            scalar_span: None,
            anchors: Vec::new(),
            budget: Budget::new(
                limits,
                cancel,
                original_len as u64 * 128 + 4096 + storage as u64,
            )?,
        };
        let mut documents = 0;
        let mut root = None;
        while let Some((event, event_span)) = builder.next()? {
            match event {
                Event::StreamStart => (),
                Event::DocumentStart(_, version) => {
                    documents += 1;
                    if documents > 1 {
                        return Err(Error::invalid(
                            "yaml_multiple_documents",
                            "baseline accepts exactly one YAML document",
                        )
                        .at(event_span.start));
                    }
                    // YAML 1.2.2 §6.8.1 requires accepting an explicit 1.1 directive.
                    // The pinned scanner always uses 1.2 line breaks, and scalar()
                    // always resolves the 1.2 core schema; the version is metadata,
                    // not a request to enable legacy booleans, numbers or breaks.
                    if version.is_some_and(|v| v.major != 1 || !matches!(v.minor, 1 | 2)) {
                        return Err(Error::invalid(
                            "yaml_version",
                            "only YAML 1.1 and 1.2 directives are admitted, using YAML 1.2 rules",
                        )
                        .at(event_span.start));
                    }
                    let Some((event, start)) = builder.next()? else {
                        return Err(Error::invalid("yaml_document", "missing document root")
                            .at(original_len));
                    };
                    root = Some(builder.node(event, start, 0)?);
                }
                Event::DocumentEnd => (),
                Event::StreamEnd => break,
                _ => {
                    return Err(Error::invalid(
                        "yaml_document",
                        "unexpected event outside document",
                    )
                    .at(event_span.start));
                }
            }
        }
        let root = match root {
            Some(root) => root,
            None => builder.insert(Kind::Null, original_len..original_len, None, 0, None)?,
        };
        Ok((builder.nodes, builder.number_spans, root))
    }
    /// Decoded UTF-8 presentation. Node/inventory spans address the original input bytes,
    /// not this view when the input was UTF-16 or UTF-32.
    pub fn source(&self) -> &str {
        &self.source
    }
    pub(crate) fn number_spelling(&self, index: usize) -> Result<&str> {
        let span = if matches!(self.offsets, encoding::Offsets::Utf8) {
            &self.nodes[index].span
        } else {
            let at = self
                .number_spans
                .binary_search_by_key(&index, |(node, _)| *node)
                .map_err(|_| {
                    Error::invalid("yaml_spelling", "numeric presentation span missing")
                })?;
            &self.number_spans[at].1
        };
        self.source.get(span.clone()).ok_or_else(|| {
            Error::invalid(
                "yaml_spelling",
                "numeric presentation span is not decoded UTF-8",
            )
        })
    }
    pub(crate) fn lexical<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        base: usize,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        encoding::lexical(&self.source, &self.offsets, base, inventory)
    }
    pub fn root(&self) -> &Node<'a> {
        &self.nodes[self.root]
    }
    pub(crate) fn root_index(&self) -> usize {
        self.root
    }
    pub fn nodes(&self) -> &[Node<'a>] {
        &self.nodes
    }
    pub fn node(&self, index: usize) -> Option<&Node<'a>> {
        self.nodes.get(index)
    }
    fn resolved(&self, mut index: usize) -> usize {
        while let Kind::Alias(target) = self.nodes[index].kind {
            index = target;
        }
        index
    }
    fn walk_expanded(
        &self,
        index: usize,
        depth: u64,
        aliases: u64,
        alias_path: &mut [usize; 32],
        traversal: &mut Traversal<'_>,
        visitor: &mut impl FnMut(usize, Option<usize>, &[usize]) -> Result<()>,
    ) -> Result<()> {
        let limits = traversal.limits;
        let cancel = traversal.cancel;
        check_cancel(cancel)?;
        if depth > limits.depth || aliases > limits.alias_depth {
            return Err(Error::limit("YAML expanded depth").at(self.nodes[index].span.start));
        }
        traversal.count = traversal
            .count
            .checked_add(1)
            .filter(|n| *n <= limits.expansion_nodes)
            .ok_or_else(|| Error::limit("YAML expansion nodes"))?;
        match &self.nodes[index].kind {
            Kind::Alias(target) => {
                visitor(index, Some(*target), &alias_path[..aliases as usize])?;
                if aliases as usize >= alias_path.len() {
                    return Err(
                        Error::limit("YAML bounded alias stack").at(self.nodes[index].span.start)
                    );
                }
                alias_path[aliases as usize] = index;
                self.walk_expanded(*target, depth, aliases + 1, alias_path, traversal, visitor)
            }
            Kind::Sequence(values) => {
                visitor(index, None, &alias_path[..aliases as usize])?;
                for child in values {
                    self.walk_expanded(*child, depth + 1, aliases, alias_path, traversal, visitor)?;
                }
                Ok(())
            }
            Kind::Mapping(values) => {
                visitor(index, None, &alias_path[..aliases as usize])?;
                for (key, value) in values {
                    self.walk_expanded(*key, depth + 1, aliases, alias_path, traversal, visitor)?;
                    self.walk_expanded(*value, depth + 1, aliases, alias_path, traversal, visitor)?;
                }
                Ok(())
            }
            _ => visitor(index, None, &alias_path[..aliases as usize]),
        }
    }
    /// Observe every expanded typed node with its exact source node, alias
    /// target (for a reference occurrence), and complete outer→inner alias path.
    /// No expanded subtree is cloned; paths are borrowed only during the call.
    pub fn visit_expanded(
        &self,
        limits: &Limits,
        cancel: &dyn Cancellation,
        mut visitor: impl FnMut(&Node<'a>, Option<&Node<'a>>, &[usize]) -> Result<()>,
    ) -> Result<()> {
        self.walk_expanded(
            self.root,
            0,
            0,
            &mut [0; 32],
            &mut Traversal::new(limits, cancel),
            &mut |index, target, path| {
                visitor(
                    &self.nodes[index],
                    target.map(|index| &self.nodes[index]),
                    path,
                )
            },
        )
    }
    /// Source syntax occurrences and expanded typed occurrences are distinct.
    /// Alias expansion paths name both alias and anchor-node occurrences; the
    /// expanded value span is the source contributor, not an invented alias span.
    pub fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        base: usize,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        self.inventory_bound(
            base,
            inventory,
            &mut crate::semantic::Ignore,
            None,
            crate::semantic::Step::ValueRoot,
        )
    }
    pub(crate) fn inventory_bound<
        'd,
        F: FnMut(&UnitRef<'_>) -> Result<()>,
        B: crate::semantic::Binder<'d>,
    >(
        &'d self,
        base: usize,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        parent: Option<usize>,
        root_step: crate::semantic::Step<'d>,
    ) -> Result<()> {
        use crate::semantic::{Native, Step};
        inventory.emit(
            Universe::Syntax,
            Some(base..base + self.original_len),
            &["yaml", "document"],
        )?;
        for node in &self.nodes {
            let role = role(&node.kind);
            inventory.emit(
                Universe::Syntax,
                Some(base + node.span.start..base + node.span.end),
                &["yaml", role],
            )?;
            if node.anchor != 0 {
                let anchor = node.anchor.to_string();
                inventory.emit(
                    Universe::Syntax,
                    Some(base + node.span.start..base + node.span.end),
                    &["yaml", "anchor-definition", &anchor],
                )?;
            }
        }
        // Scanner tokens retain directives, tags, anchors, alias spellings and
        // explicit empty collection punctuation not necessarily exposed in events.
        let mut options = parser_options(inventory.budget.limits);
        options.set_emit_comments(true);
        let scanner = granit_parser::Scanner::with_options(
            granit_parser::StrInput::new(&self.source),
            options,
        );
        for token in scanner {
            check_cancel(inventory.budget.cancel)?;
            let token = match token {
                Ok(token) => token,
                Err(error) => {
                    return Err(Error::invalid("yaml_syntax", error.to_string())
                        .at(self.offsets.marker(*error.marker())?));
                }
            };
            let range = self.offsets.span(token.span())?;
            let token_role = match token.token_type() {
                granit_parser::TokenType::VersionDirective(..) => "version-directive",
                granit_parser::TokenType::TagDirective(..) => "tag-directive",
                granit_parser::TokenType::ReservedDirective(..) => "reserved-directive",
                granit_parser::TokenType::Anchor(..) => "anchor-token",
                granit_parser::TokenType::Alias(..) => "alias-token",
                granit_parser::TokenType::Tag(..) => "tag-token",
                granit_parser::TokenType::Comment(..) => "comment",
                granit_parser::TokenType::Scalar(style, _) => match style {
                    ScalarStyle::Plain => "plain-scalar",
                    ScalarStyle::SingleQuoted => "single-quoted",
                    ScalarStyle::DoubleQuoted => "double-quoted",
                    ScalarStyle::Literal => "literal-block",
                    ScalarStyle::Folded => "folded-block",
                },
                _ => "structural-token",
            };
            inventory.emit(
                Universe::Syntax,
                Some(base + range.start..base + range.end),
                &["yaml", token_role],
            )?;
        }
        let limits = *inventory.budget.limits;
        let cancel = inventory.budget.cancel;
        #[derive(Clone, Copy)]
        struct Frame {
            node: usize,
            position: usize,
            child: usize,
        }
        let mut frames = [None::<Frame>; 65];
        let mut frame_count = 0usize;
        let mut pending = Some((parent, root_step, self.root));
        self.walk_expanded(
            self.root,
            0,
            0,
            &mut [0; 32],
            &mut Traversal::new(&limits, cancel),
            &mut |index, target, aliases| {
                let n = &self.nodes[index];
                // Resolve logical position from the actual native parent/children,
                // including alias expansion. Nothing is inferred from unit paths.
                let (parent, step, expected) = if let Some(pending) = pending.take() {
                    pending
                } else {
                    loop {
                        let frame = frames[frame_count.checked_sub(1).ok_or_else(|| {
                            Error::invalid("yaml_semantic_index", "native traversal has no parent")
                        })?]
                        .as_mut()
                        .expect("active frame");
                        let next = match &self.nodes[frame.node].kind {
                            Kind::Sequence(children) => children
                                .get(frame.child)
                                .map(|node| (Step::Ordinal(frame.child as u64), *node)),
                            Kind::Mapping(children) => {
                                children.get(frame.child / 2).map(|(key, value)| {
                                    let Kind::String(name) = &self.nodes[self.resolved(*key)].kind
                                    else {
                                        unreachable!("admitted string key")
                                    };
                                    if frame.child % 2 == 0 {
                                        (Step::Key(name), *key)
                                    } else {
                                        (Step::Value(name), *value)
                                    }
                                })
                            }
                            _ => None,
                        };
                        if let Some((step, expected)) = next {
                            frame.child += 1;
                            break (Some(frame.position), step, expected);
                        }
                        frame_count -= 1;
                    }
                };
                if expected != index {
                    return Err(Error::invalid(
                        "yaml_semantic_index",
                        "native child identity differs from expanded traversal",
                    ));
                }
                let target_index = target;
                let occurrence = CounterText::new(index as u64);
                let target = target.map(|index| CounterText::new(index as u64));
                let alias_text: [CounterText; 32] = std::array::from_fn(|at| {
                    CounterText::new(aliases.get(at).copied().unwrap_or(0) as u64)
                });
                let mut path = [""; 37];
                path[0] = "yaml";
                path[1] = if target.is_some() {
                    "alias-expansion"
                } else {
                    role(&n.kind)
                };
                path[2] = occurrence.as_str();
                for (at, text) in alias_text[..aliases.len()].iter().enumerate() {
                    path[3 + at] = text.as_str();
                }
                let mut length = 3 + aliases.len();
                if let Some(target) = &target {
                    path[length] = target.as_str();
                    length += 1;
                }
                let native = match step {
                    Step::Key(name) if target_index.is_none() => Native::Key(name),
                    _ => Native::Yaml(self, index),
                };
                let mut position = 0;
                inventory.emit_bound(
                    Universe::TypedValues,
                    Some(base + n.span.start..base + n.span.end),
                    &path[..length],
                    |unit| {
                        position = bindings.bind(
                            unit,
                            native,
                            parent,
                            if target_index.is_some() {
                                Step::Alias
                            } else {
                                step
                            },
                        )?;
                        Ok(())
                    },
                )?;
                if let Some(target) = target_index {
                    pending = Some((parent, step, target));
                } else if matches!(n.kind, Kind::Sequence(_) | Kind::Mapping(_)) {
                    if frame_count >= frames.len() {
                        return Err(Error::limit("YAML semantic parent depth"));
                    }
                    frames[frame_count] = Some(Frame {
                        node: index,
                        position,
                        child: 0,
                    });
                    frame_count += 1;
                }
                Ok(())
            },
        )
    }
    pub fn serialize(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        self.write(
            self.root,
            crate::Profile::Yaml,
            &mut output,
            &mut Traversal::new(limits, cancel),
            0,
        )?;
        Ok(output)
    }
    /// Explicit checked YAML→JSON conversion. No implicit dates, NaN/null or
    /// nonfinite-to-string encoding is introduced.
    pub fn to_json_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        self.write(
            self.root,
            crate::Profile::Json,
            &mut output,
            &mut Traversal::new(limits, cancel),
            0,
        )?;
        Ok(output)
    }
    /// Write a TOML document directly from the expanded YAML values.
    ///
    /// # Errors
    /// The root is not a mapping, a value cannot be represented in TOML, or a resource limit or cancellation stops traversal.
    #[cfg(feature = "toml")]
    pub fn to_toml_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        self.write(
            self.root,
            crate::Profile::Toml,
            &mut output,
            &mut Traversal::new(limits, cancel),
            0,
        )?;
        Ok(output)
    }
    fn write(
        &self,
        index: usize,
        target: crate::Profile,
        out: &mut Vec<u8>,
        traversal: &mut Traversal<'_>,
        depth: u64,
    ) -> Result<()> {
        let json = target == crate::Profile::Json;
        let toml = target == crate::Profile::Toml;
        let limits = traversal.limits;
        let cancel = traversal.cancel;
        check_cancel(cancel)?;
        traversal.count = traversal
            .count
            .checked_add(1)
            .ok_or_else(|| Error::limit("YAML serialization expansion"))?;
        if traversal.count > limits.expansion_nodes || depth > limits.depth {
            return Err(Error::limit("YAML serialization expansion"));
        }
        let index = self.resolved(index);
        let node = &self.nodes[index];
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        if toml && depth == 0 && !matches!(node.kind, Kind::Mapping(_)) {
            return Err(unsupported(
                "yaml_toml_root",
                "supply a mapping at the document root",
                node.span.start,
            ));
        }
        match &node.kind {
            Kind::Null if toml => Err(unsupported(
                "yaml_toml_null",
                "TOML has no null value; select YAML or JSON",
                node.span.start,
            )),
            Kind::Null => append(out, b"null", maximum),
            Kind::Bool(value) => append(out, if *value { b"true" } else { b"false" }, maximum),
            // JSON output takes the one native JSON spelling (`crate::json`), so a
            // conversion and JSON formatting agree byte for byte; YAML keeps its own.
            Kind::String(value) if json => crate::json::write_string(out, value, maximum),
            Kind::String(value) => quoted(out, value, maximum),
            Kind::Number { kind, value } => {
                write_number(*kind, value, node.span.start, target, out, traversal)
            }
            Kind::Sequence(values) => {
                append(out, b"[", maximum)?;
                for (ordinal, child) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(
                            out,
                            if json {
                                crate::json::VALUE_SEPARATOR
                            } else {
                                b", "
                            },
                            maximum,
                        )?;
                    }
                    self.write(*child, target, out, traversal, depth + 1)?;
                }
                append(out, b"]", maximum)
            }
            Kind::Mapping(values) => {
                let root_table = toml && depth == 0;
                if !root_table {
                    append(out, b"{", maximum)?;
                }
                for (ordinal, (key, value)) in values.iter().enumerate() {
                    if !root_table && ordinal > 0 {
                        append(
                            out,
                            if json {
                                crate::json::VALUE_SEPARATOR
                            } else {
                                b", "
                            },
                            maximum,
                        )?;
                    }
                    self.write(*key, target, out, traversal, depth + 1)?;
                    append(
                        out,
                        if json {
                            crate::json::NAME_SEPARATOR
                        } else if toml {
                            b" = "
                        } else {
                            b": "
                        },
                        maximum,
                    )?;
                    self.write(*value, target, out, traversal, depth + 1)?;
                    if root_table {
                        append(out, b"\n", maximum)?;
                    }
                }
                if root_table {
                    Ok(())
                } else {
                    append(out, b"}", maximum)
                }
            }
            Kind::Alias(_) => unreachable!(),
        }
    }
}
fn write_number(
    kind: NumberKind,
    value: &str,
    offset: usize,
    target: crate::Profile,
    out: &mut Vec<u8>,
    traversal: &Traversal<'_>,
) -> Result<()> {
    let limits = traversal.limits;
    let cancel = traversal.cancel;
    let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
    let json = target == crate::Profile::Json;
    let toml = target == crate::Profile::Toml;
    match kind {
        NumberKind::Integer => {
            if !json && !toml {
                append(out, b"!!int ", maximum)?;
            }
            if json || toml {
                let decimal = integer_decimal(value, limits.memory_bytes / 4, cancel)?;
                if toml && decimal.parse::<i64>().is_err() {
                    return Err(unsupported(
                        "yaml_toml_integer",
                        "the integer exceeds TOML signed 64-bit range; select YAML or JSON",
                        offset,
                    ));
                }
                append(out, decimal.as_bytes(), maximum)
            } else {
                append(out, value.as_bytes(), maximum)
            }
        }
        NumberKind::Float => {
            if !json && !toml {
                append(out, b"!!float ", maximum)?;
            }
            let value = json_decimal(value);
            if toml {
                if !value.parse::<f64>().is_ok_and(f64::is_finite) {
                    return Err(unsupported(
                        "yaml_toml_float",
                        "the finite decimal exceeds TOML float range; select YAML or JSON",
                        offset,
                    ));
                }
                append(out, value.as_bytes(), maximum)?;
                if !value.contains(['.', 'e', 'E']) {
                    append(out, b".0", maximum)?;
                }
                return Ok(());
            }
            append(out, value.as_bytes(), maximum)
        }
        NumberKind::PositiveInfinity if toml => append(out, b"inf", maximum),
        NumberKind::NegativeInfinity if toml => append(out, b"-inf", maximum),
        NumberKind::Nan if toml => append(out, b"nan", maximum),
        _ if json => Err(unsupported(
            "yaml_json_nonfinite",
            "YAML nonfinite number has no JSON representation",
            offset,
        )),
        NumberKind::PositiveInfinity => append(out, b".inf", maximum),
        NumberKind::NegativeInfinity => append(out, b"-.inf", maximum),
        NumberKind::Nan => append(out, b".nan", maximum),
    }
}
impl<'a> Builder<'a, '_, '_> {
    fn next(&mut self) -> Result<Option<(Event<'a>, Range<usize>)>> {
        check_cancel(self.budget.cancel)?;
        self.parser
            .next_event()
            .map(|result| match result {
                Ok((event, source)) => {
                    if !matches!(self.offsets, encoding::Offsets::Utf8)
                        && matches!(event, Event::Scalar(..))
                    {
                        self.scalar_span = Some(source);
                    }
                    Ok((event, self.offsets.span(source)?))
                }
                Err(error) => Err(Error::invalid("yaml_syntax", error.to_string())
                    .at(self.offsets.marker(*error.marker())?)),
            })
            .transpose()
    }
    fn insert(
        &mut self,
        kind: Kind<'a>,
        span: Range<usize>,
        style: Option<ScalarStyle>,
        anchor: usize,
        tag: Option<Cow<'a, Tag>>,
    ) -> Result<usize> {
        let occurrence = self.budget.unit()?;
        let index = self.nodes.len();
        self.budget.push(
            &mut self.nodes,
            Node {
                kind,
                span,
                occurrence,
                style,
                anchor,
                tag,
            },
        )?;
        if anchor != 0 {
            self.budget.push(&mut self.anchors, (anchor, index))?;
        }
        Ok(index)
    }
    fn resolve(&self, mut index: usize) -> usize {
        while let Kind::Alias(target) = self.nodes[index].kind {
            index = target;
        }
        index
    }
    fn node(&mut self, event: Event<'a>, start: Range<usize>, depth: u64) -> Result<usize> {
        if depth > self.budget.limits.depth {
            return Err(Error::limit("YAML depth").at(start.start));
        }
        match event {
            Event::Scalar(value, style, anchor, tag) => {
                let kind = scalar(value, style, tag.as_deref(), start.start)?;
                if matches!(kind, Kind::Number { .. })
                    && !matches!(self.offsets, encoding::Offsets::Utf8)
                {
                    let span = self.scalar_span.take().ok_or_else(|| {
                        Error::invalid("yaml_spelling", "numeric parser span missing")
                    })?;
                    self.budget.push(
                        &mut self.number_spans,
                        (self.nodes.len(), marker(span.start)?..marker(span.end)?),
                    )?;
                }
                self.insert(kind, start, Some(style), anchor, tag)
            }
            Event::Alias(anchor) => {
                let target = self
                    .anchors
                    .iter()
                    .rev()
                    .find(|(id, _)| *id == anchor)
                    .map(|(_, n)| *n)
                    .ok_or_else(|| {
                        Error::invalid(
                            "yaml_alias_cycle",
                            "alias is undefined or references an unfinished/cyclic anchor",
                        )
                        .at(start.start)
                    })?;
                self.insert(Kind::Alias(target), start, None, 0, None)
            }
            Event::SequenceStart(_, anchor, tag) => {
                check_tag(tag.as_deref(), "seq", start.start)?;
                let mut values = Vec::new();
                let end;
                loop {
                    let (event, span) = self.next()?.ok_or_else(|| {
                        Error::invalid("yaml_sequence", "unterminated sequence").at(start.start)
                    })?;
                    if matches!(event, Event::SequenceEnd) {
                        end = span.end;
                        break;
                    }
                    let value = self.node(event, span, depth + 1)?;
                    self.budget.push(&mut values, value)?;
                }
                self.insert(
                    Kind::Sequence(values),
                    start.start..end.max(start.end),
                    None,
                    anchor,
                    tag,
                )
            }
            Event::MappingStart(_, anchor, tag) => {
                check_tag(tag.as_deref(), "map", start.start)?;
                let mut values: Vec<(usize, usize)> = Vec::new();
                let end;
                loop {
                    let (event, span) = self.next()?.ok_or_else(|| {
                        Error::invalid("yaml_mapping", "unterminated mapping").at(start.start)
                    })?;
                    if matches!(event, Event::MappingEnd) {
                        end = span.end;
                        break;
                    }
                    let key = self.node(event, span, depth + 1)?;
                    let resolved = self.resolve(key);
                    let Kind::String(name) = &self.nodes[resolved].kind else {
                        return Err(Error::invalid(
                            "yaml_nonstring_key",
                            "mapping keys must be typed strings",
                        )
                        .at(self.nodes[key].span.start));
                    };
                    if values.iter().any(|(old, _)| matches!(&self.nodes[self.resolve(*old)].kind, Kind::String(old) if old == name)) { return Err(Error::invalid("duplicate_key", "duplicate YAML string key").at(self.nodes[key].span.start)); }
                    let (event, span) = self.next()?.ok_or_else(|| {
                        Error::invalid("yaml_mapping", "missing mapping value").at(start.start)
                    })?;
                    let value = self.node(event, span, depth + 1)?;
                    self.budget.push(&mut values, (key, value))?;
                }
                self.insert(
                    Kind::Mapping(values),
                    start.start..end.max(start.end),
                    None,
                    anchor,
                    tag,
                )
            }
            _ => Err(
                Error::invalid("yaml_node", "expected scalar, mapping, sequence or alias")
                    .at(start.start),
            ),
        }
    }
}

fn owned_node(node: Node<'_>) -> Node<'static> {
    let kind = match node.kind {
        Kind::Null => Kind::Null,
        Kind::Bool(value) => Kind::Bool(value),
        Kind::String(value) => Kind::String(Cow::Owned(value.into_owned())),
        Kind::Number { kind, value } => Kind::Number {
            kind,
            value: Cow::Owned(value.into_owned()),
        },
        Kind::Sequence(values) => Kind::Sequence(values),
        Kind::Mapping(values) => Kind::Mapping(values),
        Kind::Alias(target) => Kind::Alias(target),
    };
    Node {
        kind,
        span: node.span,
        occurrence: node.occurrence,
        style: node.style,
        anchor: node.anchor,
        tag: node.tag.map(|tag| Cow::Owned(tag.into_owned())),
    }
}

#[cfg(feature = "markdown")]
/// Partition a rejected document's original presentation without claiming syntax validity.
pub(crate) fn lexical_source<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    bytes: &[u8],
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    match encoding::decode(bytes, inventory.budget.limits, inventory.budget.cancel) {
        Ok(source) => source.lexical(base, inventory),
        Err(error) if error.disposition == Disposition::InvalidInput => inventory.emit(
            Universe::LexicalTrivia,
            Some(base..base + bytes.len()),
            &["invalid-encoding", "unknown-original-interval"],
        ),
        Err(error) => Err(error),
    }
}

pub(crate) fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    bytes: &[u8],
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    let source = match encoding::decode(bytes, inventory.budget.limits, inventory.budget.cancel) {
        Ok(source) => source,
        Err(error) => {
            if error.disposition == Disposition::InvalidInput {
                inventory.emit(
                    Universe::LexicalTrivia,
                    Some(0..bytes.len()),
                    &["invalid-encoding", "unknown-original-interval"],
                )?;
            }
            return Err(error);
        }
    };
    source.lexical(0, inventory)?;
    Document::from_source(source, inventory.budget.limits, inventory.budget.cancel)?
        .inventory(0, inventory)
}
fn check_tag(tag: Option<&Tag>, expected: &str, offset: usize) -> Result<()> {
    if let Some(tag) = tag
        && !(tag.handle().is_empty() && tag.suffix() == "!")
        && !tag.is_yaml_core_schema_tag(expected)
    {
        return Err(Error::invalid(
            "yaml_tag",
            "custom or incompatible YAML tag is not admitted",
        )
        .at(offset));
    }
    Ok(())
}
fn role(kind: &Kind<'_>) -> &'static str {
    match kind {
        Kind::Null => "null",
        Kind::Bool(_) => "boolean",
        Kind::String(_) => "string",
        Kind::Number {
            kind: NumberKind::Integer,
            ..
        } => "integer",
        Kind::Number { .. } => "float",
        Kind::Sequence(_) => "sequence",
        Kind::Mapping(_) => "mapping",
        Kind::Alias(_) => "alias-occurrence",
    }
}

fn scalar<'a>(
    value: Cow<'a, str>,
    style: ScalarStyle,
    tag: Option<&Tag>,
    offset: usize,
) -> Result<Kind<'a>> {
    let explicit = if let Some(tag) = tag {
        if tag.handle().is_empty() && tag.suffix() == "!" {
            Some("str")
        } else if let Some(suffix) = tag.core_suffix()
            && ["str", "null", "bool", "int", "float"].contains(&suffix)
        {
            Some(suffix)
        } else {
            return Err(
                Error::invalid("yaml_tag", "only core scalar tags are admitted").at(offset),
            );
        }
    } else {
        None
    };
    if explicit == Some("str") || (explicit.is_none() && style != ScalarStyle::Plain) {
        return Ok(Kind::String(value));
    }
    if matches!(value.as_ref(), "" | "~" | "null" | "Null" | "NULL")
        && (explicit.is_none() || explicit == Some("null"))
    {
        return Ok(Kind::Null);
    }
    if matches!(
        value.as_ref(),
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
    ) && (explicit.is_none() || explicit == Some("bool"))
    {
        return Ok(Kind::Bool(value.eq_ignore_ascii_case("true")));
    }
    let unsigned = unsigned(value.as_ref());
    let numeric_kind = if matches!(unsigned, ".inf" | ".Inf" | ".INF") {
        Some(if value.starts_with('-') {
            NumberKind::NegativeInfinity
        } else {
            NumberKind::PositiveInfinity
        })
    } else if matches!(value.as_ref(), ".nan" | ".NaN" | ".NAN") {
        Some(NumberKind::Nan)
    } else if integer_syntax(value.as_ref()) {
        Some(NumberKind::Integer)
    } else if float_syntax(value.as_ref()) {
        Some(NumberKind::Float)
    } else {
        None
    };
    if let Some(mut kind) = numeric_kind {
        if explicit == Some("float") && kind == NumberKind::Integer {
            if !unsigned.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::invalid(
                    "yaml_scalar_tag",
                    "explicit float requires decimal syntax",
                )
                .at(offset));
            }
            kind = NumberKind::Float;
        }
        if explicit.is_none()
            || explicit == Some("float")
            || (explicit == Some("int") && kind == NumberKind::Integer)
        {
            return Ok(Kind::Number { kind, value });
        }
    }
    if explicit.is_some() {
        return Err(Error::invalid(
            "yaml_scalar_tag",
            "scalar spelling does not match explicit core type",
        )
        .at(offset));
    }
    Ok(Kind::String(value))
}
fn integer_syntax(value: &str) -> bool {
    let s = unsigned(value);
    if s.is_empty() {
        return false;
    }
    if let Some(s) = value.strip_prefix("0x") {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
    } else if let Some(s) = value.strip_prefix("0o") {
        !s.is_empty() && s.bytes().all(|b| (b'0'..=b'7').contains(&b))
    } else {
        s.bytes().all(|b| b.is_ascii_digit())
    }
}
fn float_syntax(value: &str) -> bool {
    let s = unsigned(value);
    let mut parts = s.split(['e', 'E']);
    let coefficient = parts.next().unwrap_or("");
    let exponent = parts.next();
    if parts.next().is_some()
        || exponent.is_some_and(|e| {
            let e = unsigned(e);
            e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit())
        })
    {
        return false;
    }
    let mut dot = false;
    let mut digits = false;
    for b in coefficient.bytes() {
        if b == b'.' && !dot {
            dot = true;
        } else if b.is_ascii_digit() {
            digits = true;
        } else {
            return false;
        }
    }
    digits && (dot || exponent.is_some())
}
/// Radix values stay native during admission, indexing and YAML serialization.
/// Only consumers requiring decimal pay for conversion. Storage is bounded
/// before allocation, and every chunk/1024-limb block is cancellable.
pub(crate) fn integer_decimal<'a>(
    value: &'a str,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<Cow<'a, str>> {
    integer_decimal_bounded(value, maximum, cancel, || {
        Error::limit("YAML radix decimal storage")
    })
}
pub(crate) fn integer_decimal_bounded<'a>(
    value: &'a str,
    maximum: u64,
    cancel: &dyn Cancellation,
    exceeded: impl FnOnce() -> Error,
) -> Result<Cow<'a, str>> {
    check_cancel(cancel)?;
    let (radix, digits, chunk_size) = if let Some(digits) = value.strip_prefix("0x") {
        (16u64, digits, 7)
    } else if let Some(digits) = value.strip_prefix("0o") {
        (8, digits, 9)
    } else {
        return Ok(json_decimal(value));
    };
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Ok(Cow::Borrowed("0"));
    }
    let upper = digits
        .len()
        .checked_mul(if radix == 16 { 2 } else { 1 })
        .ok_or_else(|| Error::limit("YAML radix decimal size"))?;
    let capacity = upper.div_ceil(9);
    if capacity
        .checked_mul(std::mem::size_of::<u32>())
        .and_then(|n| n.checked_add(upper))
        .is_none_or(|n| n as u64 > maximum)
    {
        return Err(exceeded());
    }
    const BASE: u64 = 1_000_000_000;
    let mut decimal = Vec::<u32>::new();
    decimal
        .try_reserve_exact(capacity)
        .map_err(|_| Error::limit("YAML radix limb allocation"))?;
    decimal.push(0);
    for chunk in digits.as_bytes().chunks(chunk_size) {
        check_cancel(cancel)?;
        let mut carry = 0u64;
        let mut multiplier = 1u64;
        for byte in chunk {
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return Err(Error::invalid("yaml_integer", "invalid radix digit")),
            };
            if u64::from(digit) >= radix {
                return Err(Error::invalid("yaml_integer", "invalid radix digit"));
            }
            carry = carry * radix + u64::from(digit);
            multiplier *= radix;
        }
        for (index, limb) in decimal.iter_mut().enumerate() {
            if index % 1024 == 0 {
                check_cancel(cancel)?;
            }
            let value = u64::from(*limb) * multiplier + carry;
            *limb = (value % BASE) as u32;
            carry = value / BASE;
        }
        if carry != 0 {
            decimal.push(carry as u32);
        }
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(upper)
        .map_err(|_| Error::limit("YAML radix decimal allocation"))?;
    let mut limbs = decimal.iter().rev();
    let first = CounterText::new(u64::from(*limbs.next().expect("nonempty decimal")));
    append(&mut output, first.as_str().as_bytes(), upper as u64)?;
    for (index, limb) in limbs.enumerate() {
        if index % 1024 == 0 {
            check_cancel(cancel)?;
        }
        let mut bytes = [b'0'; 9];
        let mut value = *limb;
        for byte in bytes.iter_mut().rev() {
            *byte += (value % 10) as u8;
            value /= 10;
        }
        append(&mut output, &bytes, upper as u64)?;
    }
    Ok(Cow::Owned(
        String::from_utf8(output).expect("decimal ASCII"),
    ))
}
pub(crate) fn json_decimal(value: &str) -> Cow<'_, str> {
    let unsigned = value.trim_start_matches('+');
    let sign = usize::from(unsigned.starts_with('-'));
    let leading_dot = unsigned.as_bytes().get(sign) == Some(&b'.');
    let trailing_dot = unsigned.find('.').is_some_and(|dot| {
        unsigned
            .as_bytes()
            .get(dot + 1)
            .is_none_or(|b| matches!(b, b'e' | b'E'))
    });
    let integer_end = unsigned[sign..]
        .find(['.', 'e', 'E'])
        .map_or(unsigned.len(), |n| n + sign);
    let leading_zero = integer_end > sign + 1 && unsigned.as_bytes().get(sign) == Some(&b'0');
    if !leading_dot && !trailing_dot && !leading_zero {
        return Cow::Borrowed(unsigned);
    }
    let mut value = value.trim_start_matches('+').to_owned();
    let sign = usize::from(value.starts_with('-'));
    if value.as_bytes().get(sign) == Some(&b'.') {
        value.insert(sign, '0');
    }
    if let Some(dot) = value.find('.')
        && value
            .as_bytes()
            .get(dot + 1)
            .is_none_or(|b| matches!(b, b'e' | b'E'))
    {
        value.insert(dot + 1, '0');
    }
    let digits_start = sign;
    let integer_end = value[digits_start..]
        .find(['.', 'e', 'E'])
        .map_or(value.len(), |n| n + digits_start);
    let leading = value[digits_start..integer_end]
        .bytes()
        .take_while(|b| *b == b'0')
        .count();
    let remove = if leading == integer_end - digits_start {
        leading.saturating_sub(1)
    } else {
        leading
    };
    if remove > 0 {
        value.drain(digits_start..digits_start + remove);
    }
    Cow::Owned(value)
}

/// Write JSON values as a YAML flow document. Keys that exceed the implicit-key limit use explicit notation.
///
/// # Errors
/// The output exceeds the selected limits or the conversion is cancelled.
pub fn from_json_checked(
    doc: &crate::json::Document<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    fn emit(
        node: &crate::json::Node<'_>,
        out: &mut Vec<u8>,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        use crate::json::Kind;
        check_cancel(cancel)?;
        match &node.kind {
            Kind::Object(members) => {
                append(out, b"{", maximum)?;
                for (i, member) in members.iter().enumerate() {
                    if i != 0 {
                        append(out, b", ", maximum)?;
                    }
                    yaml_key(out, &member.key, maximum)?;
                    emit(&member.value, out, maximum, cancel)?;
                }
                append(out, b"}", maximum)
            }
            Kind::Array(items) => {
                append(out, b"[", maximum)?;
                for (i, item) in items.iter().enumerate() {
                    if i != 0 {
                        append(out, b", ", maximum)?;
                    }
                    emit(item, out, maximum, cancel)?;
                }
                append(out, b"]", maximum)
            }
            Kind::String(value) => quoted(out, value, maximum),
            _ => crate::json::Value::Source(node).write_json(out, maximum),
        }
    }
    let mut output = Vec::new();
    emit(
        doc.root(),
        &mut output,
        limits.output_bytes.min(limits.memory_bytes / 2),
        cancel,
    )?;
    Ok(output)
}

pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    json_support::validate_policy(policy)?;
    let mut limits = *limits;
    limits.memory_bytes /= 2;
    let a = Document::parse_with_cancel(left, &limits, cancel)?;
    let b = Document::parse_with_cancel(right, &limits, cancel)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    fn equal(
        a: &Document<'_>,
        ai: usize,
        b: &Document<'_>,
        bi: usize,
        policy: &EquivalencePolicy<'_>,
        cancel: &dyn Cancellation,
        maximum: u64,
    ) -> Result<bool> {
        check_cancel(cancel)?;
        let ai = a.resolved(ai);
        let bi = b.resolved(bi);
        let an = &a.nodes[ai];
        let bn = &b.nodes[bi];
        match (&an.kind, &bn.kind) {
            (Kind::Null, Kind::Null) => Ok(true),
            (Kind::Bool(a), Kind::Bool(b)) => Ok(a == b),
            (Kind::String(a), Kind::String(b)) => Ok(a == b),
            (
                Kind::Number {
                    kind: ak,
                    value: av,
                },
                Kind::Number {
                    kind: bk,
                    value: bv,
                },
            ) => {
                if ak != bk {
                    return Ok(false);
                }
                if *ak == NumberKind::Nan && policy.nan != EquivalencePolicyNan::KindEqual {
                    return Err(unsupported(
                        "yaml_nan_policy",
                        "YAML NaN has no specified IEEE payload bits under this policy",
                        an.span.start,
                    ));
                }
                if policy.number == EquivalencePolicyNumber::ExactSpelling {
                    return Ok(a.number_spelling(ai)? == b.number_spelling(bi)?);
                }
                match ak {
                    NumberKind::Nan => match policy.nan {
                        EquivalencePolicyNan::KindEqual => Ok(true),
                        EquivalencePolicyNan::BitsEqual | EquivalencePolicyNan::Unsupported => {
                            Err(unsupported(
                                "yaml_nan_policy",
                                "YAML NaN has no specified IEEE payload bits",
                                an.span.start,
                            ))
                        }
                    },
                    NumberKind::PositiveInfinity | NumberKind::NegativeInfinity => Ok(true),
                    _ => {
                        let av = if *ak == NumberKind::Integer {
                            integer_decimal(av, maximum, cancel)?
                        } else {
                            json_decimal(av)
                        };
                        let bv = if *bk == NumberKind::Integer {
                            integer_decimal(bv, maximum, cancel)?
                        } else {
                            json_decimal(bv)
                        };
                        if *ak == NumberKind::Integer
                            && policy.number == EquivalencePolicyNumber::IeeeBits
                        {
                            let exact = EquivalencePolicy {
                                number: EquivalencePolicyNumber::ExactValue,
                                ..*policy
                            };
                            json_support::number(&av, &bv, &exact)
                        } else {
                            json_support::number(&av, &bv, policy)
                        }
                    }
                }
            }
            (Kind::Sequence(av), Kind::Sequence(bv)) => {
                if av.len() != bv.len() {
                    return Ok(false);
                }
                for (aidx, bidx) in av.iter().zip(bv) {
                    if !equal(a, *aidx, b, *bidx, policy, cancel, maximum)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Kind::Mapping(av), Kind::Mapping(bv)) => {
                if av.len() != bv.len() {
                    return Ok(false);
                }
                for (ordinal, (key, value)) in av.iter().enumerate() {
                    let name = match &a.nodes[a.resolved(*key)].kind {
                        Kind::String(name) => name,
                        _ => unreachable!(),
                    };
                    let found = if policy.object_order == EquivalencePolicyObjectOrder::Significant
                    {
                        bv.get(ordinal).filter(|(key, _)| matches!(&b.nodes[b.resolved(*key)].kind, Kind::String(other) if other == name))
                    } else {
                        bv.iter().find(|(key, _)| matches!(&b.nodes[b.resolved(*key)].kind, Kind::String(other) if other == name))
                    };
                    let Some((_, other)) = found else {
                        return Ok(false);
                    };
                    if !equal(a, *value, b, *other, policy, cancel, maximum)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    equal(
        &a,
        a.root,
        &b,
        b.root,
        policy,
        cancel,
        limits.memory_bytes / 4,
    )
}

fn unsigned(value: &str) -> &str {
    value
        .strip_prefix('+')
        .or_else(|| value.strip_prefix('-'))
        .unwrap_or(value)
}
