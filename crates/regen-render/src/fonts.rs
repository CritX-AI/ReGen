// SPDX-License-Identifier: Apache-2.0
//! The fixed machine-text face of ReGen's reading views: a Terminess subset with its
//! licence, provenance and coverage, served from one content-addressed path.
//!
//! A host copies [`files`] below `<base>/<sha256>/` and links [`font_face_css`] for the
//! same base. The base is a relative directory for a self-contained tree, or an absolute
//! shared URL where several sites load the face once. The subset is an OFL Modified
//! Version produced by `scripts/terminess_subset.py`; [`uncovered`] names the characters
//! of a text it does not draw. Characters no Terminess build draws (absent from the complete
//! master as well) are named in the fallback sidecar [`FALLBACK`]: they alone may fall back
//! to the next face of [`MONO_STACK`]. Self-contained documents whose policy admits no font
//! address embed the same subset through [`embedded_font_face_css`].

/// The family every machine-text element names first.
pub const FAMILY: &str = "Terminess Nerd Font Mono";
/// The complete monospace stack: the subset, then installed Terminus and system faces.
pub const MONO_STACK: &str = "\"Terminess Nerd Font Mono\", \"Terminus\", \"Terminus (TTF)\", ui-monospace, \"DejaVu Sans Mono\", monospace";
/// The face's file name inside its content-addressed directory.
pub const FONT_FILE: &str = "terminess-nerd-font-mono-regular.woff2";
/// The subset's WOFF2 bytes.
pub const FONT: &[u8] = include_bytes!("fonts/terminess-nerd-font-mono-regular.woff2");
/// The coverage sidecar: covered codepoint ranges, the request and the source binding.
pub const COVERAGE_FILE: &str = "terminess-nerd-font-mono-regular.coverage.json";
pub const COVERAGE: &str = include_str!("fonts/terminess-nerd-font-mono-regular.coverage.json");
/// The fallback sidecar: the named codepoints no Terminess build draws, bound to the
/// complete master that lacks them.
pub const FALLBACK_FILE: &str = "terminess-nerd-font-mono-regular.fallback.json";
pub const FALLBACK: &str = include_str!("fonts/terminess-nerd-font-mono-regular.fallback.json");
pub const LICENSE_FILE: &str = "terminess-OFL.txt";
pub const LICENSE: &str = include_str!("fonts/terminess-OFL.txt");
pub const PROVENANCE_FILE: &str = "terminess-provenance.json";
pub const PROVENANCE: &str = include_str!("fonts/terminess-provenance.json");
pub const NOTICES_FILE: &str = "companion-fonts-NOTICES.txt";
pub const NOTICES: &str = include_str!("fonts/companion-fonts-NOTICES.txt");
/// The default base of a self-contained tree, relative to the stylesheet that links the face.
pub const LOCAL_BASE: &str = "fonts/";
/// Example base for a host that shares fonts across sites; not a deployment address.
pub const SHARED_BASE: &str = "https://example.org/shared/fonts/";

/// The reading face of ReGen's identity, for hosts that serve prose and labels beside the
/// machine text: IBM Plex Sans, the complete upstream normal variable WOFF2 (`@ibm/plex-sans`
/// 1.1.0, unchanged; provenance in `src/fonts/companion-provenance.json`).
pub mod reading {
    /// The family a reading element names first.
    pub const FAMILY: &str = "IBM Plex Sans";
    /// The reading stack: the face, then platform sans-serif faces.
    pub const STACK: &str = "\"IBM Plex Sans\", system-ui, sans-serif";
    pub const PROVENANCE: &str = include_str!("fonts/companion-provenance.json");
    pub const FONT_FILE: &str = "ibm-plex-sans-normal-variable.woff2";
    pub const FONT: &[u8] = include_bytes!("fonts/ibm-plex-sans-normal-variable.woff2");
    pub const LICENSE_FILE: &str = "ibm-plex-sans-OFL.txt";
    pub const LICENSE: &str = include_str!("fonts/ibm-plex-sans-OFL.txt");
    /// The `@font-face` rule for the face at `url`, over the variable weight range.
    pub fn font_face_css(url: &str) -> String {
        format!(
            "@font-face {{\n  font-family: \"{FAMILY}\";\n  src: url(\"{url}\") format(\"woff2\");\n  font-style: normal;\n  font-weight: 100 700;\n  font-display: swap;\n}}\n"
        )
    }
}

/// The lowercase hexadecimal SHA-256 of [`FONT`]: the directory that addresses it.
pub fn sha256() -> String {
    regen_core::sha256(FONT)
}

