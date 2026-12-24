// SPDX-License-Identifier: Apache-2.0
//! Pinned TOML 1.1 source tree. Raw finite-float and datetime lexemes remain
//! authoritative for exact precision, even where upstream typed access truncates.
use crate::{json_support, source::*};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::borrow::Cow;
mod binary64;
pub use binary64::fits_binary64;
mod reader;
mod syntax;
mod tree;
use tree::Form;
pub(crate) use tree::Kind;
pub use tree::{Array, Node, Table};

/// Numeric hazards for a receiver that parses all forward JSON numbers as binary64.
#[derive(Debug, Default, serde::Serialize)]
pub struct ReceiverHazards {
    pub binary64_inexact: u64,
    pub first_inexact_byte: Option<usize>,
    pub negative_zeros: u64,
    pub unchecked_numbers: u64,
}

/// Count each numeric occurrence once. Offsets refer to the unrounded JSON bytes.
///
/// # Errors
/// Returns the JSON reader's grammar, cancellation and limit refusals.
pub fn receiver_hazards(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<ReceiverHazards> {
    use crate::json::{Event, stream_with};
    let mut hazards = ReceiverHazards::default();
    stream_with(bytes, limits, cancel, None, 0, &mut |event, _| {
        if let Event::Leaf {
            kind: b'-' | b'0'..=b'9',
            input,
            ..
        } = event
        {
            let start = input.start;
            let number = bytes
                .get(input)
                .and_then(|b| std::str::from_utf8(b).ok())
                .ok_or_else(|| Error::invalid("json_span", "expected a JSON number"))?;
            match binary64::classify(number) {
                Some((false, _)) => {
                    hazards.binary64_inexact += 1;
                    hazards.first_inexact_byte.get_or_insert(start);
                }
                Some((true, true)) => hazards.negative_zeros += 1,
                Some((true, false)) => (),
                None => hazards.unchecked_numbers += 1,
            }
        }
        Ok(())
    })?;
    Ok(hazards)
}

#[derive(Clone, Copy, Debug)]
pub enum ExactFloat<'a> {
    Finite(&'a str),
    PositiveInfinity,
    NegativeInfinity,
    Nan { negative: bool },
}
#[derive(Clone, Copy, Debug)]
pub struct ExactDatetime<'a> {
    pub components: &'a toml_edit::Datetime,
    pub fraction: &'a str,
    pub lexeme: &'a str,
}
#[derive(Clone, Copy, Debug)]
pub enum Scalar<'a> {
    String(&'a str),
    Integer(i64),
    Float(ExactFloat<'a>),
    Boolean(bool),
    Datetime(ExactDatetime<'a>),
}

#[derive(Debug)]
pub struct Document<'a> {
    source: &'a str,
    tree: Node<'a>,
}
// Only the standalone TOML reader admits a larger nesting budget. Validate
// byte, unit and storage limits under the common contract, then use the
// checked TOML depth for both parsing and the counting inventory.
fn admission_limits(limits: &Limits) -> Result<Limits> {
    const MAX_DEPTH: u64 = 128;
    if limits.depth > MAX_DEPTH {
        return Err(exceeded(
            "depth",
            "TOML parser depth",
            limits.depth,
            MAX_DEPTH,
            Quantity::Levels,
        ));
    }
    Ok(Limits {
        depth: limits.depth.min(Limits::bounded().depth),
        ..*limits
    })
}

impl<'a> Document<'a> {
    /// Parse a TOML document with a caller-selected depth of at most 128.
    ///
    /// # Errors
    /// Refuses malformed input and documents that exceed a selected limit.
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let admission = admission_limits(limits)?;
        let source = admit(bytes, &admission, 1, cancel)?;
        let mut budget = Budget::new(&admission, cancel, bytes.len() as u64)?;
        budget.limits = limits;
        let Ok(depth) = u32::try_from(limits.depth) else {
            return Err(Error::limit("TOML lexical nesting"));
        };
        let tree = reader::parse(source, depth, &mut budget)?;
        check_cancel(cancel)?;
        let document = Self { source, tree };
        // Where element-level evidence is produced, admission counts the units against the unit limit and checks
        // their spans; it builds no unit reference. A plain conversion has no such limit and counts nothing.
        if limits.unit_ceiling().is_some() {
            let mut inventory =
                Inventory::counting("toml-admission", bytes, &admission, cancel, |_| Ok(()))?;
            inventory.budget.limits = limits;
            document.inventory(0, &mut inventory)?;
        }
        Ok(document)
    }
    #[must_use]
    pub fn source(&self) -> &'a str {
        self.source
    }
    /// Borrow the parsed root without copying keys or values.
    #[must_use]
    pub fn root(&self) -> &Node<'a> {
        self.root_item()
    }
    pub(crate) fn root_item(&self) -> &Node<'a> {
        &self.tree
    }
    /// # Errors
    /// Rejects values from other documents, including copies of this value.
    pub fn raw(&self, value: &Node<'_>) -> Result<&'a str> {
        if !self.tree.holds(value) {
            return Err(Error::invalid(
                "toml_owner",
                "value belongs to a different TOML tree",
            ));
        }
        self.lexeme(value)
    }
    pub(crate) fn lexeme(&self, node: &Node<'_>) -> Result<&'a str> {
        self.source.get(node.range()).ok_or_else(|| {
            Error::invalid("toml_span", "value is not bound to original TOML source")
        })
    }
    /// Prefer this exact scalar view over upstream float/nanosecond accessors.
    /// Collections remain in the TOML-native tree, not a generic JSON value.
    ///
    /// # Errors
    /// As for [`Self::raw`], the node must belong to this document.
    pub fn scalar<'d>(&'d self, value: &'d Node<'_>) -> Result<Option<Scalar<'d>>> {
        let lexeme = self.raw(value)?;
        Ok(Some(match &value.kind {
            Kind::String(value) => Scalar::String(value),
            Kind::Integer(value) => Scalar::Integer(*value),
            Kind::Boolean(value) => Scalar::Boolean(*value),
            Kind::Float(_) => Scalar::Float(match lexeme {
                "inf" | "+inf" => ExactFloat::PositiveInfinity,
                "-inf" => ExactFloat::NegativeInfinity,
                "nan" | "+nan" => ExactFloat::Nan { negative: false },
                "-nan" => ExactFloat::Nan { negative: true },
                _ => ExactFloat::Finite(lexeme),
            }),
            Kind::Datetime(date) => Scalar::Datetime(ExactDatetime {
                components: date,
                fraction: fraction(lexeme),
                lexeme,
            }),
            Kind::Array(_) | Kind::Tables(_) | Kind::Table(_) => return Ok(None),
        }))
    }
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
        syntax::inventory(self.source, base, inventory)?;
        self.visit(
            &self.tree,
            inventory,
            bindings,
            Position {
                base,
                parent,
                step: root_step,
                depth: 0,
            },
        )
    }
    fn visit<'d, F: FnMut(&UnitRef<'_>) -> Result<()>, B: crate::semantic::Binder<'d>>(
        &'d self,
        node: &'d Node<'d>,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        position: Position<'d>,
    ) -> Result<()> {
        use crate::semantic::{Native, Step};
        let Position {
            base,
            parent,
            step,
            depth,
        } = position;
        inventory.budget.depth(depth, "TOML inventory depth")?;
        let span = node.range();
        let range = Some(base + span.start..base + span.end);
        let role = node.role();
        let typed = match role {
            "implicit-table" => "table",
            "array-of-tables" => "array",
            _ => role,
        };
        // Array-of-tables members already have their table-ordinal syntax unit.
        if !matches!(step, Step::Ordinal(_)) || role != "table" {
            inventory.emit(Universe::Syntax, range.clone(), &["toml", role])?;
        }
        let mut current = 0;
        inventory.emit_bound(Universe::TypedValues, range, &["toml", typed], |unit| {
            current = bindings.bind(unit, Native::Toml(self, node), parent, step)?;
            Ok(())
        })?;
        let child = |step| Position {
            base,
            parent: Some(current),
            step,
            depth: depth + 1,
        };
        match &node.kind {
            Kind::Table(table) => {
                for (key, value) in table.iter_spanned() {
                    let span = key.span();
                    let span = Some(base + span.start..base + span.end);
                    let name = key.into_inner();
                    inventory.emit(Universe::Syntax, span.clone(), &["toml", "key"])?;
                    inventory.emit_bound(
                        Universe::TypedValues,
                        span,
                        &["toml", "string-key"],
                        |unit| {
                            bindings
                                .bind(unit, Native::Key(name), Some(current), Step::Key(name))
                                .map(|_| ())
                        },
                    )?;
                    self.visit(value, inventory, bindings, child(Step::Value(name)))?;
                }
            }
            Kind::Array(values) | Kind::Tables(values) => {
                let ordinal = if matches!(node.kind, Kind::Tables(_)) {
                    "table-ordinal"
                } else {
                    "ordinal"
                };
                for (index, value) in values.iter().enumerate() {
                    let text = CounterText::new(index as u64);
                    let span = value.range();
                    inventory.emit(
                        Universe::Syntax,
                        Some(base + span.start..base + span.end),
                        &["toml", ordinal, text.as_str()],
                    )?;
                    self.visit(
                        value,
                        inventory,
                        bindings,
                        child(Step::Ordinal(index as u64)),
                    )?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    /// Meaningful normalized table serialization. Parsed source numeric and
    /// datetime lexemes are emitted without f64/nanosecond round-off. Nested
    /// table/AOT presentation normalizes to inline tables/arrays, not JSON.
    pub fn serialize(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        let Some(table) = self.tree.as_table_like() else {
            return Err(Error::invalid("toml_root", "expected table"));
        };
        for (key, item) in table.iter() {
            check_cancel(cancel)?;
            quoted(&mut output, key, limits.output_bytes)?;
            append(&mut output, b" = ", limits.output_bytes)?;
            self.write_item(item, crate::Profile::Toml, &mut output, limits, cancel, 0)?;
            append(&mut output, b"\n", limits.output_bytes)?;
        }
        Ok(output)
    }
    /// Named checked conversion rejects datetime and nonfinite numbers at their
    /// original source interval; TOML types are never silently JSON strings/null.
    pub fn to_json_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        self.write_item(
            &self.tree,
            crate::Profile::Json,
            &mut output,
            limits,
            cancel,
            0,
        )?;
        Ok(output)
    }
    ///
    /// # Errors
    /// Typed dates, negative NaN and decimal overflow have no matching YAML core value. Limits and cancellation also stop writing.
    #[cfg(feature = "yaml")]
    pub fn to_yaml_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        self.write_item(
            &self.tree,
            crate::Profile::Yaml,
            &mut output,
            limits,
            cancel,
            0,
        )?;
        Ok(output)
    }
    fn write_item(
        &self,
        value: &Node<'_>,
        target: crate::Profile,
        out: &mut Vec<u8>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        depth: u64,
    ) -> Result<()> {
        check_cancel(cancel)?;
        if depth > limits.depth {
            return Err(exceeded(
                "depth",
                "TOML serialization depth",
                depth,
                limits.depth,
                Quantity::Levels,
            ));
        }
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        let start = value.span.start as usize;
        match &value.kind {
            Kind::String(text) => string(out, text, target, maximum),
            Kind::Boolean(b) => append(out, if *b { b"true" } else { b"false" }, maximum),
            Kind::Integer(integer) if target != crate::Profile::Toml => {
                let raw = self.lexeme(value)?;
                if raw == "-0"
                    || raw.starts_with('+')
                    || (raw.starts_with('0') && raw.len() > 1)
                    || raw.contains('_')
                {
                    append(out, integer.to_string().as_bytes(), maximum)
                } else {
                    append(out, raw.as_bytes(), maximum)
                }
            }
            Kind::Float(float) if target == crate::Profile::Json && !float.is_finite() => {
                Err(unsupported(
                    "toml_json_nonfinite",
                    "TOML nonfinite float has no JSON encoding",
                    start,
                ))
            }
            Kind::Datetime(_) if target == crate::Profile::Yaml => Err(unsupported(
                "toml_yaml_datetime",
                "YAML core has no typed date or time; select TOML",
                start,
            )),
            Kind::Float(float) if target == crate::Profile::Yaml && !float.is_finite() => {
                let raw = self.lexeme(value)?;
                let spelling: &[u8] = match raw {
                    "nan" | "+nan" => b".nan",
                    "inf" | "+inf" => b".inf",
                    "-inf" => b"-.inf",
                    _ => {
                        return Err(unsupported(
                            "toml_yaml_nonfinite",
                            "use an unsigned NaN or an explicit signed infinity",
                            start,
                        ));
                    }
                };
                append(out, spelling, maximum)
            }
            Kind::Datetime(_) if target == crate::Profile::Json => Err(unsupported(
                "toml_json_datetime",
                "TOML typed datetime has no native JSON encoding",
                start,
            )),
            Kind::Integer(_) | Kind::Float(_) | Kind::Datetime(_) => {
                let raw = self.lexeme(value)?;
                if target == crate::Profile::Toml {
                    append(out, raw.as_bytes(), maximum)
                } else {
                    append(out, decimal(raw).as_bytes(), maximum)
                }
            }
            Kind::Array(values) | Kind::Tables(values) => {
                append(out, b"[", maximum)?;
                for (ordinal, value) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(out, separator(target), maximum)?;
                    }
                    self.write_item(value, target, out, limits, cancel, depth + 1)?;
                }
                append(out, b"]", maximum)
            }
            Kind::Table(table) => {
                append(out, b"{", maximum)?;
                for (ordinal, (key, value)) in table.iter().enumerate() {
                    if ordinal > 0 {
                        append(out, separator(target), maximum)?;
                    }
                    write_key(out, key, target, maximum)?;
                    self.write_item(value, target, out, limits, cancel, depth + 1)?;
                }
                append(out, b"}", maximum)
            }
        }
    }
}
/// JSON output takes the one native JSON spelling (`crate::json`), so a
/// conversion and JSON formatting agree byte for byte; TOML keeps its own.
fn separator(target: crate::Profile) -> &'static [u8] {
    if target == crate::Profile::Json {
        crate::json::VALUE_SEPARATOR
    } else {
        b", "
    }
}
fn write_key(out: &mut Vec<u8>, key: &str, target: crate::Profile, maximum: u64) -> Result<()> {
    if target == crate::Profile::Yaml {
        return yaml_key(out, key, maximum);
    }
    string(out, key, target, maximum)?;
    let separator = if target == crate::Profile::Json {
        crate::json::NAME_SEPARATOR
    } else {
        b" = "
    };
    append(out, separator, maximum)
}
fn string(out: &mut Vec<u8>, text: &str, target: crate::Profile, maximum: u64) -> Result<()> {
    if target == crate::Profile::Json {
        crate::json::write_string(out, text, maximum)
    } else if target == crate::Profile::Yaml {
        crate::source::quoted(out, text, maximum)
    } else {
        quoted(out, text, maximum)
    }
}
pub(crate) fn decimal(raw: &str) -> Cow<'_, str> {
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    if raw.contains('_') {
        Cow::Owned(raw.replace('_', ""))
    } else {
        Cow::Borrowed(raw)
    }
}
#[derive(Clone, Copy)]
struct Position<'a> {
    base: usize,
    parent: Option<usize>,
    step: crate::semantic::Step<'a>,
    depth: u64,
}
impl Node<'_> {
    // Public callers can supply a node from another tree or a detached copy.
    // Walk the depth-bounded tree without building a second index.
    fn holds(&self, node: &Self) -> bool {
        std::ptr::eq(self, node)
            || match &self.kind {
                Kind::Table(t) => t.iter().any(|(_, child)| child.holds(node)),
                Kind::Array(a) | Kind::Tables(a) => a.iter().any(|child| child.holds(node)),
                _ => false,
            }
    }
    fn role(&self) -> &'static str {
        match &self.kind {
            Kind::String(_) => "string",
            Kind::Integer(_) => "integer",
            Kind::Float(f) if f.is_nan() => "nan",
            Kind::Float(f) if f.is_infinite() => "infinity",
            Kind::Float(_) => "finite-float",
            Kind::Boolean(_) => "boolean",
            Kind::Datetime(d) => match (d.date.is_some(), d.time.is_some(), d.offset.is_some()) {
                (true, true, true) => "offset-datetime",
                (true, true, false) => "local-datetime",
                (true, false, false) => "local-date",
                _ => "local-time",
            },
            Kind::Array(_) => "array",
            Kind::Tables(_) => "array-of-tables",
            Kind::Table(t) => match t.form {
                Form::Header => "table",
                Form::Implicit | Form::Dotted => "implicit-table",
                Form::Inline | Form::InlineDotted => "inline-table",
            },
        }
    }
}

pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    json_support::validate_policy(policy)?;
    let (a, b) = comparison_pair(left, right, limits, cancel)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    Ok(difference(&a, &a.tree, &b, &b.tree, policy, cancel)?.is_none())
}

fn comparison_pair<'a, 'b>(
    left: &'a [u8],
    right: &'b [u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Document<'a>, Document<'b>)> {
    let mut limits = *limits;
    limits.memory_bytes /= 2;
    Ok((
        Document::parse_with_cancel(left, &limits, cancel)?,
        Document::parse_with_cancel(right, &limits, cancel)?,
    ))
}

/// An affected TOML occurrence, with no scalar content.
#[derive(Debug)]
pub struct ValueDifference {
    /// JSON Pointer over decoded keys and array ordinals. Omitted if too long.
    pub path: Option<String>,
    pub offset: usize,
    pub reason: &'static str,
}

pub(crate) fn value_difference(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Option<ValueDifference>> {
    let (a, b) = comparison_pair(left, right, limits, cancel)?;
    let Some((node, reason)) = difference(&a, &a.tree, &b, &b.tree, policy, cancel)? else {
        return Ok(None);
    };
    Ok(Some(ValueDifference {
        path: locate(&a.tree, &|candidate| std::ptr::eq(candidate, node), cancel)?,
        offset: node.range().start,
        reason,
    }))
}

fn difference<'n, 's>(
    a: &Document<'s>,
    av: &'n Node<'s>,
    b: &Document<'_>,
    bv: &Node<'_>,
    p: &EquivalencePolicy<'_>,
    cancel: &dyn Cancellation,
) -> Result<Option<(&'n Node<'s>, &'static str)>> {
    check_cancel(cancel)?;
    let number = if p.number == EquivalencePolicyNumber::ExactSpelling {
        "number_spelling"
    } else {
        "value"
    };
    let (equal, reason) = match (&av.kind, &bv.kind) {
        (Kind::String(a), Kind::String(b)) => (a == b, "value"),
        (Kind::Boolean(a), Kind::Boolean(b)) => (a == b, "value"),
        (Kind::Integer(ai), Kind::Integer(bi)) => (
            if p.number == EquivalencePolicyNumber::ExactSpelling {
                a.lexeme(av)? == b.lexeme(bv)?
            } else {
                ai == bi
            },
            number,
        ),
        (Kind::Float(af), Kind::Float(bf)) => {
            let ar = a.lexeme(av)?;
            let br = b.lexeme(bv)?;
            let equal = if af.is_nan() || bf.is_nan() {
                let equivalent = match p.nan {
                    EquivalencePolicyNan::KindEqual => af.is_nan() && bf.is_nan(),
                    EquivalencePolicyNan::BitsEqual => af.to_bits() == bf.to_bits(),
                    EquivalencePolicyNan::Unsupported => {
                        return Err(unsupported(
                            "toml_nan_policy",
                            "selected comparator policy rejects NaN",
                            av.span.start as usize,
                        ));
                    }
                };
                equivalent && (p.number != EquivalencePolicyNumber::ExactSpelling || ar == br)
            } else if p.number == EquivalencePolicyNumber::ExactSpelling {
                ar == br
            } else if af.is_infinite() || bf.is_infinite() {
                af.to_bits() == bf.to_bits()
            } else {
                json_support::number(&decimal(ar), &decimal(br), p)?
            };
            (equal, number)
        }
        (Kind::Datetime(ad), Kind::Datetime(bd)) => (
            datetime_equal(ad, a.lexeme(av)?, bd, b.lexeme(bv)?, p.datetime),
            "value",
        ),
        (Kind::Array(left) | Kind::Tables(left), Kind::Array(right) | Kind::Tables(right)) => {
            if left.len() != right.len() {
                return Ok(Some((av, "array_length")));
            }
            for (l, r) in left.iter().zip(right) {
                if let Some(found) = difference(a, l, b, r, p, cancel)? {
                    return Ok(Some(found));
                }
            }
            return Ok(None);
        }
        (Kind::Table(at), Kind::Table(bt)) => {
            if at.entries.len() != bt.entries.len() {
                return Ok(Some((av, "member_count")));
            }
            for (i, (name, left)) in at.iter().enumerate() {
                let right = if p.object_order == EquivalencePolicyObjectOrder::Significant {
                    bt.entries
                        .get(i)
                        .filter(|(key, _)| key.name == name)
                        .map(|(_, v)| v)
                } else {
                    bt.get(name)
                };
                let Some(right) = right else {
                    return Ok(Some((left, "member_name_or_order")));
                };
                if let Some(found) = difference(a, left, b, right, p, cancel)? {
                    return Ok(Some(found));
                }
            }
            return Ok(None);
        }
        _ => (false, "value_kind"),
    };
    Ok((!equal).then_some((av, reason)))
}

#[derive(Clone, Copy)]
enum PathPart<'a> {
    Key(&'a str),
    Index(usize),
}

impl PathPart<'_> {
    // All callers only build a path after a comparison or adapter failed.
    fn append(self, path: &mut String) -> Option<()> {
        const MAX_POINTER_BYTES: usize = 512;
        let ordinal;
        let text = match self {
            Self::Key(key) => key,
            Self::Index(index) => {
                ordinal = CounterText::new(index as u64);
                ordinal.as_str()
            }
        };
        if path.len().saturating_add(text.len()).saturating_add(1) > MAX_POINTER_BYTES {
            return None;
        }
        path.push('/');
        for c in text.chars() {
            match c {
                '~' => path.push_str("~0"),
                '/' => path.push_str("~1"),
                _ => path.push(c),
            }
            if path.len() > MAX_POINTER_BYTES {
                return None;
            }
        }
        Some(())
    }
}

