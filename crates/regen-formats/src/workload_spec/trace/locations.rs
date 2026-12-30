// SPDX-License-Identifier: Apache-2.0
//! Source tokens indexed by the service and native field that own them.
use super::super::{SPEC_LIMITS, SpecFormat, ansible, salt};
use crate::yaml::{DocumentStream, Kind, Node};
use std::{collections::BTreeMap, ops::Range};

pub(in crate::workload_spec) type Locations = BTreeMap<String, Fields>;

#[derive(Debug, Default, Clone)]
pub(in crate::workload_spec) struct Fields(
    pub(in crate::workload_spec) BTreeMap<String, Vec<Range<usize>>>,
);

// Some readers tolerate additional attributes. A spelling from another
// dialect must never stand in for a missing or escaped native token.
fn native_attribute(format: SpecFormat, key: &str) -> bool {
    use SpecFormat::{Ansible, Chef, Compose, K8s, Nixos, Pod, Puppet, Quadlet, Salt, Terraform};
    let names = match format {
        Compose => "image entrypoint command working_dir user environment ports expose volumes tmpfs
                    healthcheck read_only security_opt cap_drop restart depends_on",
        K8s | Pod => "image command args workingDir env ports volumeMounts",
        Nixos => "image entrypoint cmd workdir user environment ports volumes dependsOn extraOptions",
        Ansible => "image entrypoint command workdir working_dir user env ports published_ports expose
                    mounts volume volumes tmpfs read_only no_new_privileges security_opt security_opts
                    cap_drop capabilities cpus memory healthcheck restart_policy",
        Salt => "image entrypoint command working_dir workdir user environment env port_bindings ports
                 binds volumes tmpfs read_only security_opt cap_drop cpus mem_limit memory healthcheck
                 restart_policy require",
        Terraform => "image entrypoint command args working_dir user env ports volumes mounts tmpfs
                      read_only security_opts capabilities cpus memory healthcheck restart depends_on
                      security_context port",
        Puppet => "image entrypoint command workdir working_dir user username env ports volumes tmpfs
                   read_only no_new_privileges cap_drop cpus memory memory_limit healthcheck restart
                   extra_parameters require",
        Chef => "image entrypoint command working_dir workdir user env port ports volumes binds tmpfs
                 read_only security_opt cap_drop cpus memory healthcheck restart_policy subscribes",
        Quadlet => return false,
    };
    names.split_ascii_whitespace().any(|name| name == key)
}

impl Fields {
    fn add(&mut self, key: &str, span: Range<usize>) {
        self.0.entry(key.to_owned()).or_default().push(span);
    }

    // Only the tokens consumed by this attribute's value, excluding comments.
    pub(in crate::workload_spec) fn tokens(
        &mut self,
        key: &str,
        spans: &[Range<usize>],
        indices: Range<usize>,
    ) {
        if let Some(tokens) = spans.get(indices) {
            self.0
                .entry(key.to_owned())
                .or_default()
                .extend_from_slice(tokens);
        }
    }

    pub(in crate::workload_spec) fn kubernetes_command(&mut self) {
        if let Some(command) = self.0.remove("command") {
            self.0.insert("entrypoint".into(), command);
        }
    }

    fn scalar(&mut self, key: &str, node: Item<'_>) {
        match &node.node.kind {
            Kind::Sequence(_) => {
                for item in node.items() {
                    self.scalar(key, item);
                }
            }
            Kind::Alias(_) | Kind::Mapping(_) | Kind::Null => {}
            _ => self.add(key, node.node.span.clone()),
        }
    }

    fn path(&mut self, item: Item<'_>, path: &[&str], key: &str) {
        if let Some(node) = item.path(path) {
            self.scalar(key, node);
        }
    }

