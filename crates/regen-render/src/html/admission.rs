// SPDX-License-Identifier: Apache-2.0
//! Admission of the observed parse ([`super::parse`]), derived per storage
//! domain instead of a single factor of the input length.
//!
//! What the parse holds splits into two parts. The part that grows with the
//! input bytes alone (the copied input, the tokenizer's strings, interned names
//! and pending table text) is reserved before the native tokenizer starts,
//! from the input length. Everything that grows with the document's structure
//! (one ledger record per tokenizer step, token, attribute and diagnostic, one
//! tree node per element, text run or comment, and the snapshot of each node in
//! the returned tree) is charged at the native callback that creates it, at
//! the layout it requests, before the record is retained. Both parts count
//! against the same `memory_bytes`, and the first charge that would exceed it
//! refuses the parse. This is admission of requested payload layouts, not
//! allocator metadata or RSS.
//!
//! Measured with a counting allocator (requested bytes, both buffers live while
//! a vector reallocates) on ReGen's own pages and on adversarial shapes, the
//! old single factor (512 times the input) was close to the densest shape (a
//! page of nothing but `<p>` costs about 445 bytes a byte) while ordinary pages
//! need 38 to 82 bytes a byte and long text under 3: one factor either refused
//! large ordinary pages or under-reserved dense ones. The `html_admission`
//! tests check that the measured peak never exceeds what this module charged.
use super::*;
use std::mem::size_of;

/// A record kept in a vector grown by doubling: its slot, the up to equal unused
/// capacity, and the previous buffer that stays live while the vector reallocates.
pub(super) const fn slots<T>() -> usize {
    3 * size_of::<T>()
}

/// The bytes reserved before the observed parse, from the input length alone.
/// Native normalization can turn one input byte into three UTF-8 bytes, and a
/// buffer grown geometrically holds its old and new capacities while growing.
pub(super) fn reservation(bytes: usize, artifact: &str, limits: &Limits) -> Option<u64> {
    let input = bytes as u64;
    let normalized = input.checked_mul(3)?;
    input // held caller source
        .checked_add(input.checked_mul(2)?) // copied input tendril, rounded capacity
        .and_then(|n| n.checked_add(normalized.checked_mul(3)?)) // tag, attribute, comment and reference strings while growing
        .and_then(|n| n.checked_add(input.checked_mul(3)?)) // native interned names
        .and_then(|n| n.checked_add(normalized.checked_mul(2)?)) // pending table text
        .and_then(|n| {
            n.checked_add(
                (size_of::<Shared<'_>>()
                    + size_of::<Sink<'_>>()
                    + size_of::<Tokens<'_, '_>>()
                    + size_of::<Tokenizer<Tokens<'_, '_>>>()
                    + 16 * size_of::<StrTendril>()
                    + 4 * size_of::<Node>()
                    + 2 * size_of::<DomNode>()
                    + 2 * size_of::<LexicalToken>()
                    + size_of::<[usize; 8]>()
                    + 4 * (artifact.len() + 64)
                    + 512) as u64,
            )
        })
        // Native reprocessing scratch and open/template/formatting stack slack.
        .and_then(|n| {
            n.checked_add(limits.depth.saturating_add(4).saturating_mul(
                (4 * size_of::<html5ever::tokenizer::Tag>()
                    + 8 * size_of::<Rc<Node>>()
                    + 4 * size_of::<u64>()) as u64,
            ))
        })
}

