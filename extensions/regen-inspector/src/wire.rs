// SPDX-License-Identifier: Apache-2.0
//! Decode once, rejecting duplicate names before a map can overwrite them.
use crate::{LIMIT, Refusal, Result, require};
use serde_core::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

struct Reader<'a> {
    left: &'a mut usize,
    refusal: &'a mut Option<&'static str>,
    depth: u8,
    document: bool,
}

impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        if self.depth > 64 {
            return Err(
                self.reject("Metadata exceeds the fixed depth limit of 64 levels. Reduce nesting.")
            );
        }
        if *self.left == 0 {
            return Err(self.reject(
                "Metadata exceeds the fixed limit of 1,000,000 JSON values. Reduce the report size.",
            ));
        }
        *self.left -= 1;
        decoder.deserialize_any(self)
    }
}

impl Reader<'_> {
    // Preserve only validator-authored reasons, never input quoted by the decoder.
    fn reject<E: Error>(self, reason: &'static str) -> E {
        *self.refusal = Some(reason);
        E::custom(reason)
    }

    fn child(&mut self) -> Reader<'_> {
        Reader {
            left: self.left,
            refusal: self.refusal,
            depth: self.depth + 1,
            document: self.document,
        }
    }
}

pub fn has_controls(value: &str) -> bool {
    value.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    })
}

impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a site report value with safe integer counts")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if has_controls(&key)
                || fields.contains_key(&key)
                || matches!(key.as_str(), "__proto__" | "prototype" | "constructor")
            {
                return Err(self.reject(
                    "Duplicate or unsafe metadata key. Rebuild with unique, unreserved keys.",
                ));
            }
            fields.insert(key, map.next_value_seed(self.child())?);
        }
        Ok(Value::Object(fields))
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(value) = seq.next_element_seed(self.child())? {
            items.push(value);
        }
        Ok(Value::Array(items))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        if !self.document && has_controls(value) {
            return Err(self.reject(
                "Control character in metadata string. Remove controls from metadata fields.",
            ));
        }
        Ok(value.into())
    }
    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        if !self.document || value < -9_007_199_254_740_991 {
            return Err(
                self.reject("Unsafe metadata number. Use safe integers for counts and offsets.")
            );
        }
        Ok(value.into())
    }
    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        if !self.document || !value.is_finite() {
            return Err(
                self.reject("Unsafe metadata number. Use safe integers for counts and offsets.")
            );
        }
        Ok(value.into())
    }
    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        if value > 9_007_199_254_740_991 {
            return Err(
                self.reject("Unsafe metadata number. Use safe integers for counts and offsets.")
            );
        }
        Ok(value.into())
    }
}

pub fn parse(bytes: &[u8]) -> Result<Value> {
    decode(bytes, false)
}

// Only normalized document values can contain escaped layout characters.
// Keys, metadata strings and any fields used as locators remain restricted.
pub fn document(bytes: &[u8]) -> Result<Value> {
    decode(bytes, true)
}

fn decode(bytes: &[u8], document: bool) -> Result<Value> {
    require(
        bytes.len() <= LIMIT,
        "Metadata exceeds the fixed byte limit of 32 MiB. Reduce the report size.",
    )?;
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let mut refusal = None;
    let result = Reader {
        left: &mut 1_000_000,
        refusal: &mut refusal,
        depth: 0,
        document,
    }
    .deserialize(&mut decoder)
    .map_err(|error| refusal.map_or_else(|| error.into(), Refusal))?;
    decoder.end()?;
    Ok(result)
}

pub fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn identity(text: &str) -> Result<&str> {
    require(
        text.starts_with(|c: char| c.is_ascii_alphanumeric())
            && text.len() <= 128
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b)),
        "Invalid identity",
    )?;
    Ok(text)
}

fn version(value: &str) -> bool {
    let (main, suffix) = value
        .split_once(['-', '+'])
        .map_or((value, None), |(main, suffix)| (main, Some(suffix)));
    let mut parts = main.split('.');
    value.len() <= 64
        && parts.clone().count() == 3
        && parts.all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && suffix.is_none_or(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        })
}