    fn container(&mut self, format: SpecFormat, body: Item<'_>) {
        for (key, value) in body.members().filter(|(k, _)| native_attribute(format, k)) {
            self.scalar(key, value);
            match key {
                "environment" | "env" => {
                    for (name, val) in value.members() {
                        self.scalar(&format!("env.{name}"), val);
                    }
                    for entry in value.items() {
                        if let Some(name) = entry.get("name").and_then(Item::string) {
                            let field = format!("env.{name}");
                            self.path(entry, &["value"], &field);
                            for source in ["secretKeyRef", "configMapKeyRef"] {
                                self.path(entry, &["valueFrom", source, "name"], &field);
                            }
                        }
                    }
                }
                "tmpfs" => {
                    for (name, _) in value.entries() {
                        self.scalar("tmpfs", name);
                    }
                }
                "volumeMounts" | "volumes" | "mounts" | "ports" | "port" | "capabilities"
                | "healthcheck" => {
                    for nested in value.items().chain(std::iter::once(value)) {
                        for (attr, node) in nested.members() {
                            self.scalar(&format!("{key}.{attr}"), node);
                        }
                    }
                }
                _ => {}
            }
        }
        match format {
            SpecFormat::Compose => {
                for key in ["cpus", "memory"] {
                    self.path(body, &["deploy", "resources", "limits", key], key);
                }
                self.path(body, &["deploy", "replicas"], "replicas");
                if let Some(update) = body.path(&["deploy", "update_config"]) {
                    let key = if update.get("max_surge").is_some() {
                        "max_surge"
                    } else {
                        "parallelism"
                    };
                    self.path(update, &[key], "update_config");
                }
            }
            SpecFormat::Pod | SpecFormat::K8s => self.pod_fields(body),
            _ => {}
        }
    }

    fn pod_fields(&mut self, body: Item<'_>) {
        self.kubernetes_command();
        for [action, field] in [
            ["exec", "command"],
            ["httpGet", "path"],
            ["tcpSocket", "port"],
        ] {
            self.path(body, &["readinessProbe", action, field], "readinessProbe");
        }
        for key in ["cpu", "memory"] {
            self.path(body, &["resources", "limits", key], key);
        }
        self.path(
            body,
            &["securityContext", "capabilities", "drop"],
            "cap_drop",
        );
        for key in [
            "runAsUser",
            "readOnlyRootFilesystem",
            "allowPrivilegeEscalation",
        ] {
            self.path(body, &["securityContext", key], key);
        }
    }
}

// JSON flow collections and YAML block collections share the bounded YAML
// source view. Never follow an alias to an occurrence in another field.
#[derive(Clone, Copy)]
struct Item<'a> {
    stream: &'a DocumentStream<'a>,
    node: &'a Node<'a>,
}

impl<'a> Item<'a> {
    fn child(self, index: usize) -> Option<Self> {
        Some(Self {
            node: self.stream.node(index)?,
            ..self
        })
    }

    fn string(self) -> Option<&'a str> {
        match &self.node.kind {
            Kind::String(text) => Some(text.as_ref()),
            _ => None,
        }
    }

    fn entries(self) -> impl Iterator<Item = (Self, Self)> {
        let pairs = match &self.node.kind {
            Kind::Mapping(pairs) => pairs.as_slice(),
            _ => &[],
        };
        pairs
            .iter()
            .filter_map(move |&(k, v)| Some((self.child(k)?, self.child(v)?)))
    }

    fn members(self) -> impl Iterator<Item = (&'a str, Self)> {
        self.entries().filter_map(|(k, v)| Some((k.string()?, v)))
    }

    fn items(self) -> impl Iterator<Item = Self> {
        let items = match &self.node.kind {
            Kind::Sequence(items) => items.as_slice(),
            _ => &[],
        };
        items.iter().filter_map(move |&i| self.child(i))
    }

    fn get(self, name: &str) -> Option<Self> {
        self.members()
            .find_map(|(key, value)| (key == name).then_some(value))
    }

    fn path(self, keys: &[&str]) -> Option<Self> {
        keys.iter().try_fold(self, |item, key| item.get(key))
    }

    fn kubernetes(self, locations: &mut Locations) -> Option<()> {
        let id = self.path(&["metadata", "name"])?.string()?;
        let spec = self.get("spec")?;
        let pod = match self.get("kind")?.string()? {
            "Deployment" => spec.path(&["template", "spec"])?,
            "Pod" => spec,
            _ => return None,
        };
        let container = pod.get("containers")?.items().next()?;
        let fields = locations.entry(id.to_owned()).or_default();
        fields.container(SpecFormat::K8s, container);
        fields.path(pod, &["restartPolicy"], "restartPolicy");
        fields.path(spec, &["replicas"], "replicas");
        fields.path(
            spec,
            &["strategy", "rollingUpdate", "maxSurge"],
            "rollingUpdate",
        );
        fields.path(
            self,
            &["metadata", "annotations", "io.critx.depends-on"],
            "io.critx.depends-on",
        );
        Some(())
    }

    fn services(self, format: SpecFormat, locations: &mut Locations) {
        match format {
            SpecFormat::Compose | SpecFormat::Nixos => {
                let key = if format == SpecFormat::Compose {
                    "services"
                } else {
                    "containers"
                };
                if let Some(services) = self.get(key) {
                    for (id, body) in services.members() {
                        let fields = locations.entry(id.to_owned()).or_default();
                        fields.container(format, body);
                        if format == SpecFormat::Nixos {
                            fields.path(
                                self,
                                &[
                                    "systemd",
                                    "services",
                                    &format!("podman-{id}"),
                                    "serviceConfig",
                                    "Restart",
                                ],
                                "Restart",
                            );
                        }
                    }
                }
            }
            SpecFormat::K8s | SpecFormat::Pod => {
                let list = if self.get("kind").and_then(Item::string) == Some("List") {
                    self.get("items").unwrap_or(self)
                } else {
                    self
                };
                for doc in list.items().chain(std::iter::once(list)) {
                    doc.kubernetes(locations);
                }
            }
            SpecFormat::Ansible => {
                for play in self.items() {
                    let tasks = ["pre_tasks", "tasks", "post_tasks"]
                        .into_iter()
                        .filter_map(|key| play.get(key))
                        .flat_map(Item::items);
                    for task in tasks.chain(std::iter::once(play)) {
                        for (module, body) in task.members() {
                            if ansible::CONTAINER_MODULES.contains(&module)
                                && let Some(id) = body.get("name").and_then(Item::string)
                            {
                                locations
                                    .entry(id.to_owned())
                                    .or_default()
                                    .container(format, body);
                            }
                        }
                    }
                }
            }
            SpecFormat::Salt => {
                for (state, decl) in self.members() {
                    let Some(args) = salt::CONTAINER_STATES.iter().find_map(|key| decl.get(key))
                    else {
                        continue;
                    };
                    let id = args
                        .items()
                        .find_map(|item| item.get("name").and_then(Item::string))
                        .unwrap_or(state);
                    let fields = locations.entry(id.to_owned()).or_default();
                    for entry in args.items() {
                        fields.container(format, entry);
                    }
                }
            }
            SpecFormat::Terraform => {
                for kind in ["docker_container", "podman_container"] {
                    if let Some(blocks) = self.path(&["resource", kind]) {
                        for (label, body) in blocks.members() {
                            let id = body.get("name").and_then(Item::string).unwrap_or(label);
                            locations
                                .entry(id.to_owned())
                                .or_default()
                                .container(format, body);
                        }
                    }
                }
            }
            SpecFormat::Quadlet | SpecFormat::Chef | SpecFormat::Puppet => {}
        }
    }
}

