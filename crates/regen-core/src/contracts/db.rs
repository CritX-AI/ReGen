// SPDX-License-Identifier: Apache-2.0
//! Frozen borrowed database records. These are data, not SQL capabilities.
//! Serde implements wire projection only; canonical DB encoding, validation and
//! bounded processing belong to the optional regen-db extension. Native receipts
//! remain unverified records until their owning authority validates them.
use super::{
    ArtifactRef, AssuranceReport, Binding, Bool, BoundDocument, ByteBinding, Diagnostic, Digest,
    Id, Implementation, InverseMode, Path, Text, Version,
};
/// Hard public JSONB nesting ceiling. Serialization rejects deeper trees
/// independently of mutable invocation limits.
pub const DB_JSONB_DEPTH_LIMIT: usize = 64;

// Keep cell contents out of logs. In particular, Debug must not recursively
// traverse an unvalidated JSONB tree before the serializer checks its depth.
macro_rules! redacted_cell {
    ($($name:ident),+ $(,)?) => {$(
        impl std::fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )+};
}
redacted_cell!(
    DecimalInteger,
    DbBool,
    DbInt,
    DbFloat32,
    DbFloat64,
    DbText,
    DbBytes,
    DbUuid,
    DbDate,
    DbTimestamp,
    DbInstant,
    DbJson,
    JsonbBool,
    JsonbString,
    JsonbEntry,
    JsonbNode,
);

#[derive(Debug, serde::Serialize)]
pub struct Timestamp<'a>(pub &'a str);

#[derive(serde::Serialize)]
pub struct DecimalInteger<'a>(pub &'a str);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbProfile {
    /// Wire: regen.db.pg-relational/1
    #[serde(rename = "regen.db.pg-relational/1")]
    RegenDbPgRelational1,
    /// Wire: regen.db.sqlite-relational/1
    #[serde(rename = "regen.db.sqlite-relational/1")]
    RegenDbSqliteRelational1,
    /// Wire: regen.db.common-relational/1
    #[serde(rename = "regen.db.common-relational/1")]
    RegenDbCommonRelational1,
}

#[derive(Debug, serde::Serialize)]
pub struct DbName<'a>(pub &'a str);

#[derive(Debug, serde::Serialize)]
pub struct TableId<'a>(pub &'a str);

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbNull {
    pub r#t: DbNullT,
}

/// Wire constant: 'null'
#[derive(Clone, Copy, Debug)]
pub struct DbNullT;
constant_wire_string!(DbNullT, "null");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbBool<'a> {
    pub r#t: DbBoolT,
    pub r#v: &'a Bool,
}

/// Wire constant: 'bool'
#[derive(Clone, Copy, Debug)]
pub struct DbBoolT;
constant_wire_string!(DbBoolT, "bool");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbInt<'a> {
    pub r#t: DbIntT,
    pub r#v: &'a str,
}

/// Wire constant: 'int'
#[derive(Clone, Copy, Debug)]
pub struct DbIntT;
constant_wire_string!(DbIntT, "int");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbDecimal<'a> {
    pub r#t: DbDecimalT,
    pub r#c: &'a DecimalInteger<'a>,
    pub r#e: i64,
}

/// Wire constant: 'decimal'
#[derive(Clone, Copy, Debug)]
pub struct DbDecimalT;
constant_wire_string!(DbDecimalT, "decimal");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbFloat32<'a> {
    pub r#t: DbFloat32T,
    pub r#width: DbFloat32Width,
    pub r#bits: &'a str,
}

/// Wire constant: 'float'
#[derive(Clone, Copy, Debug)]
pub struct DbFloat32T;
constant_wire_string!(DbFloat32T, "float");

/// Wire constant: 32
#[derive(Clone, Copy, Debug)]
pub struct DbFloat32Width;
impl serde::Serialize for DbFloat32Width {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(32)
    }
}

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbFloat64<'a> {
    pub r#t: DbFloat64T,
    pub r#width: DbFloat64Width,
    pub r#bits: &'a str,
}

/// Wire constant: 'float'
#[derive(Clone, Copy, Debug)]
pub struct DbFloat64T;
constant_wire_string!(DbFloat64T, "float");

/// Wire constant: 64
#[derive(Clone, Copy, Debug)]
pub struct DbFloat64Width;
impl serde::Serialize for DbFloat64Width {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(64)
    }
}

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbText<'a> {
    pub r#t: DbTextT,
    pub r#v: &'a str,
}

/// Wire constant: 'text'
#[derive(Clone, Copy, Debug)]
pub struct DbTextT;
constant_wire_string!(DbTextT, "text");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbBytes<'a> {
    pub r#t: DbBytesT,
    pub r#v: &'a str,
}

/// Wire constant: 'bytes'
#[derive(Clone, Copy, Debug)]
pub struct DbBytesT;
constant_wire_string!(DbBytesT, "bytes");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbUuid<'a> {
    pub r#t: DbUuidT,
    pub r#v: &'a str,
}

/// Wire constant: 'uuid'
#[derive(Clone, Copy, Debug)]
pub struct DbUuidT;
constant_wire_string!(DbUuidT, "uuid");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbDate<'a> {
    pub r#t: DbDateT,
    pub r#days: &'a str,
}

/// Wire constant: 'date'
#[derive(Clone, Copy, Debug)]
pub struct DbDateT;
constant_wire_string!(DbDateT, "date");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbTimestamp<'a> {
    pub r#t: DbTimestampT,
    pub r#us: &'a str,
}

/// Wire constant: 'timestamp'
#[derive(Clone, Copy, Debug)]
pub struct DbTimestampT;
constant_wire_string!(DbTimestampT, "timestamp");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbInstant<'a> {
    pub r#t: DbInstantT,
    pub r#us: &'a str,
}

/// Wire constant: 'instant'
#[derive(Clone, Copy, Debug)]
pub struct DbInstantT;
constant_wire_string!(DbInstantT, "instant");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct DbJson<'a> {
    pub r#t: DbJsonT,
    pub r#v: &'a str,
}

