// SPDX-License-Identifier: Apache-2.0
//! Productions [28], [75], [11], [12] and [13], without an internal subset.
use super::{is_space, name_end, qualified, refuse, syntax};
use regen_core::Result;

fn space(source: &str, at: usize) -> usize {
    at + source.bytes().skip(at).take_while(|b| is_space(*b)).count()
}

fn separated(source: &str, at: usize) -> Result<usize> {
    let next = space(source, at);
    if next == at {
        Err(syntax(
            "expected whitespace in document type declaration",
            at,
        ))
    } else {
        Ok(next)
    }
}

fn literal(source: &str, at: usize, public: bool) -> Result<usize> {
    let at = separated(source, at)?;
    let tail = source.get(at..).unwrap_or_default();
    let Some(quote @ ('\'' | '"')) = tail.chars().next() else {
        return Err(syntax("quote the external identifier", at));
    };
    let value = tail.get(1..).unwrap_or_default();
    let end = value
        .find(quote)
        .ok_or_else(|| syntax("unterminated external identifier", at))?;
    if public
        && let Some(i) = value
            .bytes()
            .take(end)
            .position(|b| !(b.is_ascii_alphanumeric() || b" \r\n-'()+,./:=?;!*#@$_%".contains(&b)))
    {
        return Err(syntax(
            "character outside the public identifier alphabet",
            at + 1 + i,
        ));
    }
    Ok(at + end + 2)
}

pub(super) fn end(source: &str, start: usize) -> Result<usize> {
    let name = separated(source, start + "<!DOCTYPE".len())?;
    let after_name = name_end(source, name)?;
    qualified(source.get(name..after_name).unwrap_or_default(), name)?;
    let mut at = space(source, after_name);
    let rest = source.get(at..).unwrap_or_default();
    if at != after_name {
        if rest.starts_with("SYSTEM") {
            at = space(source, literal(source, at + 6, false)?);
        } else if rest.starts_with("PUBLIC") {
            let after_public = literal(source, at + 6, true)?;
            at = space(source, literal(source, after_public, false)?);
        }
    }
    match source.as_bytes().get(at) {
        Some(b'>') => Ok(at + 1),
        Some(b'[') => Err(refuse(
            "xml_internal_subset",
            "remove the internal DTD subset; no declarations are applied",
            at,
        )),
        _ => Err(syntax(
            "expected the end of the document type declaration",
            at,
        )),
    }
}
