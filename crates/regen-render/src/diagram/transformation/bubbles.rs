// SPDX-License-Identifier: Apache-2.0
//! Directory projection. Paths are graph data only and never reach the host.
use super::{
    GeneratedDiagram, Layout, Node, NodeData, Relation, Role, TransformationDepth, View,
    artifact_book, artifact_view, clip_desc, count_field, invalid, make_edge, repo_array, safe_id,
    sanitize_text, str_any, subsystem_for, supplied, typed_node,
};
use crate::diagram::bubble_layout::{MAX_EDGES, MAX_NODES};
use crate::diagram::palette::Scalar;
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) mod semantic;

const MAX_VIEWS: usize = 160;
const SCHEMA: &str = "diagram_repo_graph_schema";

#[derive(Clone, Copy)]
struct File<'a> {
    id: &'a str,
    path: &'a str,
    rest: &'a str,
    root: &'a str,
    subsystem: Option<&'a str>,
    bytes: u64,
    symbols: usize,
}

fn path(value: &str) -> Result<&str> {
    let clean = value
        .strip_prefix("./")
        .unwrap_or(value)
        .trim_end_matches('/');
    if clean.is_empty()
        || clean.len() > 4096
        || clean.contains('\\')
        || clean.chars().any(char::is_control)
        || clean.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(invalid(
            SCHEMA,
            "expected a relative repository path with nonempty segments",
        ));
    }
    Ok(clean)
}

fn roots(source: &Value) -> Result<BTreeSet<&str>> {
    let mut roots = BTreeSet::new();
    for entry in repo_array(source, "include_roots")? {
        let value = entry
            .as_str()
            .ok_or_else(|| invalid(SCHEMA, "include_roots must contain paths"))?;
        let root = if matches!(value, "." | "./") {
            "."
        } else {
            path(value)?
        };
        if !roots.insert(root) {
            return Err(invalid(SCHEMA, "duplicate repository root"));
        }
    }
    if roots.len() > MAX_NODES {
        return Err(Error::limit("bubble graph repository roots"));
    }
    Ok(roots)
}

fn members(source: &Value) -> Result<BTreeMap<&str, &str>> {
    let mut members = BTreeMap::new();
    for subsystem in repo_array(source, "subsystems")? {
        let id = supplied(subsystem, "id")?;
        for member in repo_array(subsystem, "members")? {
            let item = member
                .as_str()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| invalid(SCHEMA, "expected a subsystem member ID or path"))?;
            members.insert(item.trim_end_matches('/'), id);
        }
    }
    Ok(members)
}

fn repository<'a>(name: &str, roots: &BTreeSet<&'a str>) -> Option<&'a str> {
    roots
        .iter()
        .copied()
        .filter(|root| {
            name == *root
                || name
                    .strip_prefix(*root)
                    .is_some_and(|tail| tail.starts_with('/'))
        })
        .max_by_key(|root| root.len())
}

struct Inventory<'a> {
    files: Vec<File<'a>>,
    // Case, test and symbol nodes contribute links but no extra file weight.
    owners: BTreeMap<&'a str, &'a str>,
    roots: BTreeSet<&'a str>,
}

