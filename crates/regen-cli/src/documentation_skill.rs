// SPDX-License-Identifier: Apache-2.0
//! The guide reads only display fields. Other skill keys, tools and nested
//! values never select a renderer or become part of the template context.
use regen_core::{Error, LimitRefusal, Quantity, Result};
use serde::Serialize;

#[derive(Default, Serialize)]
pub(super) struct Skill {
    name: Option<String>,
    pub description: Option<String>,
    license: Option<String>,
    version: Option<String>,
}

// Fixed display format, in UTF-8 bytes, inclusive. The Markdown capture
// ceiling also applies to the whole page, including any ignored keys.
pub(super) const BLOCK_BYTES: usize = 16 * 1024;
pub(super) const FIELD_BYTES: usize = 4096;

fn check_size(field: &str, observed: usize, ceiling: usize) -> Result<()> {
    if observed > ceiling {
        return Err(Error::limit(format!(
            "SKILL.md {field}: {observed} bytes exceeds {ceiling} bytes; shorten {field}"
        ))
        .with_refusal(LimitRefusal {
            budget: if ceiling == BLOCK_BYTES {
                "skill_frontmatter_bytes"
            } else {
                "skill_field_bytes"
            },
            what: "SKILL.md metadata",
            observed: observed as u64,
            ceiling: ceiling as u64,
            unit: Quantity::Bytes,
            exact: true,
            for_record: false,
        }));
    }
    Ok(())
}

fn invalid(field: &str) -> Error {
    Error::invalid(
        "docs_skill",
        format!("supply one plain, quoted, literal or folded scalar for SKILL.md {field}"),
    )
}

fn scalar(
    field: &str,
    value: &str,
    lines: &mut std::iter::Peekable<std::str::Lines<'_>>,
    indent: usize,
) -> Result<String> {
    let text = if value.is_empty() || value.starts_with('#') {
        // An empty display field may be omitted, but an indented value
        // requires an explicit literal or folded block marker.
        let next = lines.clone().find(|line| {
            let entry = line.trim_start();
            !entry.is_empty() && !entry.starts_with('#')
        });
        if next.is_some_and(|line| line.len() - line.trim_start_matches(' ').len() > indent) {
            return Err(invalid(field));
        }
        String::new()
    } else if matches!(value, "|" | ">") {
        let mut block = String::new();
        let mut margin = None;
        let mut previous_blank = false;
        while let Some(line) = lines.next_if(|line| {
            line.trim().is_empty() || line.len() - line.trim_start_matches(' ').len() > indent
        }) {
            if line.trim().is_empty() {
                block.push('\n');
                previous_blank = true;
                continue;
            }
            let spaces = line.len() - line.trim_start_matches(' ').len();
            let width = *margin.get_or_insert(spaces);
            if spaces < width {
                return Err(invalid(field));
            }
            let part = line.get(width..).ok_or_else(|| invalid(field))?;
            if !block.is_empty() {
                if value == "|" {
                    block.push('\n');
                } else if !previous_blank {
                    block.push(' ');
                }
            }
            block.push_str(part);
            previous_blank = false;
        }
        block
    } else if value.starts_with('"') {
        let Ok(quoted) = serde_json::from_str::<String>(value) else {
            return Err(invalid(field));
        };
        quoted
    } else if let Some(quoted) = value.strip_prefix('\'') {
        let quoted = quoted.strip_suffix('\'').ok_or_else(|| invalid(field))?;
        if quoted.split("''").any(|part| part.contains('\'')) {
            return Err(invalid(field));
        }
        quoted.replace("''", "'")
    } else if value.starts_with(['[', '{', '&', '*', '!', '>', '|']) {
        return Err(invalid(field));
    } else {
        let mut plain = value;
        for separator in [" #", "\t#"] {
            if let Some((text, _)) = plain.split_once(separator) {
                plain = text;
            }
        }
        plain.to_owned()
    };
    let text = text.trim();
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(invalid(field));
    }
    check_size(field, text.len(), FIELD_BYTES)?;
    Ok(text.to_owned())
}

