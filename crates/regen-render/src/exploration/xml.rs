// SPDX-License-Identifier: Apache-2.0
//! Closed XML syntax gate for bytes subsequently consumed as image/svg+xml.
//! The HTML DOM policy remains authoritative for passive elements and resources;
//! recovery must never make malformed or differently namespaced XML admissible.
use super::*;
const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
pub(super) fn element(name: &str) -> bool {
    matches!(
        name,
        "svg"
            | "g"
            | "defs"
            | "title"
            | "desc"
            | "style"
            | "path"
            | "rect"
            | "circle"
            | "ellipse"
            | "line"
            | "polyline"
            | "polygon"
            | "text"
            | "tspan"
            | "use"
            | "linearGradient"
            | "radialGradient"
            | "stop"
            | "clipPath"
            | "marker"
    )
}
fn character(value: char) -> bool {
    matches!(value,'\t'|'\r'|'\n'|'\u{20}'..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')
}
fn whitespace(value: u8) -> bool {
    matches!(value, b' ' | b'\t' | b'\r' | b'\n')
}
fn references(value: &str, cancel: &dyn Cancellation) -> Result<()> {
    let mut at = 0;
    while let Some(relative) = value[at..].find('&') {
        crate::check(cancel)?;
        let start = at + relative + 1;
        let end = start
            + value[start..]
                .find(';')
                .ok_or_else(|| invalid("unterminated XML character reference"))?;
        let name = &value[start..end];
        if !matches!(name, "amp" | "lt" | "gt" | "apos" | "quot") {
            let number = if let Some(hex) = name
                .strip_prefix("#x")
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                u32::from_str_radix(hex, 16).ok()
            } else if let Some(decimal) = name
                .strip_prefix('#')
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            {
                decimal.parse::<u32>().ok()
            } else {
                None
            };
            if !number.and_then(char::from_u32).is_some_and(character) {
                return Err(invalid("unsupported XML character reference"));
            }
        }
        at = end + 1;
    }
    Ok(())
}
fn spelling(name: &str) -> bool {
    match name {
        "viewBox"
        | "textLength"
        | "lengthAdjust"
        | "gradientUnits"
        | "gradientTransform"
        | "spreadMethod"
        | "clipPathUnits"
        | "markerWidth"
        | "markerHeight"
        | "markerUnits"
        | "refX"
        | "refY"
        | "preserveAspectRatio" => true,
        "viewbox"
        | "textlength"
        | "lengthadjust"
        | "gradientunits"
        | "gradienttransform"
        | "spreadmethod"
        | "clippathunits"
        | "markerwidth"
        | "markerheight"
        | "markerunits"
        | "refx"
        | "refy"
        | "preserveaspectratio" => false,
        _ => !name.bytes().any(|b| b.is_ascii_uppercase()),
    }
}
struct Scanner<'a> {
    source: &'a str,
    at: usize,
}
impl<'a> Scanner<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }
    fn space(&mut self) -> bool {
        let start = self.at;
        while self
            .source
            .as_bytes()
            .get(self.at)
            .copied()
            .is_some_and(whitespace)
        {
            self.at += 1;
        }
        self.at != start
    }
    fn name(&mut self) -> Result<&'a str> {
        let start = self.at;
        if !self
            .source
            .as_bytes()
            .get(self.at)
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            return Err(invalid("unsupported XML name"));
        }
        self.at += 1;
        while self
            .source
            .as_bytes()
            .get(self.at)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'-' | b'.' | b':'))
        {
            self.at += 1;
        }
        Ok(&self.source[start..self.at])
    }
    fn value(&mut self, cancel: &dyn Cancellation) -> Result<&'a str> {
        let quote = *self
            .source
            .as_bytes()
            .get(self.at)
            .filter(|b| matches!(**b, b'\'' | b'"'))
            .ok_or_else(|| invalid("XML attributes must be quoted"))?;
        self.at += 1;
        let start = self.at;
        self.at += self
            .rest()
            .find(quote as char)
            .ok_or_else(|| invalid("unterminated XML attribute"))?;
        let value = &self.source[start..self.at];
        self.at += 1;
        if value.contains('<') {
            return Err(invalid("XML attribute contains markup"));
        }
        references(value, cancel)?;
        Ok(value)
    }
}
pub(super) fn validate(source: &str, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    for (index, value) in source.chars().enumerate() {
        if index % 1024 == 0 {
            crate::check(cancel)?;
        }
        if !character(value) {
            return Err(invalid("invalid XML character"));
        }
    }
    let mut scanner = Scanner { source, at: 0 };
    let mut stack: Vec<(&str, bool)> = Vec::new();
    let mut attributes: Vec<(&str, &str)> = Vec::new();
    let mut root = false;
    let mut elements = 0_u64;
    while scanner.at < source.len() {
        crate::check(cancel)?;
        if scanner.rest().starts_with("<!--") {
            let end = scanner.rest()[4..]
                .find("-->")
                .ok_or_else(|| invalid("unterminated XML comment"))?
                + 4;
            let body = &scanner.rest()[4..end];
            if body.contains("--") || body.ends_with('-') {
                return Err(invalid("invalid XML comment"));
            }
            scanner.at += end + 3;
        } else if scanner.rest().starts_with("<![CDATA[") {
            if stack.is_empty() {
                return Err(invalid("XML CDATA outside SVG"));
            }
            let end = scanner.rest()[9..]
                .find("]]>")
                .ok_or_else(|| invalid("unterminated XML CDATA"))?
                + 9;
            scanner.at += end + 3;
        } else if scanner.rest().starts_with("</") {
            scanner.at += 2;
            let name = scanner.name()?;
            scanner.space();
            if !scanner.rest().starts_with('>') || stack.pop().is_none_or(|(open, _)| open != name)
            {
                return Err(invalid("mismatched XML closing tag"));
            }
            scanner.at += 1;
        } else if scanner.rest().starts_with('<') {
            scanner.at += 1;
            let name = scanner.name()?;
            if !element(name) {
                return Err(invalid("unsupported XML SVG element spelling"));
            }
            let first = stack.is_empty();
            if first && (root || name != "svg") {
                return Err(invalid("XML requires exactly one SVG root"));
            }
            elements += 1;
            if elements > limits.units.min(4096) {
                return Err(Error::limit("XML SVG element population"));
            }
            let mut xlink = stack.last().is_some_and(|(_, bound)| *bound);
            let mut namespace = false;
            attributes.clear();
            let empty = loop {
                let separated = scanner.space();
                if scanner.rest().starts_with("/>") {
                    scanner.at += 2;
                    break true;
                }
                if scanner.rest().starts_with('>') {
                    scanner.at += 1;
                    break false;
                }
                if !separated {
                    return Err(invalid("XML attributes require whitespace"));
                }
                let key = scanner.name()?;
                if !spelling(key) || attributes.iter().any(|(old, _)| *old == key) {
                    return Err(invalid("duplicate or incorrectly spelled XML attribute"));
                }
                scanner.space();
                if !scanner.rest().starts_with('=') {
                    return Err(invalid("XML attributes require values"));
                }
                scanner.at += 1;
                scanner.space();
                let value = scanner.value(cancel)?;
                match key {
                    "xmlns" => {
                        if value != SVG {
                            return Err(invalid("XML SVG namespace mismatch"));
                        }
                        namespace = true;
                    }
                    "xmlns:xlink" => {
                        if value != XLINK {
                            return Err(invalid("XML xlink namespace mismatch"));
                        }
                        xlink = true;
                    }
                    _ => (),
                }
                if attributes.len() >= 64 {
                    return Err(Error::limit("XML attributes per element"));
                }
                attributes.push((key, value));
            };
            if first && !namespace {
                return Err(invalid("XML SVG root requires its literal namespace"));
            }
            for (key, _) in &attributes {
                if key.contains(':')
                    && !matches!(*key, "xmlns:xlink" | "xml:space")
                    && !(*key == "xlink:href" && xlink)
                {
                    return Err(invalid("unsupported or unbound XML attribute namespace"));
                }
            }
            if attributes.iter().any(|(key, _)| *key == "href")
                && attributes.iter().any(|(key, _)| *key == "xlink:href")
            {
                return Err(invalid(
                    "simultaneous SVG href and xlink:href are forbidden",
                ));
            }
            root = true;
            if !empty {
                if stack.len() as u64 >= limits.depth.min(64) {
                    return Err(Error::limit("XML SVG nesting"));
                }
                stack.push((name, xlink));
            }
        } else {
            let end = scanner.rest().find('<').unwrap_or(scanner.rest().len());
            let text = &scanner.rest()[..end];
            if text.contains("]]>") || (stack.is_empty() && !text.bytes().all(whitespace)) {
                return Err(invalid("invalid XML text outside SVG"));
            }
            references(text, cancel)?;
            scanner.at += end;
        }
    }
    if !root || !stack.is_empty() {
        return Err(invalid("incomplete XML SVG"));
    }
    Ok(())
}
