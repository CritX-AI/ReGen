// SPDX-License-Identifier: Apache-2.0
//! The payload rules a complete record must satisfy, checked once by the writer before it
//! packages the members and again by the reader before it admits them. Only the native
//! reports enumerate their pages, cases and checks: a ZIP manifest cannot witness its own omissions.
use super::{Record, Run, invalid, write::charge};
use crate::{Result, capacity::RUN_BYTES, capacity::SiteCapacity, compact};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One logical member as both sides see it: in record order, with its computed digest.
pub(super) struct Listed<'a> {
    pub stage: &'a str,
    pub role: &'a str,
    pub path: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
}
/// The writer's spool and the reader's private copy expose the same members.
pub(super) trait Payloads {
    fn count(&self) -> usize;
    fn listed(&self, i: usize) -> Listed<'_>;
    /// The member with exactly this path.
    fn find(&self, path: &str) -> Option<usize>;
    /// The exact logical bytes. The caller has charged them.
    fn load(&mut self, i: usize) -> Result<Vec<u8>>;
    /// Working memory already held by the caller.
    fn working(&self) -> u64;
    fn capacity(&self) -> SiteCapacity;
}

/// The control admission both sides charge before the first byte of the archive: the raw
/// directory (entries including the manifest, and the sum of their name lengths), the reader's
/// bootstrap of the run under the bounded capacity, and the parsed run and manifest. Returns
/// the working memory the payload checks start from.
/// # Errors
/// `limit_exceeded` naming the charge, the attempted size, the limit and the remedy.
pub(super) fn control_admission(
    cap: SiteCapacity,
    entries: u64,
    names: u64,
    run: u64,
    manifest: u64,
) -> Result<u64> {
    let bounded = SiteCapacity::BoundedV1;
    let base = 4 * 1024 * 1024 + entries * 256 + names;
    charge(
        "directory working memory",
        base,
        bounded.memory_bytes(),
        None,
    )?;
    charge(
        "control working memory",
        base + 2 * run,
        bounded.memory_bytes(),
        Some(bounded),
    )?;
    let control = base + 12 * run;
    charge("run working memory", control, cap.memory_bytes(), Some(cap))?;
    charge(
        "control working memory",
        control + 12 * manifest,
        cap.memory_bytes(),
        Some(cap),
    )?;
    Ok(control + 8 * manifest)
}
/// The compressed size of one report stream, and of a site's reports together, both sides
/// charge per member: the reader from the directory, the writer as it compresses.
/// # Errors
/// `limit_exceeded` naming the role or the site family.
pub(super) fn report_charge(
    role: &str,
    packed: u64,
    site: &mut u64,
    cap: SiteCapacity,
) -> Result<()> {
    if !matches!(
        role,
        "primary" | "product" | "native-input" | "converted-output"
    ) {
        charge(role, packed, cap.report_bytes(), Some(cap))?;
    }
    if matches!(role, "site-report" | "page-report") {
        let total = *site + packed;
        charge(
            "site and page reports",
            total,
            cap.report_bytes(),
            Some(cap),
        )?;
        *site = total;
    }
    Ok(())
}
pub(super) fn index(p: &impl Payloads, path: &str) -> Result<usize> {
    p.find(path)
        .ok_or_else(|| invalid("no member with that exact path; list the record first"))
}
fn qualify(stage: &str, key: &str) -> String {
    if stage == "main" {
        key.into()
    } else {
        format!("{stage}/{key}")
    }
}

/// The shared checks beyond the layout, which the writer runs before it writes and the reader
/// after it has checked the members against their rows. One belongs to the guaranteed list:
/// each check's observation pointer resolves, in a document read strictly, to the stated
/// outcome. The rest are checked without a guarantee: a format validator's node that lists the
/// check; a round trip's forward, inverse and selected preformat stages, each with a row of
/// role `output-inventory` at its `format-inventory.json`; a retained member against the run's
/// bindings of its role in its stage, a converted output against its stage's one `primary`
/// binding row; and the rules that interpret other members' content (a receipt's identities and
/// bindings, report populations, compact rows). The reader refuses what they find, and their
/// silence is not a statement about the record.
/// # Errors
/// The first payload that the contract refuses, or exhausted working memory.
pub(super) fn verify(p: &mut impl Payloads, run: &Run, record: Record<'_>) -> Result<()> {
    let destinations = checks(p, run, record)?;
    populations(p, run)?;
    for i in 0..p.count() {
        if p.listed(i).role == "source-unit-table" {
            let stage = p.listed(i).stage.to_owned();
            with_stage(
                p,
                i,
                true,
                true,
                |tables, dispositions, provenance, limits| {
                    let invocation =
                        compact::validate_stage(tables, dispositions, provenance, limits)?;
                    stage_bindings(run, &stage, tables, &invocation)
                },
            )?;
        }
    }
    // Last, so that a member's own content is judged first; still before admission.
    retained(p, run, &destinations)
}
/// A retained member must be the one its stage's own records bind. The run binds artifacts of
/// the member's role in the member's stage (a native receipt's inventory entries and the
/// manifest's outputs are among them), and the member has the length and digest of one of
/// them; a measurement stage's converted output is its stage's one primary output, at the
/// destination its stage's evaluation used (`destinations`, per stage, from the format receipt).
/// A member that matches only its own manifest row, or whose role the run binds nowhere in its
/// stage, is refused: no retained member escapes the comparison.
fn retained(
    p: &impl Payloads,
    run: &Run,
    destinations: &BTreeMap<String, Option<String>>,
) -> Result<()> {
    // Per role and stage: the number of binding rows, and their identities.
    let mut bound = BTreeMap::<(&str, &str), (usize, BTreeSet<(Option<u64>, &str)>)>::new();
    for b in &run.bindings {
        let (rows, identities) = bound
            .entry((b.role.as_str(), super::write::key_stage(&b.key)))
            .or_default();
        *rows += 1;
        identities.insert((b.bytes, b.sha256.as_str()));
    }
    for i in 0..p.count() {
        let m = p.listed(i);
        let role = match m.role {
            "manifest" if m.path == "manifest.json" && m.stage == "main" => continue,
            "run" | "native-observation" => continue,
            "converted-output" => "primary",
            role => role,
        };
        let Some((rows, identities)) = bound.get(&(role, m.stage)) else {
            if m.role == "converted-output" {
                return Err(invalid(
                    "a converted output has no primary binding in its stage",
                ));
            }
            return Err(invalid(&format!(
                "retained {} {} has no binding of its role in its stage",
                m.role, m.path
            )));
        };
        if m.role == "converted-output" && *rows != 1 {
            return Err(invalid(
                "a converted output needs exactly one primary binding in its stage",
            ));
        }
        // The converted output is the file its stage's evaluation wrote, under the destination
        // that evaluation used: a record states no other path for it.
        if m.role == "converted-output" {
            let path = if m.stage == "main" {
                m.path
            } else {
                m.path
                    .strip_prefix(m.stage)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .unwrap_or_default()
            };
            if destinations.get(m.stage).and_then(Option::as_deref) != Some(path) {
                return Err(invalid(
                    "a converted output is not at its stage's native destination",
                ));
            }
            if m.stage == "forward"
                && matches!(
                    run.operation.as_str(),
                    "regen.measure" | "regen.measure-time" | "regen.explore"
                )
                && run.selection.parameters.destination.as_deref() != Some(path)
            {
                return Err(invalid(
                    "the selected destination differs from the forward receipt",
                ));
            }
        }
        if !identities.contains(&(Some(m.bytes), m.sha256)) {
            return Err(invalid(&format!(
                "retained {} {} differs from its stage's binding",
                m.role, m.path
            )));
        }
    }
    Ok(())
}

