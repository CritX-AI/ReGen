// SPDX-License-Identifier: Apache-2.0
//! Paragraph spelling, shared by the table importer and the RST reader and writer.
pub(crate) fn indent_of(text: &str) -> usize {
    text.len() - text.trim_start_matches(' ').len()
}
/// `[-+*•‣⁃]( +|$)`: the column where the item's text starts.
pub(crate) fn bullet(text: &str) -> Option<usize> {
    let first = text
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '+' | '*' | '\u{2022}' | '\u{2023}' | '\u{2043}'))?;
    let rest = text.get(first.len_utf8()..)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| first.len_utf8() + indent_of(rest))
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Period,
    Paren,
    Parens,
}
/// `(\(ENUM\)|ENUM\)|ENUM\.)( +|$)` with `ENUM` arabic, one letter, roman or `#`.
pub(crate) fn enumerator(text: &str) -> Option<(&str, Format, usize)> {
    let open = usize::from(text.starts_with('('));
    let length = text
        .get(open..)?
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'#')
        .count();
    let label = text.get(open..open + length)?;
    let valid = label == "#"
        || !label.is_empty()
            && (label.bytes().all(|byte| byte.is_ascii_digit())
                || matches!(label.as_bytes(), [letter] if letter.is_ascii_alphabetic())
                || label.bytes().all(|byte| b"ivxlcdm".contains(&byte))
                || label.bytes().all(|byte| b"IVXLCDM".contains(&byte)));
    let format = match (open, text.as_bytes().get(open + length)) {
        (1, Some(b')')) => Format::Parens,
        (0, Some(b')')) => Format::Paren,
        (0, Some(b'.')) => Format::Period,
        _ => return None,
    };
    let rest = text.get(open + length + 1..)?;
    (valid && (rest.is_empty() || rest.starts_with(' ')))
        .then(|| (label, format, open + length + 1 + indent_of(rest)))
}
/// `` :(?![: ])([^:\\]|\\.|:(?!([ `]|$)))*(?<! ):( +|$) ``: the index of the closing colon and the column after the marker.
pub(crate) fn field_marker(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b':') || matches!(bytes.get(1), None | Some(b':' | b' ')) {
        return None;
    }
    let mut at = 1;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => {
                if at + 1 >= bytes.len() {
                    return None;
                }
                at += 1 + text.get(at + 1..)?.chars().next().map_or(1, char::len_utf8);
            }
            b':' => match bytes.get(at + 1) {
                None | Some(b' ') => {
                    return (bytes.get(at - 1) != Some(&b' ')).then(|| {
                        (
                            at,
                            at + 1 + indent_of(text.get(at + 1..).unwrap_or_default()),
                        )
                    });
                }
                Some(b'`') => return None,
                Some(_) => at += 1,
            },
            _ => at += 1,
        }
    }
    None
}
/// `OPTION(, OPTION)*(  +| ?$)`: an option list item's marker.
pub(crate) fn option_marker(text: &str) -> bool {
    fn argument(bytes: &[u8], at: usize) -> Option<usize> {
        match bytes.get(at) {
            Some(byte) if byte.is_ascii_alphabetic() => Some(
                at + bytes
                    .get(at..)?
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                    .count(),
            ),
            Some(b'<') => {
                let close = at
                    + 1
                    + bytes
                        .get(at + 1..)?
                        .iter()
                        .position(|byte| matches!(byte, b'<' | b'>'))?;
                (bytes.get(close) == Some(&b'>') && close > at + 1).then_some(close + 1)
            }
            _ => None,
        }
    }
    // The ends of one option from `at`: with its argument first, then without.
    fn option(bytes: &[u8], at: usize) -> Vec<usize> {
        let mut ends = Vec::new();
        let (name, separators): (usize, &[u8]) = match bytes.get(at) {
            Some(b'-') if bytes.get(at + 1) == Some(&b'-') => (at + 2, b" ="),
            Some(b'/') => (at + 1, b" ="),
            Some(b'-' | b'+') => {
                if !bytes.get(at + 1).is_some_and(u8::is_ascii_alphanumeric) {
                    return ends;
                }
                let end = at + 2;
                ends.extend(argument(
                    bytes,
                    end + usize::from(bytes.get(end) == Some(&b' ')),
                ));
                ends.push(end);
                return ends;
            }
            _ => return ends,
        };
        if !bytes.get(name).is_some_and(u8::is_ascii_alphanumeric) {
            return ends;
        }
        let end = name
            + bytes
                .get(name..)
                .unwrap_or_default()
                .iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                .count();
        if bytes.get(end).is_some_and(|byte| separators.contains(byte)) {
            ends.extend(argument(bytes, end + 1));
        }
        ends.push(end);
        ends
    }
    fn rest(bytes: &[u8], at: usize, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        option(bytes, at).into_iter().any(|end| {
            let Some(tail) = bytes.get(end..) else {
                return false;
            };
            tail.is_empty()
                || tail == b" "
                || tail.starts_with(b"  ")
                || tail.starts_with(b", ") && rest(bytes, end + 2, depth + 1)
        })
    }
    rest(text.as_bytes(), 0, 0)
}
/// `(nonalphanum7bit)\1* *$`: a line of one repeated ASCII punctuation character.
pub(crate) fn adornment(text: &str) -> Option<char> {
    let first = text.chars().next().filter(char::is_ascii_punctuation)?;
    text.chars().all(|c| c == first).then_some(first)
}
/// Whether a line that starts a block is read as something other than a paragraph: the writer escapes its first character.
pub(crate) fn starts_construct(line: &str) -> bool {
    line.starts_with(' ')
        || bullet(line).is_some()
        || enumerator(line).is_some()
        || field_marker(line).is_some()
        || option_marker(line)
        || adornment(line).is_some()
        || line == ".."
        || line.starts_with(".. ")
        || line == "__"
        || line.starts_with("__ ")
        || line == "|"
        || line.starts_with("| ")
        || line == ">>>"
        || line.starts_with(">>> ")
        || line.starts_with("+-") && line.bytes().all(|byte| matches!(byte, b'+' | b'-'))
        || line.starts_with('=') && line.bytes().all(|byte| matches!(byte, b'=' | b' '))
}

pub(crate) fn needs_escape(c: char, next: Option<char>) -> bool {
    matches!(c, '\\' | '*' | '`' | '|')
        || c == '_' && !next.is_some_and(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn verbatim_paragraph(text: &str) -> bool {
    if text.is_empty()
        || text.trim() != text
        || starts_construct(text)
        || text.ends_with("::")
        || text.contains("  ")
        || text.contains(['"', '\''])
        || text.contains("--")
        || text.contains("...")
        || text.contains(". . .")
    {
        return false;
    }
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_control() || needs_escape(c, chars.peek().copied()) {
            return false;
        }
    }
    true
}
