// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::html::{DomNode, NodeValue, ParsePolicy};
const SVG: &str = "http://www.w3.org/2000/svg";

// CSS is permitted only inside an isolated image, with no imports, escapes,
// animation or external resources. Source is never inserted in the page DOM.
struct Policy<'a> {
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    derived: bool,
}
fn reference<'a>(value: &'a str, references: &mut Vec<&'a str>, policy: &Policy<'_>) -> Result<()> {
    crate::check(policy.cancel)?;
    id(value)?;
    if references.len() as u64 >= policy.limits.dag_edges.min(16384) {
        return Err(Error::limit("scene local resource references"));
    }
    references.push(value);
    Ok(())
}
fn display_priority(lower: &str, cancel: &dyn Cancellation) -> Result<()> {
    let bytes = lower.as_bytes();
    let mut at = 0;
    let mut property = None;
    let mut invalid_property = false;
    let mut in_value = false;
    let mut display = false;
    while at < bytes.len() {
        crate::check(cancel)?;
        if bytes[at..].starts_with(b"/*") {
            at += 2
                + lower[at + 2..]
                    .find("*/")
                    .ok_or_else(|| invalid("unterminated scene CSS comment"))?
                + 2;
            continue;
        }
        if matches!(bytes[at], b'\'' | b'"') {
            let quote = bytes[at];
            at += 1;
            at += lower[at..]
                .find(quote as char)
                .ok_or_else(|| invalid("unterminated scene CSS string"))?
                + 1;
            if !in_value {
                invalid_property = true;
            }
            continue;
        }
        match bytes[at] {
            b'{' | b'}' | b';' => {
                property = None;
                invalid_property = false;
                in_value = false;
                display = false;
            }
            b':' if !in_value => {
                display = !invalid_property && property == Some("display");
                in_value = true;
            }
            b'!' if display => {
                return Err(invalid(
                    "source display priority can defeat scene selection",
                ));
            }
            byte if !in_value && (byte.is_ascii_alphabetic() || matches!(byte, b'-' | b'_')) => {
                let start = at;
                at += 1;
                while bytes
                    .get(at)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_'))
                {
                    at += 1;
                }
                if property.is_some() {
                    invalid_property = true;
                } else {
                    property = Some(&lower[start..at]);
                }
                continue;
            }
            byte if !in_value && !byte.is_ascii_whitespace() => invalid_property = true,
            _ => (),
        }
        at += 1;
    }
    Ok(())
}
fn css<'a>(value: &'a str, references: &mut Vec<&'a str>, policy: &Policy<'_>) -> Result<()> {
    crate::check(policy.cancel)?;
    let lower = value.to_ascii_lowercase();
    if lower.contains(['\\', '@', '<', '>'])
        || [
            "expression",
            "behavior",
            "-moz-binding",
            "image-set(",
            "image(",
            "src(",
            "paint(",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        return Err(invalid("scene CSS must be static and local"));
    }
    if !policy.derived {
        display_priority(&lower, policy.cancel)?;
    }
    for property in ["animation", "transition"] {
        let mut rest = lower.as_str();
        while let Some(at) = rest.find(property) {
            crate::check(policy.cancel)?;
            let suffix = &rest[at + property.len()..];
            rest = suffix
                .strip_prefix(":none!important")
                .ok_or_else(|| invalid("scene motion is forbidden"))?;
        }
    }
    let mut offset = 0;
    while let Some(at) = lower[offset..].find("url(") {
        crate::check(policy.cancel)?;
        let start = offset + at + 4;
        let end = start
            + lower[start..]
                .find(')')
                .ok_or_else(|| invalid("unterminated scene resource"))?;
        let target = value[start..end].trim().trim_matches(['\'', '"']);
        let target = target
            .strip_prefix('#')
            .ok_or_else(|| invalid("external scene resource"))?;
        reference(target, references, policy)?;
        offset = end + 1;
    }
    Ok(())
}
fn attribute<'a>(node: &'a DomNode, name: &str) -> Option<&'a str> {
    if let NodeValue::Element { attributes, .. } = &node.value {
        attributes
            .iter()
            .find(|(_, n, _)| n == name)
            .map(|(_, _, v)| v.as_str())
    } else {
        None
    }
}
fn visit<'a>(
    node: &'a DomNode,
    ids: &mut BTreeMap<&'a str, &'a DomNode>,
    references: &mut Vec<&'a str>,
    count: &mut usize,
    root: &mut Option<&'a DomNode>,
    policy: &Policy<'_>,
) -> Result<()> {
    crate::check(policy.cancel)?;
    *count += 1;
    if *count > 4096 {
        return Err(Error::limit("scene node population"));
    }
    match &node.value {
        NodeValue::Document | NodeValue::Comment { .. } => (),
        NodeValue::Text { .. } => (),
        NodeValue::Element {
            namespace,
            local,
            attributes,
        } => {
            if namespace == SVG && local == "svg" && root.replace(node).is_some() {
                return Err(invalid("scene requires exactly one SVG root"));
            }
            if namespace == "http://www.w3.org/1999/xhtml"
                && matches!(local.as_str(), "html" | "head" | "body")
            {
                if !attributes.is_empty() {
                    return Err(invalid("unexpected scene wrapper"));
                }
            } else {
                if namespace != SVG || !xml::element(local) {
                    return Err(invalid("unsupported or active scene element"));
                }
                for (namespace, name, value) in attributes {
                    let lower = name.to_ascii_lowercase();
                    if !namespace.is_empty()
                        && !matches!(
                            namespace.as_str(),
                            "http://www.w3.org/1999/xlink"
                                | "http://www.w3.org/2000/xmlns/"
                                | "http://www.w3.org/XML/1998/namespace"
                        )
                    {
                        return Err(invalid("unsupported scene attribute namespace"));
                    }
                    let data = lower.starts_with("data-")
                        && lower
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-');
                    if !data
                        && !matches!(
                            lower.as_str(),
                            "id" | "class"
                                | "style"
                                | "role"
                                | "aria-label"
                                | "aria-labelledby"
                                | "aria-describedby"
                                | "aria-hidden"
                                | "xmlns"
                                | "xlink"
                                | "space"
                                | "viewbox"
                                | "width"
                                | "height"
                                | "x"
                                | "y"
                                | "x1"
                                | "x2"
                                | "y1"
                                | "y2"
                                | "cx"
                                | "cy"
                                | "r"
                                | "rx"
                                | "ry"
                                | "d"
                                | "points"
                                | "dx"
                                | "dy"
                                | "transform"
                                | "fill"
                                | "fill-rule"
                                | "fill-opacity"
                                | "stroke"
                                | "stroke-width"
                                | "stroke-opacity"
                                | "stroke-linecap"
                                | "stroke-linejoin"
                                | "stroke-miterlimit"
                                | "stroke-dasharray"
                                | "stroke-dashoffset"
                                | "opacity"
                                | "color"
                                | "font-family"
                                | "font-size"
                                | "font-weight"
                                | "font-style"
                                | "text-anchor"
                                | "dominant-baseline"
                                | "letter-spacing"
                                | "textlength"
                                | "lengthadjust"
                                | "href"
                                | "offset"
                                | "stop-color"
                                | "stop-opacity"
                                | "gradientunits"
                                | "gradienttransform"
                                | "spreadmethod"
                                | "fx"
                                | "fy"
                                | "fr"
                                | "clip-path"
                                | "clippathunits"
                                | "marker-start"
                                | "marker-mid"
                                | "marker-end"
                                | "markerwidth"
                                | "markerheight"
                                | "markerunits"
                                | "refx"
                                | "refy"
                                | "orient"
                                | "preserveaspectratio"
                                | "display"
                                | "visibility"
                                | "vector-effect"
                        )
                    {
                        return Err(invalid(format!("unsupported scene attribute: {name}")));
                    }
                    if lower == "id" {
                        id(value)?;
                        if ids.insert(value, node).is_some() {
                            return Err(invalid("duplicate scene element ID"));
                        }
                    } else if lower == "href" {
                        let target = value.strip_prefix('#').ok_or_else(|| {
                            invalid("only local fragment scene references are allowed")
                        })?;
                        reference(target, references, policy)?;
                    } else if namespace != "http://www.w3.org/2000/xmlns/"
                        && !data
                        && !matches!(
                            lower.as_str(),
                            "class"
                                | "role"
                                | "aria-label"
                                | "aria-labelledby"
                                | "aria-describedby"
                                | "aria-hidden"
                                | "space"
                        )
                    {
                        css(value, references, policy)?;
                    }
                }
                if local == "style" {
                    for child in &node.children {
                        if let NodeValue::Text { text } = &child.value {
                            css(text, references, policy)?;
                        } else {
                            return Err(invalid("unsupported scene style content"));
                        }
                    }
                }
            }
        }
        _ => {
            return Err(invalid(
                "scene declarations and processing instructions are forbidden",
            ));
        }
    }
    if node.template.is_some() {
        return Err(invalid("scene templates are forbidden"));
    }
    for child in &node.children {
        visit(child, ids, references, count, root, policy)?;
    }
    Ok(())
}
fn expanded(
    node: &DomNode,
    ids: &BTreeMap<&str, &DomNode>,
    depth: u64,
    count: &mut u64,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<()> {
    crate::check(cancel)?;
    *count += 1;
    if depth > 64 || *count > maximum {
        return Err(Error::limit("scene expanded reference population or depth"));
    }
    if let NodeValue::Element { local, .. } = &node.value
        && local == "use"
        && let Some(target) = attribute(node, "href").and_then(|v| v.strip_prefix('#'))
    {
        expanded(ids[target], ids, depth + 1, count, maximum, cancel)?;
    }
    for child in &node.children {
        expanded(child, ids, depth + 1, count, maximum, cancel)?;
    }
    Ok(())
}
pub(super) fn validate(scene: &Scene, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    let bytes = scene.svg.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 524288
        || scene.source.bytes != bytes.len() as u64
        || scene.source.sha256 != regen_core::sha256(bytes)
    {
        return Err(invalid("scene original byte identity mismatch"));
    }
    let path = &scene.source.path;
    if path.is_empty()
        || path.len() > 1024
        || path.starts_with('/')
        || path.contains(['\\', ':', '\0'])
        || path
            .split('/')
            .any(|v| v.is_empty() || v == "." || v == "..")
    {
        return Err(invalid(
            "scene source path must be a safe relative identity",
        ));
    }
    if validate_svg(&scene.svg, limits, cancel, false)? != [0.0, 0.0, scene.width, scene.height] {
        return Err(invalid("scene canvas does not match original viewBox"));
    }
    Ok(())
}
fn validate_svg(
    svg: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    derived: bool,
) -> Result<[f64; 4]> {
    let bytes = svg.as_bytes();
    xml::validate(svg, limits, cancel)?;
    let document = crate::html::parse(
        bytes,
        "exploration-scene",
        &ParsePolicy::document_recovery(),
        limits,
        cancel,
    )?;
    if document.attributes.iter().any(|v| v.duplicate) {
        return Err(invalid("duplicate scene attribute"));
    }
    let mut ids = BTreeMap::new();
    let mut references = Vec::new();
    let mut count = 0;
    let mut root = None;
    visit(
        document.tree(),
        &mut ids,
        &mut references,
        &mut count,
        &mut root,
        &Policy {
            limits,
            cancel,
            derived,
        },
    )?;
    let root = root.ok_or_else(|| invalid("scene requires an SVG root"))?;
    let canvas = if derived {
        // Embedded icons have no scene coordinates or authored canvas contract.
        [0.0; 4]
    } else {
        scene_canvas(root, svg)?
    };
    for reference in references {
        if !ids.contains_key(reference) {
            return Err(invalid("unresolved local scene reference"));
        }
    }
    expanded(
        document.tree(),
        &ids,
        0,
        &mut 0,
        limits.expansion_nodes.min(16384),
        cancel,
    )?;
    Ok(canvas)
}

fn scene_canvas(root: &DomNode, svg: &str) -> Result<[f64; 4]> {
    let mut coordinates = attribute(root, "viewBox")
        .ok_or_else(|| invalid("scene requires its original viewBox"))?
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|v| !v.is_empty());
    let mut canvas = [0.0; 4];
    for value in &mut canvas {
        *value = coordinates
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| invalid("invalid scene viewBox"))?;
    }
    if canvas.iter().any(|v| !v.is_finite())
        || canvas[0] != 0.0
        || canvas[1] != 0.0
        || canvas[2] <= 0.0
        || canvas[3] <= 0.0
        || canvas[2] > 10000.0
        || canvas[3] > 10000.0
        || coordinates.next().is_some()
    {
        return Err(invalid("invalid scene viewBox"));
    }
    if !svg.trim_start().starts_with("<svg") || !svg.trim_end().ends_with("</svg>") {
        return Err(invalid("scene must be a standalone SVG"));
    }
    Ok(canvas)
}

