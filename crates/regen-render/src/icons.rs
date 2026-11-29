// SPDX-License-Identifier: Apache-2.0
//! A small curated set of IBM Carbon icons for native markup writers.
//!
//! Carbon Design System, Copyright IBM Corp. 2016, 2023, licensed under Apache-2.0.
//! Each body is the unchanged child markup of the published 32-unit descriptor in
//! `@carbon/icons` 11.91.0, built from upstream commit
//! `571cd549545dd156e11f06fd046eb14efa6a61c3`. Changed here: the standalone `svg`
//! wrapper is written by [`Icon::svg`] and [`Icon::placed`]; geometry is untouched.
//! Source paths and digests are in `icons.provenance.json` beside this file.
//! Carbon and IBM are named to state origin only; no endorsement is implied.

/// Source paths, the pinned commit and digests for every icon in [`ALL`].
pub const PROVENANCE: &str = include_str!("icons.provenance.json");
/// The grid every icon here is drawn on.
pub const VIEW_BOX: &str = "0 0 32 32";

/// One Carbon icon: its upstream name and inner SVG, painted with `currentColor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub name: &'static str,
    pub body: &'static str,
}
impl Icon {
    /// A decorative inline `<svg>` of `size` CSS pixels, hidden from assistive
    /// technology. `attributes` is written verbatim after the class and must be
    /// trusted markup such as ` data-state="held"`, or empty.
    pub fn svg(&self, class: &str, attributes: &str, size: u32) -> String {
        format!(
            "<svg class=\"{class}\"{attributes} viewBox=\"{VIEW_BOX}\" width=\"{size}\" height=\"{size}\" fill=\"currentColor\" aria-hidden=\"true\" focusable=\"false\">{}</svg>",
            self.body
        )
    }
    /// The icon as a nested `<svg>` at `x`,`y` inside another drawing.
    pub fn placed(&self, class: &str, x: f64, y: f64, size: f64) -> String {
        format!(
            "<svg class=\"{class}\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"{size}\" height=\"{size}\" viewBox=\"{VIEW_BOX}\" aria-hidden=\"true\">{}</svg>",
            self.body
        )
    }
}

/// `checkmark`. A property held.
pub const CHECKMARK: Icon = Icon {
    name: "checkmark",
    body: r#"<path d="M13 24 4 15 5.414 13.586 13 21.171 26.586 7.586 28 9 13 24z"/>"#,
};

/// `close`. A property did not hold.
pub const CLOSE: Icon = Icon {
    name: "close",
    body: r#"<path d="M17.4141 16 24 9.4141 22.5859 8 16 14.5859 9.4143 8 8 9.4141 14.5859 16 8 22.5859 9.4143 24 16 17.4141 22.5859 24 24 22.5859 17.4141 16z"/>"#,
};

/// `error--outline`. A declared refusal.
pub const ERROR_OUTLINE: Icon = Icon {
    name: "error--outline",
    body: r#"<path d="M14.9 7.2H17.1V24.799H14.9z" transform="rotate(-45 16 16)"/><path d="M16,2A13.9138,13.9138,0,0,0,2,16,13.9138,13.9138,0,0,0,16,30,13.9138,13.9138,0,0,0,30,16,13.9138,13.9138,0,0,0,16,2Zm0,26A12,12,0,1,1,28,16,12.0353,12.0353,0,0,1,16,28Z"/>"#,
};

/// `circle-dash`. No check was computed.
pub const CIRCLE_DASH: Icon = Icon {
    name: "circle-dash",
    body: r#"<path d="M7.7,4.7a14.7,14.7,0,0,0-3,3.1L6.3,9A13.26,13.26,0,0,1,8.9,6.3Z"/><path d="M4.6,12.3l-1.9-.6A12.51,12.51,0,0,0,2,16H4A11.48,11.48,0,0,1,4.6,12.3Z"/><path d="M2.7,20.4a14.4,14.4,0,0,0,2,3.9l1.6-1.2a12.89,12.89,0,0,1-1.7-3.3Z"/><path d="M7.8,27.3a14.4,14.4,0,0,0,3.9,2l.6-1.9A12.89,12.89,0,0,1,9,25.7Z"/><path d="M11.7,2.7l.6,1.9A11.48,11.48,0,0,1,16,4V2A12.51,12.51,0,0,0,11.7,2.7Z"/><path d="M24.2,27.3a15.18,15.18,0,0,0,3.1-3.1L25.7,23A11.53,11.53,0,0,1,23,25.7Z"/><path d="M27.4,19.7l1.9.6A15.47,15.47,0,0,0,30,16H28A11.48,11.48,0,0,1,27.4,19.7Z"/><path d="M29.2,11.6a14.4,14.4,0,0,0-2-3.9L25.6,8.9a12.89,12.89,0,0,1,1.7,3.3Z"/><path d="M24.1,4.6a14.4,14.4,0,0,0-3.9-2l-.6,1.9a12.89,12.89,0,0,1,3.3,1.7Z"/><path d="M20.3,29.3l-.6-1.9A11.48,11.48,0,0,1,16,28v2A21.42,21.42,0,0,0,20.3,29.3Z"/>"#,
};

/// `arrows--horizontal`. Reversible to the byte.
pub const ARROWS_HORIZONTAL: Icon = Icon {
    name: "arrows--horizontal",
    body: r#"<path d="M11.41 26.59 7.83 23 28 23 28 21 7.83 21 11.41 17.41 10 16 4 22 10 28 11.41 26.59z"/><path d="M28 10 22 4 20.59 5.41 24.17 9 4 9 4 11 24.17 11 20.59 14.59 22 16 28 10z"/>"#,
};

