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
    limits.validate()?;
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