fn inventory<'a>(source: &'a Value, cancel: &dyn Cancellation) -> Result<Inventory<'a>> {
    let roots = roots(source)?;
    let members = members(source)?;
    let mut owners = BTreeMap::new();
    let mut files = Vec::new();
    let mut ids = BTreeSet::new();
    for node in repo_array(source, "nodes")? {
        crate::check(cancel)?;
        let id = supplied(node, "id")?;
        if !ids.insert(id) {
            return Err(invalid(SCHEMA, "duplicate repository node id"));
        }
        let kind = supplied(node, "kind")?.to_ascii_lowercase();
        let file = matches!(kind.as_str(), "file" | "module" | "package" | "crate");
        let name = match node.get("path") {
            Some(Value::String(value)) if !value.is_empty() => path(value)?,
            None | Some(Value::Null) if !file => "",
            Some(Value::String(value)) if value.is_empty() && !file => "",
            _ => {
                return Err(invalid(
                    SCHEMA,
                    "file, module and package nodes need a path",
                ));
            }
        };
        let subsystem = subsystem_for(&members, id, name).or_else(|| str_any(node, &["subsystem"]));
        let root = repository(name, &roots)
            .or_else(|| {
                str_any(node, &["repository", "repo", "include_root"])
                    .and_then(|key| roots.get(key).copied())
            })
            .or_else(|| subsystem.and_then(|key| roots.get(key).copied()))
            .or_else(|| {
                id.split_once(':')
                    .and_then(|(_, tail)| repository(tail, &roots))
            })
            .or_else(|| roots.get(".").copied());
        if let Some(owner) = root {
            owners.insert(id, owner);
        }
        if !file {
            continue;
        }
        if roots.len() >= 2 && root.is_none() {
            return Err(invalid(
                SCHEMA,
                "file path is outside the declared repositories",
            ));
        }
        let root = root.unwrap_or("");
        let rest = name
            .strip_prefix(root)
            .and_then(|tail| tail.strip_prefix('/'))
            .unwrap_or(name);
        let bytes = match node.get("byte_len") {
            None | Some(Value::Null) => 0,
            Some(_) => count_field(node, "byte_len")?,
        };
        let symbols = repo_array(node, "symbols")?;
        for symbol in symbols {
            if symbol
                .as_str()
                .or_else(|| str_any(symbol, &["name", "label", "id"]))
                .is_none_or(str::is_empty)
            {
                return Err(invalid(SCHEMA, "module symbol needs a name"));
            }
        }
        files.push(File {
            id,
            path: name,
            root,
            rest,
            bytes,
            symbols: symbols.len(),
            subsystem,
        });
    }
    if files.is_empty() {
        return Err(invalid(
            SCHEMA,
            "bubble_graph needs at least one file, module or package",
        ));
    }
    files.sort_by_key(|file| (file.path, file.id));
    Ok(Inventory {
        files,
        owners,
        roots,
    })
}

struct Group<'a> {
    label: String,
    title: String,
    root: Option<&'a str>,
    files: Vec<File<'a>>,
    leaf: bool,
}

fn trailing_segments(path: &str, count: usize) -> &str {
    let mut splits = path.rmatch_indices('/');
    match splits.nth(count.saturating_sub(1)) {
        Some((index, _)) => &path[index + 1..],
        None => path,
    }
}

fn root_labels<'a>(roots: &BTreeSet<&'a str>) -> BTreeMap<&'a str, &'a str> {
    let mut base_counts = BTreeMap::<&str, usize>::new();
    for &root in roots {
        *base_counts.entry(trailing_segments(root, 1)).or_default() += 1;
    }
    let mut two_counts = BTreeMap::<&str, usize>::new();
    for &root in roots {
        if base_counts
            .get(trailing_segments(root, 1))
            .is_some_and(|&n| n > 1)
        {
            *two_counts.entry(trailing_segments(root, 2)).or_default() += 1;
        }
    }
    roots
        .iter()
        .map(|&root| {
            let base = trailing_segments(root, 1);
            let display = if base_counts.get(base) == Some(&1) {
                base
            } else {
                let two = trailing_segments(root, 2);
                if two_counts.get(two) == Some(&1) {
                    two
                } else {
                    root
                }
            };
            (root, display)
        })
        .collect()
}

// Keep the repository and top directory visible. Below those levels, a
// common, non-branching path consumes just one view.
fn collapse(group: &mut Group<'_>) {
    while let Some((head, _)) = group
        .files
        .first()
        .and_then(|file| file.rest.split_once('/'))
    {
        if !group.files.iter().all(|file| {
            file.rest
                .split_once('/')
                .is_some_and(|(segment, _)| segment == head)
        }) {
            break;
        }
        group.label.push('/');
        group.label.push_str(head);
        group.title.push('/');
        group.title.push_str(head);
        for file in &mut group.files {
            if let Some((_, rest)) = file.rest.split_once('/') {
                file.rest = rest;
            }
        }
    }
}

