// SPDX-License-Identifier: Apache-2.0
//! A declaration selects the adapter, not its resources or evidence policy. In particular,
//! two modes with the same endpoints can need different models and different file access.
use crate::Profile;

#[cfg(feature = "json")]
pub mod chain;
#[cfg(any(feature = "json", kani))]
pub mod formal;

/// The adapter's working model for a plain conversion. A source tree belongs to its
/// own parser; it need not have an equivalent in any other profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Model {
    JsonEvents,
    SourceTree,
    Records,
    SqlTables,
    CommonmarkEvents,
    AsciidocEvents,
    RstBlocks,
    HtmlFragment,
    XmlEvents,
    XmlTree,
    XhtmlDocument,
    RequirementsView,
    SysmlGraph,
    WorkloadSpec,
}

/// How the command converts an opened file without evidence. The provider and inline
/// callers have their own retention bounds, even when they use the same adapter.
#[derive(Clone, Copy, Debug)]
pub enum Plain {
    Buffered,
    #[cfg(feature = "jsonl")]
    Records(crate::StreamingConversion),
    #[cfg(feature = "sql")]
    SqlSort,
}

impl Plain {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Buffered => "buffered",
            #[cfg(feature = "jsonl")]
            Self::Records(_) => "record-stream",
            #[cfg(feature = "sql")]
            Self::SqlSort => "sql-sort",
        }
    }
}

/// One exact registry entry. Discovery includes declarations for missing features so
/// callers can explain unsupported selections. Only [`Route::plain`] yields a file path.
#[derive(Clone, Copy, Debug)]
pub struct Route {
    key: (&'static str, Profile, Profile),
    model: Model,
}

impl Route {
    /// Every installed profile has a normalization route.
    #[must_use]
    pub fn normalization(profile: Profile) -> Option<Self> {
        Some(Self::data(("same-profile", profile, profile)))
    }

    /// Checked modes in registry order. The first entry for distinct endpoints is
    /// their default. Equal endpoints require a name to override normalization.
    pub fn checked() -> impl Iterator<Item = Self> {
        crate::data_conversions().copied().map(Self::data).chain(
            crate::REQUIREMENTS_CONVERSIONS.iter().map(|&key| Self {
                key,
                model: Model::RequirementsView,
            }),
        )
    }

    /// Resolve an explicit checked mode or the default. `same-profile` is the
    /// implicit normalization, not a name accepted by `--conversion`.
    #[must_use]
    pub fn select(named: Option<&str>, source: Profile, target: Profile) -> Option<Self> {
        if named.is_none() && source == target {
            return Self::normalization(source);
        }
        Self::checked().find(|route| {
            let (mode, from, to) = route.key;
            source == from && target == to && named.is_none_or(|name| name == mode)
        })
    }

