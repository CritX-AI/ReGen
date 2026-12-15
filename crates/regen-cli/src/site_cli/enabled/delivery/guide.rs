// SPDX-License-Identifier: Apache-2.0
//! Project guides keep their Markdown adapter inputs and reports outside the delivered pages.
use super::*;

pub(crate) struct ProjectGuide<'a> {
    pub(crate) args: &'a Args,
    pub(crate) project: &'a project_cli::ProjectBinding,
    pub(crate) level: evidence::Level,
    pub(crate) text: &'a [u8],
    pub(crate) result: &'a mut (Value, u8),
}

impl ProjectGuide<'_> {
    pub(crate) fn install(
        &mut self,
        root: &HostRoot,
        staged: (&build::AcceptedGeneration, &[(String, String)]),
        config: &Config,
        products: &[site::Product],
        limits: &Limits,
        prepare: impl FnOnce(
            evidence::Recording,
            &evidence::Inputs,
            &Transaction,
        ) -> Result<&'static str>,
    ) -> Result<()> {
        let (generation, destinations) = staged;
        let output = self.args.get("--output")?;
        if private_path(output) {
            return Err(Error::invalid(
                "site_output",
                "choose an output outside .regen",
            ));
        }
        let (_installer, held) = Transaction::begin(
            self.args.root_path(),
            output,
            self.level.recording.is_some(),
        )?;
        let name = evidence::record_if_requested(self.level.recording, |recording, t| {
            prepare(
                recording,
                t,
                held.as_ref()
                    .ok_or_else(|| Error::missing("private run directory"))?,
            )
        })
        .transpose()?;
        let mut reply = json!({"output":output,"evidence":{"level":self.level.name,"origin":self.level.origin.as_str()}});
        if let Some(tx) = &held {
            tx.withdraw()?;
        }
        let initial = installation(root.install(generation, destinations, output, limits));
        let code = report_installation(&mut reply, root, output, initial, limits, true);
        let bound: Vec<_> = products
            .iter()
            .map(|p| {
                (
                    p.destination.as_str(),
                    p.artifact.len(),
                    p.artifact.digest(),
                )
            })
            .collect();
        let code = finish_record(&mut reply, code, held.as_ref(), name, || {
            installed(root, output, &bound)
        });
        if code == 0 {
            if self.args.json {
                let names: BTreeMap<_, _> = config
                    .assets
                    .iter()
                    .map(|a| (a.destination.as_str(), a.resource.as_str()))
                    .collect();
                kept_cli::put(&mut reply,"inventory",json!(products.iter().map(|p|json!({"path":p.destination,"resource":names.get(p.destination.as_str()),"media_type":p.artifact.media_type(),"bytes":p.artifact.len(),"sha256":p.artifact.digest()})).collect::<Vec<_>>()));
            }
            if let Some(evidence) = reply.get_mut("evidence") {
                kept_cli::put(
                    evidence,
                    "companion",
                    json!(name.map(|n| format!(".regen/runs/{output}/{n}"))),
                );
            }
            kept_cli::put(
                &mut reply,
                "message",
                json!(format!(
                    "Installed {output}/index.html and {output}/agents/all.txt{}",
                    name.map(|n| format!(". Evidence: .regen/runs/{output}/{n}"))
                        .unwrap_or_default()
                )),
            );
        }
        *self.result = (reply, code);
        Ok(())
    }
}