/// Parse a bounded native document after charging its bytes and its tree.
/// The private keys by which `serde_json` (with its `arbitrary_precision` and `raw_value`
/// features) reads an object as a number or parses a string again as JSON.
const RESERVED_KEYS: [&str; 2] = [
    "$serde_json::private::Number",
    "$serde_json::private::RawValue",
];
/// Refuse an object key that names one of the library's private keys, after unescaping, so that
/// a document read into a generic value is the literal one: no object becomes a number and no
/// string is parsed again. A lexical pass over the bytes; the parse that follows judges the rest.
pub(super) fn reserved_keys(bytes: &[u8], what: &str) -> Result<()> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i) != Some(&b'"') {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < bytes.len() && bytes.get(i) != Some(&b'"') {
            i += if bytes.get(i) == Some(&b'\\') { 2 } else { 1 };
        }
        let end = (i + 1).min(bytes.len());
        i = end;
        let next = bytes
            .get(end..)
            .and_then(|rest| rest.iter().find(|b| !b.is_ascii_whitespace()));
        // A key is a string followed by a colon; an escaped marker is at most six bytes a
        // character, so a longer token cannot spell one.
        if next == Some(&b':')
            && end - start <= 6 * 31 + 2
            && let Ok(key) =
                serde_json::from_slice::<String>(bytes.get(start..end).unwrap_or_default())
            && RESERVED_KEYS.contains(&key.as_str())
        {
            return Err(invalid(&format!(
                "{what} uses the reserved serde key {key}"
            )));
        }
    }
    Ok(())
}
pub(super) fn document(p: &mut impl Payloads, i: usize, strict: bool) -> Result<Value> {
    let len = p.listed(i).bytes;
    let cap = p.capacity();
    charge(
        "native document working memory",
        p.working() + len * 2,
        cap.memory_bytes(),
        Some(cap),
    )?;
    let bytes = p.load(i)?;
    // Bound the tree before serde allocates it. Strings are charged by bytes;
    // punctuation outside strings bounds the number of array and map entries.
    let mut quoted = false;
    let mut escaped = false;
    let mut nodes = 1u64;
    for &c in &bytes {
        if escaped {
            escaped = false;
        } else if quoted && c == b'\\' {
            escaped = true;
        } else if c == b'"' {
            quoted = !quoted;
        } else if !quoted && matches!(c, b'[' | b'{' | b',' | b':') {
            nodes += 1;
        }
    }
    charge(
        "native document working memory",
        p.working() + len * 4 + nodes * 256,
        cap.memory_bytes(),
        Some(cap),
    )?;
    reserved_keys(&bytes, p.listed(i).role)?;
    if strict {
        unique_names(&bytes)?;
    }
    serde_json::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))
}
/// Refuse an object with a repeated name anywhere in a document a check's pointer is followed
/// into, so that the pointer resolves to exactly one value (RFC 6901). Names compare after
/// unescaping.
fn unique_names(bytes: &[u8]) -> Result<()> {
    use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
    struct Unique;
    impl<'de> DeserializeSeed<'de> for Unique {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
            d.deserialize_any(self)
        }
    }
    impl<'de> Visitor<'de> for Unique {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON value")
        }
        fn visit_bool<E>(self, _: bool) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_i64<E>(self, _: i64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_u64<E>(self, _: u64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_f64<E>(self, _: f64) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_str<E>(self, _: &str) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_unit<E>(self) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            while a.next_element_seed(Unique)?.is_some() {}
            Ok(())
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            let mut names = BTreeSet::new();
            while let Some(name) = a.next_key::<String>()? {
                if !names.insert(name) {
                    return Err(A::Error::custom(
                        "repeated object name in a followed native observation",
                    ));
                }
                a.next_value_seed(Unique)?;
            }
            Ok(())
        }
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    Unique
        .deserialize(&mut de)
        .and_then(|()| de.end())
        .map_err(|e| invalid(&e.to_string()))
}

/// Charge the working memory required to validate a compact stage.
pub(super) fn compact_admission(working: u64, sum: u64, cap: SiteCapacity) -> Result<()> {
    charge(
        "compact working memory",
        working.saturating_add(sum.saturating_mul(12)),
        cap.memory_bytes(),
        Some(cap),
    )
}

/// Load one stage's unit tables (and, if asked, its dispositions and provenance) after charging them.
pub(super) fn with_stage<P: Payloads, T>(
    p: &mut P,
    i: usize,
    dispositions: bool,
    provenance: bool,
    f: impl FnOnce(&compact::Tables<'_>, &[u8], &[u8], &crate::contracts::Limits) -> Result<T>,
) -> Result<T> {
    let stage = p.listed(i).stage.to_owned();
    let mut indices = [0; 4];
    let mut sum = 0;
    for (slot, name) in indices.iter_mut().zip([
        "format-source-units.json",
        "format-output-units.json",
        "format-dispositions.json",
        "format-provenance.json",
    ]) {
        *slot = index(p, &qualify(&stage, name))?;
        if (name != "format-dispositions.json" || dispositions)
            && (name != "format-provenance.json" || provenance)
        {
            sum += p.listed(*slot).bytes;
        }
    }
    let cap = p.capacity();
    compact_admission(p.working(), sum, cap)?;
    let [source, output, d, pr] = indices;
    let source = p.load(source)?;
    let output = p.load(output)?;
    let d = if dispositions { p.load(d)? } else { Vec::new() };
    let pr = if provenance { p.load(pr)? } else { Vec::new() };
    let mut limits = cap.format_limits();
    limits.report_bytes = RUN_BYTES;
    let tables = compact::Tables::parse(&source, &output, &limits)?;
    f(&tables, &d, &pr, &limits)
}

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("missing native identity field"))
}
fn items<'a>(v: &'a Value, key: &str) -> Result<&'a [Value]> {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid("missing native population"))
}
fn binding<'a>(run: &'a Run, role: &str, key: &str) -> Result<&'a super::Binding> {
    run.bindings
        .binary_search_by(|b| b.identity().cmp(&(role, key)))
        .ok()
        .and_then(|i| run.bindings.get(i))
        .ok_or_else(|| invalid(&format!("unbound native identity {role} {key}")))
}
fn artifact<'a>(run: &'a Run, stage: &str, v: &Value) -> Result<&'a super::Binding> {
    let b = binding(run, text(v, "role")?, &qualify(stage, text(v, "id")?))?;
    if b.bytes != v.get("bytes").and_then(Value::as_u64)
        || Some(b.sha256.as_str()) != v.get("sha256").and_then(Value::as_str)
    {
        return Err(invalid("native closure mismatch"));
    }
    Ok(b)
}
fn identities(stage: &str, v: &Value, run: &Run) -> Result<()> {
    match v {
        Value::Array(values) => {
            for child in values {
                identities(stage, child, run)?;
            }
        }
        Value::Object(object) => {
            if object.contains_key("id")
                && object.contains_key("bytes")
                && object.contains_key("role")
                && object.contains_key("sha256")
            {
                artifact(run, stage, v)?;
            }
            if let (Some(id), Some(version), Some(digest)) = (
                v.get("id").and_then(Value::as_str),
                v.get("version").and_then(Value::as_str),
                v.get("sha256").and_then(Value::as_str),
            ) {
                if id.starts_with("urn:regen:contract:common:") {
                    validate_common_binding(id, version, digest)?;
                }
                let key = format!("{id}@{version}");
                if binding(run, "identity", &qualify(stage, &key))
                    .or_else(|_| binding(run, "identity", &key))?
                    .sha256
                    != digest
                {
                    return Err(invalid("native profile or policy identity"));
                }
            }
            for child in object.values() {
                identities(stage, child, run)?;
            }
        }
        _ => (),
    }
    Ok(())
}