/// Wire constant: 'json'
#[derive(Clone, Copy, Debug)]
pub struct DbJsonT;
constant_wire_string!(DbJsonT, "json");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct JsonbNull {
    pub r#kind: JsonbNullKind,
}

/// Wire constant: 'null'
#[derive(Clone, Copy, Debug)]
pub struct JsonbNullKind;
constant_wire_string!(JsonbNullKind, "null");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct JsonbBool<'a> {
    pub r#kind: JsonbBoolKind,
    pub r#value: &'a Bool,
}

/// Wire constant: 'bool'
#[derive(Clone, Copy, Debug)]
pub struct JsonbBoolKind;
constant_wire_string!(JsonbBoolKind, "bool");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct JsonbString<'a> {
    pub r#kind: JsonbStringKind,
    pub r#value: &'a str,
}

/// Wire constant: 'string'
#[derive(Clone, Copy, Debug)]
pub struct JsonbStringKind;
constant_wire_string!(JsonbStringKind, "string");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct JsonbDecimalValue<'a> {
    pub r#c: &'a DecimalInteger<'a>,
    pub r#e: i64,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct JsonbDecimal<'a> {
    pub r#kind: JsonbDecimalKind,
    pub r#value: &'a JsonbDecimalValue<'a>,
}

/// Wire constant: 'decimal'
#[derive(Clone, Copy, Debug)]
pub struct JsonbDecimalKind;
constant_wire_string!(JsonbDecimalKind, "decimal");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct JsonbArray<'a> {
    pub r#kind: JsonbArrayKind,
    pub r#value: &'a [&'a JsonbNode<'a>],
}

/// Wire constant: 'array'
#[derive(Clone, Copy, Debug)]
pub struct JsonbArrayKind;
constant_wire_string!(JsonbArrayKind, "array");

/// Closed object; schema and relational admission are mandatory.
#[derive(serde::Serialize)]
pub struct JsonbEntry<'a> {
    pub r#key: &'a str,
    pub r#value: &'a JsonbNode<'a>,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct JsonbObject<'a> {
    pub r#kind: JsonbObjectKind,
    pub r#value: &'a [&'a JsonbEntry<'a>],
}

/// Wire constant: 'object'
#[derive(Clone, Copy, Debug)]
pub struct JsonbObjectKind;
constant_wire_string!(JsonbObjectKind, "object");

pub enum JsonbNode<'a> {
    V0(&'a JsonbNull),
    V1(&'a JsonbBool<'a>),
    V2(&'a JsonbString<'a>),
    V3(&'a JsonbDecimal<'a>),
    V4(&'a JsonbArray<'a>),
    V5(&'a JsonbObject<'a>),
}
struct BoundedJsonb<'node, 'data> {
    node: &'node JsonbNode<'data>,
    remaining: usize,
}

struct BoundedJsonbNodes<'slice, 'data> {
    nodes: &'slice [&'data JsonbNode<'data>],
    remaining: usize,
}

impl serde::Serialize for BoundedJsonbNodes<'_, '_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serde::Serializer::serialize_seq(serializer, Some(self.nodes.len()))?;
        for node in self.nodes {
            serde::ser::SerializeSeq::serialize_element(
                &mut sequence,
                &BoundedJsonb {
                    node,
                    remaining: self.remaining,
                },
            )?;
        }
        serde::ser::SerializeSeq::end(sequence)
    }
}

struct BoundedJsonbEntries<'slice, 'data> {
    entries: &'slice [&'data JsonbEntry<'data>],
    remaining: usize,
}

struct BoundedJsonbEntry<'entry, 'data> {
    entry: &'entry JsonbEntry<'data>,
    remaining: usize,
}

impl serde::Serialize for BoundedJsonbEntries<'_, '_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serde::Serializer::serialize_seq(serializer, Some(self.entries.len()))?;
        for entry in self.entries {
            serde::ser::SerializeSeq::serialize_element(
                &mut sequence,
                &BoundedJsonbEntry {
                    entry,
                    remaining: self.remaining,
                },
            )?;
        }
        serde::ser::SerializeSeq::end(sequence)
    }
}

impl serde::Serialize for BoundedJsonbEntry<'_, '_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut record = serde::Serializer::serialize_struct(serializer, "JsonbEntry", 2)?;
        serde::ser::SerializeStruct::serialize_field(&mut record, "key", self.entry.key)?;
        serde::ser::SerializeStruct::serialize_field(
            &mut record,
            "value",
            &BoundedJsonb {
                node: self.entry.value,
                remaining: self.remaining,
            },
        )?;
        serde::ser::SerializeStruct::end(record)
    }
}

impl serde::Serialize for BoundedJsonb<'_, '_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.node {
            JsonbNode::V0(value) => serde::Serialize::serialize(*value, serializer),
            JsonbNode::V1(value) => serde::Serialize::serialize(*value, serializer),
            JsonbNode::V2(value) => serde::Serialize::serialize(*value, serializer),
            JsonbNode::V3(value) => serde::Serialize::serialize(*value, serializer),
            JsonbNode::V4(value) => {
                if self.remaining == 0 && !value.value.is_empty() {
                    return Err(serde::ser::Error::custom(
                        "DB JSONB nesting exceeds the hard public ceiling",
                    ));
                }
                let mut record = serde::Serializer::serialize_struct(serializer, "JsonbArray", 2)?;
                serde::ser::SerializeStruct::serialize_field(&mut record, "kind", &value.kind)?;
                serde::ser::SerializeStruct::serialize_field(
                    &mut record,
                    "value",
                    &BoundedJsonbNodes {
                        nodes: value.value,
                        remaining: self.remaining.saturating_sub(1),
                    },
                )?;
                serde::ser::SerializeStruct::end(record)
            }
            JsonbNode::V5(value) => {
                if self.remaining == 0 && !value.value.is_empty() {
                    return Err(serde::ser::Error::custom(
                        "DB JSONB nesting exceeds the hard public ceiling",
                    ));
                }
                let mut record = serde::Serializer::serialize_struct(serializer, "JsonbObject", 2)?;
                serde::ser::SerializeStruct::serialize_field(&mut record, "kind", &value.kind)?;
                serde::ser::SerializeStruct::serialize_field(
                    &mut record,
                    "value",
                    &BoundedJsonbEntries {
                        entries: value.value,
                        remaining: self.remaining.saturating_sub(1),
                    },
                )?;
                serde::ser::SerializeStruct::end(record)
            }
        }
    }
}