fn partition<'a>(files: Vec<File<'a>>, roots: &BTreeSet<&'a str>, level: usize) -> Vec<Group<'a>> {
    let umbrella = level == 1 && roots.len() >= 2;
    let display_roots = umbrella.then(|| root_labels(roots));
    let mut by_name = BTreeMap::<_, Vec<File<'a>>>::new();
    if umbrella {
        for &root in roots {
            by_name.insert((root, None), Vec::new());
        }
    }
    for file in files {
        let key = if umbrella {
            (file.root, None)
        } else {
            file.rest
                .split_once('/')
                .map_or((file.rest, Some(file.id)), |(name, _)| (name, None))
        };
        by_name.entry(key).or_default().push(file);
    }
    // A broad directory gets alphabetic ranges with real child views. Do
    // not silently discard the tail or split a subdirectory across ranges.
    let stride = by_name.len().div_ceil(MAX_NODES);
    let mut groups = Vec::new();
    let mut entries = by_name.into_iter();
    while let Some(((name, id), mut files)) = entries.next() {
        let mut title = name.to_owned();
        let mut label = display_roots
            .as_ref()
            .and_then(|labels| labels.get(name).copied())
            .unwrap_or(name)
            .to_owned();
        if stride > 1 {
            let mut last = name;
            for ((next, _), items) in entries.by_ref().take(stride - 1) {
                last = next;
                files.extend(items);
            }
            if name != last {
                title = format!("{name} … {last}");
                label.clone_from(&title);
            }
        } else if !umbrella && id.is_none() {
            for file in &mut files {
                if let Some((_, rest)) = file.rest.split_once('/') {
                    file.rest = rest;
                }
            }
        }
        let mut group = Group {
            label,
            title,
            root: (umbrella && stride == 1).then_some(name),
            files,
            leaf: stride == 1 && id.is_some(),
        };
        if stride == 1 && !umbrella && !group.leaf && level > 1 {
            collapse(&mut group);
        }
        groups.push(group);
    }
    groups
}

