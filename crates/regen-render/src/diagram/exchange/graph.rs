// SPDX-License-Identifier: Apache-2.0
//! Shape and label vocabulary shared by the graph reader and writer.
use super::{Family, Result, fixed, literal};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Plain,
    Decision,
    Terminator,
}

impl Shape {
    pub(super) const ALL: [Self; 3] = [Self::Plain, Self::Decision, Self::Terminator];

    pub(super) fn mermaid(self) -> (&'static str, &'static str) {
        match self {
            Self::Plain => ("[", "]"),
            Self::Decision => ("{", "}"),
            Self::Terminator => ("([", "])"),
        }
    }

    // These are named shapes with visible roles, not an activity program.
    // In particular a plain hexagon or use case does not imply control flow.
    pub(super) fn plantuml(self) -> (&'static str, &'static str) {
        match self {
            Self::Plain => ("rectangle", ""),
            Self::Decision => ("hexagon", " <<decision>>"),
            Self::Terminator => ("usecase", " <<terminator>>"),
        }
    }
}

pub(super) fn edge_label(text: &str, family: Family) -> Result<()> {
    // Native deployment paths carry the port in the label. Admit this literal
    // form on graph arrows only; a colon is not general label punctuation.
    if family == Family::Graph
        && let Some((protocol, port)) = text.split_once(':')
        && protocol
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && protocol.bytes().all(|c| c.is_ascii_alphanumeric())
        && port.bytes().all(|c| c.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|value| value != 0)
    {
        return fixed("label characters", text.len(), 14);
    }
    literal(text, 14)
}
