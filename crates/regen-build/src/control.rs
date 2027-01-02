// SPDX-License-Identifier: Apache-2.0
//! Fixed wire/control metadata only; payload bytes never enter this module.
use regen_core::{CommonContract, Error, Result, contracts::Limits};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{collections::BTreeSet, fmt};
mod array;
mod condition;
mod object;
pub(crate) use array::{ArrayRows, RowCount};
mod provenance;
pub(crate) use provenance::ProvenanceRows;
#[cfg(test)]
mod version_tests;

pub(crate) fn protocol(message: impl Into<String>) -> Error {
    Error::new(
        regen_core::contracts::Disposition::ProtocolError,
        "protocol_error",
        message,
    )
}
fn count_depth(message: impl Into<String>) -> Error {
    let mut error = protocol(message);
    error.count_depth_limit = Some(regen_core::CountDepthLimit::Metadata);
    error
}
/// Exact local-process invocation object encoding, shared with retained host
/// evidence. Admission precedes Value allocation; key order is independent of
/// serde_json's preserve_order feature. This handles control metadata, not data.
#[cfg(feature = "executable")]
pub(crate) fn invocation_value(
    invocation: &regen_core::contracts::Invocation<'_>,
) -> Result<Value> {
    let limits = invocation.limits;
    let bytes = crate::bounded_json(invocation, limits.control_bytes)?;
    let mut value = parse(&bytes, limits)?;
    value.sort_all_objects();
    Ok(value)
}
/// Admission only, not another JSON parser or data IR. Count lexical storage
/// drivers without allocating; serde below remains the grammar/UTF-8 authority.
/// Quotes and escaped quotes hide punctuation from these counts.
fn decoding_storage(bytes: &[u8]) -> Result<u64> {
    let mut tokens = 0u64;
    let mut objects = 0u64;
    let mut arrays = 0u64;
    let mut entries = 0u64;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                tokens = tokens.saturating_add(1);
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i = i.saturating_add(1);
                }
                let end = i.min(bytes.len());
                i = i.saturating_add(1).min(bytes.len());
                let mut next = i;
                while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                    next += 1;
                }
                if bytes.get(next) == Some(&b':')
                    && [
                        b"$serde_json::private::Number".as_slice(),
                        b"$serde_json::private::RawValue".as_slice(),
                    ]
                    .iter()
                    .any(|key| encoded_key_eq(&bytes[start..end], key))
                {
                    // Value's private first-key conventions would coerce a real
                    // object to a number or reparse a string as hidden JSON,
                    // bypassing the outer shape/count/depth/NUL admission.
                    // Synthetic number maps from serde's deserializer have no
                    // literal wire key and remain admitted by Scan unchanged.
                    return Err(protocol("reserved serde control key"));
                }
            }
            b'{' => {
                tokens = tokens.saturating_add(1);
                objects = objects.saturating_add(1);
                i += 1;
            }
            b'[' => {
                tokens = tokens.saturating_add(1);
                arrays = arrays.saturating_add(1);
                i += 1;
            }
            b':' => {
                entries = entries.saturating_add(1);
                i += 1;
            }
            b'}' | b']' | b',' | b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            _ => {
                tokens = tokens.saturating_add(1);
                i += 1;
                while i < bytes.len()
                    && !matches!(
                        bytes[i],
                        b'"' | b'{'
                            | b'['
                            | b'}'
                            | b']'
                            | b','
                            | b':'
                            | b' '
                            | b'\t'
                            | b'\r'
                            | b'\n'
                    )
                {
                    i += 1;
                }
            }
        }
    }
    // Capacity envelope for the pinned serde/std container implementations,
    // not allocator bookkeeping, stack usage or an RSS/isolation guarantee:
    // * 8B covers borrowed input plus decoded strings/keys, escape scratch,
    //   exact-number buffers/copies and their old+new growth allocations.
    // * 4V per token/array covers Vec's minimum four slots and doubling peak.
    //   One extra object envelope covers root Value/Scan scratch, including a
    //   synthetic one-key number map even with the smaller BTree-backed Value.
    // * BTree nodes have 11 pairs, 12 child pointers and >=5 pairs below
    //   the root. 16(K+V)+32P per object and 4(K+V)+16P per entry cover
    //   their roots/splits AND Scan's String-key BTreeSet. The same envelope
    //   covers preserve_order IndexMap's hash+key+value entry Vec and its
    //   index/control table, including old+new growth (7/8 load, power-of-two
    //   buckets). Keys are deliberately counted as tokens too.
    // Keep this source-derived envelope in sync with dependency/toolchain
    // changes; size_of adapts to both serde_json map configurations.
    let v = size_of::<Value>() as u64;
    let k = size_of::<String>() as u64;
    let p = size_of::<usize>() as u64;
    Ok((bytes.len() as u64)
        .saturating_mul(8)
        .saturating_add(tokens.saturating_add(arrays).saturating_mul(4 * v))
        .saturating_add(
            objects
                .saturating_add(1)
                .saturating_mul(16 * (k + v) + 32 * p),
        )
        .saturating_add(entries.saturating_mul(4 * (k + v) + 16 * p)))
}

/// Compare an ASCII reserved key without allocating even for escaped spelling.
/// Other escape/Unicode validation belongs to serde, not this admission pass.
fn encoded_key_eq(raw: &[u8], key: &[u8]) -> bool {
    let mut i = 0;
    for &expected in key {
        let Some(&byte) = raw.get(i) else {
            return false;
        };
        i += 1;
        let decoded = if byte == b'\\' {
            if raw.get(i) != Some(&b'u') {
                return false;
            }
            i += 1;
            let mut code = 0u32;
            for _ in 0..4 {
                let Some(digit) = raw.get(i).and_then(|b| (*b as char).to_digit(16)) else {
                    return false;
                };
                code = code * 16 + digit;
                i += 1;
            }
            code
        } else {
            u32::from(byte)
        };
        if decoded != u32::from(expected) {
            return false;
        }
    }
    i == raw.len()
}

pub(crate) fn parse(bytes: &[u8], limits: &Limits) -> Result<Value> {
    parse_with_storage(bytes, limits).map(|(value, _)| value)
}
pub(crate) fn parse_with_storage(bytes: &[u8], limits: &Limits) -> Result<(Value, u64)> {
    parse_accounted(bytes, limits).map(|(value, storage, _)| (value, storage))
}
/// Lexical/storage admission only: no Value, numeric normalization or new grammar.
/// Returns the existing storage envelope and scanned unit count for the owner.
pub(crate) fn preflight_json(bytes: &[u8], limits: &Limits) -> Result<(u64, u64)> {
    if bytes.len() as u64 > limits.control_bytes {
        return Err(Error::limit(format!(
            "control decoding bytes {} exceed {}",
            bytes.len(),
            limits.control_bytes
        )));
    }
    let storage = decoding_storage(bytes)?;
    if storage > limits.memory_bytes / 2 {
        return Err(Error::limit(format!(
            "control decoding storage {storage} exceeds {}",
            limits.memory_bytes / 2
        )));
    }
    Ok((storage, count_values(bytes, limits)?))
}

