// SPDX-License-Identifier: Apache-2.0
//! Lean result and source-grounded reservations for the shared native sink.
use super::*;

/// Connected-document fragment names, not a source trace or a browser verdict.
#[derive(Debug, Serialize)]
pub struct FragmentIdentifiers {
    pub implementation: &'static str,
    pub source: SourceSpan,
    #[serde(serialize_with = "serialize_identifiers")]
    pub identifiers: Vec<String>,
    pub quirks: String,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub recovered_input: bool,
}

fn serialize_identifiers<S: serde::Serializer>(
    values: &[String],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    struct Text<'a>(&'a str);
    impl Serialize for Text<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            crate::serialize_text(self.0, serializer)
        }
    }
    let mut sequence = serializer.serialize_seq(Some(values.len()))?;
    for value in values {
        sequence.serialize_element(&Text(value))?;
    }
    sequence.end()
}

/// Format validity: the outcome of the selected native grammar and the same
/// normalized tree sink as [`super::parse`], without its observation ledger,
/// tree snapshot or source spans. Not a browser, layout or script verdict.
#[derive(Debug, Serialize)]
pub struct Validity {
    pub implementation: &'static str,
    pub source: SourceSpan,
    pub quirks: String,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub recovered_input: bool,
    #[serde(skip)]
    accounted_bytes: u64,
}
impl Validity {
    /// The bytes this parse charged against `memory_bytes`: its reservation and
    /// the layouts charged at the native callbacks. Not RSS.
    pub fn accounted_bytes(&self) -> u64 {
        self.accounted_bytes
    }
}

/// The bytes the lean parse ([`validate`], [`fragment_identifiers`]) reserves
/// before the native tokenizer starts, from the input length alone; tree nodes,
/// attribute slots and vectors are charged at the native callbacks. Callers can
/// compare it with each named capacity's `memory_bytes` before producing a page.
pub fn validity_reservation(bytes: usize, artifact: &str, limits: &Limits) -> Result<u64> {
    initial_reservation(bytes, artifact, limits)
}

/// Admission is for requested payload layouts, not allocator metadata or RSS.
/// Keep the independent domains explicit: caller input, input tendril, native
/// tokenizer strings/atoms, coalescing strings, and pending tree text. Native
/// normalization can replace one input byte with three UTF-8 bytes. Geometric
/// growth reserves old plus new capacities (three times the logical length).
/// Attribute arrays and tree/formatting handles are charged separately at the
/// native callbacks, not inferred from tag-looking source text.
fn initial_reservation(bytes: usize, artifact: &str, limits: &Limits) -> Result<u64> {
    let input = bytes as u64;
    let normalized = input
        .checked_mul(3)
        .ok_or_else(|| Error::limit("HTML fragment source storage"))?;
    let total = input // held caller source
        .checked_add(input.saturating_mul(2)) // copied input tendril, rounded capacity
        .and_then(|n| n.checked_add(normalized.saturating_mul(3))) // tokenizer strings
        .and_then(|n| n.checked_add(input.saturating_mul(3))) // native interned names
        .and_then(|n| n.checked_add(normalized.saturating_mul(3))) // coalescing buffer
        .and_then(|n| n.checked_add(normalized.saturating_mul(2))) // pending table text
        .and_then(|n| {
            n.checked_add(
                (size_of::<Shared<'_>>()
                    + size_of::<Sink<'_>>()
                    + size_of::<Tokens<'_, '_>>()
                    + size_of::<Tokenizer<Tokens<'_, '_>>>()
                    + 16 * size_of::<StrTendril>()
                    + 4 * size_of::<Node>()
                    + size_of::<[usize; 8]>()
                    + 2 * artifact.len()
                    + 192) as u64,
            )
        })
        // Native reprocessing scratch, open/template/formatting vector slack.
        .and_then(|n| {
            n.checked_add(limits.depth.saturating_add(4).saturating_mul(
                (4 * size_of::<html5ever::tokenizer::Tag>()
                    + 8 * size_of::<Rc<Node>>()
                    + 4 * size_of::<u64>()) as u64,
            ))
        })
        .ok_or_else(|| Error::limit("HTML fragment source storage"))?;
    Ok(total)
}

