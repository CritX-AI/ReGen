// SPDX-License-Identifier: Apache-2.0
//! `SysML` 2.0 Systems Modeling API elements (metamodel 20250201), as one array in document order.
mod graph;
mod read;
mod schema;
mod write;
use crate::{
    Profile,
    requirements::{
        json as view_json, kinds,
        view::{Context, Format, Residue, View},
    },
    rules::Adapter,
    source::Inventory,
};
use regen_core::{
    Cancellation, Result,
    contracts::{EquivalencePolicy, Limits, UnitRef, Universe},
};

/// The Systems Modeling API requirements projection. Unsupported metaclasses are carried, not validated.
#[derive(Debug)]
pub struct SysmlJson;
fn project(
    bytes: &[u8],
    capture: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let doc = crate::json::Document::parse_with_cancel(bytes, limits, cancel)?;
    read::view(capture, &doc, limits, cancel)
}
impl Format for SysmlJson {
    const NAME: &'static str = "sysml-json";
    const PROFILE: Profile = Profile::SysmlJson;
    const RESIDUE: &'static str = "sysml";
    const KINDS: &'static [(&'static str, &'static str)] = kinds::SYSML_JSON;
    const VALUE_RELATION: &'static str = "sysml-json-values";
    const IMPLEMENTED: bool = true;
    const VALIDITY: &'static str = "SysML 2.0 API element array: local identities, ownership and projected member types are checked. Other elements are carried without metaclass validation. A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model.";
    fn tables() -> &'static [&'static Adapter] {
        static SAME: Adapter = Adapter {
            source: Profile::SysmlJson,
            target: Profile::SysmlJson,
            held_by: &[crate::rules::HeldBy {
                test: "graph_and_view_round_trip",
                file: "crates/regen-formats/tests/sysml_json.rs",
                corpus: "examples/transformations/inputs/requirements/sysml-json",
            }],
            ..crate::sysml::SYSML_FORMAT
        };
        static TABLES: [&Adapter; 1] = [&SAME];
        &TABLES
    }
    fn json_shape() -> &'static str {
        "json_sysml_json_shape"
    }
    fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        bytes: &[u8],
        _: &Context<'_>,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        let doc = crate::json::Document::parse_with_cancel(
            bytes,
            inventory.budget.limits,
            inventory.budget.cancel,
        )?;
        crate::source::lexical(doc.source(), 0, inventory)?;
        let graph =
            graph::Graph::read(doc.root(), inventory.budget.limits, inventory.budget.cancel)?;
        for n in graph.nodes {
            let class = n.field("@type")?.string()?;
            let role = if schema::fields(class).is_some() {
                "element"
            } else {
                "carried-element"
            };
            inventory.emit(
                Universe::Syntax,
                Some(n.span.clone()),
                &["sysml-json", role],
            )?;
        }
        Ok(())
    }
    fn to_view(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<View> {
        if let Some(view) =
            crate::requirements::validated(Profile::SysmlJson, bytes, context, limits)
        {
            return Ok(view);
        }
        project(bytes, true, limits, cancel)
    }
    fn from_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let view = view_json::read(
            bytes,
            Self::RESIDUE,
            Self::json_shape(),
            false,
            limits,
            cancel,
        )?;
        let graph = Self::from_view(&view, context, limits, cancel)?;
        if Self::to_json(&graph, context, limits, cancel)?
            != crate::json_support::serialize(bytes, limits, cancel)?
        {
            return Err(write::shape(
                "supply the complete view with its ordered API element records; use textual sysml to generate a new API model",
            ));
        }
        Ok(graph)
    }
    fn from_view(
        view: &View,
        _: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        if let Some(span) =
            view.items
                .iter()
                .flat_map(|i| &i.attributes)
                .find_map(|a| match &a.value {
                    crate::requirements::view::Value::Null(span) => {
                        Some(span.as_ref().map_or(0, |r| r.start))
                    }
                    _ => None,
                })
        {
            return Err(crate::source::unsupported(
                "json_sysml_json_null",
                "a literal attribute cannot be null; omit the attribute if no value is stated",
                span,
            ));
        }
        let captured = view.residue.iter().find(|m| m.name.value == "elements");
        let bytes = if let Some(m) = captured {
            let Residue::List(elements) = &m.value else {
                return Err(write::shape(
                    "sysml.elements must be an array of element spellings",
                ));
            };
            let mut bytes = vec![b'['];
            for (i, element) in elements.iter().enumerate() {
                let Residue::String(s) = element else {
                    return Err(write::shape(
                        "each captured element must be a JSON object spelling",
                    ));
                };
                if (bytes.len() as u64).saturating_add(s.value.len() as u64 + 2)
                    > limits.output_bytes
                {
                    return Err(crate::source::exceeded(
                        "output_bytes",
                        "SysML JSON output",
                        (bytes.len() as u64).saturating_add(s.value.len() as u64 + 2),
                        limits.output_bytes,
                        regen_core::Quantity::Bytes,
                    ));
                }
                if i != 0 {
                    bytes.push(b',');
                }
                bytes.extend_from_slice(s.value.as_bytes());
            }
            bytes.push(b']');
            bytes
        } else {
            write::generate(view, limits, cancel)?
        };
        let returned = project(&bytes, captured.is_some(), limits, cancel)?;
        if !view_json::same(|| view, || &returned, "sysml", limits, cancel)? {
            return Err(write::shape(
                "the element graph and projected requirements must agree; remove unsupported values or correct the graph",
            ));
        }
        Ok(bytes)
    }
    fn serialize(
        bytes: &[u8],
        _: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let doc = crate::json::Document::parse_with_cancel(bytes, limits, cancel)?;
        read::view(false, &doc, limits, cancel)?;
        let mut out = Vec::new();
        crate::json::Value::Source(doc.root()).write_json(
            &mut out,
            limits
                .output_bytes
                .min(limits.memory_bytes.saturating_sub(doc.storage_bytes())),
        )?;
        Ok(out)
    }
    fn compare(
        left: &[u8],
        right: &[u8],
        _: &Context<'_>,
        _: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        Ok(Self::serialize(left, &Context::default(), limits, cancel)?
            == Self::serialize(right, &Context::default(), limits, cancel)?)
    }
}

pub(crate) fn notation(
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: &mut crate::requirements::loss::Losses,
) -> Result<Vec<u8>> {
    use crate::requirements::{
        self,
        loss::{Loss, RESIDUE},
    };
    let view = if source == Profile::SysmlJson {
        project(bytes, false, limits, cancel)?
    } else {
        requirements::to_view(source, bytes, context, limits, cancel)?
    };
    if source == Profile::SysmlJson {
        let canonical = match write::generate(&view, limits, cancel) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.disposition == regen_core::contracts::Disposition::Unsupported => {
                None
            }
            Err(error) => return Err(error),
        };
        let policy = if canonical.as_deref()
            == Some(crate::json_support::serialize(bytes, limits, cancel)?.as_slice())
        {
            requirements::loss::NORMALIZATION
        } else {
            Loss::of(context, limits)?.require(
                RESIDUE,
                "API elements and member values outside textual requirements",
                0,
            )?;
            RESIDUE
        };
        losses.drop_by("/sysml", policy, ("sysml/meta", "API element records"));
    }
    requirements::from_view(target, &view, context, limits, cancel)
}