/// The parser supplies the complete fenced block, including its delimiters.
pub(super) fn parse(block: &str) -> Result<Skill> {
    check_size("frontmatter", block.len(), BLOCK_BYTES)?;
    let mut lines = block.lines();
    lines.next();
    lines.next_back();
    let mut lines = lines.peekable();
    let mut skill = Skill::default();
    let mut metadata = false;
    let mut metadata_indent = None;
    let mut seen_metadata = false;
    while let Some(line) = lines.next() {
        let entry = line.trim_start_matches(' ');
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        let indent = line.len() - entry.len();
        if indent == 0 {
            metadata = false;
        } else if !metadata || *metadata_indent.get_or_insert(indent) != indent {
            continue;
        }
        let (key, value) = entry
            .split_once(':')
            .ok_or_else(|| invalid("frontmatter"))?;
        let key = key.trim_end();
        let value = value.trim();
        let field = match (metadata, key) {
            (false, "name") => &mut skill.name,
            (false, "description") => &mut skill.description,
            (false, "license") => &mut skill.license,
            (false, "metadata") => {
                if seen_metadata || !value.is_empty() {
                    return Err(Error::invalid(
                        "docs_skill",
                        "use one indented metadata mapping in SKILL.md",
                    ));
                }
                seen_metadata = true;
                metadata = true;
                continue;
            }
            (true, "version") => &mut skill.version,
            _ => continue,
        };
        if field.is_some() {
            return Err(invalid(key));
        }
        *field = Some(scalar(key, value, &mut lines, indent)?);
    }
    if skill.name.as_deref().is_none_or(str::is_empty) {
        return Err(Error::invalid(
            "docs_skill",
            "supply a nonempty SKILL.md name",
        ));
    }
    skill.description = skill.description.filter(|s| !s.is_empty());
    skill.license = skill.license.filter(|s| !s.is_empty());
    skill.version = skill.version.filter(|s| !s.is_empty());
    Ok(skill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_display_fields_without_interpreting_other_skill_keys() -> Result<()> {
        for (description, expected) in [
            ("Plain: use this", "Plain: use this"),
            ("C# guide\t# comment # more", "C# guide"),
            ("C# guide # comment\t# more", "C# guide"),
            ("'# authored text'", "# authored text"),
            (r#""A \"quoted\" value""#, "A \"quoted\" value"),
            ("'It''s useful'", "It's useful"),
            (
                ">\n  Build a guide\n  from source.\n\n  Then read.",
                "Build a guide from source.\nThen read.",
            ),
            ("|\n  First line\n  Second line", "First line\nSecond line"),
        ] {
            let block = format!(
                "---\nname: build\ndescription: {description}\nlicense: 'MIT'\nallowed-tools: [read]\nmetadata:\n  version: \"1.0\"\n---"
            );
            assert_eq!(
                json!(parse(&block)?),
                json!({
                    "name":"build", "description":expected, "license":"MIT", "version":"1.0"
                })
            );
        }
        Ok(())
    }

    #[test]
    fn comment_only_fields_are_empty() -> Result<()> {
        let block = concat!(
            "---\nname: build\t# tool\ndescription: # TODO\n\n  # notes\n",
            "license: # MIT\nmetadata:\n  version: # pending\n  owner: team\n---",
        );
        assert_eq!(
            json!(parse(block)?),
            json!({"name":"build", "description":null, "license":null, "version":null})
        );
        assert!(matches!(parse("---\nname: # tool\n---"), Err(e) if e.code == "docs_skill"));
        Ok(())
    }

    #[test]
    fn rejects_indented_values_under_empty_display_fields() {
        for (fields, field) in [
            ("name:\n  build", "name"),
            ("name: build\ndescription:\n  - item", "description"),
            (
                "name: build\ndescription: # TODO\n\n  # note\n  nested: 1",
                "description",
            ),
            ("name: build\nlicense:\n  MIT", "license"),
            (
                "name: build\nmetadata:\n  version:\n    major: 1",
                "version",
            ),
        ] {
            assert!(
                matches!(parse(&format!("---\n{fields}\n---")), Err(e)
                if e.code == "docs_skill" && e.message == invalid(field).message),
                "{fields}"
            );
        }
    }

    #[test]
    fn rejects_ambiguous_or_oversized_frontmatter() -> Result<(), &'static str> {
        for fields in [
            "name: one\nname: two",
            "name: 'open",
            "name: [one]",
            "name:",
        ] {
            assert!(
                matches!(parse(&format!("---\n{fields}\n---")), Err(e) if e.code == "docs_skill")
            );
        }
        for (prefix, ceiling, budget) in [
            ("---\nname: ", FIELD_BYTES, "skill_field_bytes"),
            (
                "---\nname: tool\n# ",
                BLOCK_BYTES,
                "skill_frontmatter_bytes",
            ),
        ] {
            let suffix = "\n---";
            let size = if ceiling == FIELD_BYTES {
                ceiling
            } else {
                ceiling - prefix.len() - suffix.len()
            };
            let input = |n| format!("{prefix}{}{suffix}", "a".repeat(n));
            for n in [size - 1, size] {
                assert!(parse(&input(n)).is_ok(), "{budget} at {n}");
            }
            let error = parse(&input(size + 1))
                .err()
                .ok_or("accepted over-limit metadata")?;
            assert_eq!(error.code, "limit_exceeded");
            assert_eq!(
                error.refusal.as_deref(),
                Some(&LimitRefusal {
                    budget,
                    what: "SKILL.md metadata",
                    observed: (ceiling + 1) as u64,
                    ceiling: ceiling as u64,
                    unit: Quantity::Bytes,
                    exact: true,
                    for_record: false,
                })
            );
        }
        Ok(())
    }
}