pub(super) fn validate_common_binding(id: &str, version: &str, digest: &str) -> Result<()> {
    use crate::contracts::{Binding, Digest, Id, Version};
    crate::CommonContract::from_binding(&Binding {
        id: &Id(id),
        version: &Version(version),
        sha256: &Digest(digest),
    })?;
    Ok(())
}
/// The bindings of every implementation a native receipt names, its nodes' and those inside
/// its policies and validators alike: package and descriptor digests, and a runtime closure's
/// length and digest where the receipt states them.
fn adapters(stage: &str, v: &Value, run: &Run) -> Result<()> {
    match v {
        Value::Array(values) => values
            .iter()
            .try_for_each(|child| adapters(stage, child, run)),
        Value::Object(object) => {
            if let Some(adapter) = object.get("adapter_id").and_then(Value::as_str) {
                let key = format!("{adapter}@{}", text(v, "version")?);
                let bound = |role: &str| {
                    binding(run, role, &qualify(stage, &key)).or_else(|_| binding(run, role, &key))
                };
                for (role, k) in [
                    ("implementation", "package_sha256"),
                    ("descriptor", "descriptor_sha256"),
                ] {
                    if bound(role)?.sha256 != text(v, k)? {
                        return Err(invalid("native implementation identity"));
                    }
                }
                let closure = match (
                    object.get("runtime_closure"),
                    object.get("runtime_closure_sha256"),
                ) {
                    (Some(c), _) => Some((
                        c.get("sha256").and_then(Value::as_str),
                        c.get("bytes").and_then(Value::as_u64),
                        true,
                    )),
                    (None, Some(digest)) => Some((digest.as_str(), None, false)),
                    (None, None) => None,
                };
                if let Some((digest, bytes, sized)) = closure {
                    let b = bound("runtime-closure")?;
                    if Some(b.sha256.as_str()) != digest || (sized && b.bytes != bytes) {
                        return Err(invalid("native runtime closure mismatch"));
                    }
                }
            }
            object
                .values()
                .try_for_each(|child| adapters(stage, child, run))
        }
        _ => Ok(()),
    }
}
/// `unretained` receives the inventory entries of a direct conversion that are no manifest
/// output, each to be retained as a member of the stage.
fn format_receipt(
    stage: &str,
    doc: &Value,
    run: &Run,
    record: Record<'_>,
    path: &str,
    unretained: &mut Vec<(String, Option<u64>, String)>,
) -> Result<Vec<Vec<id::Id>>> {
    identities(stage, doc, run)?;
    adapters(stage, doc, run)?;
    let mut index = Vec::new();
    for node in items(&doc["plan"], "nodes")? {
        if binding(run, "resource-set", &qualify(stage, text(node, "id")?))?.sha256
            != text(&node["resources"], "closure_sha256")?
        {
            return Err(invalid("native resource closure mismatch"));
        }
    }
    let direct =
        matches!(run.operation.as_str(), "regen.convert" | "regen.normalize") && stage == "main";
    // The checks of a node run once a node; a direct conversion's receipt has exactly one, so none is skipped.
    if direct && items(doc, "nodes")?.len() != 1 {
        return Err(invalid(
            "a direct conversion's receipt has exactly one node",
        ));
    }
    for node in items(doc, "nodes")? {
        let implm = &node["implementation"];
        let key = format!("{}@{}", text(implm, "adapter_id")?, text(implm, "version")?);
        for (role, k) in [
            ("implementation", "package_sha256"),
            ("descriptor", "descriptor_sha256"),
        ] {
            if binding(run, role, &qualify(stage, &key))
                .or_else(|_| binding(run, role, &key))?
                .sha256
                != text(implm, k)?
            {
                return Err(invalid("native implementation identity"));
            }
        }
        if let Some(closure) = implm.get("runtime_closure") {
            let b = binding(run, "runtime-closure", &qualify(stage, &key))
                .or_else(|_| binding(run, "runtime-closure", &key))?;
            if Some(b.sha256.as_str()) != closure.get("sha256").and_then(Value::as_str)
                || b.bytes != closure.get("bytes").and_then(Value::as_u64)
            {
                return Err(invalid("native runtime closure mismatch"));
            }
        }
        if direct
            && node.pointer("/limits/memory_bytes").and_then(Value::as_u64)
                != Some(crate::capacity::run_capacity(&run.selection.capacity)?.memory_bytes())
        {
            return Err(invalid("native capacity mismatch"));
        }
        let mut ids = Vec::new();
        for v in items(node, "format_validators")? {
            let id = text(v, "id")?;
            ids.push(id.to_owned());
            let role = text(v, "role")?;
            let key = qualify(stage, id);
            let check = run
                .checks
                .binary_search_by(|c| (c.stage.as_str(), c.id.as_str()).cmp(&(stage, id)))
                .ok()
                .and_then(|i| run.checks.get(i))
                .ok_or_else(|| invalid("native selection missing a format validator"))?;
            if check.checker[0] != role
                || check.checker[1] != key
                || check.observation.as_ref().is_none_or(|o| o.path != path)
            {
                return Err(invalid("native checker key"));
            }
        }
        index.push(id::Id::sorted(ids));
        if direct
            && (record.producer.version != text(implm, "version")?
                || record.producer.sha256 != text(implm, "package_sha256")?)
            && text(implm, "adapter_id")?.starts_with("regen-formats-")
        {
            return Err(invalid("producer identity"));
        }
    }
    if direct {
        direct_bindings(stage, doc, run, record, unretained)?;
    }
    Ok(index)
}
/// A receipt node's validator identifier. Its text is private to this module: every
/// comparison with it, whether a search or a scan, goes through a comparison the tests count.
mod id {
    use std::cmp::Ordering;
    pub(super) struct Id(String);
    impl Id {
        /// The identifiers in byte order, sorted once without counting.
        pub(super) fn sorted(mut ids: Vec<String>) -> Vec<Self> {
            ids.sort_unstable();
            ids.into_iter().map(Self).collect()
        }
        pub(super) fn cmp_str(&self, other: &str) -> Ordering {
            #[cfg(test)]
            super::tests::PROBES.with(|n| n.set(n.get() + 1));
            self.0.as_str().cmp(other)
        }
    }
    impl PartialEq<str> for Id {
        fn eq(&self, other: &str) -> bool {
            self.cmp_str(other).is_eq()
        }
    }
}
/// Whether a validator check's pointer names `/nodes/N/format_validity` of a receipt node
/// that lists the check. `index` holds each node's validator identifiers, sorted once; a
/// lookup is a binary search in that node's list.
fn validator_target(index: &[Vec<id::Id>], pointer: &str, id: &str) -> bool {
    pointer
        .strip_prefix("/nodes/")
        .and_then(|rest| rest.strip_suffix("/format_validity"))
        .filter(|n| n == &"0" || !n.starts_with('0'))
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| index.get(n))
        .is_some_and(|ids| ids.binary_search_by(|probe| probe.cmp_str(id)).is_ok())
}
/// A direct conversion's receipt names the parameters, inputs and outputs the run binds. Its
/// outputs are what the run installed: every inventory entry is a run binding of the same
/// identity, every manifest output is one of these entries, the `primary` entry is a manifest
/// output, and an entry that is no manifest output is retained (left in `unretained` for the
/// caller, which sees the members).
fn direct_bindings(
    stage: &str,
    doc: &Value,
    run: &Run,
    record: Record<'_>,
    unretained: &mut Vec<(String, Option<u64>, String)>,
) -> Result<()> {
    let p = &run.selection.parameters;
    let convenience = &doc["convenience"];
    for (name, slot) in [
        ("conversion", &p.conversion),
        ("source_format", &p.source_format),
        ("target_format", &p.target_format),
        ("destination", &p.destination),
        ("request_id", &p.request_id),
    ] {
        if convenience.get(name).and_then(Value::as_str) != slot.as_deref() {
            return Err(invalid("parameter mismatch"));
        }
    }
    for source in items(&doc["plan"], "inputs")? {
        let b = artifact(run, stage, source)?;
        if !record.inputs.contains(b) {
            return Err(invalid("native input binding"));
        }
    }
    let mut entries = Vec::new();
    for e in items(&doc["inventory"], "entries")? {
        let b = artifact(run, stage, &e["artifact"])?;
        let output = record.outputs.contains(b);
        if b.role == "primary" && !output {
            return Err(invalid(
                "the native primary output is not a manifest output",
            ));
        }
        if !output {
            unretained.push((b.role.clone(), b.bytes, b.sha256.clone()));
        }
        entries.push(b);
    }
    if record.outputs.iter().any(|o| !entries.contains(&o)) {
        return Err(invalid("native output binding"));
    }
    // Rule 4 from the side of the outputs, whatever the inventory omits: exactly one output of role `primary`,
    // and it is the inventory's one `primary` entry.
    let primaries: Vec<&super::Binding> = record
        .outputs
        .iter()
        .filter(|o| o.role == "primary")
        .collect();
    let [primary] = primaries.as_slice() else {
        return Err(invalid(
            "a direct conversion has exactly one primary manifest output",
        ));
    };
    if entries.iter().filter(|b| b.role == "primary").count() != 1 || !entries.contains(primary) {
        return Err(invalid(
            "the primary manifest output is not the native inventory's primary entry",
        ));
    }
    if !p.options.iter().flatten().any(|[n, _]| n == "source") {
        return Err(invalid("missing effective source option"));
    }
    for [name, value] in p.options.iter().flatten() {
        let [role, key]: [String; 2] = serde_json::from_str(value)
            .map_err(|e| invalid(&format!("file option requires a binding identity: {e}")))?;
        let b = binding(run, &role, &key)?;
        if !record.inputs.contains(b) || (name == "source" && role != "source") {
            return Err(invalid("effective option does not identify its input"));
        }
    }
    Ok(())
}
fn stage_bindings(run: &Run, stage: &str, t: &compact::Tables<'_>, invocation: &str) -> Result<()> {
    for owner in [t.source.owner(), t.output.owner()] {
        let b = binding(run, owner.role(), &qualify(stage, owner.id()))?;
        if b.bytes != Some(owner.len()) || b.sha256 != owner.digest() {
            return Err(invalid("unit table artifact differs from stage binding"));
        }
    }
    // The invocation must be bound to this very stage: a key of bare `main` has no stage
    // prefix, and a key of another stage never satisfies this one.
    let start = run
        .bindings
        .partition_point(|b| b.identity() < ("invocation", ""));
    if !run
        .bindings
        .get(start..)
        .unwrap_or_default()
        .iter()
        .take_while(|b| b.role == "invocation")
        .any(|b| b.sha256 == invocation && super::write::key_stage(&b.key) == stage)
    {
        return Err(invalid("unbound stage invocation"));
    }
    Ok(())
}
/// The value at a check's pointer is its outcome string, or an object whose `outcome` is
/// that string. A format validator's check instead points at `/nodes/N/format_validity`
/// of the native format receipt, at a node that lists the check, and has passed.
fn checks(
    p: &mut impl Payloads,
    run: &Run,
    record: Record<'_>,
) -> Result<BTreeMap<String, Option<String>>> {
    let mut refs = BTreeMap::<&str, Vec<_>>::new();
    for c in &run.checks {
        if let Some(o) = &c.observation {
            refs.entry(&o.path).or_default().push((c, o));
        }
    }
    let mut receipts = BTreeSet::new();
    // Each stage's native destination of its primary output, as its format receipt states it.
    let mut destinations = BTreeMap::<String, Option<String>>::new();
    for i in 0..p.count() {
        if p.listed(i).role != "native-observation" {
            continue;
        }
        let doc = document(p, i, refs.contains_key(p.listed(i).path))?;
        let m = p.listed(i);
        let format = doc.get("nodes").is_some()
            && doc.pointer("/plan/format").and_then(Value::as_str) == Some("regen.build-plan/1");
        let mut unretained = Vec::new();
        let index = if format {
            receipts.insert(m.stage.to_owned());
            destinations.insert(
                m.stage.to_owned(),
                doc.get("destinations")
                    .and_then(Value::as_array)
                    .and_then(|listed| {
                        listed.iter().find(|d| {
                            d.get("artifact_id").and_then(Value::as_str) == Some("result")
                        })
                    })
                    .and_then(|d| d.get("relative_path").and_then(Value::as_str))
                    .map(str::to_owned),
            );
            format_receipt(m.stage, &doc, run, record, m.path, &mut unretained)?
        } else {
            Vec::new()
        };
        let stage = m.stage.to_owned();
        for (role, bytes, sha256) in unretained {
            if !(0..p.count()).any(|j| {
                let r = p.listed(j);
                r.stage == stage && r.role == role && Some(r.bytes) == bytes && r.sha256 == sha256
            }) {
                return Err(invalid(&format!(
                    "the native inventory entry {role} is neither a manifest output nor a retained member"
                )));
            }
        }
        for &(c, o) in refs.get(m.path).into_iter().flatten() {
            let target = doc
                .pointer(&o.pointer)
                .ok_or_else(|| invalid("bad pointer into native observation"))?;
            if c.checker[0] == "format-validator" && format {
                let ok = validator_target(&index, &o.pointer, &c.id);
                if !ok
                    || target.as_str()
                        != Some("actual_inputs_and_outputs_checked_by_registered_parser")
                    || c.outcome != "passed"
                {
                    return Err(invalid("native result"));
                }
            } else if target
                .get("outcome")
                .and_then(Value::as_str)
                .or_else(|| target.as_str())
                != Some(c.outcome.as_str())
            {
                return Err(invalid("native result"));
            }
        }
    }
    if matches!(run.operation.as_str(), "regen.convert" | "regen.normalize")
        && !receipts.contains("main")
    {
        return Err(invalid("missing native format observation"));
    }
    Ok(destinations)
}
/// Per-stage page-report and offline-packet counts and the case metrics, counted in one pass.
struct Counts {
    stages: BTreeMap<String, (usize, usize)>,
    case_metrics: usize,
}
impl Counts {
    fn of(p: &impl Payloads) -> Self {
        let mut stages = BTreeMap::<String, (usize, usize)>::new();
        let mut case_metrics = 0;
        for j in 0..p.count() {
            let m = p.listed(j);
            match m.role {
                "page-report" => stages.entry(m.stage.to_owned()).or_default().0 += 1,
                "offline-packet" => stages.entry(m.stage.to_owned()).or_default().1 += 1,
                "member-metrics" => case_metrics += 1,
                _ => (),
            }
        }
        Self {
            stages,
            case_metrics,
        }
    }
    fn stage(&self, stage: &str) -> (usize, usize) {
        self.stages.get(stage).copied().unwrap_or_default()
    }
}
fn array<'a>(doc: &'a Value, key: &str) -> Result<&'a [Value]> {
    doc.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid("missing native report population"))
}
/// A site report names each page report by destination, length and digest, and whether it is offline.
fn site(p: &mut impl Payloads, i: usize, counts: &Counts, selected: Option<&str>) -> Result<()> {
    let doc = document(p, i, false)?;
    let reported = doc.pointer("/generation/capacity").and_then(Value::as_str);
    if selected.is_some() && selected != reported {
        return Err(invalid(
            "site report capacity differs from selection.site_capacity",
        ));
    }
    if let Some(id) = reported {
        use serde::Deserialize;
        let capacity = SiteCapacity::from_id(id)?;
        let declared = doc
            .pointer("/generation/limits")
            .ok_or_else(|| invalid(&format!("site report capacity {id}: missing limits")))?;
        let limits = crate::contracts::Limits::deserialize(declared)
            .map_err(|e| invalid(&format!("site report capacity {id}: {e}")))?;
        if limits != capacity.limits() {
            return Err(invalid(&format!("site report limits differ from {id}")));
        }
    }
    let stage = p.listed(i).stage;
    let pages = array(&doc, "page_reports")?;
    let mut claimed = BTreeSet::new();
    for page in pages {
        let name = page
            .pointer("/report/destination")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("missing page report reference"))?;
        let j = p
            .find(&qualify(stage, name))
            .ok_or_else(|| invalid("missing declared page report"))?;
        let m = p.listed(j);
        if m.stage != stage
            || m.role != "page-report"
            || !claimed.insert(j)
            || page
                .pointer("/report/artifact/bytes")
                .and_then(Value::as_u64)
                != Some(m.bytes)
            || page
                .pointer("/report/artifact/sha256")
                .and_then(Value::as_str)
                != Some(m.sha256)
        {
            return Err(invalid("page report identity or population mismatch"));
        }
    }
    let (count, packets) = counts.stage(stage);
    if count != pages.len()
        || packets != usize::from(doc.get("mode").and_then(Value::as_str) == Some("offline"))
    {
        return Err(invalid("site page or offline packet population mismatch"));
    }
    Ok(())
}
/// Whether a case the set records as not read is one: no member of any stage under its case index, and no
/// source bound for it under its id.
fn unread(p: &impl Payloads, run: &Run, n: usize, case: &Value) -> bool {
    let prefix = format!("case/{n}/");
    let source = case
        .get("id")
        .and_then(Value::as_str)
        .map(|id| format!("cases/{id}/source"));
    !(0..p.count()).any(|j| p.listed(j).stage.starts_with(&prefix))
        && !run.bindings.iter().any(|b| {
            b.role == "source" && source.as_deref() == Some(b.key.as_str())
                || super::write::key_stage(&b.key).starts_with(&prefix)
        })
}
/// The run's option `name`, as its canonical JSON text.
fn option<'a>(run: &'a Run, name: &str) -> Option<&'a str> {
    run.selection
        .parameters
        .options
        .iter()
        .flatten()
        .find(|[key, _]| key == name)
        .map(|[_, value]| value.as_str())
}
/// Remove the selected, completed conversions from the observed set. Leftovers were not selected.
fn measurement_stages(
    actual: &mut BTreeSet<String>,
    prefix: &str,
    completed: bool,
    candidate: bool,
    inverse: bool,
    results: Option<&Value>,
) -> Result<()> {
    use super::ConversionOutcome::{Completed, NotAttempted, Refused};
    if completed && !candidate && !actual.remove(&format!("{prefix}forward")) {
        return Err(invalid(if prefix.is_empty() {
            "a completed measurement keeps its conversion's forward stage"
        } else {
            "a completed case keeps its conversion's forward stage"
        }));
    }
    if !inverse && results.is_none() {
        return Ok(());
    }
    let bad =
        || invalid("inverse_results must name the actual inverse and reconstruction outcomes");
    let results = results.filter(|_| inverse).ok_or_else(bad)?;
    let [back, again]: [super::ConversionOutcome; 2] = serde::Deserialize::deserialize(results)
        .map_err(|e| invalid(&format!("inverse_results: {e}")))?;
    if (back != NotAttempted) != completed
        || (again != NotAttempted) != (back == Completed && !candidate)
    {
        return Err(bad());
    }
    for (phase, result) in [("inverse", back), ("layer/1/forward", again)] {
        match result {
            Completed if !actual.remove(&format!("{prefix}{phase}")) => {
                return Err(invalid(&format!(
                    "missing completed conversion stage {prefix}{phase}"
                )));
            }
            Refused(code) if code.is_empty() => return Err(bad()),
            _ => {}
        }
    }
    Ok(())
}
/// A round trip's stages: `forward`, `inverse` and the selected `preformat`, each with its inventory, and no
/// other; none keeps a converted output, since the round trip delivers its outputs.
fn roundtrip_stages(p: &impl Payloads, run: &Run) -> Result<()> {
    let selected: Vec<&str> = ["forward", "inverse"]
        .into_iter()
        .chain(
            run.selection
                .parameters
                .options
                .iter()
                .flatten()
                .filter(|[k, v]| k == "preformat" && v != "false" && v != "\"none\"")
                .map(|_| "preformat"),
        )
        .collect();
    // The stages are the selected ones and no other; a round trip delivers its outputs, so no stage keeps one.
    for j in 0..p.count() {
        let m = p.listed(j);
        if m.stage != "main" && !selected.contains(&m.stage) {
            return Err(invalid("a roundtrip stage that was not selected"));
        }
        if m.role == "converted-output" {
            return Err(invalid(
                "a roundtrip delivers its outputs and keeps no converted output",
            ));
        }
    }
    for phase in selected {
        let at = p
            .find(&format!("{phase}/format-inventory.json"))
            .ok_or_else(|| invalid("missing selected roundtrip stage"))?;
        if p.listed(at).role != "output-inventory" {
            return Err(invalid(
                "a roundtrip stage holds its format inventory at format-inventory.json",
            ));
        }
    }
    Ok(())
}
fn selected(run: &Run, name: &str) -> Result<Option<Value>> {
    option(run, name)
        .map(|s| serde_json::from_str(s).map_err(|e| invalid(&e.to_string())))
        .transpose()
}
fn case_file(run: &Run, entry: &Value, id: &str, name: &str, present: bool) -> bool {
    let key = format!("cases/{id}/{name}");
    let reference = entry.get(name);
    run.bindings
        .binary_search_by(|b| b.identity().cmp(&("source", key.as_str())))
        .is_ok()
        == present
        && if present {
            reference.and_then(Value::as_array).is_some_and(|r| matches!(r.as_slice(), [role, bound] if role == "source" && bound.as_str() == Some(&key)))
        } else {
            reference.is_none()
        }
}
fn set_population(
    p: &mut impl Payloads,
    i: usize,
    run: &Run,
    case_metrics: usize,
    inverse: bool,
    actual: &mut BTreeSet<String>,
) -> Result<()> {
    let doc = document(p, i, true)?;
    let cases = array(&doc, "members")?;
    // A case that was measured names its record's digest; one that was not (its input
    // could not be read) names none, is `dependency_incomplete` and has no stage.
    let measured = cases
        .iter()
        .filter(|case| case.get("record_sha256").is_some_and(Value::is_string))
        .count();
    if doc.pointer("/population/cases").and_then(Value::as_u64) != Some(cases.len() as u64)
        || case_metrics != measured
    {
        return Err(invalid("measurement case population mismatch"));
    }
    // The cases as the run states them: one that names a source and no candidate runs its conversion.
    let stated = selected(run, "cases")?.ok_or_else(|| invalid("missing case selection"))?;
    let stated = stated
        .as_array()
        .filter(|entries| entries.len() == cases.len())
        .ok_or_else(|| invalid("case selection and set population differ"))?;
    for (n, (case, entry)) in cases.iter().zip(stated).enumerate() {
        let id = text(case, "id")?;
        let disposition = text(case, "disposition")?;
        if text(entry, "id")? != id {
            return Err(invalid("case selection and row identifiers differ"));
        }
        let path = format!("case/{n}/main/regen-metrics.json");
        match case.get("record_sha256") {
            Some(Value::String(digest)) => {
                let at = index(p, &path)?;
                let m = p.listed(at);
                if m.role != "member-metrics" || m.sha256 != digest {
                    return Err(invalid("case metrics role or digest mismatch"));
                }
                let member = document(p, at, true)?;
                if disposition == "dependency_incomplete"
                    || text(&member, "disposition")? != disposition
                    || text(&member, "id")? != id
                    || !case_file(run, entry, id, "source", true)
                    || !case_file(
                        run,
                        entry,
                        id,
                        "candidate",
                        entry.get("candidate").is_some(),
                    )
                {
                    return Err(invalid(
                        "attempted case selection, row and retained metrics disagree",
                    ));
                }
                measurement_stages(
                    actual,
                    &format!("case/{n}/"),
                    disposition == "completed",
                    entry.get("candidate").is_some(),
                    inverse,
                    entry.get("inverse_results"),
                )?;
            }
            None | Some(Value::Null)
                if case.get("disposition").and_then(Value::as_str)
                    == Some("dependency_incomplete")
                    && entry.get("source").is_none()
                    && entry.get("inverse_results").is_none()
                    && unread(p, run, n, case) => {}
            _ => {
                return Err(invalid(
                    "a set member without a record digest is an unread case with no metrics",
                ));
            }
        }
    }
    Ok(())
}
fn trace_stages(run: &Run, actual: &mut BTreeSet<String>, inverse: bool) -> Result<()> {
    if let Some(steps) = selected(run, "steps")? {
        for (n, step) in steps
            .as_array()
            .filter(|steps| !steps.is_empty())
            .ok_or_else(|| invalid("expected trace steps"))?
            .iter()
            .enumerate()
        {
            let stage = format!("layer/{n}/forward");
            if step.get("candidate").is_none() && !actual.remove(&stage) {
                return Err(invalid(&format!(
                    "missing completed conversion stage {stage}"
                )));
            }
        }
    } else {
        measurement_stages(
            actual,
            "",
            true,
            option(run, "candidate").is_some(),
            inverse,
            selected(run, "inverse_results")?.as_ref(),
        )?;
    }
    Ok(())
}
/// A metrics set counts its cases and names each case's metrics digest; roundtrip phases follow the selection.
/// A measurement that ran its conversion and completed keeps that conversion's stage, as each such case of a
/// set does: a record is refused for a stage that is missing as for one that is there without its members.
fn populations(p: &mut impl Payloads, run: &Run) -> Result<()> {
    if run.operation == "regen.roundtrip" {
        roundtrip_stages(p, run)?;
    }
    // Which population checks apply is decided by the operation and its effective variant,
    // before any report is read; a report of another operation was refused with the layout.
    let variant = super::write::generation(&run.operation, &run.selection.parameters)?;
    let sites = super::write::report_admitted(&run.operation, variant, "site-report", "main");
    let sets = run.operation == "regen.measure-set";
    let inverse = option(run, "inverse") == Some("true");
    let measuring = matches!(
        run.operation.as_str(),
        "regen.measure"
            | "regen.measure-time"
            | "regen.explore"
            | "regen.trace"
            | "regen.measure-set"
    );
    if measuring
        && !inverse
        && option(run, "candidate").is_some()
        && (0..p.count()).any(|j| p.listed(j).stage != "main")
    {
        return Err(invalid(
            "a supplied pair runs no conversion and has no stage beside main",
        ));
    }
    let mut actual = BTreeSet::new();
    if measuring {
        actual.extend(
            (0..p.count())
                .map(|i| p.listed(i))
                .filter(|m| m.role == "converted-output" && m.stage != "main")
                .map(|m| m.stage.to_owned()),
        );
    }
    if run.operation == "regen.trace" {
        trace_stages(run, &mut actual, inverse)?;
    }
    let counts = Counts::of(p);
    for i in 0..p.count() {
        let role = p.listed(i).role.to_owned();
        let applies = match role.as_str() {
            "site-report" => sites,
            "metrics-set" => sets,
            _ => true,
        };
        let measured_once = matches!(
            run.operation.as_str(),
            "regen.measure" | "regen.measure-time" | "regen.explore"
        );
        if !applies {
            return Err(invalid(&format!(
                "a {role} report does not belong to this operation and variant"
            )));
        }
        match role.as_str() {
            "site-report" => site(p, i, &counts, run.selection.site_capacity.as_deref())?,
            // A run of the conversion (a source, no supplied candidate) that completed has its forward stage.
            "metrics" if measured_once => {
                let doc = document(p, i, true)?;
                let completed = doc.get("disposition").and_then(Value::as_str) == Some("completed");
                if option(run, "source").is_some() && !completed {
                    return Err(invalid(
                        "a single measurement record requires a completed product",
                    ));
                }
                measurement_stages(
                    &mut actual,
                    "",
                    completed,
                    option(run, "candidate").is_some(),
                    inverse,
                    selected(run, "inverse_results")?.as_ref(),
                )?;
            }
            "metrics-set" => set_population(p, i, run, counts.case_metrics, inverse, &mut actual)?,
            _ => (),
        }
    }
    if measuring && !actual.is_empty() {
        return Err(invalid(
            "conversion stage was not selected or did not complete",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    /// Members in memory that count how often a member is looked at.
    struct Counting {
        rows: Vec<(String, &'static str, String, Vec<u8>, String)>,
        by_path: BTreeMap<String, usize>,
        looks: Cell<u64>,
    }
    impl Payloads for Counting {
        fn count(&self) -> usize {
            self.rows.len()
        }
        fn listed(&self, i: usize) -> Listed<'_> {
            self.looks.set(self.looks.get() + 1);
            let r = self.rows.get(i);
            Listed {
                stage: r.map_or("", |r| &r.0),
                role: r.map_or("", |r| r.1),
                path: r.map_or("", |r| &r.2),
                bytes: r.map_or(0, |r| r.3.len() as u64),
                sha256: r.map_or("", |r| &r.4),
            }
        }
        fn find(&self, path: &str) -> Option<usize> {
            self.by_path.get(path).copied()
        }
        fn load(&mut self, i: usize) -> Result<Vec<u8>> {
            self.rows
                .get(i)
                .map(|r| r.3.clone())
                .ok_or_else(|| invalid("member"))
        }
        fn working(&self) -> u64 {
            0
        }
        fn capacity(&self) -> SiteCapacity {
            SiteCapacity::BoundedV1
        }
    }
    thread_local! {
        /// Comparisons with a validator identifier, however a lookup makes them.
        pub(super) static PROBES: Cell<u64> = const { Cell::new(0) };
    }
    /// A format receipt with `nodes` nodes, the first with `validators` validators, and one
    /// selected check per validator, each pointing at `pointer_node`.
    fn receipt(nodes: usize, validators: usize, pointer_node: usize) -> Result<(Counting, Run)> {
        let json = |e: serde_json::Error| invalid(&e.to_string());
        let digest = crate::sha256(b"x");
        let ids: Vec<String> = (0..validators).map(|n| format!("v{n:06}")).collect();
        let doc = serde_json::json!({
            "plan": {"format": "regen.build-plan/1", "nodes": (0..nodes).map(|n| serde_json::json!(
                {"id": format!("n{n}"), "resources": {"closure_sha256": digest}})).collect::<Vec<_>>()},
            "nodes": (0..nodes).map(|n| serde_json::json!({
                "implementation": {"adapter_id": "a", "version": "1.0.0",
                    "package_sha256": digest, "descriptor_sha256": digest},
                "format_validity": "actual_inputs_and_outputs_checked_by_registered_parser",
                "format_validators": if n == 0 { ids.iter().map(|id| serde_json::json!(
                    {"id": id, "role": "format-validator"})).collect::<Vec<_>>() } else { vec![] },
            })).collect::<Vec<_>>(),
        });
        let body = serde_json::to_vec(&doc).map_err(json)?;
        let mut bindings = vec![
            serde_json::json!({"bytes":null,"key":"a@1.0.0","role":"descriptor","sha256":digest}),
            serde_json::json!({"bytes":null,"key":"a@1.0.0","role":"implementation","sha256":digest}),
        ];
        bindings.extend(ids.iter().map(|id| {
            serde_json::json!(
            {"bytes":1,"key":id,"role":"format-validator","sha256":digest})
        }));
        bindings.extend((0..nodes).map(|n| {
            serde_json::json!(
            {"bytes":null,"key":format!("n{n}"),"role":"resource-set","sha256":digest})
        }));
        bindings.sort_by_key(|b| {
            (
                b.get("role").and_then(Value::as_str).map(str::to_owned),
                b.get("key").and_then(Value::as_str).map(str::to_owned),
            )
        });
        let checks: Vec<_> = ids.iter().map(|id| serde_json::json!({"checker":["format-validator",id],
            "id":id,"observation":{"path":"native-observation.json",
            "pointer":format!("/nodes/{pointer_node}/format_validity")},"outcome":"passed","stage":"main"})).collect();
        let selected: Vec<_> = ids.iter().map(|id| ["main", id.as_str()]).collect();
        let run: Run =
            serde_json::from_value(serde_json::json!({"bindings":bindings,"checks":checks,
            "format":"regen.run/1","operation":"regen.build","selection":{"capacity":"bounded",
            "checks":selected,"evidence":"complete","origin":"explicit","parameters":{}}}))
            .map_err(json)?;
        let digest = crate::sha256(&body);
        let p = Counting {
            rows: vec![(
                "main".into(),
                "native-observation",
                "native-observation.json".into(),
                body,
                digest,
            )],
            by_path: BTreeMap::from([("native-observation.json".to_owned(), 0)]),
            looks: Cell::new(0),
        };
        Ok((p, run))
    }
    /// The shared checks over one receipt node with many validators: every selected check is
    /// resolved through the node's index, each with at least one and at most 14 identifier
    /// comparisons (a scan of the validator list per check would make about
    /// validators squared / 2, and is counted the same way), and a check pointing at another
    /// node, whose validators do not list it, is refused.
    #[test]
    fn validator_checks_are_bounded_lookups_in_their_node() -> Result<()> {
        let validators = 4096;
        let producer = super::super::Producer {
            sha256: crate::sha256(b"producer"),
            version: "2.1.0".into(),
        };
        let record = Record {
            producer: &producer,
            operation: "regen.build",
            inputs: &[],
            outputs: &[],
        };
        let (mut p, run) = receipt(1, validators, 0)?;
        PROBES.with(|n| n.set(0));
        checks(&mut p, &run, record)?;
        let probes = PROBES.with(Cell::get);
        // Every lookup compares identifiers, at most ceil(log2(validators)) + 1 times; a scan
        // would make about validators / 2 comparisons a lookup.
        let bound = validators as u64 * 14;
        assert!(
            probes >= validators as u64 && probes <= bound,
            "{probes} comparisons for {validators} lookups"
        );
        // And for each lookup on its own: at least one and at most 14 comparisons.
        let (p, run) = receipt(1, validators, 0)?;
        let doc: Value =
            serde_json::from_slice(&p.rows.first().ok_or_else(|| invalid("receipt"))?.3)
                .map_err(|e| invalid(&e.to_string()))?;
        let index = format_receipt(
            "main",
            &doc,
            &run,
            record,
            "native-observation.json",
            &mut Vec::new(),
        )?;
        for check in &run.checks {
            PROBES.with(|n| n.set(0));
            assert!(validator_target(
                &index,
                "/nodes/0/format_validity",
                &check.id
            ));
            let one = PROBES.with(Cell::get);
            assert!(
                (1..=14).contains(&one),
                "{one} comparisons for {}",
                check.id
            );
        }
        let (mut p, run) = receipt(2, 8, 1)?;
        let refused = checks(&mut p, &run, record)
            .err()
            .ok_or_else(|| invalid("a check pointing at another node was accepted"))?;
        assert_eq!(refused.message, "native result");
        Ok(())
    }
    /// The private keys are refused as keys, escaped or not and at any depth; the same text as
    /// a value, or a longer key, is admitted.
    #[test]
    fn reserved_serde_keys_are_refused_only_as_keys() {
        for refused in [
            br#"{"$serde_json::private::RawValue":"{}"}"#.as_slice(),
            br#"[{"a":{"\u0024serde_json::private::Number" : "1"}}]"#,
            br#"{"a":"\"","$serde_json::private::Number":"1"}"#,
        ] {
            assert!(reserved_keys(refused, "test").is_err());
        }
        for admitted in [
            br#"{"text":"$serde_json::private::RawValue"}"#.as_slice(),
            br#"{"$serde_json::private::NumberX":1,"n":1.000}"#,
            br#"["$serde_json::private::Number", "x"]"#,
        ] {
            assert!(reserved_keys(admitted, "test").is_ok());
        }
    }
    /// A stage's provenance names its invocation: a binding of that invocation to another
    /// stage does not satisfy bare `main`, and neither does one of `main` satisfy a stage.
    #[test]
    fn an_invocation_counts_only_in_its_own_stage() -> Result<()> {
        let json = |e: serde_json::Error| invalid(&e.to_string());
        let source = include_bytes!("../../contracts/fixtures/compact/example.source-units.json");
        let output = include_bytes!("../../contracts/fixtures/compact/example.output-units.json");
        let provenance: Value = serde_json::from_slice(include_bytes!(
            "../../contracts/fixtures/compact/example.provenance.json"
        ))
        .map_err(json)?;
        let invocation = provenance
            .get(2)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("invocation"))?;
        let limits = crate::contracts::Limits::bounded();
        let tables = compact::Tables::parse(source, output, &limits)?;
        let run = |stage: &str, invocation_key: &str| -> Result<Run> {
            let mut bindings: Vec<Value> = [tables.source.owner(), tables.output.owner()]
                .iter()
                .map(|o| {
                    serde_json::json!({"bytes":o.len(),"key":qualify(stage, o.id()),
                        "role":o.role(),"sha256":o.digest()})
                })
                .collect();
            bindings.push(serde_json::json!({"bytes":null,"key":invocation_key,
                "role":"invocation","sha256":invocation}));
            bindings.sort_by_key(|b| {
                (
                    b.get("role").and_then(Value::as_str).map(str::to_owned),
                    b.get("key").and_then(Value::as_str).map(str::to_owned),
                )
            });
            serde_json::from_value(serde_json::json!({"bindings":bindings,"checks":[],
                "format":"regen.run/1","operation":"regen.measure","selection":{"capacity":"bounded",
                "checks":[],"evidence":"complete","origin":"explicit","parameters":{}}}))
            .map_err(json)
        };
        stage_bindings(&run("main", "serialize")?, "main", &tables, invocation)?;
        stage_bindings(
            &run("forward", "forward/serialize")?,
            "forward",
            &tables,
            invocation,
        )?;
        for (stage, key) in [
            ("main", "forward/serialize"),
            ("main", "case/0/main/serialize"),
            ("forward", "serialize"),
        ] {
            let refused = stage_bindings(&run(stage, key)?, stage, &tables, invocation)
                .err()
                .ok_or_else(|| invalid("an invocation of another stage was accepted"))?;
            assert_eq!(refused.message, "unbound stage invocation", "{stage} {key}");
        }
        Ok(())
    }
    /// Many site reports, each in its own stage: the population checks look at each member a
    /// bounded number of times, not once per report.
    #[test]
    fn site_populations_are_checked_in_linear_work() -> Result<()> {
        let stages: u64 = 2000;
        let mut rows = Vec::new();
        for i in 0..stages {
            let stage = format!("case/{i}/main");
            let page = format!("{stage}/pages/0.html").into_bytes();
            let site = serde_json::to_vec(&serde_json::json!({"mode":"deployed","page_reports":[
                {"report":{"artifact":{"bytes":page.len(),"sha256":crate::sha256(&page)},"destination":"pages/0.html"}}]}))
            .map_err(|e| invalid(&e.to_string()))?;
            for (role, path, body) in [
                ("page-report", format!("{stage}/pages/0.html"), page),
                ("site-report", format!("{stage}/site.json"), site),
            ] {
                let digest = crate::sha256(&body);
                rows.push((stage.clone(), role, path, body, digest));
            }
        }
        let by_path = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.2.clone(), i))
            .collect();
        let mut p = Counting {
            rows,
            by_path,
            looks: Cell::new(0),
        };
        let run: Run = serde_json::from_value(serde_json::json!({"bindings":[],"checks":[],"format":"regen.run/1",
            "operation":"regen.site","selection":{"capacity":"bounded","checks":[],"evidence":"complete",
            "origin":"explicit","parameters":{"options":[["command","\"site\""]]}}}))
        .map_err(|e| invalid(&e.to_string()))?;
        populations(&mut p, &run)?;
        let members = 2 * stages;
        assert!(p.looks.get() <= 10 * members, "{} looks", p.looks.get());
        Ok(())
    }
}
