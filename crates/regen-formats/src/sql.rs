// SPDX-License-Identifier: Apache-2.0
//! The embedding supplies the dump codecs; this crate does not depend on `regen-db`.
use crate::Profile;
#[cfg(feature = "sql")]
use crate::rules::{Adapter, HeldBy, SPELLING, value};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

pub trait Codec: std::fmt::Debug {
    /// # Errors
    /// Returns the native reader's admission or capacity error.
    fn validate(
        &self,
        profile: Profile,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()>;
    /// # Errors
    /// Returns the native codec's admission, projection or output error.
    fn convert(
        &self,
        pair: (Profile, Profile),
        mode: &str,
        bytes: &[u8],
        options: Options<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>>;
    /// Scan and sort an opened input before handing its output to the host.
    /// The host calls the supplied writer once inside its atomic stage and
    /// checks that the opened file is unchanged before installing it.
    ///
    /// # Errors
    /// The inner result carries conversion refusals; the outer result carries host failures.
    fn convert_stream<R: std::io::Read + std::io::Seek, T>(
        &self,
        route: (&str, Profile, Profile),
        input: (&mut R, u64),
        options: Options<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        install: impl FnOnce(
            &R,
            Box<dyn FnOnce(&mut dyn std::io::Write) -> Result<()> + '_>,
        ) -> Result<Result<T>>,
    ) -> Result<Result<T>>
    where
        Self: Sized;
    /// Compare carried schema and rows without recording a conversion.
    ///
    /// # Errors
    /// Refuses a non-dump profile or inadmissible input.
    fn equal(
        &self,
        profile: Profile,
        left: &[u8],
        right: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool>;
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Options<'a> {
    pub tables: Option<&'a [u8]>,
    pub strict: bool,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Context<'a> {
    pub codec: Option<&'a dyn Codec>,
    pub options: Options<'a>,
}
impl Context<'_> {
    pub(crate) fn reader(&self) -> Result<&dyn Codec> {
        self.codec
            .ok_or_else(|| Error::missing("supply the SQL dump codec with the format context"))
    }
    pub(crate) fn convert(
        &self,
        pair: (Profile, Profile),
        mode: &str,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        self.reader()?
            .convert(pair, mode, bytes, self.options, limits, cancel)
    }
}
/// The conversion policy contract of a dump route, bound only where a dump is an endpoint;
/// every other route binds `CONVERSION_SCHEMA_BYTES`, unchanged by this feature.
pub const CONVERSION_SCHEMA_BYTES: &[u8] = crate::SQL_CONVERSION_SCHEMA_BYTES;
pub const CONVERSION_SCHEMA_ID: &str = "urn:regen:formats:sql-conversion:1";
/// The conversion contract of a route: the dump one where either profile is a dump.
#[must_use]
pub fn conversion_schema(source: Profile, target: Profile) -> (&'static str, &'static [u8]) {
    if is_dump(source) || is_dump(target) {
        (CONVERSION_SCHEMA_ID, CONVERSION_SCHEMA_BYTES)
    } else {
        (
            "urn:regen:formats:conversion:1",
            crate::CONVERSION_SCHEMA_BYTES,
        )
    }
}
/// The largest table mapping a dump conversion reads: the size of the schema it describes.
pub const MAPPING_BYTES: u64 = 8 << 20;
#[must_use]
pub const fn is_dump(p: Profile) -> bool {
    matches!(p, SqlPg | SqlSqlite)
}
use Profile::{Csv, Json, SqlPg, SqlSqlite, Toml};

#[cfg(feature = "sql")]
const HELD: &[HeldBy] = &[HeldBy {
    test: "dump_commands",
    file: "crates/regen-cli/tests/sql.rs",
    corpus: "typed form, plain rows with their mapping and plain SQL dumps",
}];
#[cfg(feature = "sql")]
const fn table_with_trip(
    id: &'static str,
    source: Profile,
    target: Profile,
    round_trip: Option<crate::rules::RoundTrip>,
) -> Adapter {
    const DOCUMENT_RULES: &[crate::rules::Rule] =
        &[value(&[], &[]), SPELLING[0], SPELLING[1], SPELLING[2]];
    Adapter {
        id,
        source,
        target,
        rules: DOCUMENT_RULES,
        round_trip,
        held_by: HELD,
    }
}
#[cfg(feature = "sql")]
macro_rules! sql_round_trip {
    ("sql-to-json-typed") => {
        Some(crate::rules::RoundTrip {
            inverse: "json-typed-to-sql",
            preformatted: "document-values",
            otherwise: "document-values",
            except: "",
        })
    };
    ("json-typed-to-sql") => {
        Some(crate::rules::RoundTrip {
            inverse: "sql-to-json-typed",
            preformatted: "bytes",
            otherwise: "json-values",
            except: "",
        })
    };
    ("sql-to-toml-typed") => {
        Some(crate::rules::RoundTrip {
            inverse: "toml-to-sql-typed",
            preformatted: "document-values",
            otherwise: "document-values",
            except: "",
        })
    };
    ("toml-to-sql-typed") => {
        Some(crate::rules::RoundTrip {
            inverse: "sql-to-toml-typed",
            preformatted: "toml-values",
            otherwise: "toml-values",
            except: "",
        })
    };
    ("csv-to-sql") => {
        Some(crate::rules::RoundTrip {
            inverse: "sql-to-csv",
            preformatted: "bytes",
            otherwise: "csv-values",
            except: "",
        })
    };
    ("sql-to-csv") => {
        None
    };
    ("sql-to-json-rows") => {
        None
    };
    ("sql-to-toml-mapping") => {
        None
    };
    ("json-rows-to-sql") => {
        None
    };
    ("sql-pg-to-sqlite") => {
        None
    };
    ("sql-pg-to-sqlite-explicit-keys") => {
        None
    };
    ("sql-sqlite-to-pg") => {
        None
    };
}
macro_rules! pairs {
    ($($(#[$doc:meta])* $id:ident = $mode:tt: $(($from:ident, $to:ident)),+;)+) => {
        $($(#[$doc])* pub const $id: &str = $mode;)+
        /// Every dump conversion: mode, source and target. The first listed for a pair is its default.
        pub const PAIRS: &[(&str, Profile, Profile)] = &[$($(($id, $from, $to)),+),+];
#[cfg(feature = "sql")]
        pub(crate) const TABLES: &[Adapter] = &[
            table_with_trip("same-profile", SqlPg, SqlPg, None),
            table_with_trip("same-profile", SqlSqlite, SqlSqlite, None),
            $($(table_with_trip($mode, $from, $to, sql_round_trip!($mode))),+),+
        ];
    };
}
// The names of the dump conversions, in one table: renaming one is one edit here.
pairs!(
    /// A dump to its typed JSON form (`regen.db.typed-dump/1`), the default: exact.
    TYPED = "sql-to-json-typed": (SqlPg, Json), (SqlSqlite, Json);
    /// A dump to plain JSON rows, an array of objects per table.
    ROWS = "sql-to-json-rows": (SqlPg, Json), (SqlSqlite, Json);
    /// A dump to the TOML table mapping that reads its plain rows back.
    MAPPING = "sql-to-toml-mapping": (SqlPg, Toml), (SqlSqlite, Toml);
    /// A dump to its typed TOML form (`regen.db.typed-dump/1`): exact, invertible via `toml-to-sql-typed`.
    TYPED_TOML = "sql-to-toml-typed": (SqlPg, Toml), (SqlSqlite, Toml);
    /// The typed JSON form back to a dump, the default: no mapping, no type inference.
    FROM_TYPED = "json-typed-to-sql": (Json, SqlPg), (Json, SqlSqlite);
    /// Plain JSON rows to a dump, with the table mapping given by `--mapping`.
    FROM_ROWS = "json-rows-to-sql": (Json, SqlPg), (Json, SqlSqlite);
    /// The typed TOML form back to a dump, the default for TOML: no mapping, no type inference.
    FROM_TYPED_TOML = "toml-to-sql-typed": (Toml, SqlPg), (Toml, SqlSqlite);
    /// A single table in statement order, without type inference.
    CSV = "sql-to-csv": (SqlPg, Csv), (SqlSqlite, Csv);
    /// One records table with non-null text columns.
    FROM_CSV = "csv-to-sql": (Csv, SqlPg), (Csv, SqlSqlite);
    /// PostgreSQL integers become SQLite `INTEGER` columns by default.
    TO_SQLITE = "sql-pg-to-sqlite": (SqlPg, SqlSqlite);
    /// PostgreSQL integers become SQLite `INT` columns so inserts must supply primary keys.
    TO_SQLITE_EXPLICIT_KEYS = "sql-pg-to-sqlite-explicit-keys": (SqlPg, SqlSqlite);
    /// A SQLite dump to a PostgreSQL dump by the named type rules.
    TO_PG = "sql-sqlite-to-pg": (SqlSqlite, SqlPg);
);

#[cfg(test)]
mod tests {
    /// The names live in one table: the dump contract's modes are exactly those of `PAIRS`
    /// and `same-profile`, and a dump route binds that contract.
    #[test]
    fn the_contract_names_the_pairs() -> serde_json::Result<()> {
        let schema: serde_json::Value = serde_json::from_slice(super::CONVERSION_SCHEMA_BYTES)?;
        let mut modes: Vec<&str> = schema
            .pointer("/properties/mode/enum")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .collect();
        modes.sort_unstable();
        let mut named: Vec<&str> = super::PAIRS.iter().map(|(mode, ..)| *mode).collect();
        named.push("same-profile");
        named.sort_unstable();
        named.dedup();
        assert_eq!(modes, named);
        assert_eq!(
            super::conversion_schema(super::SqlPg, super::Json).0,
            super::CONVERSION_SCHEMA_ID
        );
        assert_eq!(super::MAPPING_BYTES, 8 << 20);
        Ok(())
    }
}