pub trait Wire {
    fn closed(&self, keys: &str) -> Result<()>;
    fn field(&self, name: &str) -> Result<&Value>;
    fn text(&self) -> Result<&str>;
    fn string(&self, name: &str) -> Result<&str> {
        self.field(name)?.text()
    }
    fn number(&self) -> Result<u64>;
    fn list(&self) -> Result<&[Value]>;
    fn rows(&self, name: &str) -> Result<&[Value]> {
        let items = self.field(name)?.list()?;
        require(items.len() <= 1024, "Invalid report population")?;
        Ok(items)
    }
    fn tuple<const N: usize>(&self) -> Result<&[Value; N]> {
        self.list()?
            .try_into()
            .map_err(|_wrong_length| Refusal("Invalid page table row"))
    }
    fn at<'a, T>(&self, table: &'a [T]) -> Result<&'a T> {
        let index = usize::try_from(self.number()?)
            .ok()
            .and_then(|i| table.get(i));
        index.ok_or(Refusal("Invalid page table reference"))
    }
    fn profile(&self) -> Result<()>;
    fn artifact(&self) -> Result<&str>;
    fn generation(&self, root: bool) -> Result<bool>;
}

impl Wire for Value {
    fn closed(&self, keys: &str) -> Result<()> {
        let mut names = keys.split_ascii_whitespace();
        require(
            self.as_object().is_some_and(|o| {
                o.len() == names.clone().count() && names.all(|k| o.contains_key(k))
            }),
            "Unknown or missing metadata field",
        )
    }
    fn field(&self, name: &str) -> Result<&Value> {
        self.get(name).ok_or(Refusal("Missing metadata field"))
    }
    fn text(&self) -> Result<&str> {
        self.as_str().ok_or(Refusal("Expected metadata string"))
    }
    fn number(&self) -> Result<u64> {
        self.as_u64()
            .ok_or(Refusal("Expected nonnegative metadata count"))
    }
    fn list(&self) -> Result<&[Value]> {
        self.as_array()
            .map(Vec::as_slice)
            .ok_or(Refusal("Invalid page table"))
    }
    fn profile(&self) -> Result<()> {
        self.closed("id version sha256")?;
        identity(self.string("id")?)?;
        require(
            version(self.string("version")?) && digest(self.string("sha256")?),
            "Invalid profile binding",
        )
    }
    fn artifact(&self) -> Result<&str> {
        self.closed("id role media_type profile bytes sha256 display_name")?;
        self.field("profile")?.profile()?;
        self.field("bytes")?.number()?;
        identity(self.string("role")?)?;
        let display = self.field("display_name")?;
        require(
            digest(self.string("sha256")?)
                && (display.is_null() || display.is_string())
                && (3..=255).contains(&self.string("media_type")?.len()),
            "Invalid artifact binding",
        )?;
        identity(self.string("id")?)
    }
    fn generation(&self, root: bool) -> Result<bool> {
        let omitted = if root {
            self.closed("capacity limits mode omitted")?;
            let capacity = self.field("capacity")?;
            let limits = self.field("limits")?;
            require(
                (capacity.is_null()
                    || matches!(
                        capacity.text()?,
                        "regen.site-capacity.bounded/1"
                            | "regen.site-capacity.bounded/2"
                            | "regen.site-capacity.large/1"
                            | "regen.site-capacity.large/2"
                    ))
                    && limits.field("report_bytes")?.number()? > 0
                    && limits.field("memory_bytes")?.number()? > 0
                    && limits
                        .as_object()
                        .is_some_and(|o| o.values().all(Value::is_u64)),
                "Invalid site generation record",
            )?;
            "page_reports.page.rendering.observations"
        } else {
            self.closed("mode omitted")?;
            "page.rendering.observations"
        };
        match (self.string("mode")?, self.field("omitted")?.list()?) {
            ("full", []) => Ok(true),
            ("dev", [loss]) if loss == omitted => Ok(false),
            ("quick", _) => Err(Refusal(
                "Quick build has no source reports; rebuild with --evidence complete",
            )),
            _ => Err(Refusal("Unknown generation mode or inconsistent omissions")),
        }
    }
}
