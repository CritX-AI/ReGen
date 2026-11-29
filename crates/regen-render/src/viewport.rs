// SPDX-License-Identifier: Apache-2.0
//! Reader-only framing. Never part of authored diagram or scene state.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const COMPONENT_CSS: &str = include_str!("viewport/component.css");
pub const COMPONENT_JS: &str = include_str!("viewport/component.js");
pub const CONTEXT_SCHEMA: &[u8] = include_bytes!("../contracts/viewport-context.schema.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Labels {
    Compact,
    #[default]
    Full,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Framing {
    Overview,
    #[default]
    Focus,
}
/// Closed partial options; omitted values inherit the preceding context.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presentation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Labels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimap: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Framing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
}
impl Presentation {
    pub fn native() -> Self {
        Self {
            labels: Some(Labels::Full),
            relations: Some(true),
            minimap: Some(true),
            inspector: Some(true),
            framing: Some(Framing::Focus),
            expanded: Some(false),
        }
    }
    fn overlay(&mut self, other: &Self) {
        if other.labels.is_some() {
            self.labels = other.labels;
        }
        if other.relations.is_some() {
            self.relations = other.relations;
        }
        if other.minimap.is_some() {
            self.minimap = other.minimap;
        }
        if other.inspector.is_some() {
            self.inspector = other.inspector;
        }
        if other.framing.is_some() {
            self.framing = other.framing;
        }
        if other.expanded.is_some() {
            self.expanded = other.expanded;
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    #[serde(default)]
    pub defaults: Presentation,
    #[serde(default)]
    pub views: BTreeMap<String, Presentation>,
}
impl Context {
    pub fn resolve(&self, view: &str) -> Presentation {
        let mut result = Presentation::native();
        result.overlay(&self.defaults);
        if let Some(options) = self.views.get(view) {
            result.overlay(options);
        }
        result
    }
    pub(crate) fn validate<'a>(
        &self,
        views: impl Iterator<Item = &'a str> + Clone,
    ) -> crate::Result<()> {
        if self
            .views
            .keys()
            .any(|id| !views.clone().any(|view| view == id))
        {
            return Err(crate::Error::invalid(
                "viewport_context",
                "presentation references an absent view",
            ));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contexts_compose_without_changing_authored_state() {
        let context: Context = serde_json::from_str(r#"{"defaults":{"labels":"compact","minimap":false},"views":{"detail":{"minimap":true,"expanded":true}}}"#).unwrap();
        let options = context.resolve("detail");
        assert_eq!(options.labels, Some(Labels::Compact));
        assert_eq!(options.minimap, Some(true));
        assert_eq!(options.expanded, Some(true));
        assert_eq!(options.inspector, Some(true));
        assert!(context.validate(["detail"].into_iter()).is_ok());
        assert!(context.validate(["other"].into_iter()).is_err());
        assert!(serde_json::from_str::<Context>(r#"{"defaults":{"labels":"arbitrary"}}"#).is_err());
        assert!(serde_json::from_str::<Context>(r#"{"defaults":{"selector":"body"}}"#).is_err());
    }
    #[test]
    fn a_host_sized_canvas_keeps_its_height_and_fits_the_frame_into_it() {
        // Opt-in through the host's own CSS: the documentation keeps its width-led camera.
        assert!(COMPONENT_JS.contains("const fill = getComputedStyle(workspace).getPropertyValue('--rgv-fill').trim() === '1';"));
        assert!(COMPONENT_JS.contains(
            "const fits = item => Math.min(maximum, whole(item), (limit - 2*pad)/item[3]);"
        ));
        assert!(COMPONENT_JS.contains("const tall = fill ? limit : anchored ?"));
        assert!(
            !COMPONENT_CSS.contains("--rgv-fill"),
            "no page opts in by default"
        );
    }
}