// Use the original repository path even after directory levels have collapsed.
fn bubble_type(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let has = |parts: &[&str]| path.split('/').any(|part| parts.contains(&part));
    if ext == "lean"
        || has(&["proofs", "kani", "evidence"])
        || matches!(
            name,
            "assurance-case.json" | "assurance-set.json" | "cert-input.json"
        )
    {
        "proof"
    } else if has(&["tests", "fuzz", "benches", "fixtures"])
        || name.starts_with("test_")
        || ["_test.rs", ".test.js", ".test.mjs", ".test.ts"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
    {
        "test"
    } else if matches!(ext, "rs" | "c" | "cpp" | "cc" | "h" | "hpp" | "wasm") {
        "rust"
    } else if matches!(ext, "json" | "toml" | "yaml" | "yml")
        || matches!(name, "Cargo.lock" | "critx-guidelines.lock")
        || has(&["schemas", "rules", "profiles"])
    {
        "schema"
    } else if has(&["docs", "guide", "chapters", "policies"])
        || matches!(
            ext,
            "md" | "rst" | "adoc" | "html" | "tera" | "scss" | "css" | "svg"
        )
    {
        "docs"
    } else {
        "tooling"
    }
}

#[derive(Default)]
struct BubbleTypes(BTreeMap<&'static str, (u128, usize)>);

impl BubbleTypes {
    fn add(&mut self, path: &str, bytes: u64) {
        let (weight, count) = self.0.entry(bubble_type(path)).or_default();
        // A zero-byte file still votes. These votes can exceed the u64 byte total.
        *weight += u128::from(bytes.max(1));
        *count += 1;
    }

    fn dominant(&self) -> Option<&'static str> {
        // max_by_key takes the last equal score, so visit the priority list in reverse.
        ["rust", "proof", "test", "schema", "docs", "tooling"]
            .into_iter()
            .rev()
            .filter_map(|kind| self.0.get(kind).map(|score| (kind, score)))
            .max_by_key(|&(_, score)| score)
            .map(|(kind, _)| kind)
    }

    fn assign(&self, node: &mut Node) {
        if let Some(kind) = self.dominant() {
            node.metadata
                .attributes
                .insert("bubble_type".into(), Scalar::String(kind.into()));
        }
    }
}

fn quantity(bytes: u64) -> String {
    for (unit, divisor) in [("GiB", 1 << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)] {
        if bytes >= divisor {
            if bytes.is_multiple_of(divisor) {
                return format!("{} {unit}", bytes / divisor);
            }
            if divisor == 1024 {
                return format!("~{} KiB", (bytes + 512) / 1024);
            }
            let tenths = (u128::from(bytes) * 10 + u128::from(divisor) / 2) / u128::from(divisor);
            return format!("~{}.{} {unit}", tenths / 10, tenths % 10);
        }
    }
    format!("{bytes} B")
}

fn make_bubble(group: &Group<'_>, index: usize) -> Result<Node> {
    let count = group.files.len();
    let mut types = BubbleTypes::default();
    if group.files.is_empty() {
        types.add(&group.title, 0);
    }
    let bytes = group.files.iter().try_fold(0_u64, |sum, file| {
        types.add(file.path, file.bytes);
        sum.checked_add(file.bytes)
            .ok_or_else(|| Error::limit("bubble graph byte total"))
    })?;
    let role = if group.leaf {
        Role::Store
    } else {
        Role::Backend
    };
    let id = safe_id("item", &group.label, index);
    let mut node = typed_node(&id, &group.label, NodeData::Component { role });
    types.assign(&mut node);
    let weight = if bytes == 0 {
        let Ok(files) = u64::try_from(count.max(1)) else {
            return Err(Error::limit("file count"));
        };
        files
    } else {
        bytes
    };
    node.weight = Some(
        serde_json::Number::from(weight)
            .as_f64()
            .ok_or_else(|| Error::limit("bubble weight"))?,
    );
    let mut badge = Vec::new();
    if bytes != 0 {
        badge.push(quantity(bytes));
    }
    if let [file] = group.files.as_slice()
        && group.leaf
    {
        if file.symbols > 0 {
            badge.push(format!(
                "{} {}",
                file.symbols,
                if file.symbols == 1 {
                    "symbol"
                } else {
                    "symbols"
                }
            ));
        }
        let subsystem = file
            .subsystem
            .map_or_else(String::new, |name| format!(" in {name}"));
        node.description = clip_desc(&format!("{}{subsystem}", file.path));
    } else {
        badge.push(format!(
            "{count} {}",
            if count == 1 { "file" } else { "files" }
        ));
        node.description = clip_desc(&group.title);
    }
    node.technical = badge.join(", ");
    Ok(node)
}

type Routes<'a> = BTreeMap<&'a str, Vec<(usize, usize)>>;

fn hierarchy<'a>(
    graph: &mut Inventory<'a>,
    title: &str,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Vec<View>, Routes<'a>)> {
    let levels = match depth {
        TransformationDepth::Summary => 1,
        TransformationDepth::Steps => 2,
        TransformationDepth::Structure | TransformationDepth::Full => 32,
    }
    .min(usize::try_from(limits.depth).unwrap_or(32));
    let mut queue = VecDeque::from([(
        "overview".to_owned(),
        title.to_owned(),
        std::mem::take(&mut graph.files),
        1,
    )]);
    let mut views = Vec::new();
    let mut routes = Routes::new();
    let mut population = 0_u64;
    while let Some((id, title, files, level)) = queue.pop_front() {
        crate::check(cancel)?;
        let mut view = artifact_view(
            &id,
            &title,
            "Bubble area represents bytes, with file count as the fallback. Arrows point to dependencies and linked repositories.",
            Layout::BubbleGraph {
                metric: "bytes".into(),
            },
        );
        for (i, group) in partition(files, &graph.roots, level)
            .into_iter()
            .enumerate()
        {
            population += 1;
            if population > limits.dag_nodes {
                return Err(Error::limit("bubble graph nodes"));
            }
            let mut node = make_bubble(&group, i)?;
            for item in &group.files {
                routes.entry(item.id).or_default().push((views.len(), i));
            }
            if let Some(root) = group.root {
                routes.entry(root).or_insert_with(|| vec![(0, i)]);
            }
            if !group.leaf && !group.files.is_empty() && level < levels {
                let next = views.len() + queue.len() + 1;
                if next < MAX_VIEWS {
                    let child = format!("directory-{next}");
                    node.child = Some(child.clone());
                    queue.push_back((child, group.title, group.files, level + 1));
                } else {
                    node.notes.push(format!(
                        "View limit reached. {} files folded.",
                        group.files.len()
                    ));
                }
            }
            view.nodes.push(node);
        }
        views.push(view);
    }
    Ok((views, routes))
}

