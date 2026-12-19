// SPDX-License-Identifier: Apache-2.0
//! Borrowed views over original mapping inputs. Compact encodings never replace
//! the retained source report bytes or introduce a second native value model.
use super::units;
use crate::json::{Document, Kind, Node};
use regen_core::{
    ArtifactStorage, Error, Result,
    contracts::*,
    unit_identity::{self, OccurrenceRef, UnitId},
};
use std::collections::BTreeMap;

struct Header {
    owner: ArtifactStorage,
    version: String,
    identity: String,
}
pub(super) struct UnitMetadata {
    header: Option<Header>,
    ids: Vec<UnitId>,
}
#[derive(Clone, Copy)]
pub(super) struct UnitView<'a> {
    node: &'a Node<'a>,
    compact: Option<(&'a Header, &'a UnitId)>,
}
fn bad(message: &str) -> Error {
    Error::invalid("mapping_inventory", message)
}
fn same(left: &UnitRef<'_>, right: &UnitRef<'_>) -> bool {
    left.id.0 == right.id.0
        && left.universe == right.universe
        && left.universe_version.0 == right.universe_version.0
        && left.occurrence.0 == right.occurrence.0
        && left.path.len() == right.path.len()
        && left.path.iter().zip(right.path).all(|(a, b)| a.0 == b.0)
        && match (left.span, right.span) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.artifact_id.0 == b.artifact_id.0
                    && a.sha256.0 == b.sha256.0
                    && a.start == b.start
                    && a.end == b.end
            }
            _ => false,
        }
}
fn alias_matches(owner: &ArtifactStorage, alias: &ArtifactRef<'_>) -> Result<bool> {
    owner.validate()?;
    owner.with_view(|original| {
        let projected = ArtifactStorage::from_view(&ArtifactRef {
            role: alias.role,
            display_name: None,
            ..*original
        })?;
        Ok(projected.matches(alias))
    })
}
impl UnitMetadata {
    pub(super) fn inspect(
        root: &Node<'_>,
        bytes: &[u8],
        alias: &ArtifactRef<'_>,
        limits: &Limits,
    ) -> Result<Self> {
        let rows = root.array()?;
        if rows
            .first()
            .is_some_and(|row| matches!(row.kind, Kind::String(_)))
        {
            if rows.len() < 3 {
                return Err(bad("compact source header is incomplete"));
            }
            rows[0].constant("regen.source-units.compact/2")?;
            let owner: ArtifactStorage = serde_json::from_slice(&bytes[rows[1].span.clone()])
                .map_err(|_| bad("compact owner is not a closed ArtifactRef"))?;
            if !alias_matches(&owner, alias)? {
                return Err(bad("compact owner differs from actual mapping input"));
            }
            let version = rows[2].string()?;
            if version != crate::source::UNIVERSE_VERSION {
                return Err(bad("unsupported compact unit universe version"));
            }
            let count = rows.len() - 3;
            if (count as u64).saturating_mul(size_of::<UnitId>() as u64) > limits.memory_bytes / 16
            {
                return Err(crate::source::exceeded(
                    "memory_bytes",
                    "compact native unit identity index",
                    (count as u64).saturating_mul(size_of::<UnitId>() as u64),
                    limits.memory_bytes / 16,
                    regen_core::Quantity::Bytes,
                ));
            }
            let identity = unit_identity::artifact_identity(owner.id(), owner.digest(), version);
            Ok(Self {
                header: Some(Header {
                    owner,
                    version: version.into(),
                    identity,
                }),
                ids: Vec::with_capacity(count),
            })
        } else {
            Ok(Self {
                header: None,
                ids: Vec::new(),
            })
        }
    }
    pub(super) fn rows<'a>(&self, root: &'a Node<'a>) -> Result<&'a [Node<'a>]> {
        let rows = root.array()?;
        Ok(if self.header.is_some() {
            &rows[3..]
        } else {
            rows
        })
    }
    pub(super) fn verify(&mut self, row: &Node<'_>, actual: &UnitRef<'_>) -> Result<bool> {
        if let Some(header) = &self.header {
            let (id, equal) = compact_unit(row, header, None, |unit| Ok(same(unit, actual)))?;
            if equal {
                self.ids.push(id);
            }
            Ok(equal)
        } else {
            units::matches(row, actual)
        }
    }
    fn view<'a>(&'a self, row: &'a Node<'a>, index: usize) -> Result<UnitView<'a>> {
        Ok(UnitView {
            node: row,
            compact: match &self.header {
                Some(header) => Some((
                    header,
                    self.ids
                        .get(index)
                        .ok_or_else(|| bad("native compact identity was not verified"))?,
                )),
                None => None,
            },
        })
    }
}
fn compact_unit<T>(
    row: &Node<'_>,
    header: &Header,
    cached: Option<&UnitId>,
    visit: impl FnOnce(&UnitRef<'_>) -> Result<T>,
) -> Result<(UnitId, T)> {
    let fields = row.array()?;
    if fields.len() != 4 {
        return Err(bad("compact unit tuple cardinality"));
    }
    let universe = unit_identity::universe_from_code(fields[0].integer(5)? as u8)
        .ok_or_else(|| bad("compact universe code"))?;
    let occurrence = Count(fields[1].integer(9_007_199_254_740_991)?);
    let interval = if matches!(fields[2].kind, Kind::Null) {
        None
    } else {
        let pair = fields[2].array()?;
        if pair.len() != 2 {
            return Err(bad("compact span cardinality"));
        }
        let start = pair[0].integer(header.owner.len())?;
        let end = pair[1].integer(header.owner.len())?;
        if start > end {
            return Err(bad("compact span order"));
        }
        Some((start, end))
    };
    let path = fields[3].array()?;
    if path.len() > 64 {
        return Err(crate::source::exceeded(
            "depth",
            "compact unit path",
            path.len() as u64,
            64,
            regen_core::Quantity::Levels,
        ));
    }
    let mut texts = [const { Text("") }; 64];
    for (text, node) in texts.iter_mut().zip(path) {
        *text = Text(node.string()?);
    }
    let id = cached.copied().unwrap_or_else(|| {
        unit_identity::unit_id(
            &header.identity,
            universe,
            occurrence.0,
            interval,
            texts[..path.len()].iter().map(|text| text.0),
        )
    });
    let identifier = Id(id.as_str());
    let version = Version(&header.version);
    let artifact = Id(header.owner.id());
    let digest = Digest(header.owner.digest());
    let span = interval.map(|(start, end)| Span {
        artifact_id: &artifact,
        sha256: &digest,
        start,
        end,
    });
    let mut references = [&Text(""); 64];
    for (reference, text) in references.iter_mut().zip(&texts).take(path.len()) {
        *reference = text;
    }
    crate::source::referenced();
    let value = visit(&UnitRef {
        id: &identifier,
        universe: &universe,
        universe_version: &version,
        span: span.as_ref(),
        occurrence: &occurrence,
        path: &references[..path.len()],
    })?;
    Ok((id, value))
}
impl<'a> UnitView<'a> {
    pub(super) fn id(self) -> Result<&'a str> {
        match self.compact {
            Some((_, id)) => Ok(id.as_str()),
            None => self.node.field("id")?.string(),
        }
    }
    pub(super) fn with_view<T>(self, visit: impl FnOnce(&UnitRef<'_>) -> Result<T>) -> Result<T> {
        match self.compact {
            Some((header, id)) => {
                compact_unit(self.node, header, Some(id), visit).map(|(_, value)| value)
            }
            None => units::with_unit(self.node, visit),
        }
    }
    pub(super) fn matches(self, actual: &UnitRef<'_>) -> Result<bool> {
        self.with_view(|expected| Ok(same(expected, actual)))
    }
    fn key(self, owner: &'a str) -> Result<(&'a str, &'a str, Universe, u64)> {
        let (universe, occurrence) =
            self.with_view(|unit| Ok((*unit.universe, unit.occurrence.0)))?;
        let version = match self.compact {
            Some((header, _)) => header.version.as_str(),
            None => self.node.field("universe_version")?.string()?,
        };
        Ok((owner, version, universe, occurrence))
    }
}
pub(super) struct Index<'a> {
    ids: BTreeMap<&'a str, (usize, UnitView<'a>)>,
    occurrences: BTreeMap<(&'a str, &'a str, Universe, u64), (usize, UnitView<'a>)>,
}
impl<'a> Index<'a> {
    pub(super) fn new(
        reports: &'a [Document<'a>],
        metadata: &'a [UnitMetadata],
        owners: &'a [&'a ArtifactRef<'a>],
        limits: &Limits,
    ) -> Result<Self> {
        if reports.len() != metadata.len() || reports.len() != owners.len() {
            return Err(bad("mapping inventory metadata count"));
        }
        let mut result = Self {
            ids: BTreeMap::new(),
            occurrences: BTreeMap::new(),
        };
        for (index, (report, metadata)) in reports.iter().zip(metadata).enumerate() {
            for (ordinal, row) in metadata.rows(report.root())?.iter().enumerate() {
                if result.ids.len() as u64 + 1 > limits.units {
                    return Err(crate::source::exceeded(
                        "units",
                        "native mapping unit indexes",
                        result.ids.len() as u64 + 1,
                        limits.units,
                        regen_core::Quantity::Records,
                    ));
                }
                if (result.ids.len() as u64).saturating_mul(512) > limits.memory_bytes / 8 {
                    return Err(crate::source::exceeded(
                        "memory_bytes",
                        "native mapping unit indexes",
                        (result.ids.len() as u64).saturating_mul(512),
                        limits.memory_bytes / 8,
                        regen_core::Quantity::Bytes,
                    ));
                }
                let unit = metadata.view(row, ordinal)?;
                if result.ids.insert(unit.id()?, (index, unit)).is_some()
                    || result
                        .occurrences
                        .insert(unit.key(owners[index].id.0)?, (index, unit))
                        .is_some()
                {
                    return Err(bad(
                        "unit ID or occurrence collides across independent ledgers",
                    ));
                }
            }
        }
        Ok(result)
    }
    pub(super) fn len(&self) -> usize {
        self.ids.len()
    }
    fn id(&self, id: &str) -> Result<(usize, UnitView<'a>)> {
        self.ids
            .get(id)
            .copied()
            .ok_or_else(|| bad("unit is outside independent ledger"))
    }
    fn reference(
        &self,
        node: &Node<'_>,
        owners: &[ArtifactStorage],
        version: &str,
    ) -> Result<(usize, UnitView<'a>)> {
        use serde::Deserialize;
        let reference = OccurrenceRef::deserialize(serde::de::value::StrDeserializer::<
            serde::de::value::Error,
        >::new(node.string()?))
        .map_err(|_| bad("invalid canonical occurrence reference"))?;
        let owner = owners
            .get(reference.owner)
            .ok_or_else(|| bad("occurrence owner outside exact dictionary"))?;
        self.occurrences
            .get(&(
                owner.id(),
                version,
                reference.universe,
                reference.occurrence,
            ))
            .copied()
            .ok_or_else(|| bad("occurrence is outside independent ledger"))
    }
}
struct Dictionaries<'a> {
    version: &'a str,
    sources: Vec<ArtifactStorage>,
    outputs: Vec<ArtifactStorage>,
    reasons: &'a [Node<'a>],
}
pub(super) struct Dispositions<'a> {
    rows: &'a [Node<'a>],
    dictionaries: Option<Dictionaries<'a>>,
}
fn dictionary(
    node: &Node<'_>,
    bytes: &[u8],
    aliases: &[&ArtifactRef<'_>],
) -> Result<Vec<ArtifactStorage>> {
    let entries = node.array()?;
    if entries.len() > 1024 {
        return Err(crate::source::exceeded(
            "owners",
            "mapping occurrence owners",
            entries.len() as u64,
            1024,
            regen_core::Quantity::Records,
        ));
    }
    let mut owners = Vec::with_capacity(entries.len());
    let mut ids = std::collections::BTreeSet::new();
    for entry in entries {
        let owner: ArtifactStorage = serde_json::from_slice(&bytes[entry.span.clone()])
            .map_err(|_| bad("invalid disposition artifact owner"))?;
        let actual = aliases
            .iter()
            .find(|alias| alias.id.0 == owner.id())
            .ok_or_else(|| bad("unknown disposition artifact owner"))?;
        if !ids.insert(owner.id().to_owned()) || !alias_matches(&owner, actual)? {
            return Err(bad("duplicate or rebound disposition artifact owner"));
        }
        owners.push(owner);
    }
    Ok(owners)
}
impl<'a> Dispositions<'a> {
    pub(super) fn new(
        root: &'a Node<'a>,
        bytes: &[u8],
        sources: &[&ArtifactRef<'_>],
        outputs: &[&ArtifactRef<'_>],
    ) -> Result<Self> {
        let rows = root.array()?;
        if rows
            .first()
            .is_some_and(|row| matches!(row.kind, Kind::String(_)))
        {
            if rows.len() < 5 {
                return Err(bad("compact disposition dictionaries missing"));
            }
            rows[0].constant("regen.dispositions.compact/2")?;
            let version = rows[1].string()?;
            if version != crate::source::UNIVERSE_VERSION {
                return Err(bad("unsupported compact disposition version"));
            }
            let reasons = rows[4].array()?;
            if reasons.is_empty() || reasons.len() > 4096 {
                return Err(bad("compact reason dictionary count"));
            }
            for reason in reasons {
                reason.string()?;
            }
            Ok(Self {
                rows: &rows[5..],
                dictionaries: Some(Dictionaries {
                    version,
                    sources: dictionary(&rows[2], bytes, sources)?,
                    outputs: dictionary(&rows[3], bytes, outputs)?,
                    reasons,
                }),
            })
        } else {
            Ok(Self {
                rows,
                dictionaries: None,
            })
        }
    }
    pub(super) fn rows(&'a self) -> impl Iterator<Item = Result<Record<'a>>> + 'a {
        self.rows.iter().map(move |node| {
            if self.dictionaries.is_some() {
                if node.array()?.len() != 5 {
                    return Err(bad("compact disposition tuple count"));
                }
            } else {
                node.closed(&["unit", "disposition", "outputs", "policy", "reason"])?;
            }
            let record = Record {
                node,
                dictionaries: self.dictionaries.as_ref(),
            };
            record.reason()?;
            Ok(record)
        })
    }
}
#[derive(Clone, Copy)]
pub(super) struct Record<'a> {
    node: &'a Node<'a>,
    dictionaries: Option<&'a Dictionaries<'a>>,
}
impl<'a> Record<'a> {
    pub(super) fn source(self, index: &Index<'a>) -> Result<(usize, UnitView<'a>, UnitView<'a>)> {
        if let Some(dict) = self.dictionaries {
            let (owner, unit) =
                index.reference(&self.node.array()?[0], &dict.sources, dict.version)?;
            Ok((owner, unit, unit))
        } else {
            let unit = UnitView {
                node: self.node.field("unit")?,
                compact: None,
            };
            let (owner, expected) = index.id(unit.id()?)?;
            Ok((owner, unit, expected))
        }
    }
    pub(super) fn disposition(self) -> Result<&'a str> {
        if self.dictionaries.is_some() {
            self.node.array()?[1].string()
        } else {
            self.node.field("disposition")?.string()
        }
    }
    pub(super) fn targets(self) -> Result<&'a [Node<'a>]> {
        if self.dictionaries.is_some() {
            self.node.array()?[2].array()
        } else {
            self.node.field("outputs")?.array()
        }
    }
    pub(super) fn target(
        self,
        node: &'a Node<'a>,
        index: &Index<'a>,
    ) -> Result<(usize, UnitView<'a>, UnitView<'a>)> {
        if let Some(dict) = self.dictionaries {
            let (owner, unit) = index.reference(node, &dict.outputs, dict.version)?;
            Ok((owner, unit, unit))
        } else {
            let unit = UnitView {
                node,
                compact: None,
            };
            let (owner, expected) = index.id(unit.id()?)?;
            Ok((owner, unit, expected))
        }
    }
    pub(super) fn policy(self) -> Result<&'a Node<'a>> {
        if self.dictionaries.is_some() {
            Ok(&self.node.array()?[3])
        } else {
            self.node.field("policy")
        }
    }
    fn reason(self) -> Result<&'a str> {
        let reason = if let Some(dict) = self.dictionaries {
            let index = self.node.array()?[4].integer(4095)? as usize;
            dict.reasons
                .get(index)
                .ok_or_else(|| bad("compact reason index outside exact dictionary"))?
                .string()?
        } else {
            self.node.field("reason")?.string()?
        };
        if reason.is_empty() {
            return Err(bad("empty disposition reason"));
        }
        Ok(reason)
    }
    pub(super) fn write_checked_exclusion(
        self,
        unit: &UnitRef<'_>,
        bytes: &mut Vec<u8>,
        maximum: u64,
    ) -> Result<()> {
        if self.dictionaries.is_none() {
            return crate::json::Value::Source(self.node).write_json(bytes, maximum);
        }
        let node = self.policy()?;
        node.closed(&["id", "version", "sha256"])?;
        let id = Id(node.field("id")?.string()?);
        let version = Version(node.field("version")?.string()?);
        let digest = Digest(node.field("sha256")?.string()?);
        let policy = Binding {
            id: &id,
            version: &version,
            sha256: &digest,
        };
        let record = DispositionRecord {
            unit,
            disposition: DispositionRecordDisposition::Excluded,
            outputs: &[],
            policy: Some(&policy),
            reason: &Text(self.reason()?),
        };
        struct Append<'a> {
            bytes: &'a mut Vec<u8>,
            maximum: u64,
        }
        impl std::io::Write for Append<'_> {
            fn write(&mut self, part: &[u8]) -> std::io::Result<usize> {
                crate::source::append(self.bytes, part, self.maximum)
                    .map_err(std::io::Error::other)?;
                Ok(part.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        serde_json::to_writer(Append { bytes, maximum }, &record).map_err(|error| {
            std::io::Error::from(error)
                .downcast::<Error>()
                .unwrap_or_else(|_| {
                    Error::invalid(
                        "policy_disposition",
                        "cannot encode the checked policy disposition",
                    )
                })
        })
    }
}