impl serde::Serialize for JsonbNode<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(
            &BoundedJsonb {
                node: self,
                remaining: DB_JSONB_DEPTH_LIMIT,
            },
            serializer,
        )
    }
}

#[cfg(test)]
mod jsonb_tests {
    use super::*;
    use std::io::{self, Write};

    struct StopWriter {
        remaining: usize,
    }

    impl Write for StopWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::other("writer limit"));
            }
            let written = bytes.len().min(self.remaining);
            self.remaining -= written;
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn serialize_shared<'a>(
        depth: usize,
        node: &'a JsonbNode<'a>,
        writer: &mut impl Write,
    ) -> Result<(), serde_json::Error> {
        if depth == 0 {
            return serde_json::to_writer(writer, node);
        }
        let children = [node, node];
        let array = JsonbArray {
            kind: JsonbArrayKind,
            value: &children,
        };
        let parent = JsonbNode::V4(&array);
        serialize_shared(depth - 1, &parent, writer)
    }

    #[test]
    fn shared_jsonb_subtrees_stop_when_the_writer_stops() {
        let null = JsonbNull {
            kind: JsonbNullKind,
        };
        let node = JsonbNode::V0(&null);
        let mut encoded = Vec::new();
        serialize_shared(1, &node, &mut encoded).unwrap();
        assert_eq!(
            encoded,
            br#"{"kind":"array","value":[{"kind":"null"},{"kind":"null"}]}"#
        );

        let mut writer = StopWriter { remaining: 128 };
        assert!(serialize_shared(DB_JSONB_DEPTH_LIMIT, &node, &mut writer).is_err());
        assert_eq!(writer.remaining, 0);
    }
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbJsonb<'a> {
    pub r#t: DbJsonbT,
    pub r#v: &'a JsonbNode<'a>,
}

/// Wire constant: 'jsonb'
#[derive(Clone, Copy, Debug)]
pub struct DbJsonbT;
constant_wire_string!(DbJsonbT, "jsonb");

#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum DbCell<'a> {
    V0(&'a DbNull),
    V1(&'a DbBool<'a>),
    V2(&'a DbInt<'a>),
    V3(&'a DbDecimal<'a>),
    V4(&'a DbFloat32<'a>),
    V5(&'a DbFloat64<'a>),
    V6(&'a DbText<'a>),
    V7(&'a DbBytes<'a>),
    V8(&'a DbUuid<'a>),
    V9(&'a DbDate<'a>),
    V10(&'a DbTimestamp<'a>),
    V11(&'a DbInstant<'a>),
    V12(&'a DbJson<'a>),
    V13(&'a DbJsonb<'a>),
}

