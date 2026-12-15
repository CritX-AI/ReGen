// SPDX-License-Identifier: Apache-2.0
//! The embedding supplies the dump codecs; this crate does not depend on `regen-db`.
use crate::{
    Profile,
    rules::{Adapter, HeldBy, SPELLING, value},
};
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
use Profile::{Json, SqlPg, SqlSqlite, Toml};

const HELD: &[HeldBy] = &[HeldBy {
    test: "dump_commands",
    file: "crates/regen-cli/tests/sql.rs",
    corpus: "typed form, plain rows with their mapping and plain SQL dumps",
}];
const fn table(id: &'static str, source: Profile, target: Profile) -> Adapter {
    const DOCUMENT_RULES: &[crate::rules::Rule] =
        &[value(&[], &[]), SPELLING[0], SPELLING[1], SPELLING[2]];
    Adapter {
        id,
        source,
        target,
        rules: DOCUMENT_RULES,
        round_trip: None,
        held_by: HELD,
    }
}
macro_rules! pairs {
    ($($(#[$doc:meta])* $id:ident = $mode:literal: $(($from:ident, $to:ident)),+;)+) => {
        $($(#[$doc])* pub const $id: &str = $mode;)+
        /// Every dump conversion: mode, source and target. The first listed for a pair is its default.
        pub const PAIRS: &[(&str, Profile, Profile)] = &[$($(($id, $from, $to)),+),+];
        pub(crate) const TABLES: &[Adapter] = &[table("same-profile", SqlPg, SqlPg), table("same-profile", SqlSqlite, SqlSqlite), $($(table($id, $from, $to)),+),+];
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
    /// The typed JSON form back to a dump, the default: no mapping, no type inference.
    FROM_TYPED = "json-typed-to-sql": (Json, SqlPg), (Json, SqlSqlite);
    /// Plain JSON rows to a dump, with the table mapping given by `--mapping`.
    FROM_ROWS = "json-rows-to-sql": (Json, SqlPg), (Json, SqlSqlite);
    /// A PostgreSQL dump to a SQLite dump by the named type rules.
    TO_SQLITE = "sql-pg-to-sqlite": (SqlPg, SqlSqlite);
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
