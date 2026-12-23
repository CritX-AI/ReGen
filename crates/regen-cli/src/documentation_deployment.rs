// SPDX-License-Identifier: Apache-2.0
//! A closed example: acceptance literals drive a launch design. Read the actual
//! candidates before rendering the comparison, not another copy of the design.
use super::*;
use regen_render::template;

pub(super) const INPUTS: [&str; 6] = [
    requirements::INPUT,
    launch::INPUTS[0],
    launch::INPUTS[1],
    launch::INPUTS[2],
    "examples/documentation/showcase/deployment-report.html",
    "examples/documentation/showcase/render-policy.json",
];

fn report(
    context: &[u8],
    template: &[u8],
    policy: &[u8],
    limits: &Limits,
) -> Result<(Vec<u8>, template_measure::Coverage)> {
    let rendered = template::render(
        &[template::Resource {
            name: "deployment-report.html",
            artifact: "report-template",
            bytes: template,
        }],
        "deployment-report.html",
        template::ContextInput {
            bytes: context,
            artifact: "field-trace",
        },
        &serde_json::from_slice(policy)
            .map_err(|e| Error::invalid("docs_showcase", e.to_string()))?,
        Some(template::Resource {
            name: "render-policy.json",
            artifact: "render-policy",
            bytes: policy,
        }),
        limits,
        &NeverCancel,
    )?;
    let coverage = template_measure::coverage(
        context,
        "field-trace",
        &rendered,
        true,
        limits,
        &NeverCancel,
    )?;
    // A successful template render can still have dropped an entire target column.
    for value in &coverage.values {
        if (value.pointer.starts_with("/rows/") || value.pointer.starts_with("/files/"))
            && (value.outputs.is_empty() || value.outputs.iter().any(|out| !out.read_back))
        {
            return Err(Error::invalid(
                "docs_showcase",
                format!("deployment report lost or changed {}", value.pointer),
            ));
        }
    }
    Ok((rendered.bytes, coverage))
}

