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

/// `settings--adjust`. A manual step.
pub const SETTINGS_ADJUST: Icon = Icon {
    name: "settings--adjust",
    body: r#"<path d="M30,8h-4.1c-0.5-2.3-2.5-4-4.9-4s-4.4,1.7-4.9,4H2v2h14.1c0.5,2.3,2.5,4,4.9,4s4.4-1.7,4.9-4H30V8z M21,12c-1.7,0-3-1.3-3-3&#9;s1.3-3,3-3s3,1.3,3,3S22.7,12,21,12z"/><path d="M2,24h4.1c0.5,2.3,2.5,4,4.9,4s4.4-1.7,4.9-4H30v-2H15.9c-0.5-2.3-2.5-4-4.9-4s-4.4,1.7-4.9,4H2V24z M11,20c1.7,0,3,1.3,3,3&#9;s-1.3,3-3,3s-3-1.3-3-3S9.3,20,11,20z"/>"#,
};

/// `data--base`. Structured data.
pub const DATA_BASE: Icon = Icon {
    name: "data--base",
    body: r#"<path d="M24,3H8A2,2,0,0,0,6,5V27a2,2,0,0,0,2,2H24a2,2,0,0,0,2-2V5A2,2,0,0,0,24,3Zm0,2v6H8V5ZM8,19V13H24v6Zm0,8V21H24v6Z"/><circle cx="11" cy="8" r="1"/><circle cx="11" cy="16" r="1"/><circle cx="11" cy="24" r="1"/>"#,
};

