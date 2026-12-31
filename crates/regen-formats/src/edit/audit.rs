// SPDX-License-Identifier: Apache-2.0
//! Geometry is checked independently of custody. A withheld side is never
//! considered opened merely because its length or its public hash matches.
#![expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
use super::{
    Change, Error, MAX, MAX_OPS, Product, Range, Request, Result, V, bad, bytes, closed, count,
    data, digest, encoded, json, mismatch, need, sha256,
};
use std::collections::{BTreeMap, BTreeSet};

const TRACE: &str = "regen.surgical-edit/1";
fn unhex(s: &str) -> Result<[u8; 32]> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(bad());
    }
    let mut out = [0; 32];
    for (n, pair) in out.iter_mut().zip(s.as_bytes().as_chunks::<2>().0) {
        *n = u8::from_str_radix(std::str::from_utf8(pair).map_err(|_utf| bad())?, 16)
            .map_err(|_hex| bad())?;
    }
    Ok(out)
}
fn raw(s: &V) -> Result<[u8; 32]> {
    unhex(data(s)?.strip_prefix("sha256:").ok_or_else(bad)?)
}
fn commitment(salt: &str, hash: &V) -> Result<String> {
    let pair = [unhex(salt)?, raw(hash)?];
    Ok(format!("sha256:{}", sha256(pair.as_flattened())))
}
pub(super) struct Salts {
    seed: Option<[u8; 32]>,
    salts: BTreeMap<(String, &'static str), String>,
}
impl Salts {
    pub(super) fn new(seed: Option<&str>) -> Result<Self> {
        Ok(Self {
            seed: seed.map(unhex).transpose()?,
            salts: BTreeMap::new(),
        })
    }
    fn salt(&mut self, pointer: &str, side: &'static str) -> Result<String> {
        if let Some(s) = self.salts.get(&(pointer.to_owned(), side)) {
            return Ok(s.clone());
        }
        let mut entropy = [0u8; 32];
        if let Some(b) = self.seed {
            entropy = b;
        } else {
            regen_core::host_fs::os_entropy(&mut entropy)
                .map_err(|_rng| Error::invalid("edit_entropy", "OS entropy unavailable"))?;
        }
        let mut material = entropy.to_vec();
        material.extend_from_slice(format!("regen.surgical-edit/1/{side}/{pointer}").as_bytes());
        let salt = sha256(&material);
        self.salts.insert((pointer.to_owned(), side), salt.clone());
        Ok(salt)
    }
    pub(super) fn commit(&mut self, pointer: &str, side: &'static str, s: &str) -> Result<String> {
        commitment(&self.salt(pointer, side)?, &V::String(digest(s)))
    }
}
fn span(start: usize, end: usize) -> V {
    json!({"start":start,"end":end})
}
fn segment(a: usize, b: usize, s: &str) -> V {
    json!({"before_start":a,"after_start":b,"bytes":s.len(),"sha256":digest(s)})
}
fn hunks(v: &V) -> Result<&[V]> {
    v["hunks"].as_array().map(Vec::as_slice).ok_or_else(bad)
}
fn hunk_id(i: usize) -> String {
    format!("hunk-{:04}", i + 1)
}
pub(super) fn record(
    p: &Request<'_>,
    input: &str,
    out: String,
    changes: &[Change],
    predecessor: Option<String>,
    salts: &mut Salts,
) -> Result<Product> {
    let mut rows = Vec::new();
    let mut gaps = Vec::new();
    let mut hidden = BTreeSet::new();
    let (mut a, mut b) = (0, 0);
    for (i, c) in changes.iter().enumerate() {
        let gap = input.get(a..c.span.start).ok_or_else(bad)?;
        if !gap.is_empty() {
            gaps.push(segment(a, b, gap));
        }
        b += gap.len();
        let before = input.get(c.span.clone()).ok_or_else(bad)?;
        let after = &c.after;
        rows.push(json!({"id":hunk_id(i),"pointer":c.pointer,"op":c.op,"redacted":false,
          "before_span":span(c.span.start,c.span.end),"after_span":span(b,b+after.len()),
          "before_utf8":before,"after_utf8":after,"before_sha256":digest(before),"after_sha256":digest(after)}));
        if c.private {
            hidden.insert(i);
        }
        a = c.span.end;
        b += after.len();
    }
    if let Some(tail) = input.get(a..).filter(|s| !s.is_empty()) {
        gaps.push(segment(a, b, tail));
    }
    let mut trace = json!({"format":TRACE,"id":"edit-1","target_format":p.format,"canonicalized":p.canonical,
        "original":bytes(input),"output":bytes(&out),"reversible":{"mode":"bytes","requires_openings":false},
        "hunks":rows,"unchanged_segments":gaps});
    if let Some(hash) = predecessor {
        trace["predecessor_trace_sha256"] = json!(hash);
    }
    let mut product = seal(trace, &hidden, p.hide_original_digest, salts, None)?;
    verify(
        &product.trace,
        Some(input),
        Some(&out),
        product.openings.as_ref(),
        product.disclosure.as_ref(),
    )?;
    product.edited = Some(out);
    Ok(product)
}
fn place(h: &V) -> V {
    let mut obj = json!({"occurrence":h["id"]});
    if h["pointer"] != "" {
        obj["pointer"] = h["pointer"].clone();
    }
    obj
}
fn wire(trace: &V, original: &V, private: &[V]) -> Result<(V, V)> {
    let mut omissions = Vec::new();
    let mut openings = Vec::new();
    for (i, h) in hunks(trace)?
        .iter()
        .filter(|h| h["redacted"] == true)
        .enumerate()
    {
        let mut item = place(h);
        item["class"] = json!("internal");
        item["commitment"] = h["before_commitment"].clone();
        omissions.push(item);
        let mut opening = place(h);
        let secret = private.get(i).ok_or_else(mismatch)?;
        for k in ["salt", "sha256", "bytes"] {
            opening[k] = secret["before"][k].clone();
        }
        openings.push(opening);
    }
    let hidden = commitment(data(&original["salt"])?, &original["sha256"])?;
    let mut disclosure = json!({"format":"critx-wire.disclosure/1","id":"disclosure","original":{"commitment":hidden},"omissions":omissions});
    // Inline clients receive the same member order used by the file writer.
    disclosure.sort_all_objects();
    let binding = bytes(&encoded(disclosure.clone())?);
    let vault = json!({"format":"critx-wire.openings/1","id":"openings","original":original,"disclosure":binding,"openings":openings});
    Ok((disclosure, vault))
}
fn binder(trace: &V, disclosure: Option<&V>) -> Result<V> {
    let original = if trace["original"].get("commitment").is_some() {
        json!({"occurrence":"disclosure.json","sha256":digest(&encoded(disclosure.ok_or_else(bad)?.clone())?)})
    } else {
        json!({"occurrence":"original","sha256":trace["original"]["sha256"]})
    };
    Ok(
        json!({"format":"critx-wire.derivation/1","id":"edit","relation":"explicit_projection","original":original,
        "derivative":{"occurrence":"edited","sha256":trace["output"]["sha256"]},
        "operation":{"occurrence":"edit-trace.json","sha256":digest(&encoded(trace.clone())?)}}),
    )
}
fn seal(
    mut trace: V,
    selected: &BTreeSet<usize>,
    hide: bool,
    salts: &mut Salts,
    prior: Option<&V>,
) -> Result<Product> {
    let mut private = Vec::new();
    let mut previous = prior.map(hunks).transpose()?.unwrap_or_default().iter();
    for (n, h) in trace["hunks"]
        .as_array_mut()
        .ok_or_else(bad)?
        .iter_mut()
        .enumerate()
    {
        if h["redacted"] == true {
            private.push(previous.next().ok_or_else(need)?.clone());
            continue;
        }
        if !selected.contains(&n) {
            continue;
        }
        let pointer = data(&h["pointer"])?.to_owned();
        let mut secret = json!({"id":h["id"]});
        let fields = h.as_object_mut().ok_or_else(bad)?;
        fields.insert("redacted".into(), json!(true));
        fields.insert("pii_class".into(), json!("internal"));
        for side in ["before", "after"] {
            let field = format!("{side}_utf8");
            let text = fields.shift_remove(&field).ok_or_else(bad)?;
            let hash = fields
                .shift_remove(&format!("{side}_sha256"))
                .ok_or_else(bad)?;
            let salt = salts.salt(&pointer, side)?;
            fields.insert(
                format!("{side}_commitment"),
                json!(commitment(&salt, &hash)?),
            );
            secret[side] = json!({"salt":salt,"sha256":hash,"bytes":data(&text)?.len()});
            secret[field] = text;
        }
        private.push(secret);
    }
    let mut disclosure = None;
    let mut openings = None;
    if !private.is_empty() {
        let mut original = prior.map_or_else(
            || trace["original"].clone(),
            |o| o["wire_openings"]["original"].clone(),
        );
        if prior.is_none() {
            original["salt"] = json!(salts.salt("", "original")?);
        }
        trace["reversible"]["requires_openings"] = json!(true);
        let (d, w) = wire(&trace, &original, &private)?;
        // Whole-document hunks would otherwise publish the private
        // preimage's digest a second time in the file binding.
        if hide
            || private
                .iter()
                .any(|h| h.pointer("/before/sha256") == trace.pointer("/original/sha256"))
        {
            trace["original"] = d["original"].clone();
        }
        let private_hashes: BTreeSet<_> = private
            .iter()
            .flat_map(|h| ["before", "after"].map(|side| &h[side]))
            .filter(|side| side["bytes"] != 0)
            .filter_map(|side| side["sha256"].as_str())
            .collect();
        // Another public change with the same raw preimage would identify
        // the sealed value. Refuse rather than publish a partial redaction.
        for h in hunks(&trace)?.iter().filter(|h| h["redacted"] == false) {
            if ["before_sha256", "after_sha256"]
                .iter()
                .any(|k| h[k].as_str().is_some_and(|s| private_hashes.contains(s)))
            {
                return Err(Error::invalid(
                    "edit_privacy",
                    "the same private slice occurs in another hunk; include every matching change",
                ));
            }
        }
        disclosure = Some(d);
        openings = Some(
            json!({"format":"regen.edit-openings/1","wire_openings":w,"hunks":private,"trace_sha256":digest(&encoded(trace.clone())?)}),
        );
    } else if hide {
        return Err(bad());
    }
    let derivation = Some(binder(&trace, disclosure.as_ref())?);
    #[cfg(feature = "foundation")]
    for item in derivation
        .iter()
        .chain(disclosure.iter())
        .chain(openings.iter().map(|o| &o["wire_openings"]))
    {
        crate::foundation::read(
            crate::Profile::CritxBinder,
            encoded(item.clone())?.as_bytes(),
            &super::Limits::bounded(),
            &super::NeverCancel,
        )?;
    }
    Ok(Product {
        edited: None,
        trace,
        derivation,
        disclosure,
        openings,
    })
}
/// Remove selected public preimages. Existing private hunks require their old vault.
///
/// # Errors
/// Refuses a malformed trace, missing selections or inconsistent prior openings.
pub fn redact_trace(
    trace: V,
    pointers: &[String],
    all: bool,
    hide: bool,
    seed: Option<&str>,
    prior: Option<&V>,
) -> Result<Product> {
    verify(&trace, None, None, prior, None)?;
    let mut pending: BTreeSet<_> = pointers.iter().map(String::as_str).collect();
    let mut selected = BTreeSet::new();
    for (i, h) in hunks(&trace)?.iter().enumerate() {
        if pending.remove(data(&h["pointer"])?) || all {
            selected.insert(i);
        }
    }
    if selected.is_empty() || !pending.is_empty() {
        return Err(bad());
    }
    let product = seal(trace, &selected, hide, &mut Salts::new(seed)?, prior)?;
    verify(
        &product.trace,
        None,
        None,
        product.openings.as_ref(),
        product.disclosure.as_ref(),
    )?;
    Ok(product)
}

/// Reconstructed bytes exist only with an edited artifact and all required secrets.
pub struct Audit {
    pub restored: Option<String>,
    pub withheld_hunks: usize,
    pub segments: usize,
    pub original_bound: bool,
}
impl std::fmt::Debug for Audit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audit")
            .field("withheld_hunks", &self.withheld_hunks)
            .finish_non_exhaustive()
    }
}
fn ensure(b: bool) -> Result<()> {
    if b { Ok(()) } else { Err(mismatch()) }
}
fn binding(v: &V, s: Option<&str>) -> Result<usize> {
    closed(v, &["bytes", "sha256"])?;
    raw(&v["sha256"])?;
    let n = count(&v["bytes"])?;
    ensure(n <= MAX && s.is_none_or(|x| *v == bytes(x)))?;
    Ok(n)
}
fn range(v: &V) -> Result<Range<usize>> {
    closed(v, &["start", "end"])?;
    let span = count(&v["start"])?..count(&v["end"])?;
    ensure(span.start <= span.end && span.end <= MAX)?;
    Ok(span)
}
fn slice(text: Option<&str>, r: Range<usize>) -> Result<Option<&str>> {
    text.map(|s| s.get(r).ok_or_else(mismatch)).transpose()
}
fn secret_side<'a>(h: &V, secret: &'a V, side: &str) -> Result<&'a str> {
    let s = &secret[side];
    closed(s, &["salt", "sha256", "bytes"])?;
    let text = data(&secret[format!("{side}_utf8")])?;
    ensure(
        count(&s["bytes"])? == text.len()
            && s["sha256"] == digest(text)
            && h[format!("{side}_commitment")] == commitment(data(&s["salt"])?, &s["sha256"])?,
    )?;
    Ok(text)
}
fn originals(trace: &V, vault: &V, disclosure: Option<&V>) -> Result<usize> {
    closed(vault, &["format", "wire_openings", "hunks", "trace_sha256"])?;
    ensure(
        vault["format"] == "regen.edit-openings/1"
            && vault["trace_sha256"] == digest(&encoded(trace.clone())?),
    )?;
    let original = &vault["wire_openings"]["original"];
    closed(original, &["salt", "bytes", "sha256"])?;
    let (d, w) = wire(trace, original, hunks(vault)?)?;
    ensure(w == vault["wire_openings"] && disclosure.is_none_or(|x| *x == d))?;
    if trace["original"].get("commitment").is_some() {
        ensure(trace["original"] == d["original"])?;
    } else {
        ensure(
            ["bytes", "sha256"]
                .iter()
                .all(|k| original[k] == trace["original"][k]),
        )?;
    }
    count(&original["bytes"])
}
struct Gaps<'a> {
    list: std::slice::Iter<'a, V>,
    source: Option<&'a str>,
    output: Option<&'a str>,
    restored: String,
    a: usize,
    b: usize,
}
impl Gaps<'_> {
    fn gap(&mut self, a: usize, b: usize) -> Result<()> {
        ensure(a >= self.a && b >= self.b && a - self.a == b - self.b)?;
        if b > self.b {
            let item = self.list.next().ok_or_else(mismatch)?;
            closed(item, &["before_start", "after_start", "bytes", "sha256"])?;
            raw(&item["sha256"])?;
            ensure(
                count(&item["before_start"])? == self.a
                    && count(&item["after_start"])? == self.b
                    && count(&item["bytes"])? == a - self.a,
            )?;
            let before = slice(self.source, self.a..a)?;
            let after = slice(self.output, self.b..b)?;
            for s in before.into_iter().chain(after) {
                ensure(item["sha256"] == digest(s))?;
            }
            if let Some(s) = after {
                self.restored.push_str(s);
            }
        }
        Ok(())
    }
    fn hunk(&mut self, h: &V, secret: Option<&V>) -> Result<()> {
        let a = range(&h["before_span"])?;
        let b = range(&h["after_span"])?;
        self.gap(a.start, b.start)?;
        let redacted = h["redacted"].as_bool().ok_or_else(bad)?;
        let mut keys = vec![
            "id",
            "op",
            "pointer",
            "redacted",
            "before_span",
            "after_span",
        ];
        if redacted {
            keys.extend(["pii_class", "before_commitment", "after_commitment"]);
        } else {
            keys.extend(["before_utf8", "after_utf8", "before_sha256", "after_sha256"]);
        }
        closed(h, &keys)?;
        let op = data(&h["op"])?;
        ensure(match op {
            "insert" => a.is_empty(),
            "remove" => b.is_empty(),
            "redact" => redacted,
            "replace" => true,
            _ => false,
        })?;
        if redacted {
            ensure(h["pii_class"] == "internal")?;
            if let Some(x) = secret {
                closed(x, &["id", "before", "after", "before_utf8", "after_utf8"])?;
                ensure(x["id"] == h["id"])?;
            }
        }
        for (side, r, artifact) in [
            ("before", a.clone(), self.source),
            ("after", b.clone(), self.output),
        ] {
            let captured = slice(artifact, r.clone())?;
            let s = if redacted {
                raw(&h[format!("{side}_commitment")])?;
                let Some(x) = secret else { continue };
                secret_side(h, x, side)?
            } else {
                let s = data(&h[format!("{side}_utf8")])?;
                ensure(h[format!("{side}_sha256")] == digest(s))?;
                s
            };
            ensure(s.len() == r.len() && captured.is_none_or(|x| s == x))?;
            if side == "before" {
                self.restored.push_str(s);
            }
        }
        self.a = a.end;
        self.b = b.end;
        Ok(())
    }
}
fn verify_disclosure(trace: &V, rows: &[V], private: usize, disclosure: Option<&V>) -> Result<()> {
    if let Some(d) = disclosure {
        closed(d, &["format", "id", "original", "omissions"])?;
        closed(&d["original"], &["commitment"])?;
        ensure(d["id"] == "disclosure" && private > 0)?;
        let omissions = d["omissions"].as_array().ok_or_else(mismatch)?;
        ensure(d["format"] == "critx-wire.disclosure/1" && omissions.len() == private)?;
        raw(&d["original"]["commitment"])?;
        if trace["original"].get("commitment").is_some() {
            ensure(trace["original"] == d["original"])?;
        }
        for (h, o) in rows.iter().filter(|h| h["redacted"] == true).zip(omissions) {
            let mut item = place(h);
            item["class"] = json!("internal");
            item["commitment"] = h["before_commitment"].clone();
            ensure(item == *o)?;
        }
    }
    Ok(())
}
/// Verify the supplied disclosure bytes before decoding any of their JSON fields.
///
/// # Errors
/// Private verification requires the exact disclosure bound by the openings.
/// Returns the same trace and opening refusals as [`verify`].
pub fn verify_bytes(
    trace: &V,
    original: Option<&str>,
    edited: Option<&str>,
    vault: Option<&V>,
    disclosure: Option<&str>,
) -> Result<Audit> {
    if let Some(vault) = vault
        && !disclosure.is_some_and(|text| vault["wire_openings"]["disclosure"] == bytes(text))
    {
        return Err(Error::invalid(
            "edit_mismatch",
            "disclosure does not match the private wire openings",
        ));
    }
    let decoded = disclosure.map(super::parse).transpose()?;
    verify(trace, original, edited, vault, decoded.as_ref())
}

