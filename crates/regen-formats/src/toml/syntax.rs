// SPDX-License-Identifier: Apache-2.0
//! Source token occurrences supplement the semantic tree's coalesced dotted and
//! implicit table keys. Every repeated spelling gets its own original interval.
use crate::source::*;
use regen_core::{
    Result,
    contracts::{UnitRef, Universe},
};
#[derive(Clone, Copy)]
enum Frame {
    Array,
    Inline { key: bool },
    Header,
}
pub(super) fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    source: &str,
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    let bytes = source.as_bytes();
    let mut at = 0;
    let mut root_key = true;
    let mut beginning = true;
    let mut stack = Vec::new();
    while at < bytes.len() {
        check_cancel(inventory.budget.cancel)?;
        let start = at;
        let key = match stack.last() {
            Some(Frame::Inline { key }) => *key,
            Some(Frame::Header) => true,
            Some(Frame::Array) => false,
            None => root_key,
        };
        let role;
        match bytes[at] {
            b' ' | b'\t' | b'\r' => {
                at += 1;
                continue;
            }
            b'\n' => {
                at += 1;
                if stack.is_empty() {
                    root_key = true;
                    beginning = true;
                }
                continue;
            }
            b'#' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
                role = "comment";
            }
            quote @ (b'\'' | b'"') => {
                let triple = bytes
                    .get(at..at + 3)
                    .is_some_and(|s| s == [quote, quote, quote]);
                at += if triple { 3 } else { 1 };
                while at < bytes.len() {
                    if at % 4096 == 0 {
                        check_cancel(inventory.budget.cancel)?;
                    }
                    if quote == b'"' && bytes[at] == b'\\' {
                        at = (at + 2).min(bytes.len());
                        continue;
                    }
                    if bytes[at] == quote {
                        if !triple {
                            at += 1;
                            break;
                        }
                        if bytes
                            .get(at..at + 3)
                            .is_some_and(|s| s == [quote, quote, quote])
                        {
                            at += 3;
                            while bytes.get(at) == Some(&quote) {
                                at += 1;
                            }
                            break;
                        }
                    }
                    at += 1;
                }
                role = match (key, quote, triple) {
                    (true, b'"', _) => "basic-quoted-key-occurrence",
                    (true, _, _) => "literal-quoted-key-occurrence",
                    (false, b'"', true) => "multiline-basic-string",
                    (false, b'"', false) => "basic-string",
                    (false, _, true) => "multiline-literal-string",
                    _ => "literal-string",
                };
                beginning = false;
            }
            b'[' => {
                if stack.len() as u64 >= inventory.budget.limits.depth {
                    return Err(exceeded(
                        "depth",
                        "TOML source token nesting",
                        stack.len() as u64 + 1,
                        inventory.budget.limits.depth,
                        Quantity::Levels,
                    ));
                }
                let header = stack.is_empty() && beginning;
                inventory.budget.push(
                    &mut stack,
                    if header { Frame::Header } else { Frame::Array },
                )?;
                at += 1;
                if header && bytes.get(at) == Some(&b'[') {
                    at += 1;
                    role = "array-of-tables-header-open";
                } else {
                    role = if header {
                        "table-header-open"
                    } else {
                        "array-open"
                    };
                }
                beginning = false;
            }
            b']' => {
                let header = matches!(stack.pop(), Some(Frame::Header));
                at += 1;
                if header && bytes.get(at) == Some(&b']') {
                    at += 1;
                }
                role = if header {
                    "table-header-close"
                } else {
                    "array-close"
                };
            }
            b'{' => {
                if stack.len() as u64 >= inventory.budget.limits.depth {
                    return Err(exceeded(
                        "depth",
                        "TOML source token nesting",
                        stack.len() as u64 + 1,
                        inventory.budget.limits.depth,
                        Quantity::Levels,
                    ));
                }
                inventory
                    .budget
                    .push(&mut stack, Frame::Inline { key: true })?;
                at += 1;
                role = "inline-table-open";
            }
            b'}' => {
                stack.pop();
                at += 1;
                role = "inline-table-close";
            }
            b'=' => {
                if let Some(Frame::Inline { key }) = stack.last_mut() {
                    *key = false;
                } else if stack.is_empty() {
                    root_key = false;
                }
                at += 1;
                role = "assignment";
            }
            b',' => {
                if let Some(Frame::Inline { key }) = stack.last_mut() {
                    *key = true;
                }
                at += 1;
                role = "comma";
            }
            b'.' if key => {
                at += 1;
                role = "dotted-key-separator";
            }
            _ => {
                at += 1;
                while at < bytes.len()
                    && !b" \t\r\n#=[]{},\"'".contains(&bytes[at])
                    && !(key && bytes[at] == b'.')
                {
                    at += 1;
                }
                role = if key {
                    "bare-key-occurrence"
                } else {
                    "scalar-token"
                };
                beginning = false;
            }
        }
        inventory.emit(
            Universe::Syntax,
            Some(base + start..base + at),
            &["toml", role],
        )?;
    }
    Ok(())
}