/// Every file of the face's directory, by name: the face, its coverage, provenance,
/// licence, component notices and fallback list.
pub fn files() -> [(&'static str, &'static [u8]); 6] {
    [
        (FONT_FILE, FONT),
        (COVERAGE_FILE, COVERAGE.as_bytes()),
        (PROVENANCE_FILE, PROVENANCE.as_bytes()),
        (LICENSE_FILE, LICENSE.as_bytes()),
        (NOTICES_FILE, NOTICES.as_bytes()),
        (FALLBACK_FILE, FALLBACK.as_bytes()),
    ]
}

/// The directory below a base that holds [`files`]: `<base><sha256>/`. An empty base is
/// [`LOCAL_BASE`]; a base without a trailing slash gains one.
pub fn directory(base: &str) -> String {
    let base = if base.is_empty() { LOCAL_BASE } else { base };
    let slash = if base.ends_with('/') { "" } else { "/" };
    format!("{base}{slash}{}/", sha256())
}

/// The URL of the face below a base.
pub fn font_url(base: &str) -> String {
    format!("{}{FONT_FILE}", directory(base))
}

/// A base admitted for [`font_face_css`]: a relative path of portable segments, or an
/// absolute `https:` URL, with nothing a CSS string or URL would need to escape.
pub fn valid_base(base: &str) -> bool {
    let path = match base.strip_prefix("https://") {
        Some(rest) => match rest.split_once('/') {
            Some((host, path))
                if !host.is_empty()
                    && host.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':')
                    }) =>
            {
                path
            }
            _ => return false,
        },
        None => base,
    };
    !base.is_empty()
        && base.len() <= 512
        && !path.starts_with('/')
        && path.split('/').all(|part| {
            part.is_empty()
                || part == ".."
                || part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        })
        && !path.split('/').any(|part| part == ".")
}

/// The `@font-face` rule for the face below `base`. `None` for a base [`valid_base`] refuses.
pub fn font_face_css(base: &str) -> Option<String> {
    let base = if base.is_empty() { LOCAL_BASE } else { base };
    valid_base(base).then(|| format!(
        "@font-face {{\n  font-family: \"{FAMILY}\";\n  src: url(\"{}\") format(\"woff2\");\n  font-style: normal;\n  font-weight: 400;\n  font-display: swap;\n}}\n",
        font_url(base)))
}

