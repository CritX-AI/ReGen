// SPDX-License-Identifier: Apache-2.0
//! Declarations specific to a forward table mapping.
use super::{Kind, Node, Reader, Result, Role};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EmptyId {
    #[default]
    Refuse,
    Continue,
    Note,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Table {
    pub otherwise: EmptyId,
    pub note_prefix: Option<String>,
    pub literal: bool,
    pub collect_notes: bool,
    /// Header to output field and its declared edge treatment.
    pub fields: BTreeMap<String, (String, bool)>,
}
impl Table {
    pub(super) fn read_policy(&mut self, r: &Reader, node: &Node<'_>) -> Result<()> {
        for member in r.object(
            node,
            "empty_id",
            Some(&["otherwise", "note_prefix", "collect_notes"]),
        )? {
            match member.key.as_ref() {
                "otherwise" => {
                    self.otherwise = match member.value.string().ok() {
                        Some("refuse") => EmptyId::Refuse,
                        Some("continue") => EmptyId::Continue,
                        Some("note") => EmptyId::Note,
                        _ => {
                            return r.bad(
                                &member.value,
                                "empty_id.otherwise is refuse, continue or note",
                            );
                        }
                    };
                }
                "collect_notes" => match member.value.kind {
                    Kind::Bool(flag) => self.collect_notes = flag,
                    _ => return r.bad(&member.value, "collect_notes is true or false"),
                },
                _ => self.note_prefix = Some(r.name(&member.value, "note_prefix", 200)?),
            }
        }
        Ok(())
    }
    pub(super) fn field<'n>(
        &mut self,
        r: &Reader,
        name: &str,
        node: &'n Node<'_>,
    ) -> Result<&'n str> {
        if name.is_empty()
            || name.chars().count() > 64
            || name
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ':' | '\\' | '`'))
        {
            return r.bad(
                node,
                "use a valid field name as the key and put the exact header in column",
            );
        }
        r.object(node, "a named field", Some(&["column", "trim_edges"]))?;
        let Some(column) = node.get("column") else {
            return r.bad(node, "a named field states its column");
        };
        let trim = match node.get("trim_edges").map(|n| &n.kind) {
            Some(Kind::Bool(trim)) => *trim,
            None => false,
            _ => return r.bad(node, "trim_edges is true or false"),
        };
        let header = r.text(column, "column")?;
        self.fields
            .insert(header.to_owned(), (name.to_owned(), trim));
        Ok(header)
    }
    pub(super) fn validate(
        &self,
        r: &Reader,
        node: &Node<'_>,
        members: &[(String, Role)],
    ) -> Result<()> {
        if self.otherwise != EmptyId::Refuse || self.note_prefix.is_some() {
            if !members.iter().any(|(_, role)| *role == Role::Text) {
                return r.bad(node, "select a text column for continuation or note rows");
            }
            if self.collect_notes && self.fields.values().any(|(name, _)| name == "note") {
                return r.bad(
                    node,
                    "the empty_id policy writes the note field; give the column another field name",
                );
            }
        }
        Ok(())
    }
}