fn count_values(bytes: &[u8], limits: &Limits) -> Result<u64> {
    struct Scan<'a> {
        count: &'a mut u64,
        exceeded: &'a mut bool,
        depth: u64,
        limits: &'a Limits,
    }
    impl<'de> DeserializeSeed<'de> for Scan<'_> {
        type Value = ();
        fn deserialize<D: serde::Deserializer<'de>>(
            self,
            d: D,
        ) -> std::result::Result<(), D::Error> {
            *self.count += 1;
            if *self.count > self.limits.units || self.depth > self.limits.depth {
                *self.exceeded = true;
                return Err(serde::de::Error::custom("metadata count/depth"));
            }
            d.deserialize_any(self)
        }
    }
    impl<'de> Visitor<'de> for Scan<'_> {
        type Value = ();
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("bounded duplicate-free JSON")
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_str<E: serde::de::Error>(self, s: &str) -> std::result::Result<(), E> {
            if s.contains('\0') {
                Err(E::custom("NUL in control string"))
            } else {
                Ok(())
            }
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            while a
                .next_element_seed(Scan {
                    count: self.count,
                    exceeded: self.exceeded,
                    depth: self.depth + 1,
                    limits: self.limits,
                })?
                .is_some()
            {}
            Ok(())
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            let mut keys = BTreeSet::new();
            while let Some(key) = a.next_key::<String>()? {
                if key.contains('\0') || !keys.insert(key) {
                    return Err(serde::de::Error::custom("duplicate/NUL control key"));
                }
                a.next_value_seed(Scan {
                    count: self.count,
                    exceeded: self.exceeded,
                    depth: self.depth + 1,
                    limits: self.limits,
                })?;
            }
            Ok(())
        }
    }
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let mut count = 0;
    let mut exceeded = false;
    Scan {
        count: &mut count,
        exceeded: &mut exceeded,
        depth: 0,
        limits,
    }
    .deserialize(&mut d)
    .map_err(|e| scan_error(&e, exceeded))?;
    d.end().map_err(|e| protocol(e.to_string()))?;
    Ok(count)
}

fn scan_error(error: &serde_json::Error, exceeded: bool) -> Error {
    if exceeded {
        count_depth(error.to_string())
    } else {
        protocol(error.to_string())
    }
}
fn parse_accounted(bytes: &[u8], limits: &Limits) -> Result<(Value, u64, u64)> {
    // The scan's escape scratch is gone before Value construction, as before.
    let (storage, count) = preflight_json(bytes, limits)?;
    let mut value: Value = serde_json::from_slice(bytes).map_err(|e| protocol(e.to_string()))?;
    fn integers(value: &mut Value) {
        match value {
            Value::Number(n) => {
                if let Ok(integer) =
                    regen_core::unsigned_integer_token(&n.to_string(), 9_007_199_254_740_991)
                {
                    *value = Value::from(integer);
                }
            }
            Value::Array(a) => {
                for v in a {
                    integers(v);
                }
            }
            Value::Object(o) => {
                for v in o.values_mut() {
                    integers(v);
                }
            }
            _ => (),
        }
    }
    integers(&mut value);
    Ok((value, storage, count))
}

/// Exact signed metadata integers, never a binary64 conversion. Data-language
/// numbers do not use this control-schema domain.
fn signed_integer(value: &Value) -> Option<i64> {
    const MAXIMUM: i64 = 9_007_199_254_740_991;
    let number = value.as_number()?;
    if let Some(value) = number.as_i64() {
        return (-MAXIMUM..=MAXIMUM).contains(&value).then_some(value);
    }
    let text = number.to_string();
    let (negative, magnitude) = text
        .strip_prefix('-')
        .map_or((false, text.as_str()), |magnitude| (true, magnitude));
    let magnitude = regen_core::unsigned_integer_token(magnitude, MAXIMUM as u64).ok()? as i64;
    Some(if negative { -magnitude } else { magnitude })
}

/// Exact offline IDs: a whole document or one unescaped $defs member.
/// URI fetching, base-URI resolution, anchors and arbitrary fragments are absent.
pub(crate) fn schema_reference(reference: &str) -> Result<(&str, Option<&str>)> {
    let (id, name) = if let Some((id, name)) = reference.split_once("#/$defs/") {
        (id, Some(name))
    } else if let Some(id) = reference.strip_suffix('#') {
        (id, None)
    } else if !reference.contains('#') {
        (reference, None)
    } else {
        return Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "schema_reference",
            "unsupported offline schema fragment",
        ));
    };
    if id.contains('#')
        || name.is_some_and(|name| {
            name.chars()
                .any(|c| c.is_control() || matches!(c, '/' | '~' | '%' | '#'))
        })
    {
        return Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "schema_reference",
            "offline references require whole documents or one unescaped definition name",
        ));
    }
    if common_contract(id)?.is_some() && name.is_none() {
        return Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "schema_reference",
            "the common definitions catalog requires an explicit definition",
        ));
    }
    Ok((id, name))
}

/// An explicitly supplied, byte-admitted schema document. This is never a fetch
/// locator; its ID is usable only inside the selected operation's resource set.
pub(crate) struct NamedSchema {
    pub(crate) id: String,
    pub(crate) value: Value,
}
pub(crate) fn schema_references(
    schema: &Value,
    depth: u64,
    visit: &mut impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    if depth > 128 {
        return Err(protocol("schema reference depth"));
    }
    if schema.is_boolean() {
        return Ok(());
    }
    let object = schema
        .as_object()
        .ok_or_else(|| protocol("invalid schema document"))?;
    if let Some(reference) = object.get("$ref") {
        visit(
            reference
                .as_str()
                .ok_or_else(|| protocol("schema reference must be text"))?,
        )?;
    }
    // Only schema positions are traversed. A literal $ref inside const/enum
    // data is not a dependency, authority, or an instruction to read anything.
    for key in ["$defs", "properties"] {
        if let Some(children) = object.get(key) {
            for child in children
                .as_object()
                .ok_or_else(|| protocol("schema map shape"))?
                .values()
            {
                schema_references(child, depth + 1, visit)?;
            }
        }
    }
    for key in ["items", "additionalProperties", "if", "then", "else"] {
        if let Some(child) = object.get(key) {
            schema_references(child, depth + 1, visit)?;
        }
    }
    for key in ["oneOf", "allOf", "prefixItems"] {
        if let Some(children) = object.get(key) {
            for child in children
                .as_array()
                .ok_or_else(|| protocol("schema sequence shape"))?
            {
                schema_references(child, depth + 1, visit)?;
            }
        }
    }
    Ok(())
}

