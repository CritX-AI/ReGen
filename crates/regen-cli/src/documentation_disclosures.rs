// SPDX-License-Identifier: Apache-2.0
//! Admit whole disclosure boundaries, never individual author-supplied tags.
//! Pair them in one Markdown container before writing any HTML. A fragment
//! gets its own pass and cannot close a disclosure opened by its host.
use pulldown_cmark::{Event, Tag, TagEnd};
use regen_render::terms::escape_attribute;
use std::{collections::BTreeMap, ops::Range};

pub(super) struct Replacement {
    pub through: usize,
    pub span: Range<usize>,
    pub html: String,
}

fn opening(raw: &str) -> Option<(String, bool)> {
    let (summary, tail) = raw
        .strip_prefix("<details>")?
        .trim_start()
        .strip_prefix("<summary>")?
        .split_once("</summary>")?;
    // Permit comparisons such as "a < b", but no markup in the summary.
    if summary.trim().is_empty()
        || summary.split('<').skip(1).any(|s| {
            s.starts_with(['/', '!', '?']) || s.starts_with(|c: char| c.is_ascii_alphabetic())
        })
    {
        return None;
    }
    let mut html = String::from("<details class=\"guide-disclosure\"><summary>");
    escape_attribute(&mut html, summary);
    html.push_str("</summary>");
    let compact = tail.strip_suffix("</details>");
    if let Some(text) = compact {
        if text.contains('<') {
            return None;
        }
        escape_attribute(&mut html, text);
        html.push_str("</details>");
    } else if !tail.trim().is_empty() {
        return None;
    }
    html.push('\n');
    Some((html, compact.is_some()))
}

pub(super) fn balanced(
    source: &str,
    events: &[(Event<'_>, Range<usize>)],
    max_depth: u64,
) -> BTreeMap<usize, Replacement> {
    let mut admitted = BTreeMap::new();
    if !source.contains("<details>") {
        return admitted;
    }
    let mut stack = Vec::new();
    let mut depth = 0usize;
    let mut input = events.iter().enumerate().peekable();
    while let Some((index, (event, span))) = input.next() {
        // Match a whole HTML block, including all its individual tag, text
        // and CRLF events. In an inline run only a whole paragraph can be
        // replaced: inserting a disclosure inside a <p> would close it.
        let end = match event {
            Event::Start(Tag::HtmlBlock) => TagEnd::HtmlBlock,
            Event::Start(Tag::Paragraph)
                if matches!(input.peek(), Some((_, (Event::InlineHtml(_), _)))) =>
            {
                TagEnd::Paragraph
            }
            Event::Start(_) => {
                depth += 1;
                continue;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                while stack.last().is_some_and(|(level, _, _)| *level > depth) {
                    stack.pop();
                }
                continue;
            }
            _ => continue,
        };
        let Some((mut through, _)) = input.find(|(_, (event, _))| *event == Event::End(end)) else {
            break;
        };
        let mut span = span.clone();
        let Some(mut raw) = source.get(span.clone()).map(str::trim) else {
            continue;
        };
        // A blank line can put the summary in a separate HTML block.
        if raw == "<details>"
            && let Some((_, (Event::Start(Tag::HtmlBlock), next))) = input.peek()
            && let Some(both) = source.get(span.start..next.end)
            && both
                .trim_start()
                .strip_prefix("<details>")
                .is_some_and(|s| s.trim_start().starts_with("<summary>"))
        {
            raw = both.trim();
            span.end = next.end;
            let Some((last, _)) =
                input.find(|(_, (event, _))| matches!(event, Event::End(TagEnd::HtmlBlock)))
            else {
                break;
            };
            through = last;
        }
        if raw == "</details>" {
            if stack.last().is_some_and(|(level, _, _)| *level == depth)
                && let Some((_, start, open)) = stack.pop()
            {
                admitted.insert(start, open);
                admitted.insert(
                    index,
                    Replacement {
                        through,
                        span,
                        html: "</details>\n".into(),
                    },
                );
            }
        } else if let Some((html, compact)) = opening(raw) {
            if stack.len() as u64 >= max_depth {
                // Leave the entire fragment literal on excess nesting.
                return BTreeMap::new();
            }
            let open = Replacement {
                through,
                span,
                html,
            };
            if compact {
                admitted.insert(index, open);
            } else {
                stack.push((depth, index, open));
            }
        }
    }
    admitted
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::Parser;

    #[test]
    fn disclosure_depth_includes_the_innermost_compact_block() {
        let max_depth = 3;
        for depth in [max_depth - 1, max_depth, max_depth + 1] {
            for compact in [false, true] {
                let pairs = depth - usize::from(compact);
                let mut source = "<details><summary>Open</summary>\n\n".repeat(pairs);
                if compact {
                    source.push_str("<details><summary>Last</summary></details>\n\n");
                }
                source.push_str(&"</details>\n\n".repeat(pairs));
                let events: Vec<_> = Parser::new(&source).into_offset_iter().collect();
                let blocks = balanced(&source, &events, max_depth as u64);
                if depth > max_depth {
                    assert!(blocks.is_empty(), "{source}");
                } else {
                    assert_eq!(blocks.len(), 2 * pairs + usize::from(compact), "{source}");
                    assert_eq!(
                        blocks
                            .values()
                            .filter(|b| b.html.contains("<summary>Last</summary></details>"))
                            .count(),
                        usize::from(compact)
                    );
                }
            }
        }
    }
}
