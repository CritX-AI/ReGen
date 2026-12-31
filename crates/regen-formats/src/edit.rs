// SPDX-License-Identifier: Apache-2.0
//! Bounded edits in original UTF-8 coordinates. Writers own installation.
//! Private preimages stay separate from the public product and diagnostics.
use crate::{Profile, canonical, json_value};
use regen_core::{Error, NeverCancel, Result, contracts::Limits, sha256};
use serde_json::{Value as V, json};
use std::ops::Range;
mod audit;
mod spans;
pub use audit::{Audit, redact_trace, verify, verify_bytes};
const MAX: usize = 4 << 20;
const MAX_OPS: usize = 1024;
const MARKER: &str = "critx-wire.withheld";

/// Products returned separately so the host can use different custody for secrets.
pub struct Product {
    pub edited: Option<String>,
    pub trace: V,
    pub derivation: Option<V>,
    pub disclosure: Option<V>,
    pub openings: Option<V>,
}
impl std::fmt::Debug for Product {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Product")
            .field("private", &self.openings.is_some())
            .finish_non_exhaustive()
    }
}
/// A host-selected reader and framing policy.
pub struct Request<'a> {
    pub profile: Profile,
    pub format: &'a str,
    pub canonical: bool,
    pub allow_withheld: bool,
    pub hide_original_digest: bool,
    pub seed: Option<&'a str>,
    pub predecessor: Option<&'a str>,
    pub context: crate::Context<'a>,
}
impl std::fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}
fn bad() -> Error {
    Error::invalid(
        "edit_patch",
        "check the closed patch, unique anchors, UTF-8 boundaries and JSON pointers",
    )
}
fn mismatch() -> Error {
    Error::invalid(
        "edit_mismatch",
        "check trace geometry, bindings, edited bytes and private openings",
    )
}
fn need() -> Error {
    Error::invalid(
        "openings_path_required",
        "supply --openings outside the public directory for private preimages",
    )
}
fn bytes(text: &str) -> V {
    json!({"bytes":text.len(),"sha256":digest(text)})
}
fn digest(text: &str) -> String {
    format!("sha256:{}", sha256(text.as_bytes()))
}
fn data(v: &V) -> Result<&str> {
    v.as_str().ok_or_else(bad)
}
fn count(v: &V) -> Result<usize> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(bad)
}
fn closed(v: &V, keys: &[&str]) -> Result<()> {
    if v.as_object()
        .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
    {
        Ok(())
    } else {
        Err(bad())
    }
}
fn flag(v: &V, k: &str) -> Result<bool> {
    v.get(k).map_or(Ok(false), |x| x.as_bool().ok_or_else(bad))
}
/// Encode a trace or wire binder without adding framing bytes.
///
/// # Errors
/// Returns a refusal if the JSON cannot be serialized.
pub fn encoded(v: V) -> Result<String> {
    String::from_utf8(canonical(v)?).map_err(|_encoding| bad())
}
/// Parse a bounded JSON document, rejecting duplicate decoded keys.
///
/// # Errors
/// Returns a refusal for malformed JSON or a budget violation.
pub fn parse(input: &str) -> Result<V> {
    if input.len() > 32 << 20 {
        return Err(bad());
    }
    let mut limits = Limits::bounded();
    limits.input_resource_bytes = 32 << 20;
    let doc = crate::json::Document::parse(input.as_bytes(), &limits)?;
    json_value(doc.root())
}