impl Shared<'_> {
    /// Storage that is no node of its own (strings, vector growth, attribute
    /// slots, coalesced text): bytes against `memory_bytes`, not a unit. Units
    /// count the nodes the lean parse builds ([`Shared::lean_node`]) and its
    /// diagnostics.
    pub(super) fn lean_charge(&self, bytes: usize) -> bool {
        self.reserve(bytes as u64)
    }
    pub(super) fn native_attribute_slot(&self) -> bool {
        if self.native_attributes.get() < self.native_attribute_slots.get() {
            return true;
        }
        // Vec's initial four slots, growth/reallocation, and the simultaneously
        // live formatting/reprocessing copies of each actual native attribute.
        if !self.lean_charge(8 * size_of::<Attribute>()) {
            return false;
        }
        self.native_attribute_slots
            .set(self.native_attribute_slots.get().saturating_add(1));
        true
    }
    pub(super) fn lean_node(&self, value_bytes: usize, attrs: usize) -> bool {
        self.charge((size_of::<Node>() + 2 * size_of::<usize>() + value_bytes
            + attrs.saturating_mul(4 * size_of::<Attribute>())
            // Native open-elements, formatting tags and template mode capacity.
            + 2 * size_of::<html5ever::tokenizer::Tag>() + 4 * size_of::<Rc<Node>>() + 2 * size_of::<u64>()) as u64)
    }
    pub(super) fn lean_vector<T>(&self, values: &mut Vec<T>) -> bool {
        if values.len() < values.capacity() {
            return true;
        }
        let capacity = values.capacity().saturating_mul(2).max(4);
        if !self.lean_charge(capacity.saturating_mul(size_of::<T>())) {
            return false;
        }
        if values.try_reserve_exact(capacity - values.len()).is_err() {
            *self.error.borrow_mut() = Some(Error::limit("HTML fragment vector allocation"));
            return false;
        }
        true
    }
}

/// What the lean parse returns: the walk's value and the parse's outcome.
struct Lean<T> {
    value: T,
    source: SourceSpan,
    quirks: String,
    diagnostics: Vec<ParseDiagnostic>,
    recovered_input: bool,
    accounted_bytes: u64,
}