fn quadlet(text: &str, locations: &mut Locations) {
    let mut section = "";
    let mut fields = Fields::default();
    let mut id = None;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        if let Some(rest) = raw.strip_prefix("# --- unit:") {
            if let Some(name) = id.take() {
                locations.insert(name, std::mem::take(&mut fields));
            }
            id = Some(
                rest.trim()
                    .trim_end_matches("---")
                    .trim()
                    .trim_end_matches(".container")
                    .to_owned(),
            );
            section = "";
            continue;
        }
        let line = raw.trim();
        if line.starts_with('[') {
            section = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !matches!(
            (section, key),
            ("[Container]", _)
                | ("[Service]", "Restart")
                | ("[Unit]", "After" | "Wants" | "Requires")
        ) {
            continue;
        }
        if section == "[Container]" {
            match key {
                "ContainerName" => id = Some(value.to_owned()),
                "Label" if value.starts_with("io.critx.workload=") => {
                    id = value.split_once('=').map(|(_, name)| name.to_owned());
                }
                _ => {}
            }
        }
        let end = start + raw.trim_end().len();
        fields.add(key, end - value.len()..end);
    }
    if let Some(name) = id {
        locations.insert(name, fields);
    }
}

pub(super) fn collect(format: SpecFormat, text: &str, locations: &mut Locations) {
    match format {
        SpecFormat::Quadlet => quadlet(text, locations),
        SpecFormat::Chef | SpecFormat::Puppet | SpecFormat::Terraform
            if !text.trim_start().starts_with('{') || format != SpecFormat::Terraform =>
        {
            for fields in locations.values_mut() {
                fields.0.retain(|key, _| {
                    let name = key.split_once('.').map_or(key.as_str(), |(name, _)| name);
                    native_attribute(format, name)
                });
            }
        }
        _ => {
            if let Ok(stream) = DocumentStream::parse(text.as_bytes(), &SPEC_LIMITS) {
                for &index in stream.roots() {
                    if let Some(node) = stream.node(index) {
                        Item {
                            stream: &stream,
                            node,
                        }
                        .services(format, locations);
                    }
                }
            }
        }
    }
}
