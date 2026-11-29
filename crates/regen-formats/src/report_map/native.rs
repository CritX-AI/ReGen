// SPDX-License-Identifier: Apache-2.0
//! Navigate parser-owned values without normalizing the report or losing source offsets.
use super::MapLimits;
use crate::{json, jsonl, yaml};
use regen_core::{Cancellation, Result};
use serde_json::Value;
use std::ops::Range;
#[derive(Clone, Copy)]
pub(super) enum Node<'a> {
    Json(&'a json::Node<'a>, usize),
    Lines(&'a [jsonl::Record<'a>], usize),
    Yaml(&'a yaml::Document<'a>, &'a yaml::Node<'a>),
    Toml(&'a toml_edit::Item, &'a str),
    #[cfg(feature = "xml")]
    Junit(super::junit::View<'a>),
}
impl<'a> Node<'a> {
    fn yaml(d: &'a yaml::Document<'a>, mut n: &'a yaml::Node<'a>) -> Self {
        // Document::parse has already bounded every expanded path and checked its targets.
        while let yaml::Kind::Alias(i) = n.kind {
            if let Some(target) = d.node(i) {
                n = target;
            } else {
                break;
            }
        }
        Self::Yaml(d, n)
    }
    pub fn is_null(self) -> bool {
        matches!(self, Self::Json(n, _) if matches!(n.kind, json::Kind::Null))
            || matches!(self, Self::Yaml(_, n) if matches!(n.kind, yaml::Kind::Null))
    }
    pub fn object(self) -> bool {
        match self {
            #[cfg(feature = "xml")]
            Self::Junit(n) => matches!(n, super::junit::View::Case(..)),
            Self::Json(n, _) => matches!(n.kind, json::Kind::Object(_)),
            Self::Yaml(_, n) => matches!(n.kind, yaml::Kind::Mapping(_)),
            Self::Toml(i, _) => i.is_table_like(),
            Self::Lines(..) => false,
        }
    }
    pub fn span(self) -> Option<Range<usize>> {
        match self {
            #[cfg(feature = "xml")]
            Self::Junit(n) => Some(n.span()),
            Self::Json(n, base) => Some(base + n.span.start..base + n.span.end),
            Self::Lines(_, end) => Some(0..end),
            Self::Yaml(_, n) => Some(n.span.clone()),
            Self::Toml(i, _) => i.span(),
        }
    }
    pub fn start(self) -> Option<usize> {
        self.span().map(|r| r.start)
    }
    pub fn selected_span(self, line: usize) -> Result<Range<usize>> {
        self.span().ok_or_else(|| {
            super::fault(
                "mapping_no_span",
                line,
                None,
                "selected node has no source span",
            )
        })
    }
    pub fn key(self, key: &str, mut visit: impl FnMut() -> Result<()>) -> Result<Option<Self>> {
        match self {
            #[cfg(feature = "xml")]
            Self::Junit(n) => return Ok(n.key(key, visit)?.map(Self::Junit)),
            Self::Json(n, b) => {
                if let json::Kind::Object(m) = &n.kind {
                    for v in m {
                        visit()?;
                        if v.key == key {
                            return Ok(Some(Self::Json(&v.value, b)));
                        }
                    }
                }
            }
            Self::Yaml(d, n) => {
                if let yaml::Kind::Mapping(m) = &n.kind {
                    for (k, v) in m {
                        visit()?;
                        if d.node(*k).is_some_and(|k| matches!(Self::yaml(d,k), Self::Yaml(_,n) if matches!(&n.kind, yaml::Kind::String(s) if s==key))) {
                        return Ok(d.node(*v).map(|v| Self::yaml(d,v)));
                    }
                    }
                }
            }
            Self::Toml(i, src) => {
                visit()?;
                return Ok(i.get(key).map(|v| Self::Toml(v, src)));
            }
            Self::Lines(..) => (),
        }
        Ok(None)
    }
    pub fn len(self) -> Option<usize> {
        match self {
            #[cfg(feature = "xml")]
            Self::Junit(n) => n.len(),
            Self::Json(n, _) => {
                if let json::Kind::Array(a) = &n.kind {
                    Some(a.len())
                } else {
                    None
                }
            }
            Self::Lines(a, _) => Some(a.len()),
            Self::Yaml(_, n) => {
                if let yaml::Kind::Sequence(a) = &n.kind {
                    Some(a.len())
                } else {
                    None
                }
            }
            Self::Toml(i, _) => i
                .as_array()
                .map(toml_edit::Array::len)
                .or_else(|| i.as_array_of_tables().map(toml_edit::ArrayOfTables::len)),
        }
    }
    pub fn at(self, index: usize) -> Option<Self> {
        match self {
            #[cfg(feature = "xml")]
            Self::Junit(n) => n.at(index).map(Self::Junit),
            Self::Lines(a, _) => a
                .get(index)
                .map(|r| Self::Json(r.document.root(), r.span.start)),
            Self::Json(n, b) => {
                if let json::Kind::Array(a) = &n.kind {
                    a.get(index).map(|v| Self::Json(v, b))
                } else {
                    None
                }
            }
            Self::Yaml(d, n) => {
                if let yaml::Kind::Sequence(a) = &n.kind {
                    d.node(*a.get(index)?).map(|v| Self::yaml(d, v))
                } else {
                    None
                }
            }
            Self::Toml(i, src) => i.get(index).map(|v| Self::Toml(v, src)),
        }
    }
    pub fn matches(self, expected: &super::grammar::Literal, line: usize) -> Result<bool> {
        use super::grammar::Literal;
        // Compare the token itself: even -0 and 0 are different numeric filters.
        let matched = match (self, expected) {
            (node, _) if node.is_null() => false,
            #[cfg(feature = "xml")]
            (Self::Junit(super::junit::View::Text(s, ..)), Literal::String(want)) => s == want,
            (Self::Json(n, _), Literal::Number(want)) if let json::Kind::Number(raw) = &n.kind => {
                raw == want
            }
            (Self::Json(n, _), Literal::String(want)) if let json::Kind::String(text) = &n.kind => {
                text == want
            }
            (Self::Json(n, _), Literal::Bool(want)) if let json::Kind::Bool(b) = &n.kind => {
                b == want
            }
            (Self::Yaml(_, n), Literal::Number(want))
                if let yaml::Kind::Number {
                    kind: yaml::NumberKind::Integer | yaml::NumberKind::Float,
                    value,
                } = &n.kind =>
            {
                value == want
            }
            (Self::Yaml(_, n), Literal::String(want)) if let yaml::Kind::String(text) = &n.kind => {
                text == want
            }
            (Self::Yaml(_, n), Literal::Bool(want)) if let yaml::Kind::Bool(b) = &n.kind => {
                b == want
            }
            (Self::Toml(i, src), Literal::Number(want))
                if (i.is_integer() || i.as_float().is_some_and(f64::is_finite))
                    && let Some(raw) = i.span().and_then(|r| src.get(r)) =>
            {
                raw == want
            }
            (Self::Toml(i, _), Literal::String(want)) if let Some(text) = i.as_str() => {
                text == want
            }
            (Self::Toml(i, _), Literal::Bool(want)) if let Some(b) = i.as_bool() => b == *want,
            _ => {
                return Err(super::fault(
                    "mapping_filter_type",
                    line,
                    self.start(),
                    "filter member must have the literal's JSON type",
                ));
            }
        };
        Ok(matched)
    }
    pub fn scalar(self, limits: &MapLimits, cancel: &dyn Cancellation) -> Result<Option<Value>> {
        Ok(match self {
            #[cfg(feature = "xml")]
            Self::Junit(super::junit::View::Text(s, ..)) => Some(Value::from(s)),
            #[cfg(feature = "xml")]
            Self::Junit(_) => None,
            Self::Json(n, _) => match &n.kind {
                json::Kind::String(s) => Some(Value::from(s.as_ref())),
                json::Kind::Bool(b) => Some(Value::from(*b)),
                json::Kind::Null => Some(Value::Null),
                json::Kind::Number(s) => serde_json::from_str(s).ok(),
                _ => None,
            },
            Self::Yaml(_, n) => match &n.kind {
                yaml::Kind::String(s) => Some(Value::from(s.as_ref())),
                yaml::Kind::Bool(b) => Some(Value::from(*b)),
                yaml::Kind::Null => Some(Value::Null),
                yaml::Kind::Number {
                    kind: yaml::NumberKind::Integer,
                    value,
                } => serde_json::from_str(&yaml::integer_decimal_bounded(
                    value,
                    limits.output_bytes as u64,
                    cancel,
                    || regen_core::Error::mapping_limit(regen_core::MapLimit::OutputBytes),
                )?)
                .ok(),
                _ => None,
            },
            Self::Toml(i, _) => i
                .as_str()
                .map(Value::from)
                .or_else(|| i.as_integer().map(Value::from))
                .or_else(|| i.as_bool().map(Value::from)),
            Self::Lines(..) => None,
        })
    }
}