/// `undo`. Values recoverable.
pub const UNDO: Icon = Icon {
    name: "undo",
    body: r#"<path d="M20,10H7.8149l3.5874-3.5859L10,5,4,11,10,17l1.4023-1.4146L7.8179,12H20a6,6,0,0,1,0,12H12v2h8a8,8,0,0,0,0-16Z"/>"#,
};

/// `arrow--right`. One-way.
pub const ARROW_RIGHT: Icon = Icon {
    name: "arrow--right",
    body: r#"<path d="M18 6 16.57 7.393 24.15 15 4 15 4 17 24.15 17 16.57 24.573 18 26 28 16 18 6z"/>"#,
};

/// `data--base`. Structured data.
pub const DATA_BASE: Icon = Icon {
    name: "data--base",
    body: r#"<path d="M24,3H8A2,2,0,0,0,6,5V27a2,2,0,0,0,2,2H24a2,2,0,0,0,2-2V5A2,2,0,0,0,24,3Zm0,2v6H8V5ZM8,19V13H24v6Zm0,8V21H24v6Z"/><circle cx="11" cy="8" r="1"/><circle cx="11" cy="16" r="1"/><circle cx="11" cy="24" r="1"/>"#,
};

/// `document`. A document or report.
pub const DOCUMENT: Icon = Icon {
    name: "document",
    body: r#"<path d="M25.7,9.3l-7-7C18.5,2.1,18.3,2,18,2H8C6.9,2,6,2.9,6,4v24c0,1.1,0.9,2,2,2h16c1.1,0,2-0.9,2-2V10C26,9.7,25.9,9.5,25.7,9.3&#9;z M18,4.4l5.6,5.6H18V4.4z M24,28H8V4h8v6c0,1.1,0.9,2,2,2h6V28z"/><path d="M10 22H22V24H10z"/><path d="M10 16H22V18H10z"/>"#,
};

/// `template`. A template.
pub const TEMPLATE: Icon = Icon {
    name: "template",
    body: r#"<path d="M26,6v4H6V6H26m0-2H6A2,2,0,0,0,4,6v4a2,2,0,0,0,2,2H26a2,2,0,0,0,2-2V6a2,2,0,0,0-2-2Z"/><path d="M10,16V26H6V16h4m0-2H6a2,2,0,0,0-2,2V26a2,2,0,0,0,2,2h4a2,2,0,0,0,2-2V16a2,2,0,0,0-2-2Z"/><path d="M26,16V26H16V16H26m0-2H16a2,2,0,0,0-2,2V26a2,2,0,0,0,2,2H26a2,2,0,0,0,2-2V16a2,2,0,0,0-2-2Z"/>"#,
};

/// `list--checked`. Evidence or a check record.
pub const LIST_CHECKED: Icon = Icon {
    name: "list--checked",
    body: r#"<path d="M16 22H30V24H16z"/><path d="M14 19.4 12.6 18 6 24.6 3.4 22 2 23.4 6 27.4z"/><path d="M16 8H30V10H16z"/><path d="M14 5.4 12.6 4 6 10.6 3.4 8 2 9.4 6 13.4z"/>"#,
};

/// Every icon in this module, in declaration order.
pub const ALL: [Icon; 11] = [
    CHECKMARK,
    CLOSE,
    ERROR_OUTLINE,
    CIRCLE_DASH,
    ARROWS_HORIZONTAL,
    UNDO,
    ARROW_RIGHT,
    DATA_BASE,
    DOCUMENT,
    TEMPLATE,
    LIST_CHECKED,
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_body_matches_its_recorded_upstream_digest() {
        let record: serde_json::Value = serde_json::from_str(PROVENANCE).unwrap();
        assert_eq!(
            record["upstream"]["commit"],
            "571cd549545dd156e11f06fd046eb14efa6a61c3"
        );
        assert_eq!(record["upstream"]["license"], "Apache-2.0");
        let listed = record["icons"].as_array().unwrap();
        assert_eq!(listed.len(), ALL.len());
        for (icon, entry) in ALL.iter().zip(listed) {
            assert_eq!(entry["name"], icon.name);
            assert_eq!(
                entry["upstream_path"],
                format!("packages/icons/src/svg/32/{}.svg", icon.name)
            );
            assert_eq!(entry["view_box"], VIEW_BOX);
            assert_eq!(
                entry["body_sha256"],
                regen_core::sha256(icon.body.as_bytes()),
                "{}",
                icon.name
            );
            // Bodies are inert geometry: nothing that names, styles or scripts the host page.
            assert!(
                ["<script", "<style", " class=", " id=", " href=", " on"]
                    .iter()
                    .all(|risk| !icon.body.contains(risk)),
                "{}",
                icon.name
            );
        }
    }
    #[test]
    fn writers_wrap_the_unchanged_body() {
        let inline = CHECKMARK.svg("mark", " data-state=\"held\"", 16);
        assert!(inline.starts_with("<svg class=\"mark\" data-state=\"held\" viewBox=\"0 0 32 32\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\" focusable=\"false\">") && inline.ends_with(&format!("{}</svg>", CHECKMARK.body)));
        assert_eq!(
            UNDO.placed("turn", 4.0, 8.25, 16.0),
            format!(
                "<svg class=\"turn\" x=\"4.0\" y=\"8.2\" width=\"16\" height=\"16\" viewBox=\"0 0 32 32\" aria-hidden=\"true\">{}</svg>",
                UNDO.body
            )
        );
    }
}