fn locate(
    root: &Node<'_>,
    matches: &impl Fn(&Node<'_>) -> bool,
    cancel: &dyn Cancellation,
) -> Result<Option<String>> {
    fn search<'n>(
        node: &'n Node<'_>,
        matches: &impl Fn(&Node<'_>) -> bool,
        reversed: &mut Vec<PathPart<'n>>,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        check_cancel(cancel)?;
        if matches(node) {
            return Ok(true);
        }
        match &node.kind {
            Kind::Table(table) => {
                for (key, node) in table.iter() {
                    if search(node, matches, reversed, cancel)? {
                        reversed.push(PathPart::Key(key));
                        return Ok(true);
                    }
                }
            }
            Kind::Array(items) | Kind::Tables(items) => {
                for (index, node) in items.iter().enumerate() {
                    if search(node, matches, reversed, cancel)? {
                        reversed.push(PathPart::Index(index));
                        return Ok(true);
                    }
                }
            }
            _ => (),
        }
        Ok(false)
    }
    let mut reversed = Vec::new();
    if !search(root, matches, &mut reversed, cancel)? {
        return Ok(None);
    }
    let mut pointer = String::new();
    Ok(reversed
        .into_iter()
        .rev()
        .try_for_each(|part| part.append(&mut pointer))
        .map(|()| pointer))
}

/// Locate a TOML adapter's input diagnostic without rendering scalar values.
/// A malformed document can provide only the enclosing location known to its reader.
#[must_use]
pub fn diagnostic_pointer(
    bytes: &[u8],
    offset: usize,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Option<String> {
    let admission = admission_limits(limits).ok()?;
    let source = admit(bytes, &admission, 1, cancel).ok()?;
    let mut budget = Budget::new(&admission, cancel, bytes.len() as u64).ok()?;
    budget.limits = limits;
    let depth = u32::try_from(limits.depth).ok()?;
    reader::diagnostic_pointer(source, depth, &mut budget, offset)
}
fn fraction(raw: &str) -> &str {
    raw.split_once('.').map_or("", |(_, tail)| {
        let length = tail.bytes().take_while(u8::is_ascii_digit).count();
        &tail[..length]
    })
}
pub(crate) fn datetime_equal(
    a: &toml_edit::Datetime,
    ar: &str,
    b: &toml_edit::Datetime,
    br: &str,
    policy: EquivalencePolicyDatetime,
) -> bool {
    if a.date.is_some() != b.date.is_some()
        || a.time.is_some() != b.time.is_some()
        || a.offset.is_some() != b.offset.is_some()
    {
        return false;
    }
    if fraction(ar).trim_end_matches('0') != fraction(br).trim_end_matches('0') {
        return false;
    }
    let clock = |t: &toml_edit::Datetime| t.time.map(|t| (t.hour, t.minute, t.second));
    if policy == EquivalencePolicyDatetime::TypedComponents || a.offset.is_none() {
        return a.date == b.date && clock(a) == clock(b) && offset(a) == offset(b);
    }
    let instant = |d: &toml_edit::Datetime| -> i64 {
        let date = d.date.expect("offset datetime has date");
        let time = d.time.expect("offset datetime has time");
        let year = i64::from(date.year) - i64::from(date.month <= 2);
        let era = year.div_euclid(400);
        let yoe = year - era * 400;
        let month = i64::from(date.month);
        let doy =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(date.day) - 1;
        let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy;
        days * 86400
            + i64::from(time.hour) * 3600
            + i64::from(time.minute) * 60
            + i64::from(time.second)
            - i64::from(offset(d).unwrap_or(0)) * 60
    };
    instant(a) == instant(b)
}
fn offset(d: &toml_edit::Datetime) -> Option<i16> {
    d.offset.map(|offset| match offset {
        toml_edit::Offset::Z => 0,
        toml_edit::Offset::Custom { minutes } => minutes,
    })
}

#[cfg(feature = "json")]
const fn carried(
    source: &'static [&'static str],
    when: &'static str,
    target: &'static [&'static str],
) -> crate::rules::Rule {
    crate::rules::Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: crate::rules::Effect::Mapped { target },
    }
}
#[cfg(feature = "json")]
const fn refused(
    source: Option<&'static [&'static str]>,
    when: &'static str,
    code: &'static str,
) -> crate::rules::Rule {
    crate::rules::Rule {
        universe: "typed_values",
        source,
        when,
        effect: crate::rules::Effect::Refused { code },
    }
}
/// The general rules of [`from_json_checked`], as data. `crate::rules` tests
/// hold this table to the function on the example corpus, in both directions.
#[cfg(feature = "json")]
pub const JSON_TO_TOML: crate::rules::Adapter = crate::rules::Adapter {
    id: "json-to-toml-checked",
    source: crate::Profile::Json,
    target: crate::Profile::Toml,
    rules: &[
        carried(&[], "", &[]),
        carried(&["json", "object"], "document root", &["toml", "table"]),
        carried(&["json", "object"], "nested", &["toml", "inline-table"]),
        carried(&["json", "array"], "", &["toml", "array"]),
        carried(&["json", "string-key"], "", &["toml", "string-key"]),
        carried(&["json", "string"], "", &["toml", "string"]),
        carried(
            &["json", "number"],
            "integer within signed 64-bit",
            &["toml", "integer"],
        ),
        carried(
            &["json", "number"],
            "decimal or exponent, finite",
            &["toml", "finite-float"],
        ),
        carried(&["json", "boolean"], "", &["toml", "boolean"]),
        refused(Some(&["json", "null"]), "", "json_toml_null"),
        refused(
            Some(&["json", "number"]),
            "integer outside signed 64-bit",
            "json_toml_integer",
        ),
        refused(
            Some(&["json", "number"]),
            "decimal or exponent, not finite",
            "json_toml_float",
        ),
        refused(None, "root that is not an object", "json_toml_root"),
        crate::rules::SPELLING[0],
        crate::rules::SPELLING[1],
        crate::rules::SPELLING[2],
    ],
    round_trip: Some(crate::rules::RoundTrip {
        inverse: "toml-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "an integer written -0 returns as 0",
    }),
    held_by: &[
        crate::rules::HeldBy {
            test: crate::rules::CORPUS_TEST,
            file: "crates/regen-formats/src/rules.rs",
            corpus: "examples/transformations/inputs/*.json and three witnesses",
        },
        crate::rules::HeldBy {
            test: crate::rules::ROUND_TRIP_TEST,
            file: "crates/regen-formats/src/rules.rs",
            corpus: "examples/transformations/inputs/*.json",
        },
    ],
};
/// The general rules of [`Document::to_json_checked`], as data, held to it the same way.
#[cfg(feature = "json")]
pub const TOML_TO_JSON: crate::rules::Adapter = crate::rules::Adapter {
    id: "toml-to-json-checked",
    source: crate::Profile::Toml,
    target: crate::Profile::Json,
    rules: &[
        carried(&[], "", &[]),
        carried(&["toml", "table"], "", &["json", "object"]),
        carried(&["toml", "inline-table"], "", &["json", "object"]),
        carried(&["toml", "array"], "", &["json", "array"]),
        carried(&["toml", "string-key"], "", &["json", "string-key"]),
        carried(&["toml", "string"], "", &["json", "string"]),
        carried(&["toml", "integer"], "", &["json", "number"]),
        carried(&["toml", "finite-float"], "", &["json", "number"]),
        carried(&["toml", "boolean"], "", &["json", "boolean"]),
        refused(None, "nan or infinite float", "toml_json_nonfinite"),
        refused(None, "date or time value", "toml_json_datetime"),
        crate::rules::SPELLING[0],
        crate::rules::SPELLING[1],
        crate::rules::SPELLING[2],
    ],
    round_trip: None,
    held_by: &[crate::rules::HeldBy {
        test: crate::rules::CORPUS_TEST,
        file: "crates/regen-formats/src/rules.rs",
        corpus: "examples/transformations/inputs/*.toml, every TOML the forward conversion wrote, three witnesses",
    }],
};