fn link_kind(kind: &str) -> Option<&'static str> {
    match kind.to_ascii_lowercase().as_str() {
        "depends_on" | "dependson" => Some("DependsOn"),
        "imports" => Some("Imports"),
        "reads_input" => Some("ReadsInput"),
        "implements_requirement" => Some("Implements"),
        "verifies_requirement" => Some("Verifies"),
        "forged_link" | "forgedlink" | "declared_link" => Some("DeclaredLink"),
        "evidences_goal" | "evidencesgoal" => Some("EvidencesGoal"),
        _ => None,
    }
}

// Each link belongs to the first view where its endpoints diverge. Retain
// direction and count each relation kind within the one visible arrow.
fn connect(
    source: &Value,
    graph: &Inventory<'_>,
    routes: &Routes<'_>,
    views: &mut [View],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    let route = |id: &str| {
        routes.get(id).or_else(|| {
            let root = graph.owners.get(id).copied().or_else(|| {
                let path = id.split_once(':').map_or(id, |(_, tail)| tail);
                repository(path, &graph.roots)
            })?;
            routes.get(root)
        })
    };
    let mut aggregate = BTreeMap::<_, BTreeMap<_, usize>>::new();
    for edge in repo_array(source, "edges")? {
        crate::check(cancel)?;
        let (from, to) = (supplied(edge, "from")?, supplied(edge, "to")?);
        let Some(kind) = link_kind(supplied(edge, "kind")?) else {
            continue;
        };
        let (Some(a), Some(b)) = (route(from), route(to)) else {
            continue;
        };
        for (&(view, left), &(other, right)) in a.iter().zip(b) {
            if view != other {
                break;
            }
            if left != right {
                *aggregate
                    .entry((view, left, right))
                    .or_default()
                    .entry(kind)
                    .or_default() += 1;
                break;
            }
        }
    }
    if u64::try_from(aggregate.len()).unwrap_or(u64::MAX) > limits.dag_edges {
        return Err(Error::limit("bubble graph edges"));
    }
    let mut omitted = BTreeMap::<_, usize>::new();
    for ((index, from, to), counts) in aggregate {
        let view = views
            .get_mut(index)
            .ok_or_else(|| invalid(SCHEMA, "missing directory view"))?;
        if view.edges.len() >= MAX_EDGES {
            *omitted.entry(index).or_default() += counts.values().sum::<usize>();
            continue;
        }
        let endpoint = |i: usize| {
            view.nodes
                .get(i)
                .map(|node| node.id.clone())
                .ok_or_else(|| invalid(SCHEMA, "missing directory bubble"))
        };
        let relation = if counts.contains_key("DeclaredLink") {
            Relation::Reference
        } else if ["Implements", "Verifies", "EvidencesGoal"]
            .iter()
            .any(|kind| counts.contains_key(kind))
        {
            Relation::Realization
        } else {
            Relation::Dependency
        };
        let label = if counts.len() == 1 {
            counts.keys().next().copied().unwrap_or("Links").to_owned()
        } else {
            format!("{} links", counts.values().sum::<usize>())
        };
        let description = counts
            .iter()
            .map(|(kind, count)| format!("{kind}: {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        view.edges.push(make_edge(
            format!("link-{from}-{to}"),
            endpoint(from)?,
            endpoint(to)?,
            &label,
            description,
            relation,
        ));
    }
    for (index, count) in omitted {
        if let Some(view) = views.get_mut(index) {
            use std::fmt::Write as _;
            let _ = write!(view.description, " · {count} relations omitted");
        }
    }
    Ok(())
}

