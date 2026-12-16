// SPDX-License-Identifier: Apache-2.0
//! Borrow the raw values until the mapping supplies their type. Deserializing an
//! object into a serde map directly would silently replace duplicate members.
use super::{Result, bad};
use serde::de::{Deserializer as _, Error as _, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt, io::Write};

pub(super) fn members(bytes: &[u8], maximum: u64) -> Result<BTreeMap<String, &RawValue>> {
    struct Members(u64);
    impl<'de> Visitor<'de> for Members {
        type Value = BTreeMap<String, &'de RawValue>;
        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an object with unique names")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut source: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((name, value)) = source.next_entry::<String, &RawValue>()? {
                if values.len() as u64 >= self.0 {
                    return Err(A::Error::custom("too many object members"));
                }
                if values.insert(name, value).is_some() {
                    return Err(A::Error::custom("duplicate member name"));
                }
            }
            Ok(values)
        }
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let result = de
        .deserialize_map(Members(maximum))
        .map_err(|e| bad(e.to_string()))?;
    de.end().map_err(|e| bad(e.to_string()))?;
    Ok(result)
}
/// Bounded JSON output, or only its length. On overflow it returns the named refusal it holds.
#[derive(Debug)]
pub(super) struct Output {
    pub bytes: Option<Vec<u8>>,
    pub len: u64,
    pub maximum: u64,
    pub overflow: regen_core::Error,
}
impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() as u64 > self.maximum.saturating_sub(self.len) {
            use std::fmt::Write as _;
            let _ = write!(
                self.overflow.message,
                "; at least {} output bytes needed",
                self.len.saturating_add(buf.len() as u64)
            );
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.len += buf.len() as u64;
        if let Some(bytes) = &mut self.bytes {
            bytes.extend_from_slice(buf);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Output {
    pub fn new(keep: bool, maximum: u64, overflow: regen_core::Error) -> Self {
        Self {
            bytes: keep.then(Vec::new),
            len: 0,
            maximum,
            overflow,
        }
    }
    pub fn json(&mut self, v: &impl serde::Serialize) -> Result<()> {
        serde_json::to_writer(&mut *self, v).map_err(|_capacity| self.overflow.clone())
    }
    pub fn put(&mut self, byte: u8) -> Result<()> {
        self.raw(&[byte])
    }
    pub fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.write_all(bytes)
            .map_err(|_capacity| self.overflow.clone())
    }
}