#[cfg(any(feature = "site", test))]
pub(crate) fn image_uri(uri: &str, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    let (header, data) = uri
        .split_once(',')
        .ok_or_else(|| invalid("missing image data"))?;
    let svg = matches!(header, "data:image/svg+xml" | "data:image/svg+xml;base64");
    if !svg
        && !matches!(
            header,
            "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
        )
    {
        return Err(invalid(
            "use a static SVG or base64 PNG, JPEG or WebP image",
        ));
    }
    if data.is_empty()
        || data.len() as u64 > limits.input_resource_bytes.min(limits.memory_bytes / 32)
    {
        return Err(Error::limit("embedded image bytes"));
    }
    let mut bytes = Vec::with_capacity(if svg { data.len() } else { 0 });
    if header.ends_with(";base64") {
        let fail = || invalid("malformed base64 image");
        let body = data.trim_end_matches('=');
        if !data.len().is_multiple_of(4) || data.len() - body.len() > 2 {
            return Err(fail());
        }
        let (mut bits, mut count) = (0u16, 0);
        for c in body.bytes() {
            crate::check(cancel)?;
            let n = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(fail()),
            };
            bits = bits << 6 | u16::from(n);
            count += 6;
            if count >= 8 {
                count -= 8;
                if svg {
                    bytes.push((bits >> count).to_le_bytes()[0]);
                }
                bits &= (1 << count) - 1;
            }
        }
        if bits != 0 {
            return Err(fail());
        }
    } else {
        let mut input = data.bytes();
        while let Some(byte) = input.next() {
            crate::check(cancel)?;
            if byte == b'%' {
                let mut digit = || {
                    input
                        .next()
                        .and_then(|c| char::from(c).to_digit(16))
                        .ok_or_else(|| invalid("malformed SVG encoding"))
                };
                bytes.push((digit()? * 16 + digit()?).to_le_bytes()[0]);
            } else if byte.is_ascii_graphic() && !matches!(byte, b'<' | b'>' | b'#' | b'\\') {
                bytes.push(byte);
            } else {
                return Err(invalid("percent-encode SVG markup"));
            }
        }
    }
    if svg {
        let svg = std::str::from_utf8(&bytes).map_err(|_| invalid("embedded SVG is not UTF-8"))?;
        let mut available = *limits;
        available.memory_bytes -= bytes.capacity() as u64;
        validate_svg(svg, &available, cancel, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct CancelAt(Cell<usize>);
    impl Cancellation for CancelAt {
        fn is_cancelled(&self) -> bool {
            let remaining = self.0.get();
            self.0.set(remaining.saturating_sub(1));
            remaining == 0
        }
    }
    #[test]
    fn css_reference_scan_is_bounded_and_interruptible_inside_one_large_value() {
        let value = format!("/* {} */", "url(#a)".repeat(50_000));
        let limits = Limits::bounded();
        let error = css(
            &value,
            &mut Vec::new(),
            &Policy {
                limits: &limits,
                cancel: &regen_core::NeverCancel,
                derived: false,
            },
        )
        .unwrap_err();
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::LimitExceeded
        );
        let cancel = CancelAt(Cell::new(3));
        let error = css(
            &value,
            &mut Vec::new(),
            &Policy {
                limits: &limits,
                cancel: &cancel,
                derived: false,
            },
        )
        .unwrap_err();
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::Cancelled
        );
    }
}
