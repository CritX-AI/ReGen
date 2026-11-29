// SPDX-License-Identifier: Apache-2.0
//! Pure control preparation only; execution and installation stay in the shared CLI path.
use regen_core::{BoundedBytes, Error, Result, StreamHasher, contracts::Limits};
use regen_formats::json::{Document, Kind};
use serde_json::{Value, json};
use std::borrow::Cow;

pub(super) fn configuration(
    input: &Document<'_>,
    pointer: &str,
    text: bool,
    limits: &Limits,
) -> Result<Vec<u8>> {
    if pointer.len() as u64 > limits.control_bytes {
        return Err(Error::limit("JSON pointer bytes"));
    }
    if !pointer.is_empty() && !pointer.starts_with('/') {
        return Err(Error::invalid(
            "pointer",
            "JSON pointer must be empty (the root) or begin with /",
        ));
    }
    let depth = if pointer.is_empty() {
        0
    } else {
        pointer.bytes().filter(|b| *b == b'/').count()
    };
    if depth as u64 > limits.depth.min(64) {
        return Err(Error::limit("JSON pointer depth"));
    }
    let mut segments = Vec::with_capacity(depth);
    let mut current = input.root();
    for token in pointer.split('/').skip(1) {
        let key = decode(token)?;
        match &current.kind {
            Kind::Object(_) => {
                if key.chars().count() > 4096 {
                    return Err(Error::limit("pointer key scalars"));
                }
                current = current.get(&key).ok_or_else(|| {
                    Error::invalid("pointer_missing", "JSON pointer object member is absent")
                })?;
                segments.push(json!({"kind":"key","key":key}));
            }
            Kind::Array(values) => {
                if key.is_empty()
                    || (key.len() > 1 && key.starts_with('0'))
                    || !key.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(Error::invalid(
                        "pointer_index",
                        "array pointer requires 0 or a nonzero decimal index without leading zeros",
                    ));
                }
                let index: usize = key.parse().map_err(|_| {
                    Error::invalid("pointer_index", "array pointer index is out of range")
                })?;
                current = values.get(index).ok_or_else(|| {
                    Error::invalid("pointer_missing", "JSON pointer array index is absent")
                })?;
                segments.push(json!({"kind":"index","index":index}));
            }
            _ => {
                return Err(Error::invalid(
                    "pointer_type",
                    "JSON pointer cannot traverse a scalar value",
                ));
            }
        }
    }
    let value = if text {
        json!(segments)
    } else {
        json!({"format":"regen.select-config/1","paths":[segments],"missing":"reject"})
    };
    encode(&value, limits)
}

fn decode(token: &str) -> Result<Cow<'_, str>> {
    if !token.contains('~') {
        return Ok(Cow::Borrowed(token));
    }
    let mut decoded = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        decoded.push(if c == '~' {
            match chars.next() {
                Some('0') => '~',
                Some('1') => '/',
                _ => {
                    return Err(Error::invalid(
                        "pointer_escape",
                        "JSON pointer permits only ~0 and ~1 escapes",
                    ));
                }
            }
        } else {
            c
        });
    }
    Ok(Cow::Owned(decoded))
}

fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
    let mut bytes = BoundedBytes::new(limits.control_bytes.min(limits.memory_bytes / 8));
    serde_json::to_writer(&mut bytes, value)
        .map_err(|_| Error::limit("generated control bytes"))?;
    Ok(bytes.into_bytes())
}

pub(super) fn declaration(text: bool, limits: &Limits) -> Result<Vec<u8>> {
    encode(
        &json!({
            "id":"result","role":"primary",
            "media_type":if text {"text/plain"} else {"application/json"},
            "profile":{"id":if text {"asset-inventory-and-opaque-copy"} else {"json-rfc8259-unique-utf8"},
                "version":"1.0.0","sha256":regen_build::PROFILES_SHA256},
            "kind":"primary_required",
            "maximum_bytes":limits.output_bytes.min(limits.stream_bytes).min(limits.memory_bytes / 8)
        }),
        limits,
    )
}

pub(super) fn request(
    inputs: &[(&str, &Document<'_>)],
    config: &Document<'_>,
    declaration: &Document<'_>,
    operation: &str,
) -> String {
    let mut hash = StreamHasher::new();
    hash.update(b"regen.simple-request/2\n");
    hash.update(&(operation.len() as u64).to_le_bytes());
    hash.update(operation.as_bytes());
    hash.update(&(inputs.len() as u64).to_le_bytes());
    for (id, document) in inputs {
        hash.update(&(id.len() as u64).to_le_bytes());
        hash.update(id.as_bytes());
        hash.update(document.digest().as_bytes());
    }
    hash.update(config.digest().as_bytes());
    hash.update(declaration.digest().as_bytes());
    format!("simple-{}", hash.finish())
}

#[cfg(unix)]
fn directory_contains(
    directory: &std::path::Path,
    path: &std::path::Path,
) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let dir = match std::fs::metadata(directory) {
        Ok(dir) if dir.is_dir() => dir,
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    for ancestor in path.ancestors() {
        match std::fs::metadata(ancestor) {
            Ok(m) if m.dev() == dir.dev() && m.ino() == dir.ino() => return Ok(true),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

#[cfg(all(test, unix))]
#[test]
fn directory_identity_matches_another_spelling_above_a_missing_suffix() -> std::io::Result<()> {
    let absolute = std::env::current_dir()?;
    let relative = std::path::Path::new("./not-created/file");
    assert!(directory_contains(&absolute, relative)?);
    assert!(!directory_contains(relative, &absolute)?);
    Ok(())
}

pub(super) fn protect_sources(
    _root: Option<&std::path::Path>,
    output: &str,
    sources: impl Iterator<Item = impl AsRef<str>>,
) -> Result<()> {
    let valid = regen_build::host::validate_destinations(&[("result".into(), output.into())]);
    #[cfg(any(unix, windows))]
    let physical = _root
        .filter(|_| valid.is_ok())
        .map(regen_build::host::HostRoot::authorize)
        .transpose()?;
    #[cfg(any(unix, windows))]
    let destination = physical
        .as_ref()
        .map(|r| r.comparison_path(output))
        .transpose()?;
    for source in sources {
        let source = source.as_ref();
        let overlaps = |a: &str, b: &str| {
            a.get(..b.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b))
                && (a.len() == b.len() || a.as_bytes().get(b.len()) == Some(&b'/'))
        };
        let spelling = overlaps(source, output) || overlaps(output, source);
        #[cfg(any(unix, windows))]
        let overlap = match (&physical, &destination) {
            (Some(root), Some(dest)) if !spelling => {
                let path = root.comparison_path(source)?;
                #[cfg(unix)]
                {
                    let contains = |dir: &std::path::Path, p: &std::path::Path| {
                        directory_contains(dir, p).map_err(|e| {
                            Error::new(
                                regen_core::contracts::Disposition::ProviderError,
                                "host_io",
                                e.to_string(),
                            )
                        })
                    };
                    contains(dest, &path)? || contains(&path, dest)?
                }
                #[cfg(windows)]
                {
                    path.starts_with(dest) || dest.starts_with(path)
                }
            }
            _ => spelling,
        };
        #[cfg(not(any(unix, windows)))]
        let overlap = spelling;
        if overlap {
            return Err(Error::invalid(
                "input_output_overlap",
                format!("--output {output:?} must be separate from input or control {source:?}"),
            ));
        }
    }
    valid
}