struct Change {
    span: Range<usize>,
    pointer: String,
    op: String,
    after: String,
    private: bool,
    marker: bool,
}
fn anchor(input: &str, op: &V) -> Result<Range<usize>> {
    let span = if op["op"] == "replace_span" {
        closed(
            op,
            &["op", "start", "end", "expect_sha256", "replacement", "pii"],
        )?;
        let r = count(&op["start"])?..count(&op["end"])?;
        let hash = data(&op["expect_sha256"])?;
        if sha256(input.get(r.clone()).ok_or_else(bad)?.as_bytes())
            != hash.strip_prefix("sha256:").unwrap_or(hash)
        {
            return Err(mismatch());
        }
        r
    } else {
        closed(
            op,
            &[
                "op",
                "expect_text",
                "prefix",
                "suffix",
                "replacement",
                "pii",
            ],
        )?;
        let text = data(&op["expect_text"])?;
        if text.is_empty() {
            return Err(bad());
        }
        let prefix = op.get("prefix").map(data).transpose()?.unwrap_or("");
        let suffix = op.get("suffix").map(data).transpose()?.unwrap_or("");
        let needle = format!("{prefix}{text}{suffix}");
        let Some(i) = input.find(&needle) else {
            return Err(Error::invalid(
                "anchor_mismatch",
                "no match for the requested anchor",
            ));
        };
        let more = input
            .get(i + needle.chars().next().ok_or_else(bad)?.len_utf8()..)
            .ok_or_else(bad)?;
        if more.contains(&needle) {
            return Err(Error::invalid(
                "ambiguous_anchor",
                "supply unique prefix and suffix context",
            ));
        }
        i + prefix.len()..i + prefix.len() + text.len()
    };
    Ok(span)
}
fn changes(input: &str, p: &Request<'_>, patch: &V) -> Result<Vec<Change>> {
    closed(patch, &["format", "operations", "ops", "pii", "marker"])?;
    if patch["format"] != "regen.edit-patch/1"
        || patch.get("ops").is_some() && patch.get("operations").is_some()
    {
        return Err(bad());
    }
    let ops = patch
        .get("operations")
        .or_else(|| patch.get("ops"))
        .and_then(V::as_array)
        .ok_or_else(bad)?;
    if !(1..=MAX_OPS).contains(&ops.len()) || input.len().saturating_mul(ops.len()) > 128 << 20 {
        return Err(bad());
    }
    let mut sensitive = std::collections::BTreeSet::new();
    if let Some(pii) = patch.get("pii") {
        for pointer in pii.as_array().ok_or_else(bad)? {
            sensitive.insert(data(pointer)?);
        }
    }
    let mut tree = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for op in ops {
        let name = data(&op["op"])?;
        let mut change = if matches!(name, "replace_span" | "anchored_replace") {
            let span = anchor(input, op)?;
            Change {
                pointer: format!("/@bytes/{}", span.start),
                span,
                op: "replace".into(),
                after: data(&op["replacement"])?.to_owned(),
                private: false,
                marker: false,
            }
        } else {
            if tree.is_none() {
                tree = Some(spans::parse(p.profile, input)?);
            }
            spans::resolve(
                input,
                p.profile,
                tree.as_ref().ok_or_else(bad)?,
                op,
                patch.get("marker"),
            )?
        };
        if !seen.insert(change.pointer.clone()) {
            return Err(overlap());
        }
        let tagged = sensitive.remove(change.pointer.as_str());
        change.private = tagged || flag(op, "pii")? || name == "redact";
        out.push(change);
    }
    if !sensitive.is_empty() {
        return Err(bad());
    }
    out.sort_by_key(|x| (x.span.start, x.span.end));
    spans::separators(input, p.profile, &mut out)?;
    if out
        .windows(2)
        .any(|pair| matches!(pair,[a,b] if a.span.end>b.span.start))
    {
        return Err(overlap());
    }
    Ok(out)
}
fn overlap() -> Error {
    Error::invalid(
        "overlapping_edits",
        "select distinct, disjoint spans in the original document",
    )
}
fn validate(p: &Request<'_>, s: &str) -> Result<()> {
    crate::check(
        p.profile,
        s.as_bytes(),
        &p.context,
        &Limits::bounded(),
        &NeverCancel,
    )
    .map_err(|_reader| {
        Error::invalid(
            "edit_format",
            "artifact fails the selected format or requires a reader resource",
        )
    })
}
fn splice(input: &str, changes: &[Change], restore_markers: bool) -> Result<String> {
    let mut out = String::new();
    let mut pos = 0;
    for c in changes {
        out.push_str(input.get(pos..c.span.start).ok_or_else(overlap)?);
        if restore_markers && c.marker {
            out.push_str(input.get(c.span.clone()).ok_or_else(bad)?);
        } else {
            out.push_str(&c.after);
        }
        pos = c.span.end;
        if out.len() > MAX {
            return Err(bad());
        }
    }
    out.push_str(input.get(pos..).ok_or_else(bad)?);
    if out.len() > MAX {
        return Err(bad());
    }
    Ok(out)
}
// Keep marker commitments tied to their exact original value even when
// canonicalization changes surrounding separators or reorders whole members.
fn canonical_changes(input: &str, out: &str, changes: Vec<Change>) -> Result<Vec<Change>> {
    let private = changes.iter().any(|c| c.private);
    let whole = || {
        vec![Change {
            span: 0..input.len(),
            pointer: String::new(),
            after: out.to_owned(),
            op: "replace".into(),
            private,
            marker: false,
        }]
    };
    if !changes.iter().any(|c| c.op == "redact") {
        return Ok(whole());
    }
    let seal_layout = changes.iter().any(|c| c.private && c.op != "redact");
    let mut markers = Vec::new();
    for change in changes.iter().filter(|c| c.op == "redact") {
        let mut found = out.match_indices(&change.after);
        let Some((at, _)) = found.next() else {
            return Err(bad());
        };
        if found.next().is_some() {
            return Err(bad());
        }
        markers.push(at..at + change.after.len());
    }
    if !markers
        .iter()
        .is_sorted_by(|left, right| left.end <= right.start)
    {
        return Err(Error::invalid(
            "canonical_marker_order",
            "canonical key ordering crosses private markers; normalize first or redact without --canonical",
        ));
    }
    let mut result = Vec::new();
    let gap = |result: &mut Vec<Change>, start: Range<usize>, end: Range<usize>| -> Result<()> {
        let after = out.get(end).ok_or_else(bad)?;
        if input.get(start.clone()) != Some(after) {
            result.push(Change {
                span: start,
                pointer: format!("/@canonical/{}", result.len()),
                after: after.into(),
                op: "replace".into(),
                private: seal_layout,
                marker: false,
            });
        }
        Ok(())
    };
    let (mut a, mut b) = (0, 0);
    for (mut change, target) in changes
        .into_iter()
        .filter(|c| c.op == "redact")
        .zip(markers)
    {
        gap(&mut result, a..change.span.start, b..target.start)?;
        a = change.span.end;
        b = target.end;
        change.after = out.get(target).ok_or_else(bad)?.into();
        result.push(change);
    }
    gap(&mut result, a..input.len(), b..out.len())?;
    if result.len() > MAX_OPS {
        return Err(bad());
    }
    Ok(result)
}
/// Resolve all operations against the same source, check the postimage and seal the trace.
///
/// # Errors
/// Invalid input, overlapping operations, entropy failure and invalid postimages are refused.
#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
pub fn apply(p: &Request<'_>, input: &str, patch: &V) -> Result<Product> {
    if input.len() > MAX {
        return Err(bad());
    }
    validate(p, input)?;
    let mut changes = changes(input, p, patch)?;
    let mut salts = audit::Salts::new(p.seed)?;
    for c in &mut changes {
        if c.op == "redact" {
            let original = input.get(c.span.clone()).ok_or_else(bad)?;
            let commitment = salts.commit(&c.pointer, "before", original)?;
            c.after = if c.marker {
                json!({(MARKER):{"commitment":commitment}}).to_string()
            } else {
                json!(format!("REDACTED:{commitment}")).to_string()
            };
        }
    }
    let mut out = splice(input, &changes, false)?;
    let masked = p.allow_withheld
        && (crate::is_foundation(p.profile) || crate::is_cert(p.profile))
        && changes.iter().any(|c| c.marker);
    if masked {
        parse(&out)?;
        validate(p, &splice(input, &changes, true)?)?;
    } else {
        validate(p, &out)?;
    }
    if p.canonical {
        if p.profile != Profile::Json
            && !crate::is_foundation(p.profile)
            && !crate::is_cert(p.profile)
        {
            return Err(bad());
        }
        let normalized = if p.profile == Profile::Json {
            canonical::jcs(&parse(&out)?)?
        } else if masked {
            encoded(parse(&out)?)?
        } else {
            String::from_utf8(crate::serialize(
                p.profile,
                out.as_bytes(),
                &Limits::bounded(),
                &NeverCancel,
                false,
            )?)
            .map_err(|_encoding| bad())?
        };
        if out != normalized {
            out = normalized;
            changes = canonical_changes(input, &out, changes)?;
        }
    }
    let predecessor = p
        .predecessor
        .map(|s| {
            let trace = parse(s)?;
            verify(&trace, None, Some(input), None, None)?;
            if trace["target_format"] != p.format {
                return Err(mismatch());
            }
            Ok(digest(s))
        })
        .transpose()?;
    audit::record(p, input, out, &changes, predecessor, &mut salts)
}