/// Refuse an observed parse whose reservation exceeds the selected limits,
/// before the native tokenizer starts, and name the capacity that would admit it.
pub(super) fn admit<'a>(
    bytes: &'a [u8],
    artifact: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(&'a str, u64)> {
    limits.validate_parser_budget()?;
    check(cancel)?;
    if bytes.len() as u64 > limits.stream_bytes || bytes.len() as u64 > limits.input_resource_bytes
    {
        return Err(Error::limit("HTML input admission"));
    }
    let reserved = reservation(bytes.len(), artifact, limits);
    if reserved.is_none_or(|reserved| reserved > limits.memory_bytes) {
        let fits = |limits: &Limits| {
            reservation(bytes.len(), artifact, limits)
                .is_some_and(|reserved| reserved <= limits.memory_bytes)
        };
        return Err(Error::limit(format!(
            "HTML parse admission: {} input bytes reserve {} bytes, above memory_bytes {}; {}",
            bytes.len(),
            reserved.map_or_else(|| "more than u64".into(), |reserved| reserved.to_string()),
            limits.memory_bytes,
            regen_core::capacity::admitting(limits, fits),
        )));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
    Ok((text, reserved.unwrap_or(u64::MAX)))
}

impl Shared<'_> {
    /// Both strings of one source span: the artifact ID and the digest.
    pub(super) fn span_strings(&self) -> usize {
        self.artifact.len() + self.digest.len()
    }
    /// One tree node with its snapshot: the counted node, its handle in its
    /// parent's children, the native open-element, formatting and template
    /// stack entries (as the lean sink charges them), the snapshot's `DomNode`
    /// slot, `strings` bytes held twice (node and snapshot) and both spans.
    pub(super) fn node_bytes(&self, strings: usize, sourced: bool) -> u64 {
        (size_of::<Node>()
            + 2 * size_of::<usize>()
            + slots::<Rc<Node>>()
            + 2 * size_of::<html5ever::tokenizer::Tag>()
            + 4 * size_of::<Rc<Node>>()
            + 2 * size_of::<u64>()
            + size_of::<DomNode>()
            + strings.saturating_mul(2)
            + if sourced { 2 * self.span_strings() } else { 0 }) as u64
    }
}

/// One native attribute of an element with its snapshot: its entry in the
/// native vectors (grown by doubling) and in the formatting list's tag copy,
/// its value (a tendril of up to twice its length, and the snapshot's copy),
/// its name (an interned entry and the snapshot's copy) and namespace, and the
/// snapshot's three-string entry.
pub(super) fn attribute_bytes(attribute: &Attribute) -> u64 {
    let name: &str = attribute.name.local.as_ref();
    let namespace: &str = attribute.name.ns.as_ref();
    (slots::<Attribute>()
        + size_of::<Attribute>()
        + attribute.value.len().saturating_mul(3)
        + 16
        + name.len().saturating_mul(2)
        + 64
        + namespace.len()
        + size_of::<(String, String, String)>()) as u64
}

#[cfg(feature = "html-convert")]
pub(super) mod plain {
    use super::{
        BufferQueue, Cancellation, Cell, DomNode, Error, LexicalToken, Limits, Node, NodeValue, Rc,
        RefCell, Result, Shared, Sink, State, StrTendril, Token, TokenSink, TokenSinkResult,
        Tokenizer, TokenizerOpts, Tokens, check, check_native_tree, conversion, native_tree,
        previous_scalar, remaining, snapshot, validity_reservation,
    };
    use html5ever::{LocalName, tree_builder::Tracer};
    use regen_core::contracts::Disposition;
    use regen_formats::source::{Budget, Holding, Quantity, Refusal, RunPath, unsupported};

    const FRAGMENT: &str = "fragment";
    const WINDOW: usize = 32 * 1024;
    const BLOCK_ENDS: &[&str] = &["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre"];

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Purpose {
        Validate,
        Source,
        Rendered,
    }

    // Only the currently dispatched tag needs a span. The tree builder
    // claims it for the matching node; no token or transition ledger survives.
    struct FragmentTokens<'a, 'b> {
        inner: Tokens<'a, 'b>,
        purpose: Purpose,
        supplied: Cell<usize>,
        closed: Cell<usize>,
        pre_end: Cell<Option<usize>>,
        wrapper: Cell<Option<usize>>,
        // At most three attributes can have counterparts on one element.
        starts: Cell<[usize; 4]>,
        bad_attribute: Cell<Option<(usize, usize)>>,
        balanced: Option<Balanced>,
    }
    // In the body insertion mode, properly nested paragraphs, headings
    // and quotations with phrasing children need neither recovery nor
    // reconstruction. For validation only, keep their names, not a DOM.
    // The native tokenizer still handles every character and attribute.
    // Any other transition goes through the full native tree builder.
    #[derive(Default)]
    struct Balanced {
        stack: RefCell<Vec<LocalName>>,
        fallback: Cell<bool>,
        text: Cell<usize>,
    }

