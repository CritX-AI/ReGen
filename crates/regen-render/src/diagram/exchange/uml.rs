// SPDX-License-Identifier: Apache-2.0
//! Editable class views. The native target always carries the arrowhead or diamond.
mod input;
mod output;
#[cfg(test)]
mod tests;

pub(super) use input::{read, recognizes};
pub(super) use output::write;

use super::{
    Family, Limits, Notation, Result, fixed, identifier, invalid, literal, population, unsupported,
};
use crate::diagram::Relation;
use std::collections::BTreeSet;

// Forward and reversed spellings in both notations. A reverse spelling also
// reverses the association of the two quoted counts with the native ends.
const ARROWS: [(Relation, &str, &str); 6] = [
    (Relation::Association, "-->", "<--"),
    (Relation::Dependency, "..>", "<.."),
    (Relation::Inheritance, "--|>", "<|--"),
    (Relation::Realization, "..|>", "<|.."),
    (Relation::Aggregation, "--o", "o--"),
    (Relation::Composition, "--*", "*--"),
];

fn budget(nodes: usize, edges: usize, members: usize, limits: &Limits) -> Result<()> {
    fixed("UML classes", nodes, 7)?;
    fixed("UML relationships", edges, 8)?;
    population(nodes, edges, limits)?;
    super::adjustable(
        "elements including UML members",
        nodes + edges + members,
        limits.units,
        "units",
    )
}

fn class_id(id: &str) -> Result<()> {
    identifier(id, Family::Graph)?;
    if id == "o"
        || [
            "classDiagram",
            "cssClass",
            "callback",
            "link",
            "interface",
            "abstract",
            "show",
            "url",
        ]
        .iter()
        .any(|reserved| id.eq_ignore_ascii_case(reserved))
    {
        return Err(unsupported(
            "reserved class ID; rename the class and its references",
        ));
    }
    Ok(())
}

fn label(text: &str, maximum: u64) -> Result<()> {
    literal(text, maximum)?;
    // Exclude list prefixes and free-standing emphasis delimiters. Both
    // target renderers preserve a bare "-" or "1." as literal text.
    if text.starts_with("- ")
        || text
            .split_once(". ")
            .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        || text.match_indices('_').any(|(i, _)| {
            let (before, after) = text.split_at(i);
            !before.ends_with(char::is_alphanumeric)
                || !after.chars().nth(1).is_some_and(char::is_alphanumeric)
        })
    {
        return Err(unsupported(
            "use plain class labels without list or emphasis markers",
        ));
    }
    Ok(())
}

fn count(value: &str) -> Result<()> {
    fixed("multiplicity bytes", value.len(), 12)?;
    let number = |n: &str| {
        !n.is_empty() && (n == "0" || !n.starts_with('0')) && n.bytes().all(|b| b.is_ascii_digit())
    };
    // Native validation checks the u32 range and the ordering of bounds.
    if value == "*"
        || number(value)
        || value
            .split_once("..")
            .is_some_and(|(lo, hi)| number(lo) && (hi == "*" || number(hi)))
    {
        Ok(())
    } else {
        Err(invalid(
            "use UML multiplicities n, *, n..m or n..* without signs or leading zeros",
        ))
    }
}

fn word(text: &str) -> bool {
    text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !text.contains("__")
}

fn typed(text: &str) -> Option<(&str, &str)> {
    let (name, ty) = if let Some((name, ty)) = text.split_once(':') {
        (
            name.strip_suffix(' ').unwrap_or(name),
            ty.strip_prefix(' ').unwrap_or(ty),
        )
    } else {
        let (ty, name) = text.split_once(' ')?;
        (name, ty)
    };
    (word(name) && word(ty)).then_some((name, ty))
}

// Only the return-type delimiter differs: Mermaid adds its own colon when
// rendering. Supplying the native colon there would make it part of the type.
struct Member<'a> {
    prefix: &'a str,
    name: &'a str,
    parameters: Option<&'a str>,
    ty: Option<&'a str>,
}

impl<'a> Member<'a> {
    fn parse(
        text: &'a str,
        syntax: Notation,
        names: &mut BTreeSet<(bool, &'a str)>,
    ) -> Result<Self> {
        fixed("UML member bytes", text.len(), 160)?;
        let bad = || {
            unsupported(
                "use +, -, # or ~ and a simple name: Type or operation(arg: Type); put a space before a Mermaid return type and a colon before a PlantUML return type",
            )
        };
        let body = text.strip_prefix(['+', '-', '#', '~']).ok_or_else(bad)?;
        let body = body.strip_prefix(' ').unwrap_or(body);
        let (prefix, _) = text.split_at(text.len() - body.len());
        let (name, parameters, ty) = if let Some((name, rest)) = body.split_once('(') {
            let (params, tail) = rest.split_once(')').ok_or_else(bad)?;
            if !word(name)
                || !params.is_empty()
                    && !params.split(',').all(|param| {
                        let param = param.strip_prefix(' ').unwrap_or(param);
                        word(param) || typed(param).is_some()
                    })
            {
                return Err(bad());
            }
            let ty = if tail.is_empty() {
                None
            } else {
                let ty = match syntax {
                    Notation::Mermaid => tail.strip_prefix(' '),
                    Notation::PlantUml => tail
                        .strip_prefix(':')
                        .map(|s| s.strip_prefix(' ').unwrap_or(s)),
                };
                Some(ty.filter(|s| word(s)).ok_or_else(bad)?)
            };
            (name, Some(params), ty)
        } else {
            let (name, ty) = typed(body).ok_or_else(bad)?;
            (name, None, Some(ty))
        };
        if !names.insert((parameters.is_some(), name)) {
            return Err(unsupported(
                "use distinct attribute and operation names within each compartment; keep overloads in the native format",
            ));
        }
        let member = Self {
            prefix,
            name,
            parameters,
            ty,
        };
        fixed(
            "normalized UML member bytes",
            member
                .parts(Notation::PlantUml)
                .iter()
                .map(|s| s.len())
                .sum(),
            160,
        )?;
        Ok(member)
    }

    fn parts(&self, syntax: Notation) -> [&'a str; 7] {
        let operation = self.parameters.is_some();
        let separator = match (self.ty, operation, syntax) {
            (None, _, _) => "",
            (_, true, Notation::Mermaid) => " ",
            _ => ": ",
        };
        [
            self.prefix,
            self.name,
            if operation { "(" } else { "" },
            self.parameters.unwrap_or_default(),
            if operation { ")" } else { "" },
            separator,
            self.ty.unwrap_or_default(),
        ]
    }
}
