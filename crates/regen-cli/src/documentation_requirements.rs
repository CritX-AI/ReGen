// SPDX-License-Identifier: Apache-2.0
//! Trace the closed deployment requirement set to values read from passive review artifacts.
use super::*;
use regen_core::requirement_set::Requirement;
use regen_formats::{requirement_set, workload};

pub(super) const INPUT: &str = "examples/documentation/showcase/requirements.md";
const IDS: [&str; 5] = [
    "REQ-DEP-1",
    "REQ-DEP-2",
    "REQ-DEP-3",
    "REQ-DEP-4",
    "REQ-DEP-5",
];
const REGION: &str = "PUBLIC_REGION";
const LINKS: [[&str; 4]; 5] = [
    [
        "service.name",
        "metadata.name",
        " (key)",
        "Container.Label.io.critx.workload",
    ],
    [
        "service.port",
        "spec.containers[0].args[1]",
        ".cmd[1]",
        "Container.Exec[1]",
    ],
    [
        "revision",
        "spec.containers[0].args[2]",
        ".cmd[2]",
        "Container.Exec[2]",
    ],
    [
        "regions[0]",
        "spec.containers[0].env[0].value (PUBLIC_REGION)",
        ".environment.PUBLIC_REGION",
        "Container.Environment.PUBLIC_REGION",
    ],
    [
        "image",
        "spec.containers[0].image",
        ".image",
        "Container.Image",
    ],
];

#[derive(Debug)]
pub(super) struct Requirements {
    rows: [Requirement; 5],
    port: u16,
    revision: u64,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("docs_showcase_requirements", message)
}

