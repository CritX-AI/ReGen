// SPDX-License-Identifier: Apache-2.0
//! Inventory only attributed Rust functions. A source cover site is distinct
//! from a satisfied cover in a particular Kani selection.
use super::{
    BTreeSet, Disposition, Error, Inputs, Result, invalid,
    model::*,
    syntax::{self, Kind, Token},
};
use serde::Deserialize;

fn ids(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .map(|s| s.trim_end_matches('.'))
        .filter(|s| {
            s.contains('-')
                && s.bytes().any(|b| b.is_ascii_digit())
                && s.starts_with(|c: char| c.is_ascii_alphabetic())
        })
        .map(str::to_owned)
}

#[derive(Default)]
struct Pending {
    docs: Vec<String>,
    notes: Vec<String>,
    proof: bool,
    test: bool,
    unwind: Option<u64>,
}

impl Pending {
    fn attribute(&mut self, parts: &[Token<'_>]) -> Result<()> {
        let attr = parts.iter().map(|t| t.text).collect::<String>();
        match attr.as_str() {
            "kani::proof" | "kani::proof()" => self.proof = true,
            "test" => self.test = true,
            _ => {
                if let Some(number) = attr
                    .strip_prefix("kani::unwind(")
                    .and_then(|v| v.strip_suffix(')'))
                {
                    self.unwind =
                        Some(number.replace('_', "").parse().map_err(|_error| {
                            invalid("use an unsigned integer for kani::unwind")
                        })?);
                }
            }
        }
        Ok(())
    }

    fn function(&self, name: &Token<'_>) -> Function {
        let mut verifies = BTreeSet::new();
        let mut description = Vec::new();
        let mut tags = false;
        for doc in &self.docs {
            if let Some((before, after)) = doc.split_once("Verifies:") {
                tags = true;
                verifies.extend(ids(after));
                description.push(before);
            } else {
                if doc.contains("FND-") {
                    tags = true;
                    verifies.extend(ids(doc));
                }
                if !doc.starts_with("FND-") {
                    description.push(doc);
                }
            }
        }
        if tags || self.docs.is_empty() {
            for note in &self.notes {
                if let Some((before, after)) = note.split_once("Verifies:") {
                    verifies.extend(ids(after));
                    description.push(before);
                } else {
                    description.push(note);
                }
            }
        }
        Function {
            name: name.text.into(),
            line: Some(name.line),
            doc: words(&description.join(" ")),
            verifies,
        }
    }
}

fn body(path: &str, name: &Token<'_>, tokens: &[Token<'_>]) -> Result<(usize, usize)> {
    let (mut depth, mut covers) = (0usize, 0usize);
    for (i, t) in tokens.iter().enumerate() {
        if t.kind != Kind::Code {
            continue;
        }
        match t.text {
            "{" => depth += 1,
            "}" if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return Ok((i + 1, covers));
                }
            }
            "kani" if depth > 0 => {
                let mut next = tokens
                    .split_at(i + 1)
                    .1
                    .iter()
                    .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Doc))
                    .map(|t| t.text);
                if next.next() == Some("::")
                    && next.next() == Some("cover")
                    && next.next() == Some("!")
                {
                    covers += 1;
                }
            }
            "fn" | ";" | "}" if depth == 0 => break,
            _ => {}
        }
    }
    Err(invalid(format!(
        "{path}:{}: supply a balanced function body for {}",
        name.line, name.text
    )))
}

fn source_path(path: &str) -> (&str, &str) {
    path.rsplit_once("/src/")
        .unwrap_or(("", path.strip_prefix("src/").unwrap_or(path)))
}

#[derive(Deserialize)]
pub(super) struct Manifest {
    package: Option<Target>,
    lib: Option<Target>,
}

#[derive(Deserialize)]
struct Target {
    name: Option<String>,
}

impl Manifest {
    fn read(inputs: &mut Inputs<'_>, root: &str) -> Result<Self> {
        let path = if root.is_empty() {
            "Cargo.toml".to_owned()
        } else {
            format!("{root}/Cargo.toml")
        };
        let exists = inputs
            .root
            .comparison_path(&path)?
            .try_exists()
            .map_err(|e| {
                Error::new(
                    Disposition::ProviderError,
                    "host_io",
                    format!("{path}: {e}"),
                )
            })?;
        if exists {
            return toml::from_str(&inputs.read(&path)?)
                .map_err(|e| invalid(format!("{path}: {}", e.message())));
        }
        let package = root
            .rsplit_once('/')
            .filter(|(parent, _)| *parent == "crates" || parent.ends_with("/crates"))
            .map(|(_, name)| Target {
                name: Some(name.to_owned()),
            });
        Ok(Self { package, lib: None })
    }
}