    // Only called on data registry entries and normalizations. In particular, a
    // table-to-requirements entry never acquires the direct record writer here.
    fn data(key: (&'static str, Profile, Profile)) -> Self {
        use Profile::{
            AsciiDoc, CommonMark, Csv, Html, Json, Jsonl, NeedsJson, Reqif, Rst, RstNeeds, SqlPg,
            SqlSqlite, Sysml, SysmlJson, Toml, TomlFrontmatter, Tsv, Xhtml, Xml, Yaml,
            YamlFrontmatter,
        };
        let model = match (key.1, key.2) {
            (SqlPg | SqlSqlite, _) | (_, SqlPg | SqlSqlite) => Model::SqlTables,
            (p, q)
                if crate::is_foundation(p)
                    || crate::is_foundation(q)
                    || crate::is_cert(p)
                    || crate::is_cert(q) =>
            {
                Model::SourceTree
            }
            (p, q) if crate::is_workload(p) || crate::is_workload(q) => Model::WorkloadSpec,
            (Csv | Tsv | Jsonl, Toml) => Model::SourceTree,
            (Csv, Html) | (Html, Csv) => Model::HtmlFragment,
            (RstNeeds, Csv) | (Csv, RstNeeds) => Model::RequirementsView,
            (Json, Json) => Model::JsonEvents,
            (Json, Xml) => Model::XmlTree,
            (Json, YamlFrontmatter | TomlFrontmatter) => Model::CommonmarkEvents,
            (Json | Yaml | Toml, _) => Model::SourceTree,
            (Jsonl | Csv | Tsv, _) => Model::Records,
            (Rst, AsciiDoc | CommonMark | Html) => Model::RstBlocks,
            (AsciiDoc, _) => Model::AsciidocEvents,
            (CommonMark | YamlFrontmatter | TomlFrontmatter, _) => Model::CommonmarkEvents,
            (Html, _) => Model::HtmlFragment,
            (Xml, _) => Model::XmlEvents,
            (Xhtml, _) => Model::XhtmlDocument,
            // Normalization checks the view but writes the original element graph.
            (SysmlJson, _) => Model::SysmlGraph,
            (Reqif | Rst | RstNeeds | NeedsJson | Sysml, _) => Model::RequirementsView,
            _ => Model::WorkloadSpec,
        };
        Self { key, model }
    }

    #[must_use]
    pub const fn key(self) -> (&'static str, Profile, Profile) {
        self.key
    }

    #[must_use]
    pub const fn model(self) -> Model {
        self.model
    }

    /// A compiled route still requires the embedding's reader, mapping and loss
    /// resources where applicable. These are checked by the selected adapter.
    #[must_use]
    pub fn plain(self) -> Option<Plain> {
        let (mode, source, target) = self.key;
        if !source.available()
            || !target.available()
            || (self.model == Model::RequirementsView && !cfg!(feature = "requirements"))
            || (self.model == Model::WorkloadSpec && !cfg!(feature = "workload"))
            || (mode == "reqif-to-needs-config" && !cfg!(feature = "rst"))
        {
            return None;
        }
        match self.model {
            #[cfg(feature = "jsonl")]
            Model::Records => Some(Plain::Records(crate::StreamingConversion {
                source,
                target,
            })),
            #[cfg(feature = "sql")]
            Model::SqlTables if source != Profile::Csv && target != Profile::Csv => {
                Some(Plain::SqlSort)
            }
            _ => Some(Plain::Buffered),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Profile::{Csv, Html, Json, Jsonl, Reqif, SqlPg, Toml, Xml, Yaml};

    #[test]
    fn only_a_declared_triple_can_select_a_writer() {
        assert!(Route::select(None, Json, Csv).is_some());
        for (named, source, target) in [
            (Some("html-to-commonmark-checked"), Html, Html),
            (None, Xml, Yaml),
            (Some("same-profile"), Json, Json),
            (Some("jsonl-to-json-checked"), Csv, Json),
            (Some("json-to-xml-checked"), Xml, Json),
            (Some("csv-table-to-requirements"), Csv, Jsonl),
            (Some("sql-to-json-rows"), SqlPg, Toml),
        ] {
            assert!(Route::select(named, source, target).is_none());
        }
        #[cfg(feature = "jsonl")]
        assert!(crate::StreamingConversion::select("same-profile", Jsonl, Json).is_none());
    }

    #[test]
    fn file_paths_require_the_adapter_as_well_as_both_readers() {
        for (mode, source, target, path) in [
            (
                "csv-to-json-checked",
                Csv,
                Json,
                cfg!(feature = "csv").then_some("record-stream"),
            ),
            (
                "html-to-xhtml-checked",
                Html,
                Profile::Xhtml,
                cfg!(all(feature = "html-convert", feature = "xhtml")).then_some("buffered"),
            ),
            (
                "xhtml-to-html-checked",
                Profile::Xhtml,
                Html,
                cfg!(all(feature = "html-convert", feature = "xhtml")).then_some("buffered"),
            ),
            (
                "jsonl-to-json-checked",
                Jsonl,
                Json,
                cfg!(feature = "jsonl").then_some("record-stream"),
            ),
            (
                "json-records-to-requirements",
                Json,
                Json,
                cfg!(feature = "requirements").then_some("buffered"),
            ),
            (
                "reqif-to-needs-config",
                Reqif,
                Toml,
                cfg!(all(feature = "reqif", feature = "rst")).then_some("buffered"),
            ),
        ] {
            let route = Route::select(Some(mode), source, target);
            assert!(route.is_some(), "{mode}");
            assert_eq!(
                route.and_then(Route::plain).map(Plain::name),
                path,
                "{mode}"
            );
        }
    }
}