/// Explicit JSON→TOML conversion. A TOML document requires an object root;
/// null and integers outside signed64 reject at the original JSON occurrence.
/// Finite decimal float lexemes are retained rather than reprinted via f64.
#[cfg(feature = "json")]
pub fn from_json_checked(
    document: &crate::json::Document<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use crate::json::{Kind, Node};
    fn string(output: &mut Vec<u8>, text: &str, budget: &Budget<'_>, maximum: u64) -> Result<()> {
        let start = output.len();
        quoted(output, text, maximum)?;
        budget.scalar(output.len() - start, "TOML scalar")
    }
    fn write(
        node: &Node<'_>,
        output: &mut Vec<u8>,
        budget: &Budget<'_>,
        maximum: u64,
        depth: u64,
    ) -> Result<()> {
        budget.depth(depth, "JSON to TOML depth")?;
        match &node.kind {
            Kind::Null => Err(unsupported(
                "json_toml_null",
                "JSON null has no native TOML value",
                node.span.start,
            )),
            Kind::Bool(value) => append(output, if *value { b"true" } else { b"false" }, maximum),
            Kind::String(value) => string(output, value, budget, maximum),
            Kind::Number(raw) => {
                budget.scalar(raw.len(), "TOML scalar")?;
                if !raw.contains(['.', 'e', 'E']) {
                    raw.parse::<i64>().map_err(|_| {
                        unsupported(
                            "json_toml_integer",
                            "JSON integer is outside native TOML signed64 range",
                            node.span.start,
                        )
                    })?;
                } else {
                    let value = raw.parse::<f64>().map_err(|_| {
                        unsupported(
                            "json_toml_float",
                            "JSON number has no native TOML float representation",
                            node.span.start,
                        )
                    })?;
                    if !value.is_finite() {
                        return Err(unsupported(
                            "json_toml_float",
                            "finite JSON decimal overflows native TOML float range",
                            node.span.start,
                        ));
                    }
                }
                append(output, raw.as_bytes(), maximum)
            }
            Kind::Array(values) => {
                append(output, b"[", maximum)?;
                for (ordinal, value) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(output, b", ", maximum)?;
                    }
                    write(value, output, budget, maximum, depth + 1)?;
                }
                append(output, b"]", maximum)
            }
            Kind::Object(values) => {
                append(output, b"{", maximum)?;
                for (ordinal, member) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(output, b", ", maximum)?;
                    }
                    string(output, &member.key, budget, maximum)?;
                    append(output, b" = ", maximum)?;
                    write(&member.value, output, budget, maximum, depth + 1)?;
                }
                append(output, b"}", maximum)
            }
        }
    }
    let Kind::Object(members) = &document.root().kind else {
        return Err(unsupported(
            "json_toml_root",
            "a TOML document requires a mapping root",
            document.root().span.start,
        ));
    };
    let budget = Budget::new(limits, cancel, document.storage_bytes())?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes / 2)
        .min(limits.memory_bytes - budget.charged());
    let mut output = Vec::new();
    for member in members {
        string(&mut output, &member.key, &budget, maximum)?;
        append(&mut output, b" = ", maximum)?;
        write(&member.value, &mut output, &budget, maximum, 1)?;
        append(&mut output, b"\n", maximum)?;
    }
    // JSON objects have unique keys; the writer quotes each as a single TOML
    // key and emits only inline collections and checked scalars. Only evidence
    // admission needs the target tree to count its syntax and typed units.
    if limits.unit_ceiling().is_some() {
        Document::parse_with_cancel(&output, limits, cancel)?;
    } else {
        admit_input(&output, limits, 1, cancel)?;
    }
    Ok(output)
}