impl Inputs<'_> {
    // Only consult the package for a possible crate-qualified match. A shared
    // manifest consumes the input budget once, even across files and units.
    pub(super) fn matches_crate(&mut self, path: &str, prefix: &str) -> Result<bool> {
        let (root, source) = source_path(path);
        if !self.manifests.contains_key(root) {
            let manifest = Manifest::read(self, root)?;
            self.manifests.insert(root.to_owned(), manifest);
        }
        let name = self.manifests.get(root).and_then(|cargo| {
            cargo
                .lib
                .as_ref()
                .filter(|_| source != "main.rs")
                .and_then(|lib| lib.name.as_deref())
                .or_else(|| cargo.package.as_ref()?.name.as_deref())
        });
        Ok(name.is_some_and(|n| {
            !n.is_empty() && n.len() == prefix.len() && n.replace('-', "_") == prefix
        }))
    }
}

// A source path supplies the file module. Inline modules extend it until
// their closing brace. The public record keeps the original function name.
pub(super) fn file_module(path: &str) -> String {
    let (_, path) = source_path(path);
    let mut parts: Vec<_> = path
        .strip_suffix(".rs")
        .unwrap_or(path)
        .split('/')
        .collect();
    if matches!(parts.last(), Some(&("lib" | "main" | "mod"))) {
        parts.pop();
    }
    let mut module = parts.join("::");
    if !module.is_empty() {
        module.push_str("::");
    }
    module
}

pub(super) fn extract(source: &Source, text: &str, remaining: &mut usize) -> Result<Rust> {
    let path = &source.path;
    let tokens = syntax::tokens(path, text, false)?;
    let mut result = Rust {
        path: path.clone(),
        ..Rust::default()
    };
    let mut docs = Vec::new();
    let mut pending = Pending::default();
    let mut module = file_module(path);
    let mut braces = Vec::new();
    let mut requested: BTreeSet<_> = source.agreement_tests.iter().map(String::as_str).collect();
    let all_tests = requested.remove("*");
    let mut rest = tokens.as_slice();
    while let Some((token, tail)) = rest.split_first() {
        rest = tail;
        match token.kind {
            Kind::Module => {
                docs.push(token.text);
                if let Some(value) = token.text.strip_prefix("Implements:") {
                    result.implements.extend(ids(value));
                }
                if let Some(value) = token.text.strip_prefix("Lean:") {
                    result.lean.push(value.trim().to_owned());
                }
            }
            Kind::Doc => pending.docs.push(token.text.to_owned()),
            Kind::Comment => {
                if !token.text.is_empty() {
                    pending.notes.push(token.text.to_owned());
                }
            }
            Kind::Code if token.text == "#" && rest.first().is_some_and(|t| t.text == "[") => {
                let inside = rest.split_at(1).1;
                let end = inside
                    .iter()
                    .position(|t| t.kind == Kind::Code && t.text == "]")
                    .ok_or_else(|| {
                        invalid(format!("{path}:{}: close the attribute", token.line))
                    })?;
                pending.attribute(inside.split_at(end).0)?;
                rest = inside.split_at(end + 1).1;
            }
            Kind::Code if token.text == "fn" && (pending.proof || pending.test) => {
                let (name, tail) = rest.split_first().ok_or_else(|| {
                    invalid(format!("{path}:{}: missing function name", token.line))
                })?;
                let (used, covers) = body(path, name, tail)?;
                if pending.proof
                    && (source.include_in_file_kani
                        || !source.kani_harnesses.is_empty()
                        || !source.kani_prefixes.is_empty())
                {
                    // A long module path can be repeated by many declarations.
                    super::records::reserve(remaining, &[&module, name.text])?;
                    result.harnesses.push(Harness {
                        function: pending.function(name),
                        qualified: format!("{module}{}", name.text),
                        unwind: pending.unwind,
                        cover_invocations: covers,
                        ..Harness::default()
                    });
                }
                if pending.test && (requested.remove(name.text) || all_tests) {
                    result.tests.push(pending.function(name));
                }
                rest = tail.split_at(used).1;
                pending = Pending::default();
            }
            Kind::Code
                if matches!(
                    token.text,
                    "pub" | "(" | ")" | "crate" | "super" | "self" | "unsafe" | "async" | "const"
                ) => {}
            _ if pending.proof => {
                return Err(invalid(format!(
                    "{path}:{}: expected a function after #[kani::proof]",
                    token.line
                )));
            }
            _ => {
                if token.kind == Kind::Code {
                    match token.text {
                        "mod" => {
                            if let [name, open, tail @ ..] = rest
                                && name.kind == Kind::Code
                                && open.kind == Kind::Code
                                && open.text == "{"
                            {
                                braces.push(module.len());
                                module.push_str(name.text);
                                module.push_str("::");
                                rest = tail;
                            }
                        }
                        "{" => braces.push(module.len()),
                        "}" => {
                            if let Some(len) = braces.pop() {
                                module.truncate(len);
                            }
                        }
                        _ => {}
                    }
                }
                pending = Pending::default();
            }
        }
    }
    if pending.proof {
        return Err(invalid(format!(
            "{path}: supply the function after #[kani::proof]"
        )));
    }
    if let Some(name) = requested
        .first()
        .copied()
        .or_else(|| (all_tests && result.tests.is_empty()).then_some("*"))
    {
        return Err(invalid(format!(
            "{path}: no #[test] function matches {name}"
        )));
    }
    result.scope = Scope::parse(&docs.join("\n"));
    Ok(result)
}