pub(crate) struct GuideRecord<'a> {
    pub(crate) base: site::SiteCapacity,
    pub(crate) level: evidence::Level,
    pub(crate) project: &'a project_cli::ProjectBinding,
    pub(crate) output: &'a str,
    pub(crate) inputs: Vec<(String, u64, String)>,
    pub(crate) products: &'a [site::Product],
    pub(crate) members: &'a [site::Product],
    pub(crate) resources: &'a [Resource<'a>],
    pub(crate) configuration: &'a [u8],
    pub(crate) adapter: &'a Value,
}
impl GuideRecord<'_> {
    pub(crate) fn stage(
        &self,
        tx: &Transaction,
        recording: evidence::Recording,
        t: &evidence::Inputs,
        limits: &Limits,
    ) -> Result<&'static str> {
        let producer = build::host::observe_running_package(limits.stream_bytes)?;
        let mut recipe = kept_cli::Recorded {
            operation: OP,
            options: vec![("command", json!("run")), ("kind", json!("guide"))],
            ..Default::default()
        };
        recipe.parameters.destination = Some(self.output.to_owned());
        recipe.parameters.request_id = Some("regen-documentation".into());
        for p in self.products {
            recipe.output("product", &p.destination, &p.bytes);
        }
        let (observation, adapter);
        let keep = |path: String, role, bytes| kept_cli::Retained {
            stage: "main".into(),
            key: path.clone(),
            path,
            role,
            bytes,
        };
        if matches!(recording, evidence::Recording::Complete(_)) {
            observation = serde_json::to_vec(&json!({"format":"regen.site-validation/1","outcome":"passed","products":self.products.iter().map(|p|&p.artifact).collect::<Vec<_>>()})).map_err(|e|Error::invalid("guide_record",e.to_string()))?;
            adapter = serde_json::to_vec(self.adapter)
                .map_err(|e| Error::invalid("guide_record", e.to_string()))?;
            recipe
                .retained
                .push(keep("adapter.json".into(), "adapter", adapter.as_slice()));
            recipe.retained.push(keep(
                "native-observation.json".into(),
                "native-observation",
                observation.as_slice(),
            ));
            recipe.retained.push(keep(
                "native-inputs/site.json".into(),
                "native-input",
                self.configuration,
            ));
            for r in self.resources.iter().filter(|r| {
                matches!(
                    r.kind,
                    ResourceKind::Data | ResourceKind::Template | ResourceKind::GeneratedData
                )
            }) {
                let suffix = if r.kind == ResourceKind::Template {
                    ".txt"
                } else {
                    ""
                };
                recipe.retained.push(keep(
                    format!("native-inputs/{}{suffix}", r.name),
                    "native-input",
                    r.bytes,
                ));
            }
            for m in self.members {
                let role = if m.destination.ends_with("regen-site.json") {
                    "site-report"
                } else if m.destination.ends_with("offline-packet.json") {
                    "offline-packet"
                } else {
                    "page-report"
                };
                recipe
                    .retained
                    .push(keep(m.destination.clone(), role, &m.bytes));
            }
        }
        let mut parts = kept_cli::parts(
            t,
            self.level.origin,
            &recipe,
            producer.sha256(),
            &self.base.limits(),
        )?;
        parts.run.selection.site_capacity = site::SiteCapacity::of(limits).map(|c| c.id().into());
        for (role, key, bytes, digest) in self
            .inputs
            .iter()
            .map(|(k, n, d)| ("source", k, *n, d))
            .chain(std::iter::once((
                "project",
                &self.project.path,
                self.project.bytes as u64,
                &self.project.sha256,
            )))
        {
            let bind = || Binding::new(t, role.into(), key.clone(), Some(bytes), digest.clone());
            parts.inputs.push(bind());
            parts.run.bindings.push(bind());
        }
        parts
            .inputs
            .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
        let record = evidence::Record::new(t, &parts.producer, OP, &parts.inputs, &parts.outputs);
        let name = match recording {
            evidence::Recording::Summary(_) => "regen-summary.json",
            evidence::Recording::Complete(_) => "regen-evidence.zip",
        };
        let path = tx.staged(name)?;
        match recording {
            evidence::Recording::Summary(s) => {
                s.write(&path, record, &evidence::Counts::unmeasured(t))?
            }
            evidence::Recording::Complete(w) => {
                parts.run.bindings.push(Binding::new(
                    t,
                    "implementation".into(),
                    "regen-site".into(),
                    None,
                    producer.sha256().into(),
                ));
                parts
                    .run
                    .bindings
                    .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
                parts
                    .run
                    .selection
                    .checks
                    .push(["main".into(), "site-validation".into()]);
                parts.run.checks.push(evidence::Check {
                    checker: ["implementation".into(), "regen-site".into()],
                    id: "site-validation".into(),
                    stage: "main".into(),
                    outcome: "passed".into(),
                    observation: Some(evidence::Observation {
                        path: "native-observation.json".into(),
                        pointer: "/outcome".into(),
                    }),
                });
                w.write(&path, record, &parts.run, &parts.members(), |m| {
                    parts
                        .bodies
                        .iter()
                        .find(|(_, p, _, _)| p == m.path)
                        .map(|(_, _, _, b)| io::Cursor::new(b.as_ref()))
                        .ok_or_else(|| Error::missing("guide record member"))
                })?;
            }
        }
        Ok(name)
    }
}
