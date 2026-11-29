// SPDX-License-Identifier: Apache-2.0
//! Pinned TOML 1.1 source tree. Raw finite-float and datetime lexemes remain
//! authoritative for exact precision, even where upstream typed access truncates.
use crate::{json_support, source::*};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::{borrow::Cow, ops::Range};
use toml_edit::{Item, Value};
mod syntax;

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

pub struct Document<'a> {
    source: &'a str,
    tree: toml_edit::Document<&'a str>,
    // Native Values live in the immutable tree's heap-backed tables/arrays;
    // moving Document does not move those nodes. Addresses are identity keys
    // only, never dereferenced. A clone/foreign node cannot claim a source span.
    values: Vec<usize>,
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
        let source = admit(bytes, limits, 384, cancel)?;
        preflight(source, limits, cancel)?;
        let Ok(depth) = u32::try_from(limits.depth) else {
            return Err(Error::limit("TOML lexical nesting"));
        };
        check_grammar(source, depth)?;
        check_cancel(cancel)?;
        let tree = toml_edit::Document::parse(source).map_err(|e| {
            let offset = e.span().map_or(0, |s| s.start);
            Error::invalid("toml_syntax", e.to_string()).at(offset)
        })?;
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64 * 256 + 4096)?;
        let mut values = Vec::new();
        fn value(
            node: &Value,
            depth: u64,
            values: &mut Vec<usize>,
            budget: &mut Budget<'_>,
        ) -> Result<()> {
            if depth > budget.limits.depth {
                return Err(Error::limit("TOML ownership depth"));
            }
            budget.push(values, std::ptr::from_ref(node).addr())?;
            match node {
                Value::Array(array) => {
                    for child in array.iter() {
                        value(child, depth + 1, values, budget)?;
                    }
                }
                Value::InlineTable(table) => {
                    for (_, child) in table.iter() {
                        value(child, depth + 1, values, budget)?;
                    }
                }
                _ => (),
            }
            Ok(())
        }
        fn item(
            node: &Item,
            depth: u64,
            values: &mut Vec<usize>,
            budget: &mut Budget<'_>,
        ) -> Result<()> {
            check_cancel(budget.cancel)?;
            if depth > budget.limits.depth {
                return Err(Error::limit("TOML ownership depth"));
            }
            match node {
                Item::Value(node) => value(node, depth, values, budget)?,
                Item::Table(table) => {
                    for (_, child) in table.iter() {
                        item(child, depth + 1, values, budget)?;
                    }
                }
                Item::ArrayOfTables(tables) => {
                    for table in tables.iter() {
                        for (_, child) in table.iter() {
                            item(child, depth + 2, values, budget)?;
                        }
                    }
                }
                Item::None => (),
            }
            Ok(())
        }
        item(tree.as_item(), 0, &mut values, &mut budget)?;
        values.sort_unstable();
        check_cancel(cancel)?;
        let document = Self {
            source,
            tree,
            values,
        };
        let mut inventory = Inventory::new("toml-admission", bytes, limits, cancel, |_| Ok(()))?;
        document.inventory(0, &mut inventory)?;
        Ok(document)
    }
    pub fn source(&self) -> &'a str {
        self.source
    }
    pub fn root(&self) -> &toml_edit::Table {
        self.tree.as_table()
    }
    pub(crate) fn root_item(&self) -> &Item {
        self.tree.as_item()
    }
    fn owns(&self, value: &Value) -> Result<()> {
        if self
            .values
            .binary_search(&std::ptr::from_ref(value).addr())
            .is_err()
        {
            return Err(Error::invalid(
                "toml_owner",
                "value belongs to a different TOML tree",
            ));
        }
        Ok(())
    }
    pub fn raw(&self, value: &Value) -> Result<&'a str> {
        self.owns(value)?;
        self.raw_owned(value)
    }
    fn raw_owned(&self, value: &Value) -> Result<&'a str> {
        value
            .span()
            .and_then(|s| self.source.get(s))
            .ok_or_else(|| {
                Error::invalid("toml_span", "value is not bound to original TOML source")
            })
    }
    /// Prefer this exact scalar view over upstream float/nanosecond accessors.
    /// Collections remain in the TOML-native tree, not a generic JSON value.
    pub fn scalar<'d>(&'d self, value: &'d Value) -> Result<Option<Scalar<'d>>> {
        self.owns(value)?;
        Ok(Some(match value {
            Value::String(value) => Scalar::String(value.value()),
            Value::Integer(value) => Scalar::Integer(*value.value()),
            Value::Boolean(value) => Scalar::Boolean(*value.value()),
            Value::Float(_) => {
                let raw = self.raw_owned(value)?;
                Scalar::Float(match raw {
                    "inf" | "+inf" => ExactFloat::PositiveInfinity,
                    "-inf" => ExactFloat::NegativeInfinity,
                    "nan" | "+nan" => ExactFloat::Nan { negative: false },
                    "-nan" => ExactFloat::Nan { negative: true },
                    _ => ExactFloat::Finite(raw),
                })
            }
            Value::Datetime(date) => {
                let lexeme = self.raw_owned(value)?;
                Scalar::Datetime(ExactDatetime {
                    components: date.value(),
                    fraction: fraction(lexeme),
                    lexeme,
                })
            }
            Value::Array(_) | Value::InlineTable(_) => return Ok(None),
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
        use crate::semantic::{Native, Step};
        syntax::inventory(self.source, base, inventory)?;
        #[derive(Clone, Copy)]
        struct Position<'a> {
            parent: Option<usize>,
            step: Step<'a>,
            depth: u64,
        }
        fn item<'d, F: FnMut(&UnitRef<'_>) -> Result<()>, B: crate::semantic::Binder<'d>>(
            doc: &'d Document<'d>,
            value: &'d Item,
            base: usize,
            inventory: &mut Inventory<'_, F>,
            bindings: &mut B,
            position: Position<'d>,
            root_span: Option<Range<usize>>,
        ) -> Result<()> {
            let Position {
                parent,
                step,
                depth,
            } = position;
            if depth > inventory.budget.limits.depth {
                return Err(Error::limit("TOML inventory depth"));
            }
            let range = root_span
                .or_else(|| value.span())
                .map(|s| base + s.start..base + s.end);
            match value {
                Item::None => Err(Error::invalid(
                    "toml_none",
                    "parsed TOML contains no-value node",
                )),
                Item::Value(value) => scalar(doc, value, base, inventory, bindings, position),
                Item::Table(table) => {
                    inventory.emit(
                        Universe::Syntax,
                        range.clone(),
                        &[
                            "toml",
                            if table.is_implicit() {
                                "implicit-table"
                            } else {
                                "table"
                            },
                        ],
                    )?;
                    let mut current = 0;
                    inventory.emit_bound(
                        Universe::TypedValues,
                        range,
                        &["toml", "table"],
                        |unit| {
                            current =
                                bindings.bind(unit, Native::TomlItem(doc, value), parent, step)?;
                            Ok(())
                        },
                    )?;
                    for (name, child) in table.iter() {
                        let key = table
                            .key(name)
                            .and_then(|key| key.span())
                            .map(|s| base + s.start..base + s.end);
                        inventory.emit(Universe::Syntax, key.clone(), &["toml", "key"])?;
                        inventory.emit_bound(
                            Universe::TypedValues,
                            key,
                            &["toml", "string-key"],
                            |unit| {
                                bindings
                                    .bind(unit, Native::Key(name), Some(current), Step::Key(name))
                                    .map(|_| ())
                            },
                        )?;
                        item(
                            doc,
                            child,
                            base,
                            inventory,
                            bindings,
                            Position {
                                parent: Some(current),
                                step: Step::Value(name),
                                depth: depth + 1,
                            },
                            None,
                        )?;
                    }
                    Ok(())
                }
                Item::ArrayOfTables(tables) => {
                    inventory.emit(
                        Universe::Syntax,
                        range.clone(),
                        &["toml", "array-of-tables"],
                    )?;
                    let mut current = 0;
                    inventory.emit_bound(
                        Universe::TypedValues,
                        range,
                        &["toml", "array"],
                        |unit| {
                            current =
                                bindings.bind(unit, Native::TomlItem(doc, value), parent, step)?;
                            Ok(())
                        },
                    )?;
                    for (ordinal, table) in tables.iter().enumerate() {
                        let text = CounterText::new(ordinal as u64);
                        let span = table.span().map(|s| base + s.start..base + s.end);
                        inventory.emit(
                            Universe::Syntax,
                            span.clone(),
                            &["toml", "table-ordinal", text.as_str()],
                        )?;
                        let mut table_position = 0;
                        inventory.emit_bound(
                            Universe::TypedValues,
                            span,
                            &["toml", "table"],
                            |unit| {
                                table_position = bindings.bind(
                                    unit,
                                    Native::TomlTable,
                                    Some(current),
                                    Step::Ordinal(ordinal as u64),
                                )?;
                                Ok(())
                            },
                        )?;
                        for (name, child) in table.iter() {
                            let key = table
                                .key(name)
                                .and_then(|key| key.span())
                                .map(|s| base + s.start..base + s.end);
                            inventory.emit(Universe::Syntax, key.clone(), &["toml", "key"])?;
                            inventory.emit_bound(
                                Universe::TypedValues,
                                key,
                                &["toml", "string-key"],
                                |unit| {
                                    bindings
                                        .bind(
                                            unit,
                                            Native::Key(name),
                                            Some(table_position),
                                            Step::Key(name),
                                        )
                                        .map(|_| ())
                                },
                            )?;
                            item(
                                doc,
                                child,
                                base,
                                inventory,
                                bindings,
                                Position {
                                    parent: Some(table_position),
                                    step: Step::Value(name),
                                    depth: depth + 2,
                                },
                                None,
                            )?;
                        }
                    }
                    Ok(())
                }
            }
        }
        fn scalar<'d, F: FnMut(&UnitRef<'_>) -> Result<()>, B: crate::semantic::Binder<'d>>(
            doc: &'d Document<'d>,
            value: &'d Value,
            base: usize,
            inventory: &mut Inventory<'_, F>,
            bindings: &mut B,
            position: Position<'d>,
        ) -> Result<()> {
            let Position {
                parent,
                step,
                depth,
            } = position;
            if depth > inventory.budget.limits.depth {
                return Err(Error::limit("TOML value depth"));
            }
            let range = value.span().map(|s| base + s.start..base + s.end);
            let role = match value {
                Value::String(_) => "string",
                Value::Integer(_) => "integer",
                Value::Float(float) => {
                    if float.value().is_nan() {
                        "nan"
                    } else if float.value().is_infinite() {
                        "infinity"
                    } else {
                        "finite-float"
                    }
                }
                Value::Boolean(_) => "boolean",
                Value::Datetime(date) => match (
                    date.value().date.is_some(),
                    date.value().time.is_some(),
                    date.value().offset.is_some(),
                ) {
                    (true, true, true) => "offset-datetime",
                    (true, true, false) => "local-datetime",
                    (true, false, false) => "local-date",
                    _ => "local-time",
                },
                Value::Array(_) => "array",
                Value::InlineTable(_) => "inline-table",
            };
            inventory.emit(Universe::Syntax, range.clone(), &["toml", role])?;
            let mut current = 0;
            inventory.emit_bound(Universe::TypedValues, range, &["toml", role], |unit| {
                current = bindings.bind(unit, Native::TomlValue(doc, value), parent, step)?;
                Ok(())
            })?;
            match value {
                Value::Array(values) => {
                    for (ordinal, child) in values.iter().enumerate() {
                        let text = CounterText::new(ordinal as u64);
                        inventory.emit(
                            Universe::Syntax,
                            child.span().map(|s| base + s.start..base + s.end),
                            &["toml", "ordinal", text.as_str()],
                        )?;
                        scalar(
                            doc,
                            child,
                            base,
                            inventory,
                            bindings,
                            Position {
                                parent: Some(current),
                                step: Step::Ordinal(ordinal as u64),
                                depth: depth + 1,
                            },
                        )?;
                    }
                }
                Value::InlineTable(table) => {
                    for (name, child) in table.iter() {
                        let key = table
                            .key(name)
                            .and_then(|key| key.span())
                            .map(|s| base + s.start..base + s.end);
                        inventory.emit(Universe::Syntax, key.clone(), &["toml", "key"])?;
                        inventory.emit_bound(
                            Universe::TypedValues,
                            key,
                            &["toml", "string-key"],
                            |unit| {
                                bindings
                                    .bind(unit, Native::Key(name), Some(current), Step::Key(name))
                                    .map(|_| ())
                            },
                        )?;
                        scalar(
                            doc,
                            child,
                            base,
                            inventory,
                            bindings,
                            Position {
                                parent: Some(current),
                                step: Step::Value(name),
                                depth: depth + 1,
                            },
                        )?;
                    }
                }
                _ => (),
            }
            Ok(())
        }
        item(
            self,
            self.tree.as_item(),
            base,
            inventory,
            bindings,
            Position {
                parent,
                step: root_step,
                depth: 0,
            },
            Some(0..self.source.len()),
        )
    }
    /// Meaningful normalized table serialization. Parsed source numeric and
    /// datetime lexemes are emitted without f64/nanosecond round-off. Nested
    /// table/AOT presentation normalizes to inline tables/arrays, not JSON.
    pub fn serialize(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        for (key, item) in self.root().iter() {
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
            self.tree.as_item(),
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
            self.tree.as_item(),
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
        item: &Item,
        target: crate::Profile,
        out: &mut Vec<u8>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        depth: u64,
    ) -> Result<()> {
        check_cancel(cancel)?;
        if depth > limits.depth {
            return Err(Error::limit("TOML serialization depth"));
        }
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        match item {
            Item::None => Err(unsupported(
                "toml_none",
                "no TOML representation for absence or null",
                0,
            )),
            Item::Value(value) => self.write_value(value, target, out, limits, cancel, depth),
            Item::Table(table) => {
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
            Item::ArrayOfTables(tables) => {
                append(out, b"[", maximum)?;
                for (ordinal, table) in tables.iter().enumerate() {
                    if ordinal > 0 {
                        append(out, separator(target), maximum)?;
                    }
                    append(out, b"{", maximum)?;
                    for (ordinal, (key, value)) in table.iter().enumerate() {
                        if ordinal > 0 {
                            append(out, separator(target), maximum)?;
                        }
                        write_key(out, key, target, maximum)?;
                        self.write_item(value, target, out, limits, cancel, depth + 2)?;
                    }
                    append(out, b"}", maximum)?;
                }
                append(out, b"]", maximum)
            }
        }
    }
    fn write_value(
        &self,
        value: &Value,
        target: crate::Profile,
        out: &mut Vec<u8>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        depth: u64,
    ) -> Result<()> {
        check_cancel(cancel)?;
        if depth > limits.depth {
            return Err(Error::limit("TOML serialization depth"));
        }
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        match value {
            Value::String(value) => string(out, value.value(), target, maximum),
            Value::Boolean(value) => append(
                out,
                if *value.value() { b"true" } else { b"false" },
                maximum,
            ),
            Value::Integer(integer) if target != crate::Profile::Toml => {
                append(out, integer.value().to_string().as_bytes(), maximum)
            }
            Value::Float(float) if target == crate::Profile::Json && !float.value().is_finite() => {
                Err(unsupported(
                    "toml_json_nonfinite",
                    "TOML nonfinite float has no JSON encoding",
                    value.span().map_or(0, |s| s.start),
                ))
            }
            Value::Datetime(_) if target == crate::Profile::Yaml => Err(unsupported(
                "toml_yaml_datetime",
                "YAML core has no typed date or time; select TOML",
                value.span().map_or(0, |s| s.start),
            )),
            Value::Float(float) if target == crate::Profile::Yaml && !float.value().is_finite() => {
                let raw = self.raw(value)?;
                let spelling: &[u8] = match raw {
                    "nan" | "+nan" => b".nan",
                    "inf" | "+inf" => b".inf",
                    "-inf" => b"-.inf",
                    _ => {
                        return Err(unsupported(
                            "toml_yaml_nonfinite",
                            "use an unsigned NaN or an explicit signed infinity",
                            value.span().map_or(0, |s| s.start),
                        ));
                    }
                };
                append(out, spelling, maximum)
            }
            Value::Datetime(_) if target == crate::Profile::Json => Err(unsupported(
                "toml_json_datetime",
                "TOML typed datetime has no native JSON encoding",
                value.span().map_or(0, |s| s.start),
            )),
            Value::Integer(_) | Value::Float(_) | Value::Datetime(_) => {
                let raw = self.raw(value)?;
                if target == crate::Profile::Toml {
                    append(out, raw.as_bytes(), maximum)
                } else {
                    append(out, decimal(raw).as_bytes(), maximum)
                }
            }
            Value::Array(values) => {
                append(out, b"[", maximum)?;
                for (ordinal, value) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(out, separator(target), maximum)?;
                    }
                    self.write_value(value, target, out, limits, cancel, depth + 1)?;
                }
                append(out, b"]", maximum)
            }
            Value::InlineTable(table) => {
                append(out, b"{", maximum)?;
                for (ordinal, (key, value)) in table.iter().enumerate() {
                    if ordinal > 0 {
                        append(out, separator(target), maximum)?;
                    }
                    write_key(out, key, target, maximum)?;
                    self.write_value(value, target, out, limits, cancel, depth + 1)?;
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
/// Check grammar before the editing parser consumes recovered dotted-key spans.
/// Bound actual parser descent too: recovery need not follow the lexical scan.
fn check_grammar(source: &str, depth: u32) -> Result<()> {
    let tokens = toml_parser::Source::new(source).lex().into_vec();
    let mut first = None;
    let mut exceeded = None;
    toml_parser::parser::parse_document(
        &tokens,
        &mut toml_parser::parser::RecursionGuard::new(&mut (), depth),
        &mut |error: toml_parser::ParseError| {
            // The pinned parser exposes the guard refusal as a ParseError, not an enum.
            if error.description() == "cannot recurse further; max recursion depth met" {
                exceeded.get_or_insert(error.unexpected().map_or(0, |s| s.start()));
            } else {
                first.get_or_insert(error);
            }
        },
    );
    if let Some(offset) = exceeded {
        return Err(Error::limit("TOML lexical nesting").at(offset));
    }
    if let Some(error) = first {
        let offset = error
            .unexpected()
            .or(error.context())
            .map_or(0, |s| s.start());
        return Err(Error::invalid("toml_syntax", error.description()).at(offset));
    }
    Ok(())
}

/// Bound parser nesting and inline-pair layout before dependency allocation.
/// A pair's key, equals sign and value start share one physical line; collection
/// and string values may continue on later lines. Strings/comments shield their
/// punctuation. Defer layout errors until the depth scan finishes so lexical
/// resource admission still precedes grammar rejection.
fn preflight(source: &str, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    #[derive(Clone, Copy)]
    enum Frame {
        Array,
        InlineBeforeKey,
        InlineKey,
        InlineBeforeValue,
        InlineValue,
    }
    let bytes = source.as_bytes();
    let mut at = 0;
    let mut depth = 0usize;
    // admit() validated the selected depth against the fixed ceiling of 64.
    let mut frames = [Frame::Array; 64];
    let mut layout_error = None;
    while at < bytes.len() {
        check_cancel(cancel)?;
        if let Some(frame) = depth.checked_sub(1).map(|index| &mut frames[index]) {
            match bytes[at] {
                b'\r' | b'\n' if matches!(frame, Frame::InlineKey | Frame::InlineBeforeValue) => {
                    layout_error.get_or_insert(at);
                }
                b',' if !matches!(frame, Frame::Array) => *frame = Frame::InlineBeforeKey,
                b'=' if matches!(frame, Frame::InlineKey) => *frame = Frame::InlineBeforeValue,
                b' ' | b'\t' | b'\r' | b'\n' | b'#' | b']' | b'}' => (),
                _ => match frame {
                    Frame::InlineBeforeKey => *frame = Frame::InlineKey,
                    Frame::InlineBeforeValue => *frame = Frame::InlineValue,
                    _ => (),
                },
            }
        }
        match bytes[at] {
            b'#' => {
                while at < bytes.len()
                    && bytes[at] != b'\n'
                    && !(bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n'))
                {
                    at += 1;
                }
            }
            quote @ (b'\'' | b'"') => {
                let key = depth > 0 && matches!(frames[depth - 1], Frame::InlineKey);
                let triple = bytes
                    .get(at..at + 3)
                    .is_some_and(|s| s == [quote, quote, quote]);
                at += if triple { 3 } else { 1 };
                while at < bytes.len() {
                    if at % 4096 == 0 {
                        check_cancel(cancel)?;
                    }
                    if key && matches!(bytes[at], b'\r' | b'\n') {
                        layout_error.get_or_insert(at);
                    }
                    if quote == b'"' && bytes[at] == b'\\' {
                        if key && matches!(bytes.get(at + 1), Some(b'\r' | b'\n')) {
                            layout_error.get_or_insert(at + 1);
                        }
                        at = (at + 2).min(bytes.len());
                        continue;
                    }
                    if bytes[at] == quote {
                        if !triple {
                            at += 1;
                            break;
                        }
                        if bytes
                            .get(at..at + 3)
                            .is_some_and(|s| s == [quote, quote, quote])
                        {
                            at += 3;
                            while bytes.get(at) == Some(&quote) {
                                at += 1;
                            }
                            break;
                        }
                    }
                    at += 1;
                }
            }
            b'[' | b'{' => {
                depth += 1;
                if depth as u64 > limits.depth {
                    return Err(Error::limit("TOML lexical nesting").at(at));
                }
                frames[depth - 1] = if bytes[at] == b'{' {
                    Frame::InlineBeforeKey
                } else {
                    Frame::Array
                };
                at += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            _ => at += 1,
        }
    }
    if let Some(offset) = layout_error {
        return Err(Error::invalid(
            "toml_inline_pair_layout",
            "inline table key, equals sign and value must start on the same physical line",
        )
        .at(offset));
    }
    Ok(())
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
    limits.memory_bytes /= 4;
    let a = Document::parse_with_cancel(left, &limits, cancel)?;
    let b = Document::parse_with_cancel(right, &limits, cancel)?;
    // Separately maintained typed parser path. Shared TOML upstream ancestry is
    // disclosed; exact precision checks below are not delegated to f64 equality.
    let a_typed: ::toml::Table = ::toml::from_str(a.source)
        .map_err(|e| Error::invalid("toml_comparator_parse", e.to_string()))?;
    let b_typed: ::toml::Table = ::toml::from_str(b.source)
        .map_err(|e| Error::invalid("toml_comparator_parse", e.to_string()))?;
    if a_typed.len() != b_typed.len() {
        return Ok(false);
    }
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    fn item(
        a: &Document<'_>,
        av: &Item,
        b: &Document<'_>,
        bv: &Item,
        p: &EquivalencePolicy<'_>,
        c: &dyn Cancellation,
    ) -> Result<bool> {
        check_cancel(c)?;
        match (av, bv) {
            (Item::Value(av), Item::Value(bv)) => value(a, av, b, bv, p, c),
            (Item::Table(av), Item::Table(bv)) => {
                if av.len() != bv.len() {
                    return Ok(false);
                }
                for (ordinal, (key, av)) in av.iter().enumerate() {
                    let bv = if p.object_order == EquivalencePolicyObjectOrder::Significant {
                        bv.iter()
                            .nth(ordinal)
                            .filter(|(name, _)| *name == key)
                            .map(|(_, v)| v)
                    } else {
                        bv.get(key)
                    };
                    let Some(bv) = bv else {
                        return Ok(false);
                    };
                    if !item(a, av, b, bv, p, c)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Item::ArrayOfTables(av), Item::ArrayOfTables(bv)) => {
                if av.len() != bv.len() {
                    return Ok(false);
                }
                for (av, bv) in av.iter().zip(bv.iter()) {
                    if av.len() != bv.len() {
                        return Ok(false);
                    }
                    for (ordinal, (key, av)) in av.iter().enumerate() {
                        let bv = if p.object_order == EquivalencePolicyObjectOrder::Significant {
                            bv.iter()
                                .nth(ordinal)
                                .filter(|(name, _)| *name == key)
                                .map(|(_, v)| v)
                        } else {
                            bv.get(key)
                        };
                        let Some(bv) = bv else {
                            return Ok(false);
                        };
                        if !item(a, av, b, bv, p, c)? {
                            return Ok(false);
                        }
                    }
                }
                Ok(true)
            }
            // Inline tables and ordinary tables are the same TOML value type.
            (Item::Table(table), Item::Value(Value::InlineTable(inline))) => {
                table_inline(a, table, b, inline, p, c)
            }
            (Item::Value(Value::InlineTable(inline)), Item::Table(table)) => {
                table_inline(b, table, a, inline, p, c)
            }
            (Item::ArrayOfTables(tables), Item::Value(Value::Array(array))) => {
                tables_array(a, tables, b, array, p, c)
            }
            (Item::Value(Value::Array(array)), Item::ArrayOfTables(tables)) => {
                tables_array(b, tables, a, array, p, c)
            }
            _ => Ok(false),
        }
    }
    fn table_inline(
        a: &Document<'_>,
        table: &toml_edit::Table,
        b: &Document<'_>,
        inline: &toml_edit::InlineTable,
        p: &EquivalencePolicy<'_>,
        c: &dyn Cancellation,
    ) -> Result<bool> {
        if table.len() != inline.len() {
            return Ok(false);
        }
        for (ordinal, (key, av)) in table.iter().enumerate() {
            let bv = if p.object_order == EquivalencePolicyObjectOrder::Significant {
                inline
                    .iter()
                    .nth(ordinal)
                    .filter(|(name, _)| *name == key)
                    .map(|(_, v)| v)
            } else {
                inline.get(key)
            };
            let Some(bv) = bv else {
                return Ok(false);
            };
            // Borrowing an inline Value as an Item would clone its subtree.
            if let Item::Value(av) = av {
                if !value(a, av, b, bv, p, c)? {
                    return Ok(false);
                }
            } else if let (Item::Table(table), Value::InlineTable(inline)) = (av, bv) {
                if !table_inline(a, table, b, inline, p, c)? {
                    return Ok(false);
                }
            } else if let (Item::ArrayOfTables(tables), Value::Array(array)) = (av, bv) {
                if !tables_array(a, tables, b, array, p, c)? {
                    return Ok(false);
                }
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn tables_array(
        a: &Document<'_>,
        tables: &toml_edit::ArrayOfTables,
        b: &Document<'_>,
        array: &toml_edit::Array,
        p: &EquivalencePolicy<'_>,
        c: &dyn Cancellation,
    ) -> Result<bool> {
        if tables.len() != array.len() {
            return Ok(false);
        }
        for (table, value) in tables.iter().zip(array.iter()) {
            let Value::InlineTable(inline) = value else {
                return Ok(false);
            };
            if !table_inline(a, table, b, inline, p, c)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn value(
        a: &Document<'_>,
        av: &Value,
        b: &Document<'_>,
        bv: &Value,
        p: &EquivalencePolicy<'_>,
        c: &dyn Cancellation,
    ) -> Result<bool> {
        check_cancel(c)?;
        match (av, bv) {
            (Value::String(a), Value::String(b)) => Ok(a.value() == b.value()),
            (Value::Boolean(a), Value::Boolean(b)) => Ok(a.value() == b.value()),
            (Value::Integer(ai), Value::Integer(bi)) => {
                if p.number == EquivalencePolicyNumber::ExactSpelling {
                    Ok(a.raw(av)? == b.raw(bv)?)
                } else {
                    // TOML integer -0/+0 are the same integer value as 0.
                    // The separate IEEE signed-zero policy applies to floats.
                    Ok(ai.value() == bi.value())
                }
            }
            (Value::Float(af), Value::Float(bf)) => {
                let ar = a.raw(av)?;
                let br = b.raw(bv)?;
                if af.value().is_nan() || bf.value().is_nan() {
                    let equivalent = match p.nan {
                        EquivalencePolicyNan::KindEqual => {
                            af.value().is_nan() && bf.value().is_nan()
                        }
                        EquivalencePolicyNan::BitsEqual => {
                            af.value().to_bits() == bf.value().to_bits()
                        }
                        EquivalencePolicyNan::Unsupported => {
                            return Err(unsupported(
                                "toml_nan_policy",
                                "selected comparator policy rejects NaN",
                                av.span().map_or(0, |s| s.start),
                            ));
                        }
                    };
                    return Ok(equivalent
                        && (p.number != EquivalencePolicyNumber::ExactSpelling || ar == br));
                }
                if p.number == EquivalencePolicyNumber::ExactSpelling {
                    return Ok(ar == br);
                }
                if af.value().is_infinite() || bf.value().is_infinite() {
                    return Ok(af.value() == bf.value());
                }
                json_support::number(&decimal(ar), &decimal(br), p)
            }
            (Value::Datetime(ad), Value::Datetime(bd)) => {
                datetime_equal(ad.value(), a.raw(av)?, bd.value(), b.raw(bv)?, p.datetime)
            }
            (Value::Array(a_values), Value::Array(b_values)) => {
                if a_values.len() != b_values.len() {
                    return Ok(false);
                }
                for (av, bv) in a_values.iter().zip(b_values.iter()) {
                    if !value(a, av, b, bv, p, c)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Value::InlineTable(at), Value::InlineTable(bt)) => {
                if at.len() != bt.len() {
                    return Ok(false);
                }
                for (ordinal, (key, av)) in at.iter().enumerate() {
                    let bv = if p.object_order == EquivalencePolicyObjectOrder::Significant {
                        bt.iter()
                            .nth(ordinal)
                            .filter(|(name, _)| *name == key)
                            .map(|(_, v)| v)
                    } else {
                        bt.get(key)
                    };
                    let Some(bv) = bv else {
                        return Ok(false);
                    };
                    if !value(a, av, b, bv, p, c)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    item(&a, a.tree.as_item(), &b, b.tree.as_item(), policy, cancel)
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
) -> Result<bool> {
    if a.date.is_some() != b.date.is_some()
        || a.time.is_some() != b.time.is_some()
        || a.offset.is_some() != b.offset.is_some()
    {
        return Ok(false);
    }
    if fraction(ar).trim_end_matches('0') != fraction(br).trim_end_matches('0') {
        return Ok(false);
    }
    let clock = |t: &toml_edit::Datetime| t.time.map(|t| (t.hour, t.minute, t.second));
    if policy == EquivalencePolicyDatetime::TypedComponents || a.offset.is_none() {
        return Ok(a.date == b.date && clock(a) == clock(b) && offset(a) == offset(b));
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
    Ok(instant(a) == instant(b))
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
    fn write(
        node: &Node<'_>,
        output: &mut Vec<u8>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        depth: u64,
    ) -> Result<()> {
        check_cancel(cancel)?;
        if depth > limits.depth {
            return Err(Error::limit("JSON to TOML depth"));
        }
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        match &node.kind {
            Kind::Null => Err(unsupported(
                "json_toml_null",
                "JSON null has no native TOML value",
                node.span.start,
            )),
            Kind::Bool(value) => append(output, if *value { b"true" } else { b"false" }, maximum),
            Kind::String(value) => quoted(output, value, maximum),
            Kind::Number(raw) => {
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
                    write(value, output, limits, cancel, depth + 1)?;
                }
                append(output, b"]", maximum)
            }
            Kind::Object(values) => {
                append(output, b"{", maximum)?;
                for (ordinal, member) in values.iter().enumerate() {
                    if ordinal > 0 {
                        append(output, b", ", maximum)?;
                    }
                    quoted(output, &member.key, maximum)?;
                    append(output, b" = ", maximum)?;
                    write(&member.value, output, limits, cancel, depth + 1)?;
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
    let mut output = Vec::new();
    for member in members {
        quoted(&mut output, &member.key, limits.output_bytes)?;
        append(&mut output, b" = ", limits.output_bytes)?;
        write(&member.value, &mut output, limits, cancel, 1)?;
        append(&mut output, b"\n", limits.output_bytes)?;
    }
    // Verify exact target grammar, including 1.1 inline table/string rules.
    Document::parse_with_cancel(&output, limits, cancel)?;
    Ok(output)
}

// JSON quoting differs at DEL, which TOML requires to be escaped.
fn quoted(output: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    append(output, b"\"", maximum)?;
    for c in text.chars() {
        match c {
            '"' => append(output, b"\\\"", maximum)?,
            '\\' => append(output, b"\\\\", maximum)?,
            '\u{8}' => append(output, b"\\b", maximum)?,
            '\t' => append(output, b"\\t", maximum)?,
            '\n' => append(output, b"\\n", maximum)?,
            '\u{c}' => append(output, b"\\f", maximum)?,
            '\r' => append(output, b"\\r", maximum)?,
            c if c <= '\u{1f}' || c == '\u{7f}' => {
                let hex = b"0123456789abcdef";
                let c = c as usize;
                append(
                    output,
                    &[b'\\', b'u', b'0', b'0', hex[c >> 4], hex[c & 15]],
                    maximum,
                )?;
            }
            c => {
                let mut utf8 = [0; 4];
                append(output, c.encode_utf8(&mut utf8).as_bytes(), maximum)?;
            }
        }
    }
    append(output, b"\"", maximum)
}

#[cfg(test)]
mod grammar_tests {
    #[test]
    fn grammar_depth_counts_open_collections_not_delimiters_in_strings() {
        assert!(super::check_grammar("x=[{a='[[['}]", 2).is_ok());
        assert!(matches!(
            super::check_grammar("x=[{a=[]}]", 2),
            Err(error) if error.code == "limit_exceeded" && error.offset == Some(6)
        ));
    }

    #[test]
    fn grammar_depth_at_capacity() {
        for depth in [63, 64, 65] {
            let source = format!("x={}{}", "[".repeat(depth), "]".repeat(depth));
            let result = super::check_grammar(&source, 64);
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