/// `cube`. A deployment manifest.
pub const CUBE: Icon = Icon {
    name: "cube",
    body: r#"<path d="M28.5039,8.1362l-12-7a1,1,0,0,0-1.0078,0l-12,7A1,1,0,0,0,3,9V23a1,1,0,0,0,.4961.8638l12,7a1,1,0,0,0,1.0078,0l12-7A1,1,0,0,0,29,23V9A1,1,0,0,0,28.5039,8.1362ZM16,3.1577,26.0156,9,16,14.8423,5.9844,9ZM5,10.7412l10,5.833V28.2588L5,22.4258ZM17,28.2588V16.5742l10-5.833V22.4258Z"/>"#,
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

/// `arrow--left`. Back to the parent view.
pub const ARROW_LEFT: Icon = Icon {
    name: "arrow--left",
    body: r#"<path d="M14 26 15.41 24.59 7.83 17 28 17 28 15 7.83 15 15.41 7.41 14 6 4 16 14 26z"/>"#,
};

/// `table-of-contents`. The views of a book.
pub const TABLE_OF_CONTENTS: Icon = Icon {
    name: "table-of-contents",
    body: r#"<path d="M4 6H22V8H4z"/><path d="M4 12H22V14H4z"/><path d="M4 18H22V20H4z"/><path d="M4 24H22V26H4z"/><path d="M26 6H28V8H26z"/><path d="M26 12H28V14H26z"/><path d="M26 18H28V20H26z"/><path d="M26 24H28V26H26z"/>"#,
};

/// `flow--data`. A drawing of a case.
pub const FLOW_DATA: Icon = Icon {
    name: "flow--data",
    body: r#"<path d="M20,23H11.86a4.17,4.17,0,0,0-.43-1L22,11.43A3.86,3.86,0,0,0,24,12a4,4,0,1,0-3.86-5H11.86a4,4,0,1,0,0,2h8.28a4.17,4.17,0,0,0,.43,1L10,20.57A3.86,3.86,0,0,0,8,20a4,4,0,1,0,3.86,5H20v3h8V20H20ZM8,10a2,2,0,1,1,2-2A2,2,0,0,1,8,10ZM24,6a2,2,0,1,1-2,2A2,2,0,0,1,24,6ZM8,26a2,2,0,1,1,2-2A2,2,0,0,1,8,26Zm14-4h4v4H22Z"/>"#,
};

/// `information`. A key to what the drawing shows.
pub const INFORMATION: Icon = Icon {
    name: "information",
    body: r#"<path d="M17 22 17 14 13 14 13 16 15 16 15 22 12 22 12 24 20 24 20 22 17 22z"/><path d="M16,8a1.5,1.5,0,1,0,1.5,1.5A1.5,1.5,0,0,0,16,8Z"/><path d="M16,30A14,14,0,1,1,30,16,14,14,0,0,1,16,30ZM16,4A12,12,0,1,0,28,16,12,12,0,0,0,16,4Z"/>"#,
};

/// `reset`. Back to the opening view.
pub const RESET: Icon = Icon {
    name: "reset",
    body: r#"<path d="M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z"/>"#,
};

/// `maximize`. Enter full screen.
pub const MAXIMIZE: Icon = Icon {
    name: "maximize",
    body: r#"<path d="M20 2 20 4 26.586 4 18 12.582 19.414 14 28 5.414 28 12 30 12 30 2 20 2z"/><path d="M14 19.416 12.592 18 4 26.586 4 20 2 20 2 30 12 30 12 28 5.414 28 14 19.416z"/>"#,
};

/// `minimize`. Exit full screen.
pub const MINIMIZE: Icon = Icon {
    name: "minimize",
    body: r#"<path d="M4 18 4 20 10.586 20 2 28.582 3.414 30 12 21.414 12 28 14 28 14 18 4 18z"/><path d="M30 3.416 28.592 2 20 10.586 20 4 18 4 18 14 28 14 28 12 21.414 12 30 3.416z"/>"#,
};

/// `zoom--in`. Zoom in.
pub const ZOOM_IN: Icon = Icon {
    name: "zoom--in",
    body: r#"<path d="M18 12 14 12 14 8 12 8 12 12 8 12 8 14 12 14 12 18 14 18 14 14 18 14 18 12z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>"#,
};

/// `zoom--out`. Zoom out.
pub const ZOOM_OUT: Icon = Icon {
    name: "zoom--out",
    body: r#"<path d="M8 12H18V14H8z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>"#,
};

/// `fit-to-screen`. Fit the whole drawing.
pub const FIT_TO_SCREEN: Icon = Icon {
    name: "fit-to-screen",
    body: r#"<path d="M22 16 24 16 24 8 16 8 16 10 22 10 22 16z"/><path d="M8 24 16 24 16 22 10 22 10 16 8 16 8 24z"/><path d="M26,28H6a2.0023,2.0023,0,0,1-2-2V6A2.0023,2.0023,0,0,1,6,4H26a2.0023,2.0023,0,0,1,2,2V26A2.0023,2.0023,0,0,1,26,28ZM6,6V26H26.0012L26,6Z"/>"#,
};

/// Every icon in this module, in declaration order.
pub const ALL: [Icon; 23] = [
    CHECKMARK,
    CLOSE,
    ERROR_OUTLINE,
    CIRCLE_DASH,
    ARROWS_HORIZONTAL,
    UNDO,
    ARROW_RIGHT,
    SETTINGS_ADJUST,
    DATA_BASE,
    CUBE,
    DOCUMENT,
    TEMPLATE,
    LIST_CHECKED,
    ARROW_LEFT,
    TABLE_OF_CONTENTS,
    FLOW_DATA,
    INFORMATION,
    RESET,
    MAXIMIZE,
    MINIMIZE,
    ZOOM_IN,
    ZOOM_OUT,
    FIT_TO_SCREEN,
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
    /// The diagram reader draws its controls in script; each glyph there is the
    /// same unchanged body as here, so one provenance record covers both.
    #[cfg(feature = "diagram")]
    #[test]
    fn the_diagram_reader_uses_these_bodies() {
        let table = crate::diagram::COMPONENT_JS
            .split_once("const GLYPHS = Object.freeze({\n")
            .and_then(|(_, rest)| rest.split_once("\n  });"))
            .map_or("", |(table, _)| table);
        let entries: Vec<(&str, &str)> = table
            .lines()
            .filter_map(|line| {
                let (name, body) = line.trim().split_once("': '")?;
                Some((name.trim_start_matches('\''), body.strip_suffix("',")?))
            })
            .collect();
        assert_eq!(entries.len(), 14);
        for (name, body) in entries {
            assert!(
                ALL.iter()
                    .any(|icon| icon.name == name && icon.body == body),
                "{name}"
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