pub(super) fn measure(limits: &Limits, mut read: &mut Reader<'_>) -> Result<Case> {
    let [source, _, _, _, template, policy] = INPUTS;
    let source = read(source)?;
    let spec = requirements::import(&source, limits)?;
    let design = spec.design();
    let design_bytes = encode(&design)?;
    let launch = launch::project(&design_bytes, limits, &mut read)?;
    let rows = spec.trace(&design, &launch)?;
    let template = read(template)?;
    let policy = read(policy)?;
    let mut artifacts = vec![
        artifact(
            "requirements",
            "Requirements",
            "input",
            "text/markdown",
            &source,
        )?,
        artifact(
            "design",
            "Launch design",
            "output",
            "application/json",
            &design_bytes,
        )?,
    ];
    append_launch(&launch, &mut artifacts)?;
    let files = artifacts.iter().map(|file| {
        let text = file["content"].as_str().ok_or_else(|| Error::missing("launch artifact text"))?;
        Ok(json!({"name":format!("{}.txt",file["id"].as_str().ok_or_else(|| Error::missing("launch artifact id"))?),
            "bytes":text.len(),"sha256":file["sha256"]}))
    }).collect::<Result<Vec<Value>>>()?;
    let text = |id| {
        std::str::from_utf8(content(&artifacts, id)?)
            .map_err(|_| Error::invalid("docs_showcase", "non-text launch product"))
    };
    let context = encode(&json!({
        "service":design["service"]["name"], "port":design["service"]["port"].to_string(),
        "revision":design["revision"].to_string(), "region":design["regions"][0], "image":design["image"],
        "files":files, "rows":rows,
        "pod_text":text("launch-pod")?, "options_text":text("nixos-options")?,
        "nix_text":text("nixos-module")?, "quadlet_text":text("podman-quadlet")?,
    }))?;
    let (html, coverage) = report(&context, &template, &policy, limits)?;
    artifacts.extend([
        artifact(
            "field-trace",
            "Field trace",
            "output",
            "application/json",
            &context,
        )?,
        artifact("report", "Design report", "output", "text/html", &html)?,
        artifact(
            "render-coverage",
            "Report byte ranges",
            "trace",
            "application/json",
            &encode(&coverage.record)?,
        )?,
        artifact(
            "nixos-receipt",
            "NixOS receipt",
            "trace",
            "application/json",
            &regen_formats::workload::canonical(&launch.nixos.receipt)?,
        )?,
        artifact(
            "quadlet-receipt",
            "Quadlet receipt",
            "trace",
            "application/json",
            &regen_formats::workload::canonical(&launch.quadlet.receipt)?,
        )?,
    ]);
    let count = rows.len();
    let mapping = rows.iter().map(|row| json!({
        "source":{"label":row["id"]},"label":"Acceptance literal","target":{"label":row["field"]},
        "state":"mapped","detail":row["acceptance"]
    })).collect::<Vec<_>>();
    let mut views = vec![
        json!({"id":"design","level":"transformation","title":"Design",
        "source":"Requirements","target":"Launch design","unit":"requirements","rules":mapping,
        "summary":"Each ID selects one typed acceptance literal. The requirement prose explains its purpose; it is not parsed as a command."}),
    ];
    let [prepare, nixos, quadlet] = views::launch_reviews(&launch, &mut views, "design")?;
    let mapped = |source: &str, action: &str, target: &str| json!({"source":{"label":source},"label":action,"state":"mapped","target":{"label":target}});
    views.push(json!({"id":"trace","level":"transformation","title":"Trace",
        "source":"Generated declarations","target":"Field trace","unit":"profiles",
        "summary":"Read all three declarations back and compare the selected fields with the original acceptance literals. A changed target stops the report.",
        "rules":[mapped("Pod JSON", "Read container", "Pod fields"),mapped("NixOS options", "Read OCI settings", "NixOS fields"),mapped("Podman Quadlet", "Read directives", "Quadlet fields")] }));
    views.push(json!({"id":"render","level":"transformation","title":"Render",
        "source":"Field trace","target":"Design report","unit":"sections",
        "summary":"Render one offline HTML file. Compare the trace cells and inventory values with the text at their observed output byte ranges.",
        "rules":[mapped("Launch design", "Summarize", "Design values"),mapped("Requirements and readbacks", "Align by ID", "Requirement trace"),mapped("File names, sizes and digests", "Identify bytes", "Artifact inventory"),mapped("Generated declarations", "Escape as text", "Generated target files")] }));
    Case::capture(json!({
        "format":"regen.static-showcase/1", "title":"From deployment requirements to a design review",
        "summary":"Which port will the ledger routing check receive? Follow REQ-DEP-2 into the Pod, the NixOS command and the Podman Quadlet. Render turns the field trace into a report you can review offline.",
        "artifacts":artifacts,"views":views,"relations":[
            {"from":"requirements","to":"design","label":"Design","check":{
                "view":"design","title":"Every requirement has a design field","outcome":"held",
                "summary":"The imported table supplies the service name, port, revision, region and expected image pin.",
                "measure":{"covered":count,"total":count,"unit":"requirements"}}},
            prepare, nixos, quadlet,
            {"from":"nixos-options","to":"field-trace","label":"Trace","check":{
                "view":"trace","title":"The selected target fields match","outcome":"held",
                "summary":"The Pod, NixOS options and Quadlet agree with the accepted literals, including argument positions and the full image digest.",
                "measure":{"covered":count,"total":count,"unit":"requirements"},
                "facts":[fact("Profiles read", "Pod, NixOS OCI and Podman Quadlet"),fact("Activation", "None")] }},
            {"from":"podman-quadlet","to":"field-trace","label":"Trace"},
            {"from":"field-trace","to":"report","label":"Render","check":{
                "view":"render","title":"The trace and file inventory read back","outcome":"held",
                "summary":"Each recorded trace cell and file identifier appears as text in the HTML report.","evidence":"render-coverage",
                "facts":[fact("Report bytes",html.len().to_string()),fact("Report SHA-256",sha256(&html)),fact("Context values read back",format!("{} of {}",coverage.exact(),coverage.values.len()))]}}
        ],"notes":[
            "The acceptance column gives exact literals, not commands. The launch settings independently pin the image. A different pin, a missing requirement or a mismatched field stops the record job.",
            "The Pod runs a routing check with --no-activate. Its port is a command argument, not a published endpoint. The candidates are passive files. No workload was started, no Nix module was evaluated and no systemd unit was generated.",
            "The requirement count covers these five statements only. The files and their digests identify the comparison inputs, not an installed system or a release decision."
        ]
    }))
}
