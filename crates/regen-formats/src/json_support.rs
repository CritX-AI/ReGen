// SPDX-License-Identifier: Apache-2.0
use crate::{
    json::{Decimal, Document, Kind, Node, Value},
    source::*,
};
use regen_core::{Cancellation, Error, Result, contracts::*};

pub fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    document: &Document<'_>,
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    inventory_bound(
        document,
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
    document: &'d Document<'_>,
    base: usize,
    inventory: &mut Inventory<'_, F>,
    bindings: &mut B,
    parent: Option<usize>,
    step: crate::semantic::Step<'d>,
) -> Result<()> {
    use crate::semantic::{Native, Step};
    fn node<'d, F: FnMut(&UnitRef<'_>) -> Result<()>, B: crate::semantic::Binder<'d>>(
        n: &'d Node<'d>,
        base: usize,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        parent: Option<usize>,
        step: Step<'d>,
        depth: u64,
    ) -> Result<()> {
        if depth > inventory.budget.limits.depth {
            return Err(Error::limit("JSON inventory depth"));
        }
        let role = match n.kind {
            Kind::Null => "null",
            Kind::Bool(_) => "boolean",
            Kind::Number(_) => "number",
            Kind::String(_) => "string",
            Kind::Array(_) => "array",
            Kind::Object(_) => "object",
        };
        let span = base + n.span.start..base + n.span.end;
        inventory.emit(Universe::Syntax, Some(span.clone()), &["json", role])?;
        let mut current = 0;
        inventory.emit_bound(Universe::TypedValues, Some(span), &["json", role], |unit| {
            current = bindings.bind(unit, Native::Json(n), parent, step)?;
            Ok(())
        })?;
        match &n.kind {
            Kind::Array(values) => {
                for (ordinal, value) in values.iter().enumerate() {
                    let text = CounterText::new(ordinal as u64);
                    inventory.emit(
                        Universe::Syntax,
                        Some(base + value.span.start..base + value.span.end),
                        &["json", "ordinal", text.as_str()],
                    )?;
                    node(
                        value,
                        base,
                        inventory,
                        bindings,
                        Some(current),
                        Step::Ordinal(ordinal as u64),
                        depth + 1,
                    )?;
                }
            }
            Kind::Object(values) => {
                for member in values {
                    inventory.emit(
                        Universe::Syntax,
                        Some(base + member.key_span.start..base + member.value.span.end),
                        &["json", "member"],
                    )?;
                    inventory.emit(
                        Universe::Syntax,
                        Some(base + member.key_span.start..base + member.key_span.end),
                        &["json", "key"],
                    )?;
                    inventory.emit_bound(
                        Universe::TypedValues,
                        Some(base + member.key_span.start..base + member.key_span.end),
                        &["json", "string-key"],
                        |unit| {
                            bindings
                                .bind(
                                    unit,
                                    Native::Key(&member.key),
                                    Some(current),
                                    Step::Key(&member.key),
                                )
                                .map(|_| ())
                        },
                    )?;
                    node(
                        &member.value,
                        base,
                        inventory,
                        bindings,
                        Some(current),
                        Step::Value(&member.key),
                        depth + 1,
                    )?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    node(document.root(), base, inventory, bindings, parent, step, 0)
}

pub fn validate_policy(policy: &EquivalencePolicy<'_>) -> Result<()> {
    if !regen_core::valid_id(policy.id.id.0)
        || !regen_core::valid_version(policy.id.version.0)
        || !regen_core::valid_digest(policy.id.sha256.0)
    {
        return Err(Error::invalid(
            "equivalence_binding",
            "invalid equivalence policy identity",
        ));
    }
    for (index, loss) in policy.allowed_losses.iter().enumerate() {
        if !regen_core::valid_id(loss.0)
            || policy.allowed_losses[..index]
                .iter()
                .any(|old| old.0 == loss.0)
        {
            return Err(Error::invalid(
                "comparison_losses",
                "invalid or duplicate authorized loss identity",
            ));
        }
    }
    // Loss permissions govern structural exclusions. They never relax this
    // complete typed equality relation or silently permit a missing value.
    Ok(())
}
pub fn number(left: &str, right: &str, policy: &EquivalencePolicy<'_>) -> Result<bool> {
    if policy.number == EquivalencePolicyNumber::ExactSpelling {
        return Ok(left == right);
    }
    let left_decimal = Decimal::from_token(left.trim_start_matches('+'));
    let right_decimal = Decimal::from_token(right.trim_start_matches('+'));
    let zero_token = |s: &str| {
        s.split(['e', 'E'])
            .next()
            .unwrap_or(s)
            .bytes()
            .filter(u8::is_ascii_digit)
            .all(|b| b == b'0')
    };
    if zero_token(left) && zero_token(right) {
        return Ok(policy.negative_zero == EquivalencePolicyNegativeZero::Equal
            || left.starts_with('-') == right.starts_with('-'));
    }
    match policy.number {
        EquivalencePolicyNumber::ExactValue => Ok(left_decimal == right_decimal),
        EquivalencePolicyNumber::ExactSpelling => unreachable!(),
        EquivalencePolicyNumber::IeeeBits => {
            let a = left.parse::<f64>().map_err(|_| {
                unsupported(
                    "ieee_conversion",
                    "number has no finite IEEE binary64 encoding",
                    0,
                )
            })?;
            let b = right.parse::<f64>().map_err(|_| {
                unsupported(
                    "ieee_conversion",
                    "number has no finite IEEE binary64 encoding",
                    0,
                )
            })?;
            if !a.is_finite() || !b.is_finite() {
                return Err(unsupported(
                    "ieee_conversion",
                    "finite decimal overflows IEEE binary64",
                    0,
                ));
            }
            Ok(
                if policy.negative_zero == EquivalencePolicyNegativeZero::Equal
                    && a == 0.0
                    && b == 0.0
                {
                    true
                } else {
                    a.to_bits() == b.to_bits()
                },
            )
        }
    }
}
/// Independently selectable comparison, correlated with the strict JSON parser.
/// Exact-decimal comparison is separate from serialization and never uses f64
/// unless the caller explicitly selects the IEEE-bits policy.
pub fn nodes(
    left: &Node<'_>,
    right: &Node<'_>,
    policy: &EquivalencePolicy<'_>,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    check_cancel(cancel)?;
    match (&left.kind, &right.kind) {
        (Kind::Null, Kind::Null) => Ok(true),
        (Kind::Bool(a), Kind::Bool(b)) => Ok(a == b),
        (Kind::String(a), Kind::String(b)) => Ok(a == b),
        (Kind::Number(a), Kind::Number(b)) => number(a, b, policy),
        (Kind::Array(a), Kind::Array(b)) => {
            if a.len() != b.len() {
                return Ok(false);
            }
            for (a, b) in a.iter().zip(b) {
                if !nodes(a, b, policy, cancel)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Kind::Object(a), Kind::Object(b)) => {
            if a.len() != b.len() {
                return Ok(false);
            }
            for (ordinal, a) in a.iter().enumerate() {
                let b = if policy.object_order == EquivalencePolicyObjectOrder::Significant {
                    b.get(ordinal).filter(|b| b.key == a.key)
                } else {
                    b.iter().find(|b| b.key == a.key)
                };
                let Some(b) = b else { return Ok(false) };
                if !nodes(&a.value, &b.value, policy, cancel)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}
pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    validate_policy(policy)?;
    let mut sublimits = *limits;
    sublimits.memory_bytes /= 2;
    let a = Document::parse_with_cancel(left, &sublimits, cancel)?;
    sublimits.memory_bytes = limits
        .memory_bytes
        .checked_sub(a.storage_bytes())
        .ok_or_else(|| Error::limit("comparison storage"))?;
    let b = Document::parse_with_cancel(right, &sublimits, cancel)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    nodes(a.root(), b.root(), policy, cancel)
}
pub fn serialize(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    let document = Document::parse_with_cancel(bytes, limits, cancel)?;
    let mut out = Vec::new();
    Value::Source(document.root()).write_json(
        &mut out,
        limits
            .output_bytes
            .min(limits.memory_bytes.saturating_sub(document.storage_bytes())),
    )?;
    check_cancel(cancel)?;
    Ok(out)
}