    impl Balanced {
        fn accepts(&self, token: Token, limits: &Limits) -> bool {
            let mut stack = self.stack.borrow_mut();
            // The synthetic html element is at depth one.
            let depth = stack.len() as u64 + 2;
            if let Token::CharacterTokens(text) = token {
                self.text.set(self.text.get().saturating_add(text.len()));
                return depth <= limits.depth && self.text.get() as u64 <= limits.memory_bytes / 4;
            }
            self.text.set(0);
            let Token::TagToken(tag) = token else {
                return matches!(token, Token::EOFToken) && stack.is_empty();
            };
            if tag.kind == html5ever::tokenizer::EndTag {
                return stack.pop().as_ref() == Some(&tag.name);
            }
            if depth > limits.depth
                || tag
                    .attrs
                    .iter()
                    .any(|a| a.value.len() as u64 > limits.memory_bytes / 4)
            {
                return false;
            }
            let block = stack
                .last()
                .is_none_or(|parent| AsRef::<str>::as_ref(parent) == "blockquote");
            match tag.name.as_ref() {
                "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" if block => (),
                "a" if !stack
                    .iter()
                    .any(|parent| AsRef::<str>::as_ref(parent) == "a") => {}
                "em" | "strong" | "code" => (),
                "br" | "img" => return true,
                "hr" if block => return true,
                _ => return false,
            }
            if tag.self_closing {
                return false;
            }
            // The initial parser reservation already covers native open
            // element and formatting stacks up to the selected depth.
            stack.push(tag.name);
            true
        }
    }

    impl FragmentTokens<'_, '_> {
        fn offset(&self) -> usize {
            self.supplied
                .get()
                .saturating_sub(remaining(self.inner.queue))
        }

        fn observe_tag(&self, token: &Token, end: usize) {
            let shared = &self.inner.shared;
            let start = shared.token_start.get();
            let (kind, name) = match token {
                Token::TagToken(tag) => {
                    let local = tag.name.as_ref();
                    if self.wrapper.get().is_none() && matches!(local, "html" | "head" | "body") {
                        self.wrapper.set(Some(start));
                    }
                    if tag.kind != html5ever::tokenizer::StartTag {
                        return;
                    }
                    // A fenced block consumes the language class itself. The
                    // tree walk still checks that code is the only child.
                    let after_pre = self.pre_end.replace((local == "pre").then_some(end));
                    let language = local == "code"
                        && after_pre == Some(start)
                        && matches!(tag.attrs.as_slice(), [a] if a.name.ns.is_empty()
                            && AsRef::<str>::as_ref(&a.name.local) == "class"
                            && a.value.starts_with("language-"));
                    if !language
                        && self.bad_attribute.get().is_none()
                        && let Some(index) = tag.attrs.iter().position(|attr| {
                            !conversion::allowed_attribute(local, attr.name.local.as_ref())
                        })
                        && let Some(&offset) = self.starts.get().get(index)
                    {
                        self.bad_attribute.set(Some((start, offset)));
                    }
                    ("start_tag", Some(local.to_owned()))
                }
                Token::DoctypeToken(_) => {
                    if self.wrapper.get().is_none() {
                        self.wrapper.set(Some(start));
                    }
                    return;
                }
                Token::CommentToken(_) => ("comment", None),
                _ => return,
            };
            shared.claimed.set(false);
            *shared.current.borrow_mut() = Some(LexicalToken {
                kind,
                name,
                span: shared.span(start..end),
            });
        }
    }