#[derive(serde::Serialize)]
pub struct DbRow<'a>(pub &'a [&'a DbCell<'a>]);
impl std::fmt::Debug for DbRow<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbRow")
            .field("cells", &self.0.len())
            .finish_non_exhaustive()
    }
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeBool {
    pub r#engine: PgTypeBoolEngine,
    pub r#namespace: PgTypeBoolNamespace,
    pub r#name: PgTypeBoolName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeBoolEngine;
constant_wire_string!(PgTypeBoolEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeBoolNamespace;
constant_wire_string!(PgTypeBoolNamespace, "pg_catalog");

/// Wire constant: 'bool'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeBoolName;
constant_wire_string!(PgTypeBoolName, "bool");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeInt2 {
    pub r#engine: PgTypeInt2Engine,
    pub r#namespace: PgTypeInt2Namespace,
    pub r#name: PgTypeInt2Name,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt2Engine;
constant_wire_string!(PgTypeInt2Engine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt2Namespace;
constant_wire_string!(PgTypeInt2Namespace, "pg_catalog");

/// Wire constant: 'int2'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt2Name;
constant_wire_string!(PgTypeInt2Name, "int2");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeInt4 {
    pub r#engine: PgTypeInt4Engine,
    pub r#namespace: PgTypeInt4Namespace,
    pub r#name: PgTypeInt4Name,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt4Engine;
constant_wire_string!(PgTypeInt4Engine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt4Namespace;
constant_wire_string!(PgTypeInt4Namespace, "pg_catalog");

/// Wire constant: 'int4'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt4Name;
constant_wire_string!(PgTypeInt4Name, "int4");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeInt8 {
    pub r#engine: PgTypeInt8Engine,
    pub r#namespace: PgTypeInt8Namespace,
    pub r#name: PgTypeInt8Name,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt8Engine;
constant_wire_string!(PgTypeInt8Engine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt8Namespace;
constant_wire_string!(PgTypeInt8Namespace, "pg_catalog");

/// Wire constant: 'int8'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeInt8Name;
constant_wire_string!(PgTypeInt8Name, "int8");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeFloat4 {
    pub r#engine: PgTypeFloat4Engine,
    pub r#namespace: PgTypeFloat4Namespace,
    pub r#name: PgTypeFloat4Name,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat4Engine;
constant_wire_string!(PgTypeFloat4Engine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat4Namespace;
constant_wire_string!(PgTypeFloat4Namespace, "pg_catalog");

/// Wire constant: 'float4'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat4Name;
constant_wire_string!(PgTypeFloat4Name, "float4");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeFloat8 {
    pub r#engine: PgTypeFloat8Engine,
    pub r#namespace: PgTypeFloat8Namespace,
    pub r#name: PgTypeFloat8Name,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat8Engine;
constant_wire_string!(PgTypeFloat8Engine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat8Namespace;
constant_wire_string!(PgTypeFloat8Namespace, "pg_catalog");

/// Wire constant: 'float8'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeFloat8Name;
constant_wire_string!(PgTypeFloat8Name, "float8");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeText {
    pub r#engine: PgTypeTextEngine,
    pub r#namespace: PgTypeTextNamespace,
    pub r#name: PgTypeTextName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTextEngine;
constant_wire_string!(PgTypeTextEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTextNamespace;
constant_wire_string!(PgTypeTextNamespace, "pg_catalog");

/// Wire constant: 'text'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTextName;
constant_wire_string!(PgTypeTextName, "text");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeBytea {
    pub r#engine: PgTypeByteaEngine,
    pub r#namespace: PgTypeByteaNamespace,
    pub r#name: PgTypeByteaName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeByteaEngine;
constant_wire_string!(PgTypeByteaEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeByteaNamespace;
constant_wire_string!(PgTypeByteaNamespace, "pg_catalog");

/// Wire constant: 'bytea'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeByteaName;
constant_wire_string!(PgTypeByteaName, "bytea");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeUuid {
    pub r#engine: PgTypeUuidEngine,
    pub r#namespace: PgTypeUuidNamespace,
    pub r#name: PgTypeUuidName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeUuidEngine;
constant_wire_string!(PgTypeUuidEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeUuidNamespace;
constant_wire_string!(PgTypeUuidNamespace, "pg_catalog");

/// Wire constant: 'uuid'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeUuidName;
constant_wire_string!(PgTypeUuidName, "uuid");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeDate {
    pub r#engine: PgTypeDateEngine,
    pub r#namespace: PgTypeDateNamespace,
    pub r#name: PgTypeDateName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeDateEngine;
constant_wire_string!(PgTypeDateEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeDateNamespace;
constant_wire_string!(PgTypeDateNamespace, "pg_catalog");

/// Wire constant: 'date'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeDateName;
constant_wire_string!(PgTypeDateName, "date");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeJson {
    pub r#engine: PgTypeJsonEngine,
    pub r#namespace: PgTypeJsonNamespace,
    pub r#name: PgTypeJsonName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonEngine;
constant_wire_string!(PgTypeJsonEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonNamespace;
constant_wire_string!(PgTypeJsonNamespace, "pg_catalog");

/// Wire constant: 'json'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonName;
constant_wire_string!(PgTypeJsonName, "json");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeJsonb {
    pub r#engine: PgTypeJsonbEngine,
    pub r#namespace: PgTypeJsonbNamespace,
    pub r#name: PgTypeJsonbName,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonbEngine;
constant_wire_string!(PgTypeJsonbEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonbNamespace;
constant_wire_string!(PgTypeJsonbNamespace, "pg_catalog");

/// Wire constant: 'jsonb'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeJsonbName;
constant_wire_string!(PgTypeJsonbName, "jsonb");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeNumeric {
    pub r#engine: PgTypeNumericEngine,
    pub r#namespace: PgTypeNumericNamespace,
    pub r#name: PgTypeNumericName,
    pub r#precision: Option<u64>,
    pub r#scale: Option<i64>,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeNumericEngine;
constant_wire_string!(PgTypeNumericEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeNumericNamespace;
constant_wire_string!(PgTypeNumericNamespace, "pg_catalog");

/// Wire constant: 'numeric'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeNumericName;
constant_wire_string!(PgTypeNumericName, "numeric");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeVarchar {
    pub r#engine: PgTypeVarcharEngine,
    pub r#namespace: PgTypeVarcharNamespace,
    pub r#name: PgTypeVarcharName,
    pub r#length: Option<u64>,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeVarcharEngine;
constant_wire_string!(PgTypeVarcharEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeVarcharNamespace;
constant_wire_string!(PgTypeVarcharNamespace, "pg_catalog");

/// Wire constant: 'varchar'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeVarcharName;
constant_wire_string!(PgTypeVarcharName, "varchar");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeTimestamp {
    pub r#engine: PgTypeTimestampEngine,
    pub r#namespace: PgTypeTimestampNamespace,
    pub r#name: PgTypeTimestampName,
    pub r#precision: u64,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestampEngine;
constant_wire_string!(PgTypeTimestampEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestampNamespace;
constant_wire_string!(PgTypeTimestampNamespace, "pg_catalog");

/// Wire constant: 'timestamp'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestampName;
constant_wire_string!(PgTypeTimestampName, "timestamp");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgTypeTimestamptz {
    pub r#engine: PgTypeTimestamptzEngine,
    pub r#namespace: PgTypeTimestamptzNamespace,
    pub r#name: PgTypeTimestamptzName,
    pub r#precision: u64,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestamptzEngine;
constant_wire_string!(PgTypeTimestamptzEngine, "postgresql");

/// Wire constant: 'pg_catalog'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestamptzNamespace;
constant_wire_string!(PgTypeTimestamptzNamespace, "pg_catalog");

/// Wire constant: 'timestamptz'
#[derive(Clone, Copy, Debug)]
pub struct PgTypeTimestamptzName;
constant_wire_string!(PgTypeTimestamptzName, "timestamptz");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct SqliteType<'a> {
    pub r#engine: SqliteTypeEngine,
    pub r#declared_type: &'a str,
    pub r#affinity: SqliteTypeAffinity,
    pub r#strict_type: Option<SqliteTypeStrictType>,
}

/// Wire constant: 'sqlite'
#[derive(Clone, Copy, Debug)]
pub struct SqliteTypeEngine;
constant_wire_string!(SqliteTypeEngine, "sqlite");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SqliteTypeAffinity {
    /// Wire: INTEGER
    #[serde(rename = "INTEGER")]
    INTEGER,
    /// Wire: REAL
    #[serde(rename = "REAL")]
    REAL,
    /// Wire: TEXT
    #[serde(rename = "TEXT")]
    TEXT,
    /// Wire: BLOB
    #[serde(rename = "BLOB")]
    BLOB,
    /// Wire: NUMERIC
    #[serde(rename = "NUMERIC")]
    NUMERIC,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SqliteTypeStrictType {
    /// Wire: INT
    #[serde(rename = "INT")]
    INT,
    /// Wire: INTEGER
    #[serde(rename = "INTEGER")]
    INTEGER,
    /// Wire: REAL
    #[serde(rename = "REAL")]
    REAL,
    /// Wire: TEXT
    #[serde(rename = "TEXT")]
    TEXT,
    /// Wire: BLOB
    #[serde(rename = "BLOB")]
    BLOB,
    /// Wire: ANY
    #[serde(rename = "ANY")]
    ANY,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct CommonType {
    pub r#engine: CommonTypeEngine,
    pub r#name: CommonTypeName,
}

/// Wire constant: 'common'
#[derive(Clone, Copy, Debug)]
pub struct CommonTypeEngine;
constant_wire_string!(CommonTypeEngine, "common");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CommonTypeName {
    /// Wire: int64
    #[serde(rename = "int64")]
    Int64,
    /// Wire: text
    #[serde(rename = "text")]
    Text,
    /// Wire: binary
    #[serde(rename = "binary")]
    Binary,
}

#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum DbType<'a> {
    V0(&'a PgTypeBool),
    V1(&'a PgTypeInt2),
    V2(&'a PgTypeInt4),
    V3(&'a PgTypeInt8),
    V4(&'a PgTypeFloat4),
    V5(&'a PgTypeFloat8),
    V6(&'a PgTypeText),
    V7(&'a PgTypeBytea),
    V8(&'a PgTypeUuid),
    V9(&'a PgTypeDate),
    V10(&'a PgTypeJson),
    V11(&'a PgTypeJsonb),
    V12(&'a PgTypeNumeric),
    V13(&'a PgTypeVarchar),
    V14(&'a PgTypeTimestamp),
    V15(&'a PgTypeTimestamptz),
    V16(&'a SqliteType<'a>),
    V17(&'a CommonType),
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbColumn<'a> {
    pub r#name: &'a DbName<'a>,
    pub r#ordinal: u64,
    pub r#native_type: &'a DbType<'a>,
    pub r#nullable: &'a Bool,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbPrimaryKey<'a> {
    pub r#kind: DbPrimaryKeyKind,
    pub r#name: &'a DbName<'a>,
    pub r#columns: &'a [&'a DbName<'a>],
}

/// Wire constant: 'primary_key'
#[derive(Clone, Copy, Debug)]
pub struct DbPrimaryKeyKind;
constant_wire_string!(DbPrimaryKeyKind, "primary_key");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbUniqueKey<'a> {
    pub r#kind: DbUniqueKeyKind,
    pub r#name: &'a DbName<'a>,
    pub r#columns: &'a [&'a DbName<'a>],
    pub r#nulls_distinct: &'a Bool,
}

/// Wire constant: 'unique'
#[derive(Clone, Copy, Debug)]
pub struct DbUniqueKeyKind;
constant_wire_string!(DbUniqueKeyKind, "unique");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbForeignKey<'a> {
    pub r#kind: DbForeignKeyKind,
    pub r#name: &'a DbName<'a>,
    pub r#columns: &'a [&'a DbName<'a>],
    pub r#referenced_schema: &'a DbName<'a>,
    pub r#referenced_table: &'a DbName<'a>,
    pub r#referenced_columns: &'a [&'a DbName<'a>],
    pub r#on_delete: DbForeignKeyOnDelete,
    pub r#on_update: DbForeignKeyOnUpdate,
    pub r#match: DbForeignKeyMatch,
    pub r#deferrable: &'a Bool,
    pub r#initially_deferred: &'a Bool,
}

/// Wire constant: 'foreign_key'
#[derive(Clone, Copy, Debug)]
pub struct DbForeignKeyKind;
constant_wire_string!(DbForeignKeyKind, "foreign_key");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbForeignKeyOnDelete {
    /// Wire: no_action
    #[serde(rename = "no_action")]
    NoAction,
    /// Wire: restrict
    #[serde(rename = "restrict")]
    Restrict,
    /// Wire: cascade
    #[serde(rename = "cascade")]
    Cascade,
    /// Wire: set_null
    #[serde(rename = "set_null")]
    SetNull,
    /// Wire: set_default
    #[serde(rename = "set_default")]
    SetDefault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbForeignKeyOnUpdate {
    /// Wire: no_action
    #[serde(rename = "no_action")]
    NoAction,
    /// Wire: restrict
    #[serde(rename = "restrict")]
    Restrict,
    /// Wire: cascade
    #[serde(rename = "cascade")]
    Cascade,
    /// Wire: set_null
    #[serde(rename = "set_null")]
    SetNull,
    /// Wire: set_default
    #[serde(rename = "set_default")]
    SetDefault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbForeignKeyMatch {
    /// Wire: simple
    #[serde(rename = "simple")]
    Simple,
    /// Wire: full
    #[serde(rename = "full")]
    Full,
}

#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum DbConstraint<'a> {
    V0(&'a DbPrimaryKey<'a>),
    V1(&'a DbUniqueKey<'a>),
    V2(&'a DbForeignKey<'a>),
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct PgFlags {
    pub r#engine: PgFlagsEngine,
    pub r#relation_kind: PgFlagsRelationKind,
    pub r#persistence: PgFlagsPersistence,
}

/// Wire constant: 'postgresql'
#[derive(Clone, Copy, Debug)]
pub struct PgFlagsEngine;
constant_wire_string!(PgFlagsEngine, "postgresql");

/// Wire constant: 'ordinary'
#[derive(Clone, Copy, Debug)]
pub struct PgFlagsRelationKind;
constant_wire_string!(PgFlagsRelationKind, "ordinary");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PgFlagsPersistence {
    /// Wire: permanent
    #[serde(rename = "permanent")]
    Permanent,
    /// Wire: unlogged
    #[serde(rename = "unlogged")]
    Unlogged,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct SqliteFlags<'a> {
    pub r#engine: SqliteFlagsEngine,
    pub r#strict: &'a Bool,
    pub r#without_rowid: &'a Bool,
    pub r#rowid_behavior: SqliteFlagsRowidBehavior,
}

/// Wire constant: 'sqlite'
#[derive(Clone, Copy, Debug)]
pub struct SqliteFlagsEngine;
constant_wire_string!(SqliteFlagsEngine, "sqlite");

/// Wire constant: 'outside_reconstruction_scope'
#[derive(Clone, Copy, Debug)]
pub struct SqliteFlagsRowidBehavior;
constant_wire_string!(SqliteFlagsRowidBehavior, "outside_reconstruction_scope");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct CommonFlags {
    pub r#engine: CommonFlagsEngine,
    pub r#ordinary_table: CommonFlagsOrdinaryTable,
}

/// Wire constant: 'common'
#[derive(Clone, Copy, Debug)]
pub struct CommonFlagsEngine;
constant_wire_string!(CommonFlagsEngine, "common");

/// Wire constant: True
#[derive(Clone, Copy, Debug)]
pub struct CommonFlagsOrdinaryTable;
impl serde::Serialize for CommonFlagsOrdinaryTable {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum DbFlags<'a> {
    V0(&'a PgFlags),
    V1(&'a SqliteFlags<'a>),
    V2(&'a CommonFlags),
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbTableSchema<'a> {
    pub r#id: &'a TableId<'a>,
    pub r#schema_name: &'a DbName<'a>,
    pub r#table_name: &'a DbName<'a>,
    pub r#columns: &'a [&'a DbColumn<'a>],
    pub r#constraints: &'a [&'a DbConstraint<'a>],
    pub r#flags: &'a DbFlags<'a>,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbSchema<'a> {
    pub r#format: DbSchemaFormat,
    pub r#profile: &'a DbProfile,
    pub r#tables: &'a [&'a DbTableSchema<'a>],
}

/// Wire constant: 'regen.db.schema/1'
#[derive(Clone, Copy, Debug)]
pub struct DbSchemaFormat;
constant_wire_string!(DbSchemaFormat, "regen.db.schema/1");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbLogicalTable<'a> {
    pub r#id: &'a TableId<'a>,
    pub r#rows: u64,
    pub r#sha256: &'a Digest<'a>,
    pub r#bytes: u64,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbLogicalInventory<'a> {
    pub r#format: DbLogicalInventoryFormat,
    pub r#profile: &'a DbProfile,
    pub r#schema: &'a ByteBinding<'a>,
    pub r#tables: &'a [&'a DbLogicalTable<'a>],
}

/// Wire constant: 'regen.db.logical-inventory/1'
#[derive(Clone, Copy, Debug)]
pub struct DbLogicalInventoryFormat;
constant_wire_string!(DbLogicalInventoryFormat, "regen.db.logical-inventory/1");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbOmission<'a> {
    pub r#object: &'a str,
    pub r#kind: DbOmissionKind,
    pub r#reason: &'a Text<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbOmissionKind {
    /// Wire: schema_object
    #[serde(rename = "schema_object")]
    SchemaObject,
    /// Wire: type
    #[serde(rename = "type")]
    Type,
    /// Wire: rowid_behavior
    #[serde(rename = "rowid_behavior")]
    RowidBehavior,
    /// Wire: nan_payload
    #[serde(rename = "nan_payload")]
    NanPayload,
    /// Wire: capture_metadata
    #[serde(rename = "capture_metadata")]
    CaptureMetadata,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbTableArtifact<'a> {
    pub r#id: &'a TableId<'a>,
    pub r#schema_name: &'a DbName<'a>,
    pub r#table_name: &'a DbName<'a>,
    pub r#rows: u64,
    pub r#artifact: &'a ArtifactRef<'a>,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbSnapshot<'a> {
    pub r#format: DbSnapshotFormat,
    pub r#profile: &'a DbProfile,
    pub r#layout: DbSnapshotLayout,
    pub r#codec_policy: &'a Binding<'a>,
    pub r#schema: &'a ArtifactRef<'a>,
    pub r#tables: &'a [&'a DbTableArtifact<'a>],
    pub r#logical_digest: &'a Digest<'a>,
    pub r#omissions: &'a [&'a DbOmission<'a>],
    pub r#capture_receipt: &'a ArtifactRef<'a>,
}

/// Wire constant: 'regen.db.snapshot/1'
#[derive(Clone, Copy, Debug)]
pub struct DbSnapshotFormat;
constant_wire_string!(DbSnapshotFormat, "regen.db.snapshot/1");

/// Wire constant: 'regen.db.typed-text/1'
#[derive(Clone, Copy, Debug)]
pub struct DbSnapshotLayout;
constant_wire_string!(DbSnapshotLayout, "regen.db.typed-text/1");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbLimits {
    pub r#control_bytes: u64,
    pub r#schema_bytes: u64,
    pub r#frame_bytes: u64,
    pub r#artifacts: u64,
    pub r#diagnostics: u64,
    pub r#tables: u64,
    pub r#columns: u64,
    pub r#rows: u64,
    pub r#identifier_bytes: u64,
    pub r#decoded_cell_bytes: u64,
    pub r#encoded_row_bytes: u64,
    pub r#coefficient_digits: u64,
    pub r#exponent_abs: u64,
    pub r#depth: u64,
    pub r#input_resource_bytes: u64,
    pub r#output_bytes: u64,
    pub r#evidence_bytes: u64,
    pub r#rss_bytes: u64,
    pub r#spool_bytes: u64,
    pub r#capture_ms: u64,
    pub r#statement_ms: u64,
    pub r#lock_wait_ms: u64,
    pub r#invocation_ms: u64,
    pub r#cancel_grace_ms: u64,
    pub r#sort_fan_in: u64,
    pub r#sort_run_bytes: u64,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbCodecPolicy<'a> {
    pub r#format: DbCodecPolicyFormat,
    pub r#canonicalization: DbCodecPolicyCanonicalization,
    pub r#specification: &'a ByteBinding<'a>,
    pub r#type_profile: &'a DbProfile,
    pub r#schemas: &'a [&'a Binding<'a>],
    pub r#ordering: DbCodecPolicyOrdering,
    pub r#escaping: DbCodecPolicyEscaping,
    pub r#numeric: DbCodecPolicyNumeric,
    pub r#unicode: DbCodecPolicyUnicode,
    pub r#permitted_losses: &'a [DbCodecPolicyPermittedLossesItem],
    pub r#reconstruction_support: &'a InverseMode,
    pub r#limits: &'a DbLimits,
}

/// Wire constant: 'regen.db.codec-policy/1'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyFormat;
constant_wire_string!(DbCodecPolicyFormat, "regen.db.codec-policy/1");

/// Wire constant: 'regen.db.canonical-json/1'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyCanonicalization;
constant_wire_string!(DbCodecPolicyCanonicalization, "regen.db.canonical-json/1");

/// Wire constant: 'utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyOrdering;
constant_wire_string!(
    DbCodecPolicyOrdering,
    "utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained"
);

/// Wire constant: 'quote_backslash_controls_u00xx_other_scalars_literal'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyEscaping;
constant_wire_string!(
    DbCodecPolicyEscaping,
    "quote_backslash_controls_u00xx_other_scalars_literal"
);

/// Wire constant: 'tagged_exact_decimal_ieee_bits_canonical_nan'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyNumeric;
constant_wire_string!(
    DbCodecPolicyNumeric,
    "tagged_exact_decimal_ieee_bits_canonical_nan"
);

/// Wire constant: 'scalar_exact_no_normalization'
#[derive(Clone, Copy, Debug)]
pub struct DbCodecPolicyUnicode;
constant_wire_string!(DbCodecPolicyUnicode, "scalar_exact_no_normalization");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbCodecPolicyPermittedLossesItem {
    /// Wire: nan_payload
    #[serde(rename = "nan_payload")]
    NanPayload,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbCaptureRequest<'a> {
    pub r#format: DbCaptureRequestFormat,
    pub r#request_id: &'a Id<'a>,
    pub r#source_binding_id: &'a Id<'a>,
    pub r#selection_policy_sha256: &'a Digest<'a>,
    pub r#consistency: DbCaptureRequestConsistency,
    pub r#profile: &'a DbProfile,
    pub r#limits: &'a DbLimits,
}

/// Wire constant: 'regen.db.capture-request/1'
#[derive(Clone, Copy, Debug)]
pub struct DbCaptureRequestFormat;
constant_wire_string!(DbCaptureRequestFormat, "regen.db.capture-request/1");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbCaptureRequestConsistency {
    /// Wire: pg_readonly_repeatable_read
    #[serde(rename = "pg_readonly_repeatable_read")]
    PgReadonlyRepeatableRead,
    /// Wire: sqlite_read_transaction
    #[serde(rename = "sqlite_read_transaction")]
    SqliteReadTransaction,
    /// Wire: sqlite_consistent_backup
    #[serde(rename = "sqlite_consistent_backup")]
    SqliteConsistentBackup,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbNativeIdentity<'a> {
    pub r#engine: DbNativeIdentityEngine,
    pub r#version: &'a Version<'a>,
    pub r#library: &'a Binding<'a>,
    pub r#driver: &'a Binding<'a>,
    pub r#locale: &'a Binding<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbNativeIdentityEngine {
    /// Wire: postgresql
    #[serde(rename = "postgresql")]
    Postgresql,
    /// Wire: sqlite
    #[serde(rename = "sqlite")]
    Sqlite,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbCapturedInventory<'a> {
    pub r#schema: &'a ArtifactRef<'a>,
    pub r#tables: &'a [&'a DbTableArtifact<'a>],
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbCaptureReceipt<'a> {
    pub r#format: DbCaptureReceiptFormat,
    pub r#request_id: &'a Id<'a>,
    pub r#request_sha256: &'a Digest<'a>,
    pub r#profile: &'a DbProfile,
    pub r#selection_sha256: &'a Digest<'a>,
    pub r#schema_sha256: &'a Digest<'a>,
    pub r#source_binding_id: &'a Id<'a>,
    pub r#native: &'a DbNativeIdentity<'a>,
    pub r#consistency_method: DbCaptureReceiptConsistencyMethod,
    pub r#consistency_scope: &'a ArtifactRef<'a>,
    pub r#started_at: &'a Timestamp<'a>,
    pub r#completed_at: &'a Timestamp<'a>,
    pub r#native_evidence: &'a [&'a ArtifactRef<'a>],
    pub r#captured_inventory: &'a DbCapturedInventory<'a>,
    pub r#relation_counts: &'a [&'a DbLogicalTable<'a>],
    pub r#omissions: &'a [&'a DbOmission<'a>],
    pub r#losses: &'a [&'a Id<'a>],
    pub r#diagnostics: &'a [&'a Diagnostic<'a>],
}

/// Wire constant: 'regen.db.capture-receipt/1'
#[derive(Clone, Copy, Debug)]
pub struct DbCaptureReceiptFormat;
constant_wire_string!(DbCaptureReceiptFormat, "regen.db.capture-receipt/1");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbCaptureReceiptConsistencyMethod {
    /// Wire: pg_readonly_repeatable_read
    #[serde(rename = "pg_readonly_repeatable_read")]
    PgReadonlyRepeatableRead,
    /// Wire: sqlite_read_transaction
    #[serde(rename = "sqlite_read_transaction")]
    SqliteReadTransaction,
    /// Wire: sqlite_consistent_backup
    #[serde(rename = "sqlite_consistent_backup")]
    SqliteConsistentBackup,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbImportOperation<'a> {
    pub r#kind: DbImportOperationKind,
    pub r#table_id: &'a TableId<'a>,
    pub r#schema_sha256: &'a Digest<'a>,
    pub r#input: Option<&'a ArtifactRef<'a>>,
    pub r#rows: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbImportOperationKind {
    /// Wire: create_table
    #[serde(rename = "create_table")]
    CreateTable,
    /// Wire: create_primary_key
    #[serde(rename = "create_primary_key")]
    CreatePrimaryKey,
    /// Wire: create_unique_key
    #[serde(rename = "create_unique_key")]
    CreateUniqueKey,
    /// Wire: create_foreign_key
    #[serde(rename = "create_foreign_key")]
    CreateForeignKey,
    /// Wire: insert_rows
    #[serde(rename = "insert_rows")]
    InsertRows,
    /// Wire: verify_target
    #[serde(rename = "verify_target")]
    VerifyTarget,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbTarget<'a> {
    pub r#binding_id: &'a Id<'a>,
    pub r#target_class: DbTargetTargetClass,
    pub r#generation: &'a Id<'a>,
    pub r#schema_sha256: &'a Digest<'a>,
    pub r#head_sha256: &'a Digest<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbTargetTargetClass {
    /// Wire: fresh_logical_database
    #[serde(rename = "fresh_logical_database")]
    FreshLogicalDatabase,
    /// Wire: fresh_schema
    #[serde(rename = "fresh_schema")]
    FreshSchema,
    /// Wire: reviewed_nonempty_migration
    #[serde(rename = "reviewed_nonempty_migration")]
    ReviewedNonemptyMigration,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbImportPlan<'a> {
    pub r#format: DbImportPlanFormat,
    pub r#request_id: &'a Id<'a>,
    pub r#plan_id: &'a Id<'a>,
    pub r#input_sha256: &'a Digest<'a>,
    pub r#profile: &'a DbProfile,
    pub r#schema_sha256: &'a Digest<'a>,
    pub r#target: &'a DbTarget<'a>,
    pub r#compatible_versions: &'a [&'a Binding<'a>],
    pub r#operations: &'a [&'a DbImportOperation<'a>],
    pub r#exclusions: &'a [&'a DbOmission<'a>],
    pub r#authority_scope: &'a BoundDocument<'a>,
    pub r#migration_policy: &'a Binding<'a>,
}

/// Wire constant: 'regen.db.import-plan/1'
#[derive(Clone, Copy, Debug)]
pub struct DbImportPlanFormat;
constant_wire_string!(DbImportPlanFormat, "regen.db.import-plan/1");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbImportReceipt<'a> {
    pub r#format: DbImportReceiptFormat,
    pub r#plan: &'a ArtifactRef<'a>,
    pub r#request_id: &'a Id<'a>,
    pub r#input_sha256: &'a Digest<'a>,
    pub r#target: &'a DbTarget<'a>,
    pub r#disposition: DbImportReceiptDisposition,
    pub r#commit_observation: &'a [&'a ArtifactRef<'a>],
    pub r#post_target: Option<&'a DbTarget<'a>>,
    pub r#recapture: Option<&'a ArtifactRef<'a>>,
    pub r#verification: Option<&'a ArtifactRef<'a>>,
    pub r#diagnostics: &'a [&'a Diagnostic<'a>],
}

/// Wire constant: 'regen.db.import-receipt/1'
#[derive(Clone, Copy, Debug)]
pub struct DbImportReceiptFormat;
constant_wire_string!(DbImportReceiptFormat, "regen.db.import-receipt/1");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbImportReceiptDisposition {
    /// Wire: rejected
    #[serde(rename = "rejected")]
    Rejected,
    /// Wire: conflict
    #[serde(rename = "conflict")]
    Conflict,
    /// Wire: committed
    #[serde(rename = "committed")]
    Committed,
    /// Wire: unresolved
    #[serde(rename = "unresolved")]
    Unresolved,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbVerification<'a> {
    pub r#format: DbVerificationFormat,
    pub r#profile: &'a DbProfile,
    pub r#codec_policy: &'a Binding<'a>,
    pub r#assurance: &'a AssuranceReport<'a>,
    pub r#cases: &'a [&'a ArtifactRef<'a>],
    pub r#losses: &'a [&'a DbOmission<'a>],
}

/// Wire constant: 'regen.db.verification/1'
#[derive(Clone, Copy, Debug)]
pub struct DbVerificationFormat;
constant_wire_string!(DbVerificationFormat, "regen.db.verification/1");

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbGitBlob<'a> {
    pub r#path: &'a Path<'a>,
    pub r#git_oid: &'a str,
    pub r#sha256: &'a Digest<'a>,
    pub r#bytes: u64,
    pub r#change: DbGitBlobChange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbGitBlobChange {
    /// Wire: add
    #[serde(rename = "add")]
    Add,
    /// Wire: modify
    #[serde(rename = "modify")]
    Modify,
    /// Wire: delete
    #[serde(rename = "delete")]
    Delete,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbGitExclusion<'a> {
    pub r#path: &'a Path<'a>,
    pub r#reason: &'a Text<'a>,
}

/// Closed object; schema and relational admission are mandatory.
#[derive(Debug, serde::Serialize)]
pub struct DbGitCheck<'a> {
    pub r#format: DbGitCheckFormat,
    pub r#staged_blobs: &'a [&'a DbGitBlob<'a>],
    pub r#checker: &'a Implementation<'a>,
    pub r#config: &'a BoundDocument<'a>,
    pub r#schemas: &'a [&'a Binding<'a>],
    pub r#codec_verifications: &'a [&'a ArtifactRef<'a>],
    pub r#exclusions: &'a [&'a DbGitExclusion<'a>],
    pub r#diagnostics: &'a [&'a Diagnostic<'a>],
    pub r#obligation: DbGitCheckObligation,
    pub r#no_source_write_observation: &'a ArtifactRef<'a>,
}

/// Wire constant: 'regen.db.git-check/1'
#[derive(Clone, Copy, Debug)]
pub struct DbGitCheckFormat;
constant_wire_string!(DbGitCheckFormat, "regen.db.git-check/1");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DbGitCheckObligation {
    /// Wire: satisfied
    #[serde(rename = "satisfied")]
    Satisfied,
    /// Wire: unsatisfied
    #[serde(rename = "unsatisfied")]
    Unsatisfied,
    /// Wire: not_evaluated
    #[serde(rename = "not_evaluated")]
    NotEvaluated,
}
