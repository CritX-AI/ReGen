// SPDX-License-Identifier: Apache-2.0
//! Ordered, native transformations. Only the final site installer writes files.
use super::*;
use regen_formats::json::Node;
use regen_render::diagram::{gsn, publication};

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("project_steps", message)
}

fn path(name: &str) -> Result<&str> {
    if !regen_core::portable_path(name) || site_cli::enabled::delivery::private_path(name) {
        return Err(invalid(format!(
            "use a portable project path outside .regen: {name}"
        )));
    }
    Ok(name)
}

fn transform(
    step: &Node<'_>,
    mut read: impl FnMut(&str) -> Result<Vec<u8>>,
    limits: &Limits,
) -> Result<Vec<u8>> {
    match step.field("kind")?.string()? {
        "gsn" => {
            step.closed(&["kind", "input", "sources", "output"])?;
            let sources = step.field("sources")?.object()?;
            if sources.len() > 32 {
                return Err(Error::limit("at most 32 assurance cases per project step"));
            }
            let input = read(step.field("input")?.string()?)?;
            let mut cases = BTreeMap::new();
            for member in sources {
                cases.insert(member.key.to_string(), read(member.value.string()?)?);
            }
            gsn::transform(&input, &cases, limits, &NeverCancel)?
                .rendered
                .products
                .into_iter()
                .find(|p| p.destination == "diagram-data.json")
                .map(|p| p.bytes)
                .ok_or_else(|| Error::missing("GSN diagram data"))
        }
        "diagram" => {
            let view = step.get("view").map(Node::string).transpose()?;
            if view.is_some() {
                step.closed(&["kind", "input", "view", "output"])?;
            } else {
                step.closed(&["kind", "input", "output"])?;
            }
            let input = read(step.field("input")?.string()?)?;
            let config = serde_json::from_value(json!({"format":"regen.diagram-config/1",
                "theme":"critx-ai-2026","appearance":"system","view":view}))
            .map_err(|e| invalid(e.to_string()))?;
            let mut figures = publication::render_images(
                &input,
                &config,
                publication::ImageFormat::Svg,
                limits,
                &NeverCancel,
            )?;
            if figures.len() != 1 {
                return Err(invalid("select one diagram view for the SVG output"));
            }
            figures
                .pop()
                .map(|figure| figure.source)
                .ok_or_else(|| Error::missing("diagram view"))
        }
        _ => Err(invalid("step kind must be gsn or diagram")),
    }
}

pub(super) fn stage(
    root: &HostRoot,
    directory: &Path,
    output: &str,
    steps: &[Node<'_>],
    limits: &Limits,
) -> Result<Staging> {
    if steps.len() > 32 {
        return Err(Error::limit("at most 32 project steps"));
    }
    let names = steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let name = path(step.field("output")?.string()?)?;
            Ok((format!("step-{i}"), name.to_owned()))
        })
        .collect::<Result<Vec<_>>>()?;
    build::host::validate_destinations(&names)?;
    simple::protect_sources(Some(directory), output, names.iter().map(|(_, name)| name))?;
    for (_, name) in &names {
        if root
            .comparison_path(name)?
            .try_exists()
            .map_err(|e| invalid(e.to_string()))?
        {
            return Err(invalid(format!(
                "a staged output would hide an existing path: {name}"
            )));
        }
    }

    let mut remaining = limits.input_resource_bytes.min(limits.memory_bytes / 8);
    let mut staged = Staging::default();
    for (step, (id, name)) in steps.iter().zip(&names) {
        let read = |source: &str| {
            let source = path(source)?;
            if let Some(bytes) = staged.files.get(source) {
                return Ok(bytes.clone());
            }
            simple::protect_sources(Some(directory), output, std::iter::once(source))?;
            let bytes = root.capture(source, remaining)?;
            let size = bytes.len() as u64;
            remaining = remaining.saturating_sub(size);
            staged
                .inputs
                .insert(source.to_owned(), (size, sha256(&bytes)));
            Ok(bytes)
        };
        let product = transform(step, read, limits).map_err(|mut error| {
            error.message = format!("{id} ({name}): {}", error.message);
            error
        })?;
        remaining = remaining
            .checked_sub(product.len() as u64)
            .ok_or_else(|| Error::limit("project steps exceed the shared input budget"))?;
        staged.files.insert(name.clone(), product);
    }
    Ok(staged)
}