/// Other schema namespaces are supplied by the operation. Common catalog IDs
/// are reserved: an unknown revision cannot be supplied under a familiar name.
pub(crate) fn common_contract(id: &str) -> Result<Option<CommonContract>> {
    id.starts_with("urn:regen:contract:common:")
        .then(|| CommonContract::from_id(id))
        .transpose()
}

/// The shipped, exact frozen schema subset used by transport. Unknown schema
/// keywords/patterns fail closed rather than pretending to implement Draft2020-12.
pub(crate) struct Schemas {
    contract: CommonContract,
    root: &'static Value,
    common_conditions: bool,
}
impl Schemas {
    pub(crate) fn new() -> Result<Self> {
        #[cfg(all(test, feature = "json"))]
        crate::node_preparation_tests::count_schemas();
        Self::for_contract(CommonContract::V2)
    }

    pub(crate) fn for_contract(contract: CommonContract) -> Result<Self> {
        use std::sync::LazyLock;
        fn catalog(contract: CommonContract) -> Result<(Value, bool)> {
            let root = parse(contract.bytes(), &Limits::bounded())?;
            let conditions = condition::has_conditions(&root);
            Ok((root, conditions))
        }
        static V1: LazyLock<Result<(Value, bool)>> = LazyLock::new(|| catalog(CommonContract::V1));
        static V2: LazyLock<Result<(Value, bool)>> = LazyLock::new(|| catalog(CommonContract::V2));
        let (root, common_conditions) = match contract {
            CommonContract::V1 => V1.as_ref(),
            CommonContract::V2 => V2.as_ref(),
        }
        .map_err(Clone::clone)?;
        Ok(Self {
            contract,
            root,
            common_conditions: *common_conditions,
        })
    }

    fn owning_definition(root: &Value, value: &Value, name: &str) -> Result<Option<Self>> {
        let Some(contract) = root
            .get("$id")
            .and_then(Value::as_str)
            .map(common_contract)
            .transpose()?
            .flatten()
        else {
            return Ok(None);
        };
        let schemas = Self::for_contract(contract)?;
        let definition = schemas.definition(name)?;
        Ok(
            std::ptr::eq(std::ptr::from_ref(value), std::ptr::from_ref(definition))
                .then_some(schemas),
        )
    }

    fn definition(&self, name: &str) -> Result<&Value> {
        self.root
            .get("$defs")
            .and_then(|definitions| definitions.get(name))
            .ok_or_else(|| protocol(format!("unknown common definition {name}")))
    }