/// The lean native parse: the selected HTML5ever grammar and the same
/// normalized tree sink, retaining the tree only for `walk` and bounded
/// diagnostics. `refuse` names an admission refusal: of the input length
/// (`None`) or of a reservation above `memory_bytes`.
fn lean<T>(
    bytes: &[u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
    refuse: impl FnOnce(Option<u64>) -> Error,
    walk: impl FnOnce(&Rc<Node>, &Shared<'_>) -> Result<T>,
) -> Result<Lean<T>> {
    limits.validate()?;
    check(cancel)?;
    if !regen_core::valid_id(artifact) {
        return Err(Error::invalid(
            "artifact_id",
            "invalid HTML source artifact",
        ));
    }
    if bytes.len() as u64 > limits.stream_bytes || bytes.len() as u64 > limits.input_resource_bytes
    {
        return Err(refuse(None));
    }
    let reserved = initial_reservation(bytes.len(), artifact, limits)?;
    if reserved > limits.memory_bytes {
        return Err(refuse(Some(reserved)));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
    let shared = Rc::new(Shared {
        bytes,
        artifact,
        digest: regen_core::sha256(bytes),
        limits,
        cancel,
        cursor: Cell::new(0),
        token_start: Cell::new(0),
        current: RefCell::new(None),
        claimed: Cell::new(false),
        tokens: RefCell::new(Vec::new()),
        transitions: RefCell::new(Vec::new()),
        diagnostics: RefCell::new(Vec::new()),
        count: Cell::new(0),
        memory: Cell::new(reserved),
        error: RefCell::new(None),
        attribute_start: Cell::new(None),
        attributes: RefCell::new(Vec::new()),
        lean: true,
        native_attributes: Cell::new(0),
        native_attribute_slots: Cell::new(0),
        record_transitions: false,
        select_fragment: policy.select_fragment(),
        saw_selectedcontent: Cell::new(false),
        table_text: Cell::new(false),
    });
    // The document's otherwise-unused name is an already-admitted emergency
    // element handle for infallible TreeSink callbacks after a latched failure.
    // Failed parses never expose this tree and insertions stop immediately.
    let document = Node::new(
        NodeValue::Document,
        Some(QualName::new(None, ns!(html), LocalName::from("html"))),
        Vec::new(),
        None,
        false,
        None,
        "synthetic_document",
    );
    let sink = Sink {
        document,
        shared: shared.clone(),
        quirks: Cell::new(QuirksMode::NoQuirks),
    };
    let tree = native_tree(sink, policy)?;
    if let Some(error) = shared.error.borrow_mut().take() {
        return Err(error);
    }
    let initial_state = policy
        .fragment
        .as_ref()
        .map(|fragment| tree.tokenizer_state_for_context_elem(fragment.scripting));
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(text));
    let tokenizer = Tokenizer::new(
        Tokens {
            tree,
            queue: &queue,
            shared: shared.clone(),
            pending_text: RefCell::new(StrTendril::new()),
        },
        TokenizerOpts {
            exact_errors: true,
            discard_bom: false,
            initial_state,
            ..Default::default()
        },
    );
    loop {
        let status = tokenizer.feed(&queue);
        if let Some(error) = shared.error.borrow_mut().take() {
            return Err(error);
        }
        if matches!(status, html5ever::TokenizerResult::Done) {
            break;
        }
    }
    tokenizer.end();
    if let Some(error) = shared.error.borrow_mut().take() {
        return Err(error);
    }
    check_native_tree(&tokenizer.sink.tree.sink.document, limits, cancel)?;
    check(cancel)?;
    let recovered_input = !shared.diagnostics.borrow().is_empty();
    if recovered_input && matches!(policy.recovery, Recovery::Strict) {
        return Err(Error::invalid(
            "html_parse",
            "original HTML contains parse errors under strict selected policy",
        )
        .at(shared.diagnostics.borrow()[0].observed_interval.start));
    }
    let value = walk(&tokenizer.sink.tree.sink.document, &shared)?;
    Ok(Lean {
        value,
        source: shared.span(0..bytes.len()),
        quirks: format!("{:?}", tokenizer.sink.tree.sink.quirks.get()),
        diagnostics: shared.diagnostics.take(),
        recovered_input,
        accounted_bytes: shared.memory.get(),
    })
}

/// A detached tree for a renderer consuming its own SVG. No source ledger or
/// tokenizer transitions. Reserve a second tree before copying the snapshot.
#[cfg(feature = "diagram")]
pub(crate) fn drawing_tree(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<DomNode> {
    let parsed = lean(
        bytes,
        "drawing",
        &ParsePolicy::document_recovery(),
        limits,
        cancel,
        |_| Error::limit("diagram drawing tree"),
        |document, shared| {
            if !shared.reserve(shared.memory.get()) {
                return Err(Error::limit("diagram drawing snapshot"));
            }
            snapshot(document, 0, limits, cancel)
        },
    )?;
    Ok(parsed.value)
}

// Only connected descendants have document anchors. The visitor returns
// false once it has seen every name it needs; never enter a template tree.
fn visit_ids(
    node: &Node,
    depth: u64,
    shared: &Shared<'_>,
    visit: &mut impl FnMut(&str) -> Result<bool>,
) -> Result<bool> {
    check(shared.cancel)?;
    if depth > shared.limits.depth {
        return Err(Error::limit("HTML fragment DOM depth"));
    }
    if let Some(name) = &node.name {
        for attr in node.attributes.borrow().iter() {
            if attr.name.ns == ns!()
                && (AsRef::<str>::as_ref(&attr.name.local) == "id"
                    || (name.ns == ns!(html)
                        && AsRef::<str>::as_ref(&name.local) == "a"
                        && AsRef::<str>::as_ref(&attr.name.local) == "name"))
                && !attr.value.is_empty()
                && !visit(&attr.value)?
            {
                return Ok(false);
            }
        }
    }
    for child in node.children.borrow().iter() {
        if !visit_ids(child, depth + 1, shared, visit)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A copied page needs neither the observed token ledger nor a detached
/// tree. Retain only the caller's outstanding links, not every ID in a book.
#[cfg(feature = "site")]
pub(crate) fn match_fragments(
    bytes: &[u8],
    artifact: &str,
    site: &Limits,
    cancel: &dyn Cancellation,
    wanted: &mut BTreeSet<Cow<'_, str>>,
) -> Result<()> {
    use regen_core::site_accounting::fragment_parse_bytes;
    let limits = Limits {
        memory_bytes: fragment_parse_bytes(site),
        ..*site
    };
    lean(
        bytes,
        artifact,
        &ParsePolicy::document_recovery(),
        &limits,
        cancel,
        |reserved| {
            let Some(reserved) = reserved else {
                return Error::limit("HTML fragment input admission");
            };
            let fits = |other: &Limits| {
                initial_reservation(bytes.len(), artifact, other)
                    .is_ok_and(|amount| amount <= fragment_parse_bytes(other))
            };
            Error::limit(format!(
                "HTML fragment admission: {} input bytes reserve {reserved} bytes, above the fragment budget of {} bytes; {}",
                bytes.len(),
                limits.memory_bytes,
                regen_core::capacity::admitting(site, fits)
            ))
        },
        |document, shared| {
            visit_ids(document, 0, shared, &mut |id| {
                wanted.remove(id);
                Ok(!wanted.is_empty())
            })
        },
    )?;
    Ok(())
}

/// Parse with the selected HTML5ever grammar and the same normalized tree sink,
/// retaining only connected identifiers and bounded diagnostics. Template
/// document fragments are not document descendants; only HTML `a[name]` is a
/// legacy named anchor. Empty names are excluded (the empty fragment addresses
/// the document itself). IDs remain case-sensitive, decoded native values.
pub fn fragment_identifiers(
    bytes: &[u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<FragmentIdentifiers> {
    let parsed = lean(
        bytes,
        artifact,
        policy,
        limits,
        cancel,
        |reserved| {
            Error::limit(if reserved.is_some() {
                "HTML fragment source storage"
            } else {
                "HTML fragment input admission"
            })
        },
        |document, shared| {
            let mut identifiers = Vec::new();
            visit_ids(document, 0, shared, &mut |id| {
                if !shared.lean_charge(id.len()) || !shared.lean_vector(&mut identifiers) {
                    return Err(shared.error.take().expect("latched fragment budget"));
                }
                identifiers.push(id.to_owned());
                Ok(true)
            })?;
            identifiers.sort_unstable();
            identifiers.dedup();
            if !shared.lean_charge(32) {
                return Err(shared
                    .error
                    .borrow_mut()
                    .take()
                    .expect("latched fragment budget"));
            }
            Ok(identifiers)
        },
    )?;
    Ok(FragmentIdentifiers {
        implementation: IMPLEMENTATION,
        source: parsed.source,
        identifiers: parsed.value,
        quirks: parsed.quirks,
        diagnostics: parsed.diagnostics,
        recovered_input: parsed.recovered_input,
    })
}

/// Check format validity with the selected HTML5ever grammar and the same
/// normalized tree sink as [`super::parse`], keeping no observation ledger,
/// snapshot or identifier: what a format validator needs, at the cost of the
/// lean reservation ([`validity_reservation`]) and the layouts charged at the
/// native callbacks. A `Strict` policy refuses any parse error. A refused
/// reservation names the capacity that would admit it.
pub fn validate(
    bytes: &[u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Validity> {
    let refuse = |reserved: Option<u64>| {
        let Some(reserved) = reserved else {
            return Error::limit("HTML validity input admission");
        };
        let fits = |limits: &Limits| {
            initial_reservation(bytes.len(), artifact, limits)
                .is_ok_and(|reserved| reserved <= limits.memory_bytes)
        };
        Error::limit(format!(
            "HTML validity admission: {} input bytes reserve {reserved} bytes, above memory_bytes {}; {}",
            bytes.len(),
            limits.memory_bytes,
            regen_core::capacity::admitting(limits, fits),
        ))
    };
    let parsed = lean(bytes, artifact, policy, limits, cancel, refuse, |_, _| {
        Ok(())
    })?;
    Ok(Validity {
        implementation: IMPLEMENTATION,
        source: parsed.source,
        quirks: parsed.quirks,
        diagnostics: parsed.diagnostics,
        recovered_input: parsed.recovered_input,
        accounted_bytes: parsed.accounted_bytes,
    })
}