pub(super) fn project(
    source: &Value,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let mut graph = inventory(source, cancel)?;
    let title = sanitize_text(
        str_any(source, &["workspace_name", "title", "name"]).unwrap_or("Repository"),
        60,
        "Repository",
    );
    let (mut views, routes) = hierarchy(&mut graph, &title, depth, limits, cancel)?;
    connect(source, &graph, &routes, &mut views, limits, cancel)?;
    artifact_book(views, "critx.repo-graph/1", limits, cancel)
}

#[cfg(test)]
mod tests {
    use super::{BubbleTypes, bubble_type, quantity};

    #[test]
    fn byte_totals_precede_file_counts_and_type_priority() {
        let mut types = BubbleTypes::default();
        types.add("lib.rs", 10);
        types.add("README.md", 9);
        assert_eq!(types.dominant(), Some("rust"));
        types.add("guide/index.md", 0);
        assert_eq!(types.dominant(), Some("docs"));
        types.add("tests/a.rs", 11);
        assert_eq!(types.dominant(), Some("test"));
        types.add("proof.lean", 11);
        assert_eq!(types.dominant(), Some("proof"));
    }

    #[test]
    fn bubble_types_use_whole_segments_and_specific_files_before_extensions() {
        for (path, expected) in [
            ("tests/kani/check.rs", "proof"),
            ("proofs/fixtures/data.json", "proof"),
            ("evidence/result.html", "proof"),
            ("src/Model.lean", "proof"),
            ("assurance-case.json", "proof"),
            ("cert-input.json", "proof"),
            ("benches/lib.rs", "test"),
            ("fixtures/records.yaml", "test"),
            ("src/view.test.mjs", "test"),
            ("src/parser_test.rs", "test"),
            ("src/test_read.py", "test"),
            ("contests/math.cpp", "rust"),
            ("policy.wasm", "rust"),
            ("Cargo.lock", "schema"),
            ("rules/README.md", "schema"),
            (".github/workflows/check.yml", "schema"),
            ("chapters/intro", "docs"),
            ("images/legend.svg", "docs"),
            ("scripts/build.sh", "tooling"),
            ("unknown", "tooling"),
        ] {
            assert_eq!(bubble_type(path), expected, "{path}");
        }
    }

    #[test]
    fn binary_quantities_mark_rounding_even_when_the_result_looks_exact() {
        for (bytes, expected) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1 KiB"),
            (1535, "~1 KiB"),
            (1536, "~2 KiB"),
            ((1 << 20) - 1, "~1024 KiB"),
            (1 << 20, "1 MiB"),
            ((1 << 20) + 1, "~1.0 MiB"),
            (215 << 18, "~53.8 MiB"),
            ((1 << 30) - 1, "~1024.0 MiB"),
            (1 << 30, "1 GiB"),
            (5 << 28, "~1.3 GiB"),
            (u64::MAX, "~17179869184.0 GiB"),
        ] {
            assert_eq!(quantity(bytes), expected, "{bytes} bytes");
        }
    }
}
