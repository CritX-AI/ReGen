// SPDX-License-Identifier: Apache-2.0
//! Turn a complete, passive theme pair into ordinary Markdown images. Never
//! forward authored HTML, or consume part of a block that failed recognition.
use super::{Error, Event, LinkType, Result, Tag, TagEnd};
use std::{collections::VecDeque, ops::Range};

type Spanned<'a> = (Event<'a>, Range<usize>);

/// Read quoted attributes into fixed slots. Unknown and duplicate names fail.
fn tag<'a, const N: usize>(
    input: &mut &'a str,
    opening: &str,
    names: [&str; N],
) -> Option<[Option<&'a str>; N]> {
    let mut rest = input.strip_prefix(opening)?;
    let mut fields = [None; N];
    loop {
        let next = rest.trim_ascii_start();
        let close = if matches!(opening, "<source" | "<img") && next.starts_with('/') {
            "/>"
        } else {
            ">"
        };
        if let Some(tail) = next.strip_prefix(close) {
            *input = tail.trim_ascii_start();
            return Some(fields);
        }
        if next.len() == rest.len() {
            return None;
        }
        let (name, value) = next.split_once('=')?;
        let name = name.trim_ascii_end();
        let (_, slot) = names
            .into_iter()
            .zip(&mut fields)
            .find(|(key, _)| *key == name)?;
        let value = value.trim_ascii_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, tail) = value.strip_prefix(quote)?.split_once(quote)?;
        if value.contains(['<', '\0']) || slot.replace(value).is_some() {
            return None;
        }
        rest = tail;
    }
}

fn local(path: &str) -> bool {
    // The guide resolves parent steps against the page and enforces the root.
    if path.len() as u64 > regen_core::site_accounting::MAX_PATH_BYTES {
        return false;
    }
    let mut name = path;
    while let Some(tail) = name.strip_prefix("../").or_else(|| name.strip_prefix("./")) {
        name = tail;
    }
    regen_core::portable_path(name)
}

fn source<'a>(input: &mut &'a str) -> Option<(&'static str, &'a str)> {
    let [media, path] = tag(input, "<source", ["media", "srcset"])?;
    let theme = match media? {
        "(prefers-color-scheme: dark)" => "dark",
        "(prefers-color-scheme: light)" => "light",
        _ => return None,
    };
    Some((theme, path.filter(|path| local(path))?))
}

struct Picture<'a> {
    variants: [(&'static str, &'a str); 2],
    alt: &'a str,
    linked: bool,
}

fn picture(raw: &str) -> Option<Picture<'_>> {
    let mut input = raw.trim_ascii();
    let mut href = None;
    if input.starts_with("<a") {
        let [link] = tag(&mut input, "<a", ["href"])?;
        href = Some(link?);
        input = input.strip_suffix("</a>")?.trim_ascii_end();
    } else if let Some(inner) = input.strip_prefix(r#"<p align="center">"#) {
        input = inner.strip_suffix("</p>")?.trim_ascii();
    }
    input = input
        .strip_prefix("<picture>")?
        .strip_suffix("</picture>")?
        .trim_ascii();
    let first = source(&mut input)?;
    let second = if input.starts_with("<source") {
        Some(source(&mut input)?)
    } else {
        None
    };
    let [alt, src, width, height] = tag(&mut input, "<img", ["alt", "src", "width", "height"])?;
    let alt = alt?;
    let src = src?;
    let second = second.unwrap_or(("light", src));
    if !input.is_empty()
        || alt.len() > 2048
        || [width, height]
            .into_iter()
            .flatten()
            .any(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()))
        || first.0 == second.0
        || first.1 == second.1
        || !local(src)
        || (src != first.1 && src != second.1)
        || href.is_some_and(|url| url != first.1 && url != second.1)
    {
        return None;
    }
    Some(Picture {
        variants: [first, second],
        alt,
        linked: href.is_some(),
    })
}

impl<'a> Picture<'a> {
    fn emit(self, span: &Range<usize>, output: &mut VecDeque<Spanned<'a>>) {
        let mut push = |event| output.push_back((event, span.clone()));
        push(Event::Start(Tag::Paragraph));
        for (index, (theme, path)) in self.variants.into_iter().enumerate() {
            if index != 0 {
                push(Event::SoftBreak);
            }
            if self.linked {
                push(Event::Start(Tag::Link {
                    link_type: LinkType::Inline,
                    dest_url: path.into(),
                    title: "".into(),
                    id: "".into(),
                }));
            }
            push(Event::Start(Tag::Image {
                link_type: LinkType::Inline,
                dest_url: format!("{path}#gh-{theme}-mode-only").into(),
                title: "".into(),
                id: "".into(),
            }));
            push(Event::Text(self.alt.into()));
            push(Event::End(TagEnd::Image));
            if self.linked {
                push(Event::End(TagEnd::Link));
            }
        }
        push(Event::End(TagEnd::Paragraph));
    }
}

pub(super) fn normalize<'a>(
    source: &'a str,
    mut input: impl Iterator<Item = Result<Spanned<'a>>>,
) -> impl Iterator<Item = Result<Spanned<'a>>> {
    // CommonMark can split one picture into inline tags or a multiline HTML
    // block. In either case the opening event spans the whole container.
    let mut pending = VecDeque::new();
    std::iter::from_fn(move || {
        if let Some(event) = pending.pop_front() {
            return Some(Ok(event));
        }
        let first = input.next()?;
        if let Ok((Event::Start(tag @ (Tag::HtmlBlock | Tag::Paragraph)), span)) = &first
            && let Some(pair) = source.get(span.clone()).and_then(picture)
        {
            for item in input.by_ref() {
                match item {
                    Err(error) => return Some(Err(error)),
                    Ok((Event::End(end), _)) if end == tag.to_end() => {
                        pair.emit(span, &mut pending);
                        return pending.pop_front().map(Ok);
                    }
                    _ => {}
                }
            }
            return Some(Err(Error::missing("Markdown picture boundary")));
        }
        Some(first)
    })
}