// JSON quoting differs at DEL, which TOML requires to be escaped.
fn quoted(output: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    append(output, b"\"", maximum)?;
    let mut rest = text.as_bytes();
    while let Some(index) = rest
        .iter()
        .position(|&b| matches!(b, b'"' | b'\\' | 0..=31 | 127))
    {
        let (prefix, tail) = rest.split_at(index);
        let Some((&b, suffix)) = tail.split_first() else {
            break;
        };
        let escape: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            8 => b"\\b",
            b'\t' => b"\\t",
            b'\n' => b"\\n",
            12 => b"\\f",
            b'\r' => b"\\r",
            _ => {
                let hex = |n: u8| if n < 10 { b'0' + n } else { b'a' + (n - 10) };
                &[b'\\', b'u', b'0', b'0', hex(b >> 4), hex(b & 15)]
            }
        };
        append(output, prefix, maximum)?;
        append(output, escape, maximum)?;
        rest = suffix;
    }
    append(output, rest, maximum)?;
    append(output, b"\"", maximum)
}

#[cfg(test)]
mod grammar_tests {
    #[test]
    fn root_spans_the_complete_source() -> regen_core::Result<()> {
        let source = b"# before\n[[rows]]\nx = [1, +12.5]\n# after\n";
        let document = super::Document::parse(source, &super::Limits::bounded())?;
        let root = document.root_item();
        assert_eq!(root.range(), 0..source.len());
        let values = root
            .get("rows")
            .and_then(super::Node::as_array_of_tables)
            .and_then(|rows| rows.get(0))
            .and_then(|row| row.get("x"))
            .and_then(super::Node::as_array);
        assert!(
            values.is_some_and(|values| {
                values.iter().map(super::Node::range).eq([23..24, 26..31])
            })
        );
        Ok(())
    }

    /// Exercise the parser's recursion guard independently of the selected budget.
    fn check_grammar(source: &str, depth: u32) -> regen_core::Result<()> {
        let limits = super::Limits::bounded();
        let mut budget = super::Budget::new(&limits, &regen_core::NeverCancel, 0)?;
        super::reader::parse(source, depth, &mut budget).map(drop)
    }
    #[test]
    fn grammar_depth_counts_open_collections_not_delimiters_in_strings() {
        assert!(check_grammar("x=[{a='[[['}]", 2).is_ok());
        assert!(matches!(
            check_grammar("x=[{a=[]}]", 2),
            Err(error) if error.code == "limit_exceeded" && error.offset == Some(6)
        ));
    }

    #[test]
    fn grammar_depth_at_capacity() {
        for depth in [63, 64, 65] {
            let source = format!("x={}{}", "[".repeat(depth), "]".repeat(depth));
            let result = check_grammar(&source, 64);
            if depth <= 64 {
                assert!(result.is_ok(), "{result:?}");
            } else {
                assert!(matches!(
                    result, Err(error) if error.code == "limit_exceeded" && error.offset == Some(66)
                ));
            }
        }
    }
}