    #[cfg(feature = "json")]
    pub(crate) fn declared(value: &Value) -> Result<Self> {
        let major = value
            .get("contract_major")
            .and_then(signed_integer)
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| protocol("expected numeric contract_major"))?;
        Self::for_contract(CommonContract::from_major(major)?)
    }
    pub(crate) fn check(&self, name: &str, value: &Value) -> Result<()> {
        let definition = self.definition(name)?;
        if self.common_conditions {
            self.validate_conditions(self.root, definition, &[])?;
        }
        self.validate(self.root, definition, value, 0, &[])
    }
    pub(crate) fn supplied(
        &self,
        schema: &Value,
        value: &Value,
        references: &[NamedSchema],
    ) -> Result<()> {
        self.validate_conditions(schema, schema, references)?;
        self.validate(schema, schema, value, 0, references)
    }
    /// Config/policy roots may be oneOf unions of closed object contracts, not
    /// just first-party schema IDs. References remain entirely offline.
    pub(crate) fn closed_object(&self, schema: &Value) -> Result<()> {
        self.closed_object_at(schema, schema, 0)
    }
    fn closed_object_at(&self, root: &Value, schema: &Value, depth: u64) -> Result<()> {
        if depth > 128 {
            return Err(protocol("closed schema reference depth"));
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (selected, target) = self.reference(root, reference, &[])?;
            return self.closed_object_at(selected, target, depth + 1);
        }
        if schema.get("type").and_then(Value::as_str) == Some("object")
            && schema.get("additionalProperties") == Some(&Value::Bool(false))
        {
            return Ok(());
        }
        if let Some(alternatives) = schema.get("oneOf").and_then(Value::as_array) {
            if alternatives.is_empty() {
                return Err(protocol("empty closed schema union"));
            }
            for alternative in alternatives {
                self.closed_object_at(root, alternative, depth + 1)?;
            }
            return Ok(());
        }
        Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "schema_closed_root",
            "configuration/policy schema must select closed offline object contracts",
        ))
    }
    pub(crate) fn document(&self, value: &Value) -> Result<()> {
        let selected = self.document_schema(value)?;
        if self.common_conditions {
            self.validate_conditions(self.root, selected, &[])?;
        }
        self.validate(self.root, selected, value, 0, &[])
    }
    fn document_schema<'a>(&'a self, value: &Value) -> Result<&'a Value> {
        let format = value
            .get("format")
            .ok_or_else(|| protocol("common document requires its exact format discriminator"))?;
        let definitions = self
            .root
            .get("$defs")
            .and_then(Value::as_object)
            .ok_or_else(|| protocol("common definitions"))?;
        let mut selected = definitions
            .iter()
            .filter(|(_, schema)| schema.pointer("/properties/format/const") == Some(format));
        let (name, definition) = selected
            .next()
            .ok_or_else(|| protocol("unknown common document format"))?;
        if selected.next().is_some() {
            return Err(protocol("ambiguous common document format"));
        }
        if name == "AssuranceReport" {
            return Err(Error::new(
                regen_core::contracts::Disposition::Unsupported,
                "assurance_reconciliation",
                "assurance reports require the separately admitted reconciliation evaluator",
            ));
        }
        Ok(definition)
    }
    /// Follow only schema-declared canonical BoundDocument references. Literal
    /// adapter data with `artifact`/`schema` field names is not a host reference.
    pub(crate) fn bound_documents<'a>(
        &self,
        schema: Option<&Value>,
        value: &'a Value,
    ) -> Result<Vec<&'a Value>> {
        let (root, selected) = if let Some(schema) = schema {
            (schema, schema)
        } else {
            (self.root, self.document_schema(value)?)
        };
        self.validate_conditions(root, selected, &[])?;
        let mut documents = Vec::new();
        self.bound_documents_at(root, selected, value, 0, &mut documents)?;
        Ok(documents)
    }
    fn bound_documents_at<'a>(
        &self,
        root: &Value,
        schema: &Value,
        value: &'a Value,
        depth: u64,
        documents: &mut Vec<&'a Value>,
    ) -> Result<()> {
        if depth > 128 {
            return Err(protocol("bound-document schema reference depth"));
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (selected, target) = self.reference(root, reference, &[])?;
            if Self::owning_definition(selected, target, "BoundDocument")?.is_some() {
                documents.push(value);
                return Ok(());
            }
            return self.bound_documents_at(selected, target, value, depth + 1, documents);
        }
        if let Some(alternatives) = schema.get("oneOf").and_then(Value::as_array) {
            let mut selected = None;
            for alternative in alternatives {
                match self.validate(root, alternative, value, depth + 1, &[]) {
                    Ok(()) if selected.is_some() => {
                        return Err(protocol("bound-document schema union is ambiguous"));
                    }
                    Ok(()) => selected = Some(alternative),
                    Err(error)
                        if error.disposition
                            == regen_core::contracts::Disposition::ProtocolError => {}
                    Err(error) => return Err(error),
                }
            }
            let selected = selected
                .ok_or_else(|| protocol("bound-document schema union has no admitted branch"))?;
            self.bound_documents_at(root, selected, value, depth + 1, documents)?;
        }
        if let Some(constraints) = schema.get("allOf").and_then(Value::as_array) {
            for constraint in constraints {
                self.bound_documents_at(root, constraint, value, depth + 1, documents)?;
            }
        }
        if let Some(condition) = schema.get("if") {
            let selected = match self.validate(root, condition, value, depth + 1, &[]) {
                Ok(()) => "then",
                Err(error)
                    if error.disposition == regen_core::contracts::Disposition::ProtocolError =>
                {
                    "else"
                }
                Err(error) => return Err(error),
            };
            if let Some(branch) = schema.get(selected) {
                self.bound_documents_at(root, branch, value, depth + 1, documents)?;
            }
        }
        if let (Some(properties), Some(object)) = (
            schema.get("properties").and_then(Value::as_object),
            value.as_object(),
        ) {
            for (name, child) in properties {
                if let Some(value) = object.get(name) {
                    self.bound_documents_at(root, child, value, depth + 1, documents)?;
                }
            }
        }
        if let (Some(additional), Some(object)) = (
            schema
                .get("additionalProperties")
                .filter(|schema| schema.is_object()),
            value.as_object(),
        ) {
            let declared = schema.get("properties").and_then(Value::as_object);
            for (name, value) in object {
                if !declared.is_some_and(|properties| properties.contains_key(name)) {
                    self.bound_documents_at(root, additional, value, depth + 1, documents)?;
                }
            }
        }
        if let Some(values) = value.as_array() {
            let prefix = schema.get("prefixItems").and_then(Value::as_array);
            for (index, value) in values.iter().enumerate() {
                if let Some(child) = prefix
                    .and_then(|items| items.get(index))
                    .or_else(|| schema.get("items"))
                {
                    self.bound_documents_at(root, child, value, depth + 1, documents)?;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn references(&self, documents: &[NamedSchema]) -> Result<()> {
        for document in documents {
            schema_references(&document.value, 0, &mut |reference| {
                self.reference(&document.value, reference, documents)
                    .map(|_| ())
            })?;
        }
        Ok(())
    }
    fn reference<'a>(
        &'a self,
        root: &'a Value,
        reference: &str,
        documents: &'a [NamedSchema],
    ) -> Result<(&'a Value, &'a Value)> {
        let (id, name) = schema_reference(reference)?;
        let selected = if id.is_empty() {
            root
        } else if let Some(contract) = common_contract(id)? {
            if self.contract == contract {
                self.root
            } else {
                Self::for_contract(contract)?.root
            }
        } else {
            &documents
                .iter()
                .find(|document| document.id == id)
                .ok_or_else(|| {
                    Error::missing(format!("offline schema reference unavailable: {id}"))
                })?
                .value
        };
        let definition = if let Some(name) = name {
            selected
                .get("$defs")
                .and_then(|definitions| definitions.get(name))
                .ok_or_else(|| {
                    Error::missing(format!(
                        "offline schema definition unavailable: {reference}"
                    ))
                })?
        } else {
            selected
        };
        Ok((selected, definition))
    }
    fn validate(
        &self,
        root: &Value,
        schema: &Value,
        v: &Value,
        depth: u64,
        references: &[NamedSchema],
    ) -> Result<()> {
        if depth > 128 {
            return Err(Error::limit("schema reference depth"));
        }
        if let Some(allow) = schema.as_bool() {
            return if allow {
                Ok(())
            } else {
                Err(protocol("schema forbids value"))
            };
        }
        let condition::Form {
            minimum,
            maximum,
            kind,
            pattern,
        } = condition::form(schema)?;
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (selected, definition) = self.reference(root, reference, references)?;
            return self.validate(selected, definition, v, depth + 1, references);
        }
        if let Some(alternatives) = schema.get("oneOf").and_then(Value::as_array) {
            let mut matches = 0;
            for alternative in alternatives {
                match self.validate(root, alternative, v, depth + 1, references) {
                    Ok(()) => matches += 1,
                    Err(e)
                        if e.disposition == regen_core::contracts::Disposition::ProtocolError => {}
                    Err(e) => return Err(e),
                }
            }
            if matches != 1 {
                return Err(protocol("schema oneOf mismatch"));
            }
        }
        if let Some(constraints) = schema.get("allOf").and_then(Value::as_array) {
            let mut admitted = true;
            for constraint in constraints {
                match self.validate(root, constraint, v, depth + 1, references) {
                    Ok(()) => {}
                    Err(error)
                        if error.disposition
                            == regen_core::contracts::Disposition::ProtocolError =>
                    {
                        admitted = false
                    }
                    Err(error) => return Err(error),
                }
            }
            if !admitted {
                return Err(protocol("schema allOf mismatch"));
            }
        }
        if let Some(condition) = schema.get("if") {
            let selected = match self.validate(root, condition, v, depth + 1, references) {
                Ok(()) => "then",
                Err(error)
                    if error.disposition == regen_core::contracts::Disposition::ProtocolError =>
                {
                    "else"
                }
                Err(error) => return Err(error),
            };
            if let Some(branch) = schema.get(selected) {
                self.validate(root, branch, v, depth + 1, references)?;
            }
        }
        if schema.get("const").is_some_and(|x| x != v)
            || schema
                .get("enum")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.contains(v))
        {
            if let Some(id) = v.as_str()
                && matches!(
                    root.get("$id").and_then(Value::as_str),
                    Some("urn:regen:site:results:4" | "urn:regen:site:results:5")
                )
                && root
                    .pointer("/$defs/generation/properties/capacity")
                    .is_some_and(|capacity| std::ptr::eq(schema, capacity))
            {
                regen_core::capacity::SiteCapacity::from_id(id)?;
            }
            return Err(protocol("schema constant/enum mismatch"));
        }
        let integer = signed_integer(v);
        if let Some(t) = kind {
            let valid = match t {
                "object" => v.is_object(),
                "array" => v.is_array(),
                "string" => v.is_string(),
                "boolean" => v.is_boolean(),
                "null" => v.is_null(),
                "integer" => integer.is_some(),
                _ => false,
            };
            if !valid {
                return Err(protocol("schema type mismatch"));
            }
        }
        if v.is_number() {
            let n = integer.ok_or_else(|| protocol("schema requires an exact safe integer"))?;
            if minimum.is_some_and(|x| n < x) || maximum.is_some_and(|x| n > x) {
                return Err(protocol("schema integer range"));
            }
        }
        if let Some(s) = v.as_str() {
            let len = s.chars().count() as u64;
            if s.contains('\0')
                || schema
                    .get("minLength")
                    .and_then(Value::as_u64)
                    .is_some_and(|x| len < x)
                || schema
                    .get("maxLength")
                    .and_then(Value::as_u64)
                    .is_some_and(|x| len > x)
            {
                return Err(protocol("schema string bound"));
            }
            if pattern.is_some_and(|pattern| !pattern.matches(s)) {
                return Err(protocol("schema pattern mismatch"));
            }
        }
        if let Some(a) = v.as_array() {
            if schema
                .get("minItems")
                .and_then(Value::as_u64)
                .is_some_and(|x| (a.len() as u64) < x)
                || schema
                    .get("maxItems")
                    .and_then(Value::as_u64)
                    .is_some_and(|x| a.len() as u64 > x)
            {
                return Err(protocol("schema array bound"));
            }
            for (i, item) in a.iter().enumerate() {
                if schema.get("uniqueItems") == Some(&Value::Bool(true)) && a[..i].contains(item) {
                    return Err(protocol("schema duplicate item"));
                }
                if let Some(s) = schema
                    .get("prefixItems")
                    .and_then(Value::as_array)
                    .and_then(|prefix| prefix.get(i))
                    .or_else(|| schema.get("items"))
                {
                    self.validate(root, s, item, depth + 1, references)?;
                }
            }
        }
        if let Some(o) = v.as_object() {
            if schema
                .get("minProperties")
                .and_then(Value::as_u64)
                .is_some_and(|n| (o.len() as u64) < n)
                || schema
                    .get("maxProperties")
                    .and_then(Value::as_u64)
                    .is_some_and(|n| o.len() as u64 > n)
            {
                return Err(protocol("schema object bound"));
            }
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for key in required {
                    if !o.contains_key(key.as_str().ok_or_else(|| {
                        Error::new(
                            regen_core::contracts::Disposition::Unsupported,
                            "schema_shape",
                            "schema required names must be text",
                        )
                    })?) {
                        return Err(protocol("missing required field"));
                    }
                }
            }
            for (key, value) in o {
                if let Some(s) = schema.get("properties").and_then(|p| p.get(key)) {
                    self.validate(root, s, value, depth + 1, references)?;
                } else if let Some(additional) = schema.get("additionalProperties") {
                    self.validate(root, additional, value, depth + 1, references)?;
                }
            }
        }
        Ok(())
    }
}
#[cfg(feature = "executable")]
pub(crate) fn number(v: &Value, key: &str) -> Result<u64> {
    let n = v
        .get(key)
        .and_then(Value::as_number)
        .ok_or_else(|| protocol("missing integer"))?;
    regen_core::unsigned_integer_token(&n.to_string(), 9_007_199_254_740_991)
}
#[cfg(feature = "executable")]
pub(crate) fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| protocol("missing string"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assurance::metadata::SelectorStorage;
    use regen_core::contracts::{Digest, Id, Selector, Span};

    #[test]
    fn lexical_preflight_preserves_accounting_guards_and_existing_number_policy() {
        let bytes=br#"{"signed":-9223372036854775808,"unsigned":18446744073709551615,"decimal":1.0,"exponent":1e0}"#;
        let limits = Limits::bounded();
        let (storage, units) = preflight_json(bytes, &limits).unwrap();
        let (value, original_storage) = parse_with_storage(bytes, &limits).unwrap();
        assert_eq!(storage, original_storage);
        assert!(units > 0);
        assert_eq!(value["signed"].as_i64(), Some(i64::MIN));
        assert_eq!(value["unsigned"].as_u64(), Some(u64::MAX));
        assert_eq!(value["decimal"], Value::from(1));
        assert_eq!(value["exponent"], Value::from(1));
        for invalid in [
            br#"{"same":0,"\u0073ame":1}"#.as_slice(),
            br#"{"nul\u0000key":0}"#,
            br#"{"value":"nul\u0000text"}"#,
            br#"{"$serde_json::private::Number":"1"}"#,
            b"[0] trailing",
            b"\"\xff\"",
        ] {
            assert!(preflight_json(invalid, &limits).is_err());
        }
        let mut selected = limits;
        selected.control_bytes = 2;
        assert!(preflight_json(b"[0]", &selected).is_err());
        selected = limits;
        selected.units = 1;
        assert!(preflight_json(b"[0]", &selected).is_err());
        selected = limits;
        selected.depth = 0;
        assert!(preflight_json(b"[0]", &selected).is_err());
        selected = limits;
        selected.memory_bytes = 1024;
        assert!(preflight_json(b"[0,0]", &selected).is_err());
    }
    use serde_json::json;

    #[test]
    fn tuple_reports_keep_position_types_suffix_rules_and_dependency_custody() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"type":"array","minItems":2,"prefixItems":[{"const":"span"},{"type":"integer","minimum":0}],"items":false});
        schemas.supplied(&schema, &json!(["span", 7]), &[]).unwrap();
        for value in [
            json!([7, "span"]),
            json!(["span"]),
            json!(["span", 7, null]),
            json!(["span", -1]),
        ] {
            assert!(schemas.supplied(&schema, &value, &[]).is_err());
        }
        let repeated =
            json!({"type":"array","prefixItems":[{"type":"string"}],"items":{"type":"boolean"}});
        schemas
            .supplied(&repeated, &json!(["kind", true, false]), &[])
            .unwrap();
        assert!(
            schemas
                .supplied(&repeated, &json!(["kind", true, 1]), &[])
                .is_err()
        );
        let dependency = NamedSchema {
            id: "urn:example:tuple:1".into(),
            value: json!({"$id":"urn:example:tuple:1","type":"integer"}),
        };
        let selected =
            json!({"type":"array","prefixItems":[{"$ref":"urn:example:tuple:1"}],"items":false});
        assert!(schemas.supplied(&selected, &json!([1]), &[]).is_err());
        schemas
            .supplied(&selected, &json!([1]), &[dependency])
            .unwrap();
        let mut references = Vec::new();
        schema_references(&selected, 0, &mut |reference| {
            references.push(reference.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(references, ["urn:example:tuple:1"]);
        assert!(schema_references(&json!({"prefixItems":{}}), 0, &mut |_| Ok(())).is_err());
    }

    #[test]
    fn large_string_heavy_report_preserves_every_field_under_selected_memory() {
        let text = "content { [ : , ] } \"quoted\" \\ source\r\nÜ".repeat(8);
        let records: Vec<_> = (0..6000)
            .map(|i| {
                json!({
                    "id":format!("element-{i}"),
                    "source":text,
                    "template":"shared/navigation.html",
                    "selector":{"start":i,"end":i + 1},
                    "availability":"available"
                })
            })
            .collect();
        let report = json!({"format":"generic-report/1","records":records});
        let bytes = serde_json::to_vec(&report).unwrap();
        let mut limits = Limits::bounded();
        limits.control_bytes = limits.report_bytes;
        assert!(bytes.len() as u64 <= limits.control_bytes);
        assert!((bytes.len() as u64) * 96 > limits.memory_bytes / 2);
        assert!(decoding_storage(&bytes).unwrap() <= limits.memory_bytes / 2);
        assert_eq!(parse(&bytes, &limits).unwrap(), report);

        // Length and storage are separate admissions; whitespace/string-heavy
        // reports do not acquire permission to exceed the selected wire cap.
        limits.control_bytes = bytes.len() as u64 - 1;
        assert_eq!(
            parse(&bytes, &limits).unwrap_err().disposition,
            regen_core::contracts::Disposition::LimitExceeded
        );
    }

    #[test]
    fn dense_nested_and_key_rich_metadata_admit_before_any_owned_decode() {
        let dense = serde_json::to_vec(&vec![0; 8192]).unwrap();
        let key_rich = serde_json::to_vec(
            &(0..3000)
                .map(|i| (format!("key-{i}"), Value::Null))
                .collect::<serde_json::Map<_, _>>(),
        )
        .unwrap();
        let nested = serde_json::to_vec(
            &(0..512)
                .map(|i| json!({"key":i,"nested":[{"leaf":null}]}))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        for bytes in [dense, key_rich, nested] {
            let bound = decoding_storage(&bytes).unwrap();
            let mut limits = Limits::bounded();
            limits.memory_bytes = bound * 2 - 1;
            assert!(bound > limits.memory_bytes / 2);
            assert_eq!(
                parse(&bytes, &limits).unwrap_err().disposition,
                regen_core::contracts::Disposition::LimitExceeded
            );
            limits.memory_bytes = bound * 2;
            assert_eq!(
                parse(&bytes, &limits).unwrap(),
                serde_json::from_slice::<Value>(&bytes).unwrap()
            );
        }
    }

    #[test]
    fn control_scan_keeps_duplicate_nul_utf8_units_and_depth_rules() {
        for bytes in [
            br#"{"same":0,"\u0073ame":1}"#.as_slice(),
            br#"{"nul\u0000key":0}"#,
            br#"{"value":"nul\u0000string"}"#,
            b"{\"value\":\"\xff\"}",
            b"{} trailing",
            br#"{"a":[1,]}"#,
        ] {
            assert_eq!(
                parse(bytes, &Limits::bounded()).unwrap_err().disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
        let bytes = br#"{"a":[null]}"#;
        let mut limits = Limits::bounded();
        limits.units = 3;
        limits.depth = 2;
        assert_eq!(parse(bytes, &limits).unwrap(), json!({"a":[null]}));
        limits.units = 2;
        assert_eq!(
            parse(bytes, &limits).unwrap_err().disposition,
            regen_core::contracts::Disposition::ProtocolError
        );
        limits.units = 3;
        limits.depth = 1;
        assert_eq!(
            parse(bytes, &limits).unwrap_err().disposition,
            regen_core::contracts::Disposition::ProtocolError
        );

        // Keep serde's existing arbitrary-precision Scan visitor accounting:
        // a decimal token visits a synthetic map and its string at depth + 1.
        limits.units = 1;
        limits.depth = 0;
        assert_eq!(parse(b"1", &limits).unwrap(), json!(1));
        assert_eq!(
            parse(b"1.0", &limits).unwrap_err().disposition,
            regen_core::contracts::Disposition::ProtocolError
        );
        limits.units = 2;
        assert!(parse(b"1.0", &limits).is_err());
        limits.depth = 1;
        assert_eq!(parse(b"1.0", &limits).unwrap(), json!(1));
    }

    #[test]
    fn exact_control_numbers_never_round_into_safe_integer_domain() {
        let value = parse(
            br#"{"max":90071992547409910e-1,"min":-90071992547409910e-1,"fraction":9007199254740990.999999999999999999,"outside":9007199254740992,"huge":18446744073709551616,"counter":10e-1}"#,
            &Limits::bounded(),
        ).unwrap();
        assert_eq!(value["max"].as_u64(), Some(9_007_199_254_740_991));
        assert_eq!(signed_integer(&value["min"]), Some(-9_007_199_254_740_991));
        assert_eq!(value["counter"].as_u64(), Some(1));
        assert_eq!(
            value["fraction"].to_string(),
            "9007199254740990.999999999999999999"
        );
        assert_eq!(value["huge"].to_string(), "18446744073709551616");
        let schemas = Schemas::new().unwrap();
        for key in ["fraction", "outside", "huge"] {
            assert_eq!(
                schemas
                    .supplied(&json!({"type":"integer"}), &value[key], &[])
                    .unwrap_err()
                    .disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
        // Signed support must not turn negative schema counters into valid
        // unsigned lengths; mathematical positive integers still normalize.
        let valid = parse(br#"{"type":"array","maxItems":10e-1}"#, &Limits::bounded()).unwrap();
        schemas.supplied(&valid, &json!([null]), &[]).unwrap();
        let negative = parse(br#"{"type":"array","maxItems":-1}"#, &Limits::bounded()).unwrap();
        assert_eq!(
            schemas
                .supplied(&negative, &json!([]), &[])
                .unwrap_err()
                .code,
            "schema_numeric_profile"
        );
    }

    #[test]
    fn literal_private_markers_cannot_hide_metadata_or_reparse_strings() {
        for bytes in [
            br#"{"$serde_json::private::Number":"1"}"#.as_slice(),
            br#"{"\u0024serde_json::private::\u004eumber":"1"}"#,
            br#"{"$serde_json::private::RawValue":"[null,null]"}"#,
            br#"{"safe":0,"\u0024serde_json::private::RawValue":"{\"a\":\"\\u0000\"}"}"#,
            br#"[{"$serde_json::private::RawValue":"[[[[0]]]]"}]"#,
        ] {
            assert_eq!(
                parse(bytes, &Limits::bounded()).unwrap_err().disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
        // Ordinary string values and different literal key names are not
        // private deserializer markers. Nor are real exact numeric tokens.
        let bytes = br#"{"text":"$serde_json::private::RawValue","$serde_json::private::NumberX":"1","number":1.000}"#;
        assert_eq!(
            parse(bytes, &Limits::bounded()).unwrap(),
            json!({"text":"$serde_json::private::RawValue","$serde_json::private::NumberX":"1","number":1})
        );
    }

    #[test]
    fn selectors_keep_null_root_and_empty_member_distinct() {
        let document = br#"{"":0,"enabled":false}"#;
        let digest = regen_core::sha256(document);
        let span = Span {
            artifact_id: &Id("document"),
            sha256: &Digest(&digest),
            start: 0,
            end: document.len() as u64,
        };
        let schemas = Schemas::new().unwrap();
        for pointer in [None, Some(""), Some("/"), Some("/enabled"), Some("/~0~1")] {
            let bytes = serde_json::to_vec(&Selector {
                span: &span,
                json_pointer: pointer,
            })
            .unwrap();
            let value = parse(&bytes, &Limits::bounded()).unwrap();
            schemas.check("Selector", &value).unwrap();
            let stored: SelectorStorage = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(stored.json_pointer.as_deref(), pointer);
            assert_eq!(stored.span.digest(), digest);
            assert_eq!(stored.span.end, document.len() as u64);
        }
    }

    #[test]
    fn selectors_reject_omission_invalid_type_escape_and_control_nul() {
        let schemas = Schemas::new().unwrap();
        let span =
            json!({"artifact_id":"source","sha256":regen_core::sha256(b"x"),"start":0,"end":1});
        let missing = json!({"span":span});
        assert!(schemas.check("Selector", &missing).is_err());
        assert!(serde_json::from_value::<SelectorStorage>(missing).is_err());
        for pointer in [
            json!(false),
            json!(0),
            json!([]),
            json!({}),
            json!("not-a-pointer"),
            json!("/~"),
            json!("/~2"),
            json!("/~00~"),
        ] {
            assert!(
                schemas
                    .check("Selector", &json!({"span":span,"json_pointer":pointer}))
                    .is_err()
            );
        }
        let nul = serde_json::to_vec(&json!({"span":span,"json_pointer":"/\0"})).unwrap();
        assert!(parse(&nul, &Limits::bounded()).is_err());
    }

    #[test]
    fn signed_report_integers_preserve_bounds_and_unsigned_counters() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({
            "type":"object","additionalProperties":false,"required":["exit_code","bytes"],
            "properties":{
                "exit_code":{"oneOf":[{"type":"null"},{"type":"integer","minimum":-2147483648i64,"maximum":2147483647}]},
                "bytes":{"type":"integer","minimum":0,"maximum":1024}
            }
        });
        for code in [-2147483648i64, -1, 0, 2147483647] {
            schemas
                .supplied(&schema, &json!({"exit_code":code,"bytes":0}), &[])
                .unwrap();
        }
        schemas
            .supplied(&schema, &json!({"exit_code":null,"bytes":1024}), &[])
            .unwrap();
        for value in [
            json!({"exit_code":-2147483649i64,"bytes":0}),
            json!({"exit_code":2147483648i64,"bytes":0}),
            json!({"exit_code":0,"bytes":-1}),
            json!({"exit_code":0,"bytes":1025}),
            json!({"exit_code":0.5,"bytes":0}),
        ] {
            assert_eq!(
                schemas
                    .supplied(&schema, &value, &[])
                    .unwrap_err()
                    .disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
        for value in [-9007199254740992i64, 9007199254740992i64] {
            assert!(
                schemas
                    .supplied(&json!({"type":"integer"}), &json!(value), &[])
                    .is_err()
            );
            assert_eq!(
                schemas
                    .supplied(&json!({"type":"integer","minimum":value}), &json!(0), &[])
                    .unwrap_err()
                    .code,
                "schema_numeric_profile"
            );
        }
        for schema in [
            json!({"type":"array","minItems":-1}),
            json!({"type":"string","maxLength":-1}),
            json!({"type":"integer","minimum":0.5}),
        ] {
            assert_eq!(
                schemas.supplied(&schema, &json!(0), &[]).unwrap_err().code,
                "schema_numeric_profile"
            );
        }
    }
    #[test]
    fn logical_table_identifiers_require_the_frozen_digest_namespace() {
        let schemas = Schemas::new().unwrap();
        let digest = regen_core::sha256(b"native table identity");
        schemas
            .check("TableId", &json!(format!("table-{digest}")))
            .unwrap();
        for value in [
            digest.clone(),
            format!("tables-{digest}"),
            format!("table-{}", digest.to_uppercase()),
            format!("table-{}", &digest[..63]),
            format!("table-{digest}0"),
            format!("table-{digest}/child"),
        ] {
            assert_eq!(
                schemas
                    .check("TableId", &json!(value))
                    .unwrap_err()
                    .disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
    }

    #[test]
    fn conditional_report_constraints_keep_both_outcomes_and_base_bounds() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({
            "$comment":"Bounded conditions, not a general regex/schema engine",
            "$defs":{"Positive":{"type":"integer","minimum":0},"Negative":{"type":"integer","maximum":-1}},
            "type":"object","additionalProperties":false,"required":["kind","value"],
            "properties":{"kind":{"type":"string"},"value":{"type":"integer","maximum":10}},
            "allOf":[{
                "if":{"properties":{"kind":{"pattern":"^control/"}}},
                "then":{"properties":{"value":{"$ref":"#/$defs/Positive"}}},
                "else":{"properties":{"value":{"$ref":"#/$defs/Negative"}}}
            }]
        });
        for value in [
            json!({"kind":"control/event","value":0}),
            json!({"kind":"ordinary","value":-1}),
        ] {
            schemas.supplied(&schema, &value, &[]).unwrap();
        }
        for value in [
            json!({"kind":"control/event","value":-1}),
            json!({"kind":"control/event","value":11}),
            json!({"kind":"ordinary","value":0}),
        ] {
            assert_eq!(
                schemas
                    .supplied(&schema, &value, &[])
                    .unwrap_err()
                    .disposition,
                regen_core::contracts::Disposition::ProtocolError
            );
        }
        schemas
            .supplied(&json!({"then":false,"else":false}), &json!(null), &[])
            .unwrap();
    }

    #[test]
    fn conditional_schema_errors_and_reference_limits_are_not_false_conditions() {
        let schemas = Schemas::new().unwrap();
        for condition in [
            json!({"unknown":true}),
            json!({"properties":false}),
            json!({"required":[7]}),
            json!({"required":["absent",7]}),
            json!({"pattern":"^control/.*"}),
        ] {
            let value = if condition.get("required").is_some() {
                json!({})
            } else {
                json!("control/event")
            };
            let schema = json!({"if":condition,"then":true,"else":true});
            assert_eq!(
                schemas
                    .supplied(&schema, &value, &[])
                    .unwrap_err()
                    .disposition,
                regen_core::contracts::Disposition::Unsupported
            );
        }
        let recursive = json!({"$defs":{"Again":{"$ref":"#/$defs/Again"}},
            "if":{"$ref":"#/$defs/Again"},"then":true,"else":true});
        assert_eq!(
            schemas
                .supplied(&recursive, &json!(null), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::LimitExceeded
        );
        assert_eq!(
            schemas
                .supplied(&json!({"allOf":[false,{"unknown":true}]}), &json!(0), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::Unsupported
        );
        assert_eq!(
            schemas
                .supplied(&json!({"allOf":[]}), &json!(0), &[])
                .unwrap_err()
                .code,
            "schema_shape"
        );
    }

    #[test]
    fn unsupported_condition_patterns_cannot_hide_behind_instance_bounds() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"if":{"type":"string","maxLength":0,"pattern":"^control-css/.*"},
            "then":false,"else":true});
        assert_eq!(
            schemas
                .supplied(&schema, &json!("x"), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::Unsupported
        );
    }

    #[test]
    fn unsupported_condition_types_cannot_hide_behind_constants() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"if":{"const":"x","type":"number"},"then":false,"else":true});
        assert_eq!(
            schemas
                .supplied(&schema, &json!("y"), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::Unsupported
        );
    }

    #[test]
    fn unsupported_condition_members_cannot_hide_behind_required_mismatches() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"if":{"required":["absent"],"properties":{"field":{"unknown":true}}},
            "then":false,"else":true});
        assert_eq!(
            schemas
                .supplied(&schema, &json!({"field":"x"}), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::Unsupported
        );
    }

    #[test]
    fn conditional_references_and_bound_documents_keep_actual_owning_branches() {
        let schemas = Schemas::new().unwrap();
        let digest = regen_core::sha256(b"{}");
        let artifact = regen_core::ArtifactStorage::capture(
            "document",
            "configuration",
            "application/json",
            regen_core::BindingStorage::new("json", "1.0.0", digest.clone()).unwrap(),
            b"{}",
        )
        .unwrap();
        let mut value = json!({"enabled":true,"document":{"artifact":artifact,
            "schema":{"id":"example-schema","version":"1.0.0","sha256":digest}}});
        let schema = json!({
            "type":"object","additionalProperties":false,"required":["enabled","document"],
            "properties":{"enabled":{"type":"boolean"},"document":{"type":"object"}},
            "$defs":{"BoundDocument":{"type":"object"}},
            "oneOf":[{"properties":{"enabled":{"const":true}}},{"properties":{"enabled":{"const":false}}}],
            "allOf":[{"if":{"properties":{"enabled":{"const":true}}},
                "then":{"properties":{"document":{"$ref":"urn:regen:contract:common:1#/$defs/BoundDocument"}}},
                "else":{"properties":{"document":{"$ref":"#/$defs/BoundDocument"}}}}]
        });
        schemas.supplied(&schema, &value, &[]).unwrap();
        let documents = schemas.bound_documents(Some(&schema), &value).unwrap();
        assert_eq!(documents.len(), 1);
        assert!(std::ptr::eq(documents[0], &value["document"]));
        value["enabled"] = json!(false);
        schemas.supplied(&schema, &value, &[]).unwrap();
        assert!(
            schemas
                .bound_documents(Some(&schema), &value)
                .unwrap()
                .is_empty()
        );
        let selected = json!({"allOf":[{"$ref":"urn:base"}],
            "if":{"$ref":"urn:condition"},"then":{"$ref":"urn:yes"},"else":{"$ref":"urn:no"},
            "const":{"$ref":"not-a-schema-reference"}});
        let mut references = BTreeSet::new();
        schema_references(&selected, 0, &mut |reference| {
            references.insert(reference.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            references,
            ["urn:base", "urn:condition", "urn:no", "urn:yes"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        );
    }

    #[test]
    fn finite_decimal_and_literal_prefix_patterns_do_not_enable_regex_fallback() {
        let schemas = Schemas::new().unwrap();
        for (pattern, accepted, rejected) in [
            ("^[0-9]+$", vec!["0", "12"], vec!["", "-1", "１", "1x"]),
            ("^([0-9]+)?$", vec!["", "0", "12"], vec!["-1", "１", "1x"]),
            (
                "^control-css/",
                vec!["control-css/", "control-css/event"],
                vec!["xcontrol-css/event", "control-css"],
            ),
        ] {
            let schema = json!({"type":"string","pattern":pattern});
            for value in accepted {
                schemas.supplied(&schema, &json!(value), &[]).unwrap();
            }
            for value in rejected {
                assert_eq!(
                    schemas
                        .supplied(&schema, &json!(value), &[])
                        .unwrap_err()
                        .disposition,
                    regen_core::contracts::Disposition::ProtocolError
                );
            }
        }
        assert_eq!(
            schemas
                .supplied(
                    &json!({"pattern":"^control-css/.*"}),
                    &json!("control-css/event"),
                    &[]
                )
                .unwrap_err()
                .code,
            "schema_pattern"
        );
    }

    #[test]
    fn condition_forms_follow_only_reachable_definitions_and_ignore_literal_data() {
        let schemas = Schemas::new().unwrap();
        let mut schema = json!({
            "$defs":{"Selected":{"type":"string","pattern":"^owned/"},
                "Unused":{"type":"number","pattern":"unavailable.*"}},
            "if":{"$ref":"#/$defs/Selected"},"then":true,"else":true
        });
        for value in [json!("owned/record"), json!("ordinary")] {
            schemas.supplied(&schema, &value, &[]).unwrap();
        }
        schema["$defs"]["Selected"] =
            json!({"required":["absent"],"properties":{"field":{"unknown":true}}});
        assert_eq!(
            schemas
                .supplied(&schema, &json!({"field":"x"}), &[])
                .unwrap_err()
                .disposition,
            regen_core::contracts::Disposition::Unsupported
        );
        let literal =
            json!({"if":{"const":{"$ref":"unavailable","type":"unknown"}},"then":true,"else":true});
        schemas.supplied(&literal, &json!(null), &[]).unwrap();
    }

    #[test]
    fn condition_references_keep_the_selected_external_definition_root() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"$defs":{"Flag":{"const":"outer"}},
            "if":{"$ref":"urn:condition#/$defs/Gate"},
            "then":{"const":"inner"},"else":{"const":"outer"}});
        let document = NamedSchema {
            id: "urn:condition".into(),
            value: json!({
                "$id":"urn:condition","$defs":{"Gate":{"$ref":"#/$defs/Flag"},"Flag":{"const":"inner"}}
            }),
        };
        for value in [json!("inner"), json!("outer")] {
            schemas
                .supplied(&schema, &value, std::slice::from_ref(&document))
                .unwrap();
        }
        assert!(schemas.supplied(&schema, &json!("inner"), &[]).is_err());
    }
}