    impl TokenSink for FragmentTokens<'_, '_> {
        type Handle = Rc<Node>;
        fn coalesces_character_tokens(&self) -> bool {
            self.inner.coalesces_character_tokens()
        }
        fn observe_source(&self, state: State, _: bool, _: bool, _: &BufferQueue) -> bool {
            let shared = &self.inner.shared;
            if shared.error.borrow().is_some()
                || self.balanced.as_ref().is_some_and(|b| b.fallback.get())
            {
                return false;
            }
            if let Err(error) = check(shared.cancel) {
                *shared.error.borrow_mut() = Some(error);
                return false;
            }
            if self.purpose == Purpose::Source
                && matches!(state, State::TagOpen | State::RawLessThanSign(_))
            {
                shared.token_start.set(self.offset().saturating_sub(1));
            }
            shared.native_attribute_slot()
        }
        fn observe_attribute_start(&self) {
            let shared = &self.inner.shared;
            let mut starts = self.starts.get();
            if self.purpose == Purpose::Source
                && let Some(slot) = usize::try_from(shared.native_attributes.get())
                    .ok()
                    .and_then(|i| starts.get_mut(i))
            {
                *slot = previous_scalar(shared.bytes, self.offset());
                self.starts.set(starts);
            }
            self.inner.observe_attribute_start();
        }
        fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<Self::Handle> {
            let shared = &self.inner.shared;
            // A parse error can occur in the middle of an unfinished token.
            if !matches!(token, Token::ParseError(_)) {
                shared.cursor.set(self.offset());
            }
            if !matches!(token, Token::CharacterTokens(_)) {
                let end = shared.cursor.get();
                if self.purpose == Purpose::Source {
                    self.observe_tag(&token, end);
                }
                if let Token::TagToken(t) = &token {
                    if t.kind == html5ever::tokenizer::EndTag
                        && (self.purpose == Purpose::Validate
                            || BLOCK_ENDS.contains(&t.name.as_ref()))
                    {
                        self.closed.set(end);
                    }
                    shared.native_attributes.set(0);
                    // The lean node charge includes the attribute slots,
                    // but the names and values outlive the tokenizer window.
                    if self.balanced.is_none() {
                        for attr in &t.attrs {
                            if !shared.lean_charge(2 * (attr.name.local.len() + attr.value.len())) {
                                return TokenSinkResult::Continue;
                            }
                        }
                    }
                }
            }
            if let Some(balanced) = &self.balanced {
                if !balanced.accepts(token, shared.limits) {
                    balanced.fallback.set(true);
                }
                return TokenSinkResult::Continue;
            }
            if self.inner.tree.may_coalesce_character_tokens()
                && let Token::CharacterTokens(text) = token
            {
                let mut pending = self.inner.pending_text.borrow_mut();
                if pending.is_empty() {
                    *pending = text;
                } else {
                    pending.push_slice(&text);
                }
                return TokenSinkResult::Continue;
            }
            let result = self.inner.process_token(token, line);
            if self.purpose == Purpose::Source {
                shared.current.take();
            }
            result
        }
        fn end(&self) {
            self.inner.end();
        }
        fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
            self.inner
                .adjusted_current_node_present_but_not_in_html_namespace()
        }
    }

    // A body fragment starts with exactly the document, synthetic html and
    // context handles. Open elements, active formatting entries, forms and
    // other references into the tree prevent retiring its children.
    #[derive(Default)]
    struct Handles(Cell<usize>);
    impl Tracer for Handles {
        type Handle = Rc<Node>;
        fn trace_handle(&self, _: &Self::Handle) {
            self.0.set(self.0.get() + 1);
        }
    }

    impl FragmentTokens<'_, '_> {
        fn boundary(&self) -> bool {
            if self.purpose == Purpose::Rendered || self.closed.get() != self.supplied.get() {
                return false;
            }
            if let Some(balanced) = &self.balanced {
                return balanced.stack.borrow().is_empty();
            }
            let handles = Handles::default();
            self.inner.tree.trace_handles(&handles);
            handles.0.get() == 3 && self.inner.pending_text.borrow().is_empty()
        }
        fn finish(&self, failure: Option<Error>) -> Result<bool> {
            if let Some(offset) = self.wrapper.get() {
                return Err(unsupported(
                    "html_markdown_wrapper",
                    "supply body contents rather than a document wrapper",
                    offset,
                ));
            }
            if self.purpose == Purpose::Source
                && let Some(d) = self.inner.shared.diagnostics.borrow().first()
            {
                return Err(unsupported(
                    "html_markdown_recovery",
                    "correct the HTML parse diagnostic before converting",
                    d.observed_interval.start,
                ));
            }
            if let Some(error) = failure {
                return Err(error);
            }
            check(self.inner.shared.cancel)?;
            Ok(true)
        }
        fn error(&self) -> Result<()> {
            let shared = &self.inner.shared;
            let Some(error) = shared.error.take() else {
                return Ok(());
            };
            Err(native_error(error, shared.limits))
        }
    }

    fn native_error(error: Error, limits: &Limits) -> Error {
        let (limit, what, allowed, quantity) = if error.message == "HTML native tree depth" {
            (
                "depth",
                "HTML native tree depth",
                limits.depth,
                Quantity::Levels,
            )
        } else if error.message == "HTML diagnostics" {
            (
                "diagnostics",
                "HTML diagnostics",
                limits.diagnostics,
                Quantity::Records,
            )
        } else if error.message.starts_with("HTML observation/tree budget:") {
            (
                "memory_bytes",
                "HTML fragment tree",
                limits.memory_bytes,
                Quantity::Bytes,
            )
        } else {
            return error;
        };
        // The native sink stopped on the first crossing, not a measured
        // total. Do not promise that any larger capacity admits the rest.
        Refusal {
            limit,
            what,
            allowed,
            observed: allowed + 1,
            quantity,
            exact: false,
        }
        .record()
    }

    fn snapshot_bytes(node: &Node, depth: u64, budget: &mut Budget<'_>) -> Result<()> {
        budget.depth(depth, "HTML native tree depth")?;
        let mut bytes = size_of::<DomNode>();
        if let Some(name) = &node.name {
            bytes += name.ns.len() + name.local.len();
        }
        for attr in node.attributes.borrow().iter() {
            budget.scalar(attr.value.len(), "HTML attribute")?;
            bytes += size_of::<(String, String, String)>()
                + attr.name.ns.len()
                + attr.name.local.len()
                + attr.value.len();
        }
        // snapshot moves the native text buffer, but copies comments.
        match &node.value {
            NodeValue::Text { .. } => budget.scalar(node.text.borrow().len(), "HTML text")?,
            NodeValue::Comment { text } => bytes += text.len(),
            _ => (),
        }
        budget.charge_named(bytes, "HTML fragment snapshot")?;
        for child in node.children.borrow().iter().chain(node.template.iter()) {
            snapshot_bytes(child, depth + 1, budget)?;
        }
        Ok(())
    }

    pub(crate) struct Batch<'a> {
        pub tree: DomNode,
        pub original: &'a [u8],
        pub bad_attribute: Option<(usize, usize)>,
        pub budget: Budget<'a>,
        pub last: bool,
    }

    fn feed(
        tokens: &Tokenizer<FragmentTokens<'_, '_>>,
        queue: &BufferQueue,
        text: &str,
        last: bool,
    ) -> Result<()> {
        queue.push_back(StrTendril::from(text));
        loop {
            let status = tokens.feed(queue);
            tokens.sink.error()?;
            if matches!(status, html5ever::TokenizerResult::Done) {
                break;
            }
        }
        if last {
            tokens.end();
            tokens.sink.error()?;
        }
        Ok(())
    }

    fn tokenizer<'a, 'b>(
        bytes: &'a [u8],
        budget: &Budget<'a>,
        queue: &'b BufferQueue,
        purpose: Purpose,
        balanced: bool,
    ) -> Result<Tokenizer<FragmentTokens<'a, 'b>>> {
        let policy = conversion::policy();
        let mut state = Shared::observed(
            bytes,
            FRAGMENT,
            &policy,
            (budget.limits, budget.cancel),
            budget.charged(),
            false,
            false,
        );
        state.lean = true;
        let shared = Rc::new(state);
        let tree = native_tree(Sink::observed(shared.clone()), &policy)
            .map_err(|e| native_error(e, budget.limits))?;
        if let Some(error) = shared.error.take() {
            return Err(native_error(error, budget.limits));
        }
        let initial_state = Some(tree.tokenizer_state_for_context_elem(false));
        Ok(Tokenizer::new(
            FragmentTokens {
                inner: Tokens {
                    tree,
                    queue,
                    shared,
                    pending_text: RefCell::default(),
                },
                purpose,
                supplied: Cell::new(0),
                closed: Cell::new(0),
                pre_end: Cell::new(None),
                wrapper: Cell::new(None),
                starts: Cell::default(),
                bad_attribute: Cell::new(None),
                balanced: balanced.then(Balanced::default),
            },
            TokenizerOpts {
                exact_errors: true,
                discard_bom: false,
                initial_state,
                ..Default::default()
            },
        ))
    }

    pub(crate) fn parse(
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        held: u64,
        purpose: Purpose,
        mut visit: impl FnMut(Batch<'_>) -> Result<usize>,
    ) -> Result<()> {
        let limits = &limits.without_unit_ceiling();
        let base = validity_reservation(0, FRAGMENT, limits)?;
        let mut budget = Budget::new(limits, cancel, held)?;
        if let Some(ceiling) = Holding::Tree.ceilings(RunPath::Plain, limits).input {
            ceiling.admit(bytes.len() as u64, "HTML fragment input")?;
        }
        budget.charge_named(
            usize::try_from(base).unwrap_or(usize::MAX),
            "HTML fragment parser",
        )?;
        let text = std::str::from_utf8(bytes)
            .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
        if purpose == Purpose::Validate
            && bytes.len() > WINDOW
            && walk(text, &budget, purpose, true, &mut visit)?
        {
            return Ok(());
        }
        walk(text, &budget, purpose, false, &mut visit).map(drop)
    }

    fn retire(document: &Node, shared: &Shared<'_>, baseline: u64) {
        if let Some(root) = document.children.borrow().first() {
            drop(root.children.take());
        }
        shared.native_attribute_slots.set(0);
        let diagnostics = shared.diagnostics.borrow();
        let held = diagnostics.iter().fold(
            diagnostics.capacity() * size_of::<super::ParseDiagnostic>(),
            |sum, d| sum.saturating_add(d.message.capacity()),
        );
        shared.memory.set(baseline.saturating_add(held as u64));
    }

    // Probe at most once per window, preferably just after a possible
    // block end. Only a native closing token and the builder's live handles
    // can establish a boundary; quoted '>' characters cannot retire a tree.
    fn window_end(text: &str, position: usize, purpose: Purpose) -> usize {
        let cut = text.ceil_char_boundary(position.saturating_add(WINDOW));
        if purpose == Purpose::Rendered {
            return cut;
        }
        let stop = text.floor_char_boundary(cut.saturating_add(WINDOW));
        let mut end = cut;
        for part in text.get(cut..stop).unwrap_or_default().split_inclusive('>') {
            end += part.len();
            if let Some((_, name)) = part.rsplit_once("</")
                && let Some(name) = name.strip_suffix('>')
                && (purpose == Purpose::Validate
                    || BLOCK_ENDS
                        .iter()
                        .any(|tag| tag.eq_ignore_ascii_case(name.trim_end())))
            {
                return end;
            }
        }
        stop
    }

    fn walk(
        text: &str,
        budget: &Budget<'_>,
        purpose: Purpose,
        balanced: bool,
        visit: &mut impl FnMut(Batch<'_>) -> Result<usize>,
    ) -> Result<bool> {
        let limits = budget.limits;
        let cancel = budget.cancel;
        let bytes = text.as_bytes();
        let base = validity_reservation(0, FRAGMENT, limits)?;
        let queue = BufferQueue::default();
        let tokens = tokenizer(bytes, budget, &queue, purpose, balanced)?;
        let shared = &tokens.sink.inner.shared;
        let baseline = shared.memory.get();
        let document = &tokens.sink.inner.tree.sink.document;
        let mut position = 0usize;
        let mut start = 0;
        let mut failure = None;
        let mut retained = 0;
        loop {
            let end = window_end(text, position, purpose);
            let last = end == text.len();
            let chunk = text
                .get(position..end)
                .ok_or_else(|| Error::invalid("utf8", "invalid HTML window"))?;
            // Carry the unconsumed suffix (including incomplete tokens)
            // and the coalescing buffer into the next feed, not past windows.
            let pending = tokens.sink.inner.pending_text.borrow().len() as u64;
            let active = end.saturating_sub(shared.cursor.get());
            let scratch = validity_reservation(active, FRAGMENT, limits)? - base - active as u64
                + 3 * pending;
            let mut live = Budget::new(limits, cancel, shared.memory.get())?;
            live.charge_named(
                usize::try_from(scratch).unwrap_or(usize::MAX),
                "HTML fragment tokenizer",
            )?;
            shared.memory.set(live.charged());
            tokens.sink.supplied.set(end);
            feed(&tokens, &queue, chunk, last)?;
            shared.memory.set(shared.memory.get() - scratch);
            if tokens
                .sink
                .balanced
                .as_ref()
                .is_some_and(|b| b.fallback.get())
            {
                return Ok(false);
            }
            position = end;
            if !last && !tokens.sink.boundary() {
                continue;
            }
            if purpose == Purpose::Validate {
                check_native_tree(document, limits, cancel).map_err(|e| native_error(e, limits))?;
            } else if failure.is_none()
                && tokens.sink.wrapper.get().is_none()
                && (purpose == Purpose::Rendered || shared.diagnostics.borrow().is_empty())
            {
                let mut live = Budget::new(limits, cancel, shared.memory.get())?;
                snapshot_bytes(document, 0, &mut live)?;
                // A line feed separating two top-level tags is layout. The
                // renderer writes it after the first block; the tokenizer
                // sees it at the start of the next batch.
                let boundary = if bytes
                    .get(end..)
                    .is_some_and(|tail| tail.starts_with(b"\n<") || tail == b"\n")
                {
                    end + 1
                } else {
                    end
                };
                let original = bytes
                    .get(start..boundary)
                    .ok_or_else(|| Error::invalid("html_position", "invalid fragment interval"))?;
                start = boundary;
                match visit(Batch {
                    tree: snapshot(document, 0, limits, cancel)?,
                    original,
                    budget: live,
                    bad_attribute: tokens.sink.bad_attribute.take(),
                    last,
                }) {
                    Ok(bytes) => retained = bytes,
                    Err(error)
                        if matches!(
                            error.disposition,
                            Disposition::LimitExceeded | Disposition::Cancelled
                        ) =>
                    {
                        return Err(error);
                    }
                    Err(error) => failure = Some(error),
                }
            }
            if last {
                break;
            }
            retire(document, shared, baseline.saturating_add(retained as u64));
        }
        tokens.sink.finish(failure)
    }

    #[cfg(test)]
    #[test]
    fn cancelled_batch_precedes_later_recovery() {
        let html = format!("{}<p a=x a=y>", "<p>text</p>".repeat(3200));
        let result = parse(
            html.as_bytes(),
            &Limits::bounded(),
            &regen_core::NeverCancel,
            html.len() as u64,
            Purpose::Source,
            |_| Err(Error::new(Disposition::Cancelled, "cancelled", "cancelled")),
        );
        assert!(matches!(result, Err(e) if e.disposition == Disposition::Cancelled));
    }

    impl regen_formats::html_conversion::PlainValidation for conversion::BodyFragment {
        fn validate_plain(
            &self,
            bytes: &[u8],
            limits: &Limits,
            cancel: &dyn Cancellation,
        ) -> Result<()> {
            parse(
                bytes,
                limits,
                cancel,
                bytes.len() as u64,
                Purpose::Validate,
                |_| Ok(0),
            )
        }
    }
}
