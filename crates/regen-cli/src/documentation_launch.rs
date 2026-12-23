// SPDX-License-Identifier: Apache-2.0
//! Render the public release-routing check from rebuilt JSON, then project its review bytes.

use regen_core::{
    ArtifactStorage, BindingStorage, Error, NeverCancel, Result, contracts::Limits, sha256,
};
use regen_formats::workload::{self, Projection};
use regen_render::site::{self, Resource, ResourceKind};
use serde_json::{Value, json};

pub(super) const INPUTS: [&str; 3] = [
    "examples/documentation/showcase/launch-site.json",
    "examples/documentation/showcase/launch-pod.json.tera",
    "examples/documentation/showcase/launch-settings.json",
];

#[derive(Debug)]
pub(super) struct Launch {
    pub(super) pod: Vec<u8>,
    pub(super) nixos: Projection,
    pub(super) quadlet: Projection,
}

pub(super) fn project(
    reconstructed: &[u8],
    limits: &Limits,
    read: &mut impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<Launch> {
    let [config_path, template_path, settings_path] = INPUTS;
    let config = read(config_path)?;
    let template = read(template_path)?;
    let settings = read(settings_path)?;

    let profiles = sha256(regen_core::PROFILES_BYTES);
    let config_binding = ArtifactStorage::capture(
        "launch-site-config",
        "configuration",
        "application/json",
        BindingStorage::new(site::CONFIG_ID, "1.0.0", sha256(site::CONFIG_SCHEMA))?,
        &config,
    )?;
    let template_binding = ArtifactStorage::capture(
        "launch-pod-template",
        "documentation-source",
        "text/x-tera",
        BindingStorage::new("tera-pinned-renderer", "1.0.0", &profiles)?,
        &template,
    )?;
    let json = BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", &profiles)?;
    let settings_binding = ArtifactStorage::capture(
        "launch-settings",
        "documentation-source",
        "application/json",
        json.clone(),
        &settings,
    )?;
    let deployment_binding = ArtifactStorage::capture(
        "launch-rebuilt-deployment",
        "reconstruction",
        "application/json",
        json,
        reconstructed,
    )?;
    let rendered = site::render_with(
        Resource {
            name: "launch-site.json",
            kind: ResourceKind::Data,
            artifact: &config_binding,
            bytes: &config,
        },
        &[
            Resource {
                name: "launch-pod.json.tera",
                kind: ResourceKind::Template,
                artifact: &template_binding,
                bytes: &template,
            },
            Resource {
                name: "launch-settings.json",
                kind: ResourceKind::Data,
                artifact: &settings_binding,
                bytes: &settings,
            },
            Resource {
                name: "deployment.json",
                kind: ResourceKind::Data,
                artifact: &deployment_binding,
                bytes: reconstructed,
            },
        ],
        &site::Generation::site(limits, false),
        &NeverCancel,
    )?;
    // Do not reserialize: `regen site` delivers these same bytes, and the workload
    // reader requires canonical Pod JSON before it projects the public literals.
    let pod = rendered
        .products
        .into_iter()
        .find(|product| product.destination == "ledger.pod.json")
        .ok_or_else(|| Error::missing("launch site product ledger.pod.json"))?
        .bytes;
    let nixos = workload::project("pod", "nixos", &pod, true, true)?;
    let quadlet = workload::project("pod", "quadlet", &pod, true, true)?;
    // Both targets can agree on the wrong input. Check the template's actual
    // projection against the reconstructed release and the separate image pin.
    let decode = |bytes: &[u8]| {
        serde_json::from_slice::<Value>(bytes)
            .map_err(|error| Error::invalid("docs_showcase", error.to_string()))
    };
    let release = decode(reconstructed)?;
    let options = decode(&settings)?;
    let expected = json!({
        "workload_id": release["service"]["name"],
        "image": options["image"],
        "args": ["check-release-routing", format!("--port={}", release["service"]["port"]),
                 format!("--revision={}", release["revision"]), "--no-activate"],
        "env": {"PUBLIC_REGION": release["regions"][0]},
    });
    if nixos.receipt["projection"] != expected || quadlet.receipt["projection"] != expected {
        return Err(Error::invalid(
            "docs_showcase",
            "the rendered Pod does not match the release routing check and pinned image",
        ));
    }
    Ok(Launch {
        pod,
        nixos,
        quadlet,
    })
}