/// The `@font-face` rule with the subset embedded as a `data:` URI, for a self-contained
/// document whose policy admits embedded fonts only (`font-src data:`). The embedded bytes
/// are [`FONT`], so they carry the same content address, licence and coverage.
pub fn embedded_font_face_css() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(FONT.len().div_ceil(3) * 4);
    for chunk in FONT.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | (u32::from(*byte) << (16 - 8 * index))
        });
        for index in 0..4 {
            encoded.push(if index <= chunk.len() {
                char::from(ALPHABET[((value >> (18 - 6 * index)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    format!(
        "@font-face {{\n  font-family: \"{FAMILY}\";\n  src: url(\"data:font/woff2;base64,{encoded}\") format(\"woff2\");\n  font-style: normal;\n  font-weight: 400;\n  font-display: swap;\n}}\n"
    )
}

/// The codepoints of the fallback sidecar: drawn by no Terminess build.
pub fn fallback() -> Vec<u32> {
    let value: serde_json::Value =
        serde_json::from_str(FALLBACK).expect("the embedded fallback sidecar is JSON");
    value["codepoints"]
        .as_array()
        .expect("the fallback sidecar lists codepoints")
        .iter()
        .map(|entry| {
            entry["codepoint"]
                .as_str()
                .and_then(|text| text.strip_prefix("U+"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .expect("the sidecar names codepoints as U+hex")
        })
        .collect()
}

/// The face's rule followed by a rule that sets every machine-text element in the
/// monospace stack. Hosts with their own variables keep their selectors and use
/// [`MONO_STACK`] instead.
pub fn stylesheet(base: &str) -> Option<String> {
    Some(format!(
        "{}code, kbd, samp, pre, tt {{ font-family: {MONO_STACK}; }}\n",
        font_face_css(base)?
    ))
}

/// A stylesheet for rustdoc's `--extend-css`: the face, the code family of both rustdoc
/// font settings, and `kbd`, `samp` and `tt`, which rustdoc sets in the platform face.
pub fn rustdoc_css(base: &str) -> Option<String> {
    Some(format!(
        "{}:root, :root.sans-serif-fonts {{ --font-family-code: {MONO_STACK}; }}\nkbd, samp, tt {{ font-family: var(--font-family-code); }}\n",
        font_face_css(base)?
    ))
}

/// The covered codepoints as inclusive ranges, read from the sidecar.
pub fn coverage() -> Vec<(u32, u32)> {
    let value: serde_json::Value =
        serde_json::from_str(COVERAGE).expect("the embedded coverage sidecar is JSON");
    let point = |text: &serde_json::Value| {
        text.as_str()
            .and_then(|text| text.strip_prefix("U+"))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .expect("the sidecar names codepoints as U+hex")
    };
    value["covered_ranges"]
        .as_array()
        .expect("the sidecar lists covered ranges")
        .iter()
        .map(|range| (point(&range[0]), point(&range[1])))
        .collect()
}

/// Whether the subset draws a character. Controls (line feeds, tabs) draw nothing and count as covered.
pub fn covers(ranges: &[(u32, u32)], character: char) -> bool {
    let point = u32::from(character);
    character.is_control()
        || ranges
            .binary_search_by(|(first, last)| {
                if *last < point {
                    std::cmp::Ordering::Less
                } else if *first > point {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
}

/// The distinct characters of `text` the subset does not draw, in codepoint order.
pub fn uncovered(text: &str) -> Vec<char> {
    let ranges = coverage();
    let mut missing: Vec<char> = text
        .chars()
        .filter(|character| !covers(&ranges, *character))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sidecar() -> serde_json::Value {
        serde_json::from_str(COVERAGE).unwrap()
    }

    #[test]
    fn notice_digests_match_the_packaged_files() -> Result<(), Box<dyn std::error::Error>> {
        let mut rows = include_str!("../NOTICE")
            .lines()
            .skip_while(|line| *line != "SHA-256 of each supplied font and companion file:")
            .skip(1)
            .take_while(|line| !line.is_empty())
            .peekable();
        assert!(rows.peek().is_some(), "missing NOTICE digest table");
        for row in rows {
            let (expected, path) = row.split_once("  ").ok_or("invalid NOTICE digest row")?;
            let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))?;
            assert_eq!(regen_core::sha256(&bytes), expected, "{path}");
        }
        Ok(())
    }

    #[test]
    fn the_sidecar_and_provenance_bind_the_embedded_subset() {
        let digest = sha256();
        assert_eq!(sidecar()["sha256"], digest.as_str());
        assert_eq!(sidecar()["bytes"], FONT.len());
        let provenance: serde_json::Value = serde_json::from_str(PROVENANCE).unwrap();
        assert_eq!(provenance["sha256"], digest.as_str());
        assert_eq!(provenance["modifiedVersion"], true);
        assert_eq!(
            provenance["reservedFontNameUse"]
                .as_str()
                .unwrap()
                .split(':')
                .next(),
            Some("none")
        );
        assert!(FONT.starts_with(b"wOF2"));
        assert!(LICENSE.contains("SIL OPEN FONT LICENSE Version 1.1"));
    }

    #[test]
    fn the_reading_face_is_the_unchanged_upstream_plex_sans() {
        // The digest the companion provenance records for the byte-for-byte upstream file.
        assert_eq!(
            regen_core::sha256(reading::FONT),
            "18d275659b887e786cbea99db12c0ecb137699fd6ce848f5bff0c21f6257d8ea"
        );
        assert!(reading::FONT.starts_with(b"wOF2"));
        assert!(reading::LICENSE.contains("SIL OPEN FONT LICENSE Version 1.1"));
        let rule = reading::font_face_css("fonts/reading.woff2");
        assert!(
            rule.contains("font-family: \"IBM Plex Sans\"")
                && rule.contains("url(\"fonts/reading.woff2\")")
                && rule.contains("font-weight: 100 700")
        );
    }

    #[test]
    fn the_subset_covers_its_request_except_what_the_source_lacks() {
        let ranges = coverage();
        assert!(
            ranges.windows(2).all(|pair| pair[0].1 + 1 < pair[1].0),
            "sorted, disjoint, merged ranges"
        );
        let absent: Vec<(u32, u32)> = sidecar()["absent_in_source"]
            .as_array()
            .unwrap()
            .iter()
            .map(|range| {
                let point = |value: &serde_json::Value| {
                    u32::from_str_radix(value.as_str().unwrap().trim_start_matches("U+"), 16)
                        .unwrap()
                };
                (point(&range[0]), point(&range[1]))
            })
            .collect();
        for range in sidecar()["requested_ranges"].as_array().unwrap() {
            let point = |value: &serde_json::Value| {
                u32::from_str_radix(value.as_str().unwrap().trim_start_matches("U+"), 16).unwrap()
            };
            for code in point(&range["first"])..=point(&range["last"]) {
                let character = char::from_u32(code).unwrap();
                assert!(
                    covers(&ranges, character)
                        || absent
                            .iter()
                            .any(|(first, last)| (*first..=*last).contains(&code)),
                    "U+{code:04X}"
                );
            }
        }
        for text in [
            "fn main() { println!(\"Grüße — ✓ → ≤ ┌─┐ █ ■\"); }",
            "Ā ž € … ‰",
        ] {
            assert_eq!(uncovered(text), Vec::<char>::new(), "{text}");
        }
        assert_eq!(uncovered("ok 🦀 ⓘ\n\t"), vec!['ⓘ', '🦀']);
    }

    #[test]
    fn faces_are_addressed_by_content_below_a_local_or_shared_base() {
        let digest = sha256();
        assert_eq!(font_url(""), format!("fonts/{digest}/{FONT_FILE}"));
        assert_eq!(
            font_url("../shared"),
            format!("../shared/{digest}/{FONT_FILE}")
        );
        assert_eq!(
            font_url(SHARED_BASE),
            format!("https://example.org/shared/fonts/{digest}/{FONT_FILE}")
        );
        let css = stylesheet(SHARED_BASE).unwrap();
        assert!(css.contains(&format!(
            "src: url(\"https://example.org/shared/fonts/{digest}/{FONT_FILE}\") format(\"woff2\")"
        )));
        assert!(
            css.contains("code, kbd, samp, pre, tt { font-family: \"Terminess Nerd Font Mono\"")
        );
        assert!(rustdoc_css("").unwrap().contains(
            ":root, :root.sans-serif-fonts { --font-family-code: \"Terminess Nerd Font Mono\""
        ));
        for refused in [
            "http://critx.ai/fonts/",
            "/fonts/",
            "fonts/\")",
            "https:///x",
            "a b/",
            "./fonts/",
            "javascript:x",
            "https://critx.ai",
        ] {
            assert!(font_face_css(refused).is_none(), "{refused}");
        }
        assert_eq!(
            files().map(|(name, _)| name),
            [
                FONT_FILE,
                COVERAGE_FILE,
                PROVENANCE_FILE,
                LICENSE_FILE,
                NOTICES_FILE,
                FALLBACK_FILE
            ]
        );
    }

    #[test]
    fn the_embedded_face_carries_the_subset_bytes() {
        let css = embedded_font_face_css();
        let encoded = css
            .split_once("base64,")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0;
        let value = |byte: u8| {
            ALPHABET_INDEX
                .iter()
                .position(|candidate| *candidate == byte)
                .map(|index| index as u32)
        };
        const ALPHABET_INDEX: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut decoded = Vec::new();
        for quad in encoded.as_bytes().chunks(4) {
            let digits: Vec<u32> = quad.iter().filter_map(|byte| value(*byte)).collect();
            let joined = digits.iter().enumerate().fold(0u32, |acc, (index, digit)| {
                acc | (digit << (18 - 6 * index))
            });
            decoded.extend((0..digits.len() - 1).map(|index| (joined >> (16 - 8 * index)) as u8));
        }
        assert_eq!(decoded, FONT);
        assert!(css.starts_with("@font-face {\n  font-family: \"Terminess Nerd Font Mono\";\n  src: url(\"data:font/woff2;base64,d09GMg"));
    }

    #[test]
    fn the_fallback_names_only_codepoints_the_master_lacks() {
        let value: serde_json::Value = serde_json::from_str(FALLBACK).unwrap();
        // The complete master the subset was cut from, which draws none of them either.
        assert_eq!(value["master"]["sha256"], sidecar()["source"]["sha256"]);
        assert_eq!(
            value["master"]["sha256"],
            "da0c3f304fa909ff063101893dfd8691113d920df3e2ec7814a8a214ea3d64ed"
        );
        let ranges = coverage();
        let points = fallback();
        assert!(
            !points.is_empty() && points.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted, distinct"
        );
        for (point, entry) in points.iter().zip(value["codepoints"].as_array().unwrap()) {
            assert!(
                !covers(&ranges, char::from_u32(*point).unwrap()),
                "U+{point:04X} is drawn by the subset"
            );
            assert!(!entry["name"].as_str().unwrap().is_empty());
        }
    }
}