fn decimal(text: &str) -> Option<u64> {
    if (text.len() > 1 && text.starts_with('0')) || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn lower_alnum(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

fn label(text: &str, max: usize) -> bool {
    text.len() <= max
        && text.bytes().next().is_some_and(lower_alnum)
        && text.bytes().next_back().is_some_and(lower_alnum)
        && text.bytes().all(|b| lower_alnum(b) || b == b'-')
}

pub(super) fn import(source: &[u8], limits: &Limits) -> Result<Requirements> {
    let mut rows = requirement_set::import(
        Profile::CommonMark,
        (INPUT, source),
        &requirement_set::Resources::default(),
        limits,
        &NeverCancel,
    )?
    .set
    .requirements;
    let ids = || invalid("expected exactly REQ-DEP-1 through REQ-DEP-5");
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let rows: [Requirement; 5] = rows.try_into().map_err(|_| ids())?;
    for (row, id) in rows.iter().zip(IDS) {
        if row.id != id {
            return Err(ids());
        }
        if row.domain.as_deref() != Some("deployment")
            || !row.targets.as_ref().is_some_and(|targets| {
                targets.len() == 3
                    && ["pod", "nixos", "quadlet"]
                        .iter()
                        .all(|&target| targets.iter().any(|t| t == target))
            })
        {
            return Err(invalid(format!(
                "{id} must declare deployment and targets pod, nixos, quadlet"
            )));
        }
    }
    let [name, port, revision, region, image] = &rows;
    if !name
        .acceptance
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_lowercase)
        || !label(&name.acceptance, 32)
    {
        return Err(invalid("REQ-DEP-1 requires a lowercase workload name"));
    }
    let port = decimal(&port.acceptance)
        .and_then(|n| u16::try_from(n).ok())
        .filter(|&n| n != 0)
        .ok_or_else(|| invalid("REQ-DEP-2 requires a decimal port from 1 through 65535"))?;
    let revision = decimal(&revision.acceptance)
        .ok_or_else(|| invalid("REQ-DEP-3 requires a decimal unsigned 64-bit revision"))?;
    if !label(&region.acceptance, 64) {
        return Err(invalid("REQ-DEP-4 requires one lowercase region label"));
    }
    // The matched launch must also pass the workload reader's full registry grammar.
    if !image
        .acceptance
        .split_once("@sha256:")
        .is_some_and(|(_, digest)| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return Err(invalid(
            "REQ-DEP-5 requires an explicit registry image with a SHA-256 digest pin",
        ));
    }
    Ok(Requirements {
        rows,
        port,
        revision,
    })
}

impl Requirements {
    pub(super) fn design(&self) -> Value {
        let [name, _, _, region, image] = &self.rows;
        json!({
            "service": {"name": name.acceptance, "port": self.port},
            "revision": self.revision,
            "regions": [region.acceptance],
            "image": image.acceptance,
        })
    }

    pub(super) fn trace(&self, design: &Value, launch: &launch::Launch) -> Result<Vec<Value>> {
        let [name, _, _, region, image] = &self.rows;
        let service = &design["service"];
        if design.as_object().is_none_or(|fields| fields.len() != 4)
            || service.as_object().is_none_or(|fields| fields.len() != 2)
            || service["name"].as_str() != Some(name.acceptance.as_str())
            || service["port"].as_u64() != Some(u64::from(self.port))
            || design["revision"].as_u64() != Some(self.revision)
            || !matches!(design["regions"].as_array().map(Vec::as_slice),
                Some([value]) if value.as_str() == Some(region.acceptance.as_str()))
            || design["image"].as_str() != Some(image.acceptance.as_str())
        {
            return Err(invalid(
                "design fields do not match the deployment requirements",
            ));
        }

        // The native readers enforce restartPolicy Never, autoStart false, and a
        // Quadlet Container-only definition; the comparison also checks the command.
        let pod = workload::parse("pod", &launch.pod)?;
        let nixos = workload::parse("nixos", &launch.nixos.candidate)?;
        let quadlet = workload::parse("quadlet", &launch.quadlet.candidate)?;
        let pod_values = self.readback("Pod", &pod)?;
        let nixos_values = self.readback("NixOS options", &nixos)?;
        let quadlet_values = self.readback("Quadlet", &quadlet)?;
        Ok(self
            .rows
            .iter()
            .zip(LINKS)
            .zip(pod_values.into_iter().zip(nixos_values).zip(quadlet_values))
            .map(|((row, [field, pod, nixos_field, quadlet]), ((p, n), q))| {
                json!({
                    "id": row.id,
                    "shall": row.shall,
                    "acceptance": row.acceptance,
                    "field": field,
                    "pod": format!("{pod} = {p}"),
                    "nixos": format!("containers.{}{nixos_field} = {n}", nixos.workload_id),
                    "quadlet": format!("{quadlet} = {q}"),
                })
            })
            .collect())
    }

    fn readback<'a>(&self, target: &str, value: &'a workload::Workload) -> Result<[&'a str; 5]> {
        let guard = || {
            invalid(format!(
                "{target} must use the passive release-routing command"
            ))
        };
        let [program, port, revision, mode] = value.args.as_slice() else {
            return Err(guard());
        };
        if program != "check-release-routing" || mode != "--no-activate" {
            return Err(guard());
        }
        let region = value
            .env
            .get(REGION)
            .filter(|_| value.env.len() == 1)
            .ok_or_else(|| invalid(format!("{target} must set only {REGION}")))?;
        for (row, actual) in self.rows.iter().zip([
            Some(value.workload_id.as_str()),
            port.strip_prefix("--port="),
            revision.strip_prefix("--revision="),
            Some(region.as_str()),
            Some(value.image.as_str()),
        ]) {
            if actual != Some(row.acceptance.as_str()) {
                return Err(invalid(format!(
                    "{target} readback does not match {}",
                    row.id
                )));
            }
        }
        Ok([&value.workload_id, port, revision, region, &value.image])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;
    const IMAGE: &str = concat!(
        "registry.example.invalid/releases/ledger-routing-check@sha256:",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    );

    fn source() -> std::io::Result<String> {
        fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(INPUT),
        )
    }

    fn launch(port: u16, region: &str) -> Result<launch::Launch> {
        let pod = workload::canonical(&json!({
            "apiVersion": "v1", "kind": "Pod", "metadata": {"name": "ledger"},
            "spec": {"containers": [{"name": "main", "image": IMAGE,
                "args": ["check-release-routing", format!("--port={port}"),
                    "--revision=9007199254740993", "--no-activate"],
                "env": [{"name": "PUBLIC_REGION", "value": region}]}], "restartPolicy": "Never"},
        }))?;
        let nixos = workload::project("pod", "nixos", &pod, true, true)?;
        let quadlet = workload::project("pod", "quadlet", &pod, true, true)?;
        Ok(launch::Launch {
            pod,
            nixos,
            quadlet,
        })
    }

    #[test]
    fn changed_requirements_drive_typed_design_and_trace() -> TestResult {
        let spec = source()?
            .replace("`8443`", "`9443`")
            .replace("`eu-west`", "`us-central`");
        let is_row = |line: &&str| line.starts_with("| REQ-DEP-");
        let source = spec
            .lines()
            .take_while(|line| !is_row(line))
            .chain(spec.lines().rev().filter(is_row))
            .collect::<Vec<_>>()
            .join("\n");
        let requirements = import(source.as_bytes(), &Limits::bounded())?;
        let design = requirements.design();
        assert_eq!(
            design,
            json!({"service":{"name":"ledger","port":9443},
            "revision":9007199254740993_u64,"regions":["us-central"],"image":IMAGE})
        );
        let trace = requirements.trace(&design, &launch(9443, "us-central")?)?;
        assert_eq!(
            trace
                .iter()
                .filter_map(|row| row["id"].as_str())
                .collect::<Vec<_>>(),
            IDS
        );
        let port = trace.get(1).ok_or("missing port trace")?;
        let region = trace.get(3).ok_or("missing region trace")?;
        assert_eq!(port["nixos"], "containers.ledger.cmd[1] = --port=9443");
        assert_eq!(
            region["quadlet"],
            "Container.Environment.PUBLIC_REGION = us-central"
        );
        Ok(())
    }

    #[test]
    fn refuses_wrong_design_wrong_candidate_and_activation_directives() -> TestResult {
        let requirements = import(source()?.as_bytes(), &Limits::bounded())?;
        let design = requirements.design();
        let mut wrong_design = design.clone();
        wrong_design["revision"] = json!(9007199254740992_u64);
        assert!(
            requirements
                .trace(&wrong_design, &launch(8443, "eu-west")?)
                .is_err()
        );
        let mut output = launch(8443, "eu-west")?;
        output.nixos.candidate = std::str::from_utf8(&output.nixos.candidate)?
            .replace("eu-west", "us-central")
            .into_bytes();
        assert!(
            matches!(requirements.trace(&design, &output), Err(error) if error.message.contains("NixOS options") && error.message.contains("REQ-DEP-4"))
        );
        let mut output = launch(8443, "eu-west")?;
        output
            .quadlet
            .candidate
            .extend_from_slice(b"[Install]\nWantedBy=default.target\n");
        assert!(requirements.trace(&design, &output).is_err());
        let mut output = launch(8443, "eu-west")?;
        output.pod = std::str::from_utf8(&output.pod)?
            .replace("--no-activate", "--other-mode")
            .into_bytes();
        assert!(
            matches!(requirements.trace(&design, &output), Err(error) if error.message.contains("passive"))
        );
        Ok(())
    }

    #[test]
    fn refuses_unknown_missing_and_duplicate_ids() -> TestResult {
        let spec = source()?;
        let missing = spec
            .lines()
            .filter(|line| !line.contains("REQ-DEP-4"))
            .collect::<Vec<_>>()
            .join("\n");
        for input in [
            spec.replace("REQ-DEP-4", "REQ-DEP-8"),
            missing,
            spec.replace("REQ-DEP-4", "REQ-DEP-3"),
        ] {
            assert!(import(input.as_bytes(), &Limits::bounded()).is_err());
        }
        Ok(())
    }

    #[test]
    fn refuses_invalid_literals_and_scope() -> TestResult {
        let spec = source()?;
        for (expected, invalid) in [
            ("`ledger`", "`bad name`"),
            ("`8443`", "`8443.0`"),
            ("`8443`", "`65536`"),
            ("`9007199254740993`", "`09007199254740993`"),
            ("`eu-west`", "`eu-west, us-central`"),
            (
                IMAGE,
                "registry.example.invalid/releases/ledger-routing-check:latest",
            ),
            ("| deployment |", "| review |"),
            ("pod, nixos, quadlet", "pod, nixos"),
        ] {
            assert!(
                import(
                    spec.replacen(expected, invalid, 1).as_bytes(),
                    &Limits::bounded()
                )
                .is_err(),
                "accepted {invalid}"
            );
        }
        assert!(import(b"\xff", &Limits::bounded()).is_err());
        Ok(())
    }
}