#[cfg(test)]
mod tests {
    use super::{Profile, Request, Result, apply, encoded, parse, redact_trace, verify};
    use serde_json::json;
    #[test]
    fn private_openings_bind_each_utf8_preimage_and_its_byte_count()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let seed = "aa".repeat(32);
        let source = r#"{"name":"Zoë","n":7}"#;
        let product = apply(
            &Request {
                profile: Profile::Json,
                format: "json",
                seed: Some(&seed),
                context: crate::Context::default(),
                allow_withheld: false,
                canonical: false,
                hide_original_digest: true,
                predecessor: None,
            },
            source,
            &json!({"format":"regen.edit-patch/1","ops":[{"op":"redact","pointer":"/name"}]}),
        )?;
        let edited = product.edited.as_deref().ok_or("missing output")?;
        assert!(!edited.contains("Zoë"));
        assert!(!encoded(product.trace.clone())?.contains("Zoë"));
        let check = |vault: Option<&serde_json::Value>| {
            verify(
                &product.trace,
                None,
                Some(edited),
                vault,
                product.disclosure.as_ref(),
            )
        };
        let withheld = check(None)?;
        assert_eq!(withheld.withheld_hunks, 1);
        assert!(withheld.restored.is_none() && !withheld.original_bound);
        let vault = product
            .openings
            .as_ref()
            .ok_or("missing private openings")?;
        assert_eq!(check(Some(vault))?.restored.as_deref(), Some(source));
        assert_eq!(vault.pointer("/hunks/0/before/bytes"), Some(&json!(6)));
        for (pointer, replacement) in [
            ("/hunks/0/before/bytes", json!(7)),
            ("/hunks/0/before_utf8", json!(r#""Zoé""#)),
            ("/hunks/0/after/salt", json!("00".repeat(32))),
            ("/hunks", json!([])),
        ] {
            let mut changed = vault.clone();
            *changed
                .pointer_mut(pointer)
                .ok_or("missing private field")? = replacement;
            let error = check(Some(&changed))
                .err()
                .ok_or("accepted changed vault")?;
            assert_eq!(error.code, "edit_mismatch", "{pointer}");
        }
        Ok(())
    }

    #[test]
    fn opened_trace_matches_after_selective_sealing() -> Result<()> {
        let seed = "aa".repeat(32);
        let run = |profile, format, input: &str, ops| {
            apply(
                &Request {
                    profile,
                    format,
                    seed: Some(&seed),
                    context: crate::Context::default(),
                    allow_withheld: false,
                    canonical: false,
                    hide_original_digest: false,
                    predecessor: None,
                },
                input,
                &json!({"format":"regen.edit-patch/1","ops":ops}),
            )
        };
        let source = "{\"a\":2,\"b\":3,\"c\":4}";
        let edited = run(
            Profile::Json,
            "json",
            source,
            json!([{"op":"remove","pointer":"/b"},{"op":"remove","pointer":"/c"}]),
        )?;
        assert_eq!(edited.edited.as_deref(), Some("{\"a\":2}"));
        let trace = parse(&encoded(edited.trace)?)?;
        let hidden = redact_trace(trace, &[], true, true, Some(&seed), None)?;
        let checked = verify(
            &hidden.trace,
            None,
            edited.edited.as_deref(),
            hidden.openings.as_ref(),
            hidden.disclosure.as_ref(),
        )?;
        assert_eq!(checked.restored.as_deref(), Some(source));
        assert_eq!(checked.withheld_hunks, 0);
        assert!(checked.original_bound);
        assert!(hidden.derivation.is_some());
        assert!(checked.segments > 0);
        let insert = run(
            Profile::Json,
            "json",
            "{}",
            json!([{"op":"insert","pointer":"/a","value":2},{"op":"insert","pointer":"/b","value":3}]),
        )?;
        assert_eq!(
            parse(insert.edited.as_deref().unwrap_or_default())?,
            json!({"a":2,"b":3})
        );
        #[cfg(feature = "toml")]
        {
            let toml = run(
                Profile::Toml,
                "toml",
                "[parent]\na.b = 1\n",
                json!([{"op":"insert","pointer":"/parent/a/c","value":2}]),
            )?;
            assert_eq!(
                toml.edited.as_deref(),
                Some("[parent]\na.b = 1\na.\"c\" = 2\n")
            );
        }
        #[cfg(feature = "yaml")]
        {
            let yaml = run(
                Profile::Yaml,
                "yaml",
                "x: |\n  red\n  blue\ny: ok\n",
                json!([{"op":"set","pointer":"/x","value":"a"}]),
            )?;
            assert_eq!(yaml.edited.as_deref(), Some("x: \"a\"\ny: ok\n"));
        }
        Ok(())
    }
}