/// Check exact coverage and bindings for every supplied byte stream.
///
/// # Errors
/// Refuses unknown fields, inconsistent spans, changed bytes and invalid openings.
pub fn verify(
    trace: &V,
    original: Option<&str>,
    edited: Option<&str>,
    vault: Option<&V>,
    disclosure: Option<&V>,
) -> Result<Audit> {
    closed(
        trace,
        &[
            "format",
            "id",
            "target_format",
            "canonicalized",
            "predecessor_trace_sha256",
            "original",
            "output",
            "reversible",
            "hunks",
            "unchanged_segments",
        ],
    )?;
    let id = data(&trace["id"])?;
    let name = data(&trace["target_format"])?;
    ensure(
        trace["format"] == TRACE
            && regen_core::valid_id(id)
            && regen_core::valid_id(name)
            && trace["canonicalized"].is_boolean(),
    )?;
    if let Some(hash) = trace.get("predecessor_trace_sha256") {
        raw(hash)?;
    }
    let rows = hunks(trace)?;
    let private = rows.iter().filter(|h| h["redacted"] == true).count();
    ensure(
        (1..=MAX_OPS).contains(&rows.len())
            && trace["reversible"] == json!({"mode":"bytes","requires_openings":private>0}),
    )?;
    let length = binding(&trace["output"], edited)?;
    let mut expected = if let Some(c) = trace["original"].get("commitment") {
        ensure(private > 0)?;
        closed(&trace["original"], &["commitment"])?;
        raw(c)?;
        original.map(str::len)
    } else {
        Some(binding(&trace["original"], original)?)
    };
    if let Some(v) = vault {
        ensure(private > 0 && hunks(v)?.len() == private)?;
        let n = originals(trace, v, disclosure)?;
        ensure(
            expected.is_none_or(|len| len == n)
                && n <= MAX
                && original.is_none_or(|s| digest(s) == v["wire_openings"]["original"]["sha256"]),
        )?;
        expected = Some(n);
    }
    verify_disclosure(trace, rows, private, disclosure)?;
    let mut secrets = vault.map(hunks).transpose()?.unwrap_or_default().iter();
    let segments = trace["unchanged_segments"].as_array().ok_or_else(bad)?;
    let mut gaps = Gaps {
        list: segments.iter(),
        source: original,
        output: edited,
        restored: String::new(),
        a: 0,
        b: 0,
    };
    let mut pointers = BTreeSet::new();
    for (i, h) in rows.iter().enumerate() {
        ensure(h["id"] == hunk_id(i) && pointers.insert(data(&h["pointer"])?))?;
        super::spans::tokens(data(&h["pointer"])?)?;
        gaps.hunk(
            h,
            if h["redacted"] == true {
                secrets.next()
            } else {
                None
            },
        )?;
    }
    let remaining = length.checked_sub(gaps.b).ok_or_else(mismatch)?;
    let total = gaps.a + remaining;
    ensure(total <= MAX && expected.is_none_or(|n| n == total))?;
    gaps.gap(total, length)?;
    ensure(gaps.list.next().is_none())?;
    let withheld_hunks = if vault.is_some() { 0 } else { private };
    let restored = if edited.is_some() && withheld_hunks == 0 {
        let hash = vault.map_or(&trace["original"]["sha256"], |v| {
            &v["wire_openings"]["original"]["sha256"]
        });
        ensure(digest(&gaps.restored) == *hash && original.is_none_or(|s| s == gaps.restored))?;
        Some(gaps.restored)
    } else {
        None
    };
    Ok(Audit {
        restored,
        withheld_hunks,
        segments: segments.len(),
        original_bound: vault.is_some() || trace["original"].get("sha256").is_some(),
    })
}
