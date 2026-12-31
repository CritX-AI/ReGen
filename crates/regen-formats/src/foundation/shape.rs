// SPDX-License-Identifier: Apache-2.0
//! Fixed constraints indexed by `scripts/foundation_shapes.py`. Record data
//! cannot install a schema, resolve a URI, or select an executable.
use super::{V, array, string};
use std::collections::BTreeSet;
use std::sync::OnceLock;

pub(super) fn valid(v: &V) -> bool {
    static CONTRACT: OnceLock<Option<V>> = OnceLock::new();
    let Some(table) = CONTRACT.get_or_init(|| {
        serde_json::from_slice(include_bytes!("../../contracts/foundation-shapes.json")).ok()
    }) else {
        return false;
    };
    let Some(index) = table["records"].get(string(&v["format"])) else {
        return false;
    };
    fits(&table["shapes"], index, v)
}
fn fits(table: &V, index: &V, v: &V) -> bool {
    let Some(s) = index
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .and_then(|n| table.get(n))
    else {
        return false;
    };
    let test = |ix: &V| fits(table, ix, v);
    if s.get("const").is_some_and(|x| x != v)
        || s.get("enum").is_some_and(|x| !array(x).contains(v))
        || s.get("not").is_some_and(test)
        || s.get("oneOf")
            .is_some_and(|x| array(x).iter().filter(|x| test(x)).count() != 1)
        || s.get("anyOf").is_some_and(|x| !array(x).iter().any(test))
        || !array(&s["allOf"]).iter().all(test)
        || s.get("if")
            .and_then(|x| s.get(if test(x) { "then" } else { "else" }))
            .is_some_and(|x| !test(x))
    {
        return false;
    }
    if let Some(t) = s.get("type") {
        let kind = |t: &V| match string(t) {
            "string" => v.is_string(),
            "integer" => v.is_i64() || v.is_u64(),
            "object" => v.is_object(),
            "boolean" => v.is_boolean(),
            "array" => v.is_array(),
            "null" => v.is_null(),
            "extension" => extension(v),
            _ => false,
        };
        if !kind(t) && !array(t).iter().any(kind) {
            return false;
        }
    }
    match v {
        V::String(x) => {
            range(s, "minLength", "maxLength", x.len() as u64)
                && s.get("lex").is_none_or(|name| lex(string(name), x))
        }
        V::Number(n) => {
            let int = |v: &V| {
                v.as_u64()
                    .map(i128::from)
                    .or_else(|| v.as_i64().map(i128::from))
            };
            let x = n
                .as_u64()
                .map(i128::from)
                .or_else(|| n.as_i64().map(i128::from));
            int(&s["minimum"]).is_none_or(|m| x.is_some_and(|x| x >= m))
                && int(&s["maximum"]).is_none_or(|m| x.is_some_and(|x| x <= m))
        }
        V::Array(xs) => {
            let mut seen = BTreeSet::new();
            range(s, "minItems", "maxItems", xs.len() as u64)
                && xs.iter().all(|x| {
                    s.get("items").is_none_or(|i| fits(table, i, x))
                        && (s["uniqueItems"] != true || seen.insert(x.to_string()))
                })
        }
        V::Object(obj) => {
            let has = |keys: &V| array(keys).iter().all(|k| obj.contains_key(string(k)));
            has(&s["required"])
                && obj.iter().all(|(k, x)| {
                    s["dependentRequired"].get(k).is_none_or(has)
                        && s.get("propertyNames")
                            .is_none_or(|i| fits(table, i, &V::String(k.clone())))
                        && s["fields"]
                            .get(k)
                            .or_else(|| s.get("extra"))
                            .is_none_or(|i| i == true || fits(table, i, x))
                })
        }
        _ => true,
    }
}
fn range(s: &V, min: &str, max: &str, n: u64) -> bool {
    n >= s[min].as_u64().unwrap_or(0) && n <= s[max].as_u64().unwrap_or(u64::MAX)
}
fn extension(v: &V) -> bool {
    match v {
        V::Null => false,
        V::Number(n) => n.is_i64(),
        V::Array(a) => a.iter().all(extension),
        V::Object(o) => o.values().all(extension),
        _ => true,
    }
}
pub(super) fn id(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
pub(super) fn key(s: &str) -> bool {
    !matches!(s.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
        && !s.contains('\\')
        && !s.chars().any(char::is_control)
        && s.split('/').all(|p| !matches!(p, "" | "." | ".."))
}
fn slug(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
fn format_name(s: &str) -> bool {
    if s.is_empty() || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    s.strip_prefix("critx.").is_none_or(|f| {
        f == "native-test.lab-enrollment/1"
            || f.split_once('/').is_some_and(|(name, n)| {
                slug(name)
                    && !n.is_empty()
                    && !n.starts_with('0')
                    && n.bytes().all(|b| b.is_ascii_digit())
            })
    })
}
pub(super) fn version(s: &str, policy: bool) -> bool {
    let components = |tail: &str, numeric: bool| {
        tail.split('.').all(|x| {
            !x.is_empty()
                && x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !(numeric
                    && x.len() > 1
                    && x.starts_with('0')
                    && x.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let (main, build) = s.split_once('+').map_or((s, None), |(a, b)| (a, Some(b)));
    let (base, pre) = main
        .split_once('-')
        .map_or((main, None), |(a, b)| (a, Some(b)));
    let mut parts = base.split('.');
    let mut next = || {
        parts.next().and_then(|x| {
            if x.is_empty()
                || x.len() > 1 && x.starts_with('0')
                || !x.bytes().all(|b| b.is_ascii_digit())
            {
                None
            } else {
                x.parse::<u64>().ok()
            }
        })
    };
    let (Some(a), Some(b), Some(c)) = (next(), next(), next()) else {
        return false;
    };
    parts.next().is_none()
        && (!policy || (a, b, c, pre.is_none()) >= (1, 3, 0, true))
        && pre.is_none_or(|x| components(x, true))
        && build.is_none_or(|x| components(x, false))
}
pub(super) fn utc(s: &str) -> Option<(u32, u32, u32, u32, u32, u32, u32)> {
    let base = s.strip_suffix('Z')?;
    let (stamp, f) = base
        .split_once('.')
        .map_or((base, None), |(a, b)| (a, Some(b)));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !stamp.is_ascii()
        || stamp.len() != 19
        || stamp.get(4..5) != Some("-")
        || stamp.get(7..8) != Some("-")
        || stamp.get(10..11) != Some("T")
        || stamp.get(13..14) != Some(":")
        || stamp.get(16..17) != Some(":")
    {
        return None;
    }
    let mut nums = stamp
        .split(['-', ':', 'T'])
        .map(|p| digits(p).then(|| p.parse::<u32>().ok()).flatten());
    let (year, month, day, hour, minute, second) = (
        nums.next()??,
        nums.next()??,
        nums.next()??,
        nums.next()??,
        nums.next()??,
        nums.next()??,
    );
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    let micros = match f {
        None => 0,
        Some(p) if (1..=6).contains(&p.len()) && digits(p) => format!("{p:0<6}").parse().ok()?,
        _ => return None,
    };
    (year > 0 && day > 0 && day <= days && hour < 24 && minute < 60 && second < 60)
        .then_some((year, month, day, hour, minute, second, micros))
}
fn lex(rule: &str, s: &str) -> bool {
    let hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    };
    let reference = || {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_./:@+=-".contains(&b))
    };
    match rule {
        "repo-key" => key(s) && s.split('/').all(|segment| segment.len() <= 128),
        "repo-id" => {
            s.starts_with(|c: char| c.is_ascii_alphanumeric())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        }
        "tree" => matches!(s.len(), 40 | 64) && hex(s),
        "hex" => s.len() == 64 && hex(s),
        "badhex" => !hex(s),
        "digest" => s
            .strip_prefix("sha256:")
            .is_some_and(|x| x.len() == 64 && hex(x)),
        "id" => id(s),
        "badid" => !id(s),
        "ref" => reference(),
        "badref" => !reference(),
        "utc" => utc(s).is_some(),
        "key" => key(s),
        "path" => key(s) && s.split('/').all(id),
        "version" => version(s, false),
        "policy" => version(s, true),
        "badver" => !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b)),
        "format" => format_name(s),
        "pointer" => {
            s.starts_with('/')
                && !s.chars().any(char::is_control)
                && s.split('~').skip(1).all(|p| p.starts_with(['0', '1']))
        }
        "gate" => s.strip_prefix("CX-ADD-").is_some_and(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase() || b == b'-')
        }),
        "note" => s.trim() == s && !s.chars().any(char::is_control),
        "deferred" => s
            .strip_prefix("J-DEFERRED: ")
            .is_some_and(|x| !x.trim().is_empty()),
        "reason" => s
            .strip_prefix("J-")
            .and_then(|s| s.split_once(": "))
            .is_some_and(|(kind, text)| {
                !text.trim().is_empty()
                    && kind
                        .split('-')
                        .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_uppercase()))
            }),
        "blank" => s.trim().is_empty(),
        "executable" => {
            s.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                && !s.contains("..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        }
        "environment" => {
            s.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
                && s.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        }
        "text" => !s.trim().is_empty(),
        "nonul" => !s.contains('\0'),
        "control" => s.chars().any(char::is_control),
        "printable" => !s.chars().any(char::is_control),
        "term" => {
            !s.is_empty()
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'-')
        }
        _ => false,
    }
}
