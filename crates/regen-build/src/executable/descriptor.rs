// SPDX-License-Identifier: Apache-2.0
use crate::control::{Schemas, parse, protocol};
use regen_core::{BindingStorage, Result, contracts::*};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Media {
    media_type: String,
    profile: BindingStorage,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Op {
    operation: Operation,
    inputs: Vec<Media>,
    outputs: Vec<Media>,
    config_schema: BindingStorage,
    result_schema: BindingStorage,
    determinism: String,
    inverse_relations: Vec<serde_json::Value>,
    limits: Limits,
    required_capabilities: Vec<String>,
    streaming: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bytes {
    sha256: String,
    bytes: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dep {
    id: String,
    version: String,
    sha256: String,
    license_expression: String,
    notices: Vec<Bytes>,
    kind: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptorStorage {
    format: String,
    id: String,
    version: String,
    package_sha256: String,
    contract_major: u64,
    minor_min: u64,
    minor_max: u64,
    operations: Vec<Op>,
    license_expression: String,
    notices: Vec<Bytes>,
    dependencies: Vec<Dep>,
    targets: Vec<String>,
}
struct B<'a> {
    id: Id<'a>,
    version: Version<'a>,
    digest: Digest<'a>,
}
impl<'a> B<'a> {
    fn new(s: &'a BindingStorage) -> Self {
        Self {
            id: Id(s.id()),
            version: Version(s.version()),
            digest: Digest(s.digest()),
        }
    }
    fn view(&self) -> Binding<'_> {
        Binding {
            id: &self.id,
            version: &self.version,
            sha256: &self.digest,
        }
    }
}
struct OpBacking<'a> {
    bindings: Vec<B<'a>>,
    streaming: Bool,
}
impl DescriptorStorage {
    pub fn from_json(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let value = parse(bytes, limits)?;
        Schemas::new()?.check("AdapterDescriptor", &value)?;
        let d: Self = serde_json::from_value(value).map_err(|e| protocol(e.to_string()))?;
        for o in &d.operations {
            if o.determinism != "pure_deterministic"
                || !o.required_capabilities.is_empty()
                || !o.inverse_relations.is_empty()
            {
                return Err(regen_core::Error::new(
                    Disposition::Unsupported,
                    "descriptor_profile",
                    "executable pure composition supports capability-free deterministic declarations; inverse assurance is not implemented",
                ));
            }
        }
        Ok(d)
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&AdapterDescriptor<'_>) -> T) -> T {
        let id = Id(&self.id);
        let version = Version(&self.version);
        let package = Digest(&self.package_sha256);
        let backing: Vec<_> = self
            .operations
            .iter()
            .map(|o| OpBacking {
                bindings: o
                    .inputs
                    .iter()
                    .chain(&o.outputs)
                    .map(|m| B::new(&m.profile))
                    .chain([B::new(&o.config_schema), B::new(&o.result_schema)])
                    .collect(),
                streaming: Bool(o.streaming),
            })
            .collect();
        let bindings: Vec<Vec<_>> = backing
            .iter()
            .map(|b| b.bindings.iter().map(B::view).collect())
            .collect();
        let media: Vec<Vec<_>> = self
            .operations
            .iter()
            .zip(&bindings)
            .map(|(o, b)| {
                o.inputs
                    .iter()
                    .chain(&o.outputs)
                    .zip(b)
                    .map(|(m, p)| MediaProfile {
                        media_type: &m.media_type,
                        profile: p,
                    })
                    .collect()
            })
            .collect();
        let media_refs: Vec<Vec<_>> = media.iter().map(|m| m.iter().collect()).collect();
        let operations: Vec<_> = self
            .operations
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let n = o.inputs.len() + o.outputs.len();
                OperationDescriptor {
                    operation: &o.operation,
                    inputs: &media_refs[i][..o.inputs.len()],
                    outputs: &media_refs[i][o.inputs.len()..],
                    config_schema: &bindings[i][n],
                    result_schema: &bindings[i][n + 1],
                    determinism: OperationDescriptorDeterminism::PureDeterministic,
                    inverse_relations: &[],
                    limits: &o.limits,
                    required_capabilities: &[],
                    streaming: &backing[i].streaming,
                }
            })
            .collect();
        let op_refs: Vec<_> = operations.iter().collect();
        let notice_digests: Vec<_> = self.notices.iter().map(|b| Digest(&b.sha256)).collect();
        let notices: Vec<_> = self
            .notices
            .iter()
            .zip(&notice_digests)
            .map(|(b, d)| ByteBinding {
                sha256: d,
                bytes: b.bytes,
            })
            .collect();
        let notice_refs: Vec<_> = notices.iter().collect();
        let dep_ids: Vec<_> = self
            .dependencies
            .iter()
            .map(|d| (Id(&d.id), Version(&d.version), Digest(&d.sha256)))
            .collect();
        let dep_notice_digests: Vec<Vec<_>> = self
            .dependencies
            .iter()
            .map(|d| d.notices.iter().map(|n| Digest(&n.sha256)).collect())
            .collect();
        let dep_notices: Vec<Vec<_>> = self
            .dependencies
            .iter()
            .zip(&dep_notice_digests)
            .map(|(d, ds)| {
                d.notices
                    .iter()
                    .zip(ds)
                    .map(|(n, d)| ByteBinding {
                        sha256: d,
                        bytes: n.bytes,
                    })
                    .collect()
            })
            .collect();
        let dep_notice_refs: Vec<Vec<_>> =
            dep_notices.iter().map(|ns| ns.iter().collect()).collect();
        let deps: Vec<_> = self
            .dependencies
            .iter()
            .enumerate()
            .map(|(i, d)| Dependency {
                id: &dep_ids[i].0,
                version: &dep_ids[i].1,
                sha256: &dep_ids[i].2,
                license_expression: &d.license_expression,
                notices: &dep_notice_refs[i],
                kind: match d.kind.as_str() {
                    "compiled" => DependencyKind::Compiled,
                    "interpreter" => DependencyKind::Interpreter,
                    "entry_script" => DependencyKind::EntryScript,
                    "runtime_package" => DependencyKind::RuntimePackage,
                    _ => DependencyKind::Asset,
                },
            })
            .collect();
        let dep_refs: Vec<_> = deps.iter().collect();
        let targets: Vec<_> = self.targets.iter().map(|t| Id(t)).collect();
        let target_refs: Vec<_> = targets.iter().collect();
        // Constant values were checked against the frozen schema at admission.
        let _ = (
            &self.format,
            self.contract_major,
            self.minor_min,
            self.minor_max,
        );
        f(&AdapterDescriptor {
            format: AdapterDescriptorFormat,
            id: &id,
            version: &version,
            package_sha256: &package,
            contract_major: AdapterDescriptorContractMajor,
            minor_min: AdapterDescriptorMinorMin,
            minor_max: AdapterDescriptorMinorMax,
            operations: &op_refs,
            license_expression: &self.license_expression,
            notices: &notice_refs,
            dependencies: &dep_refs,
            targets: &target_refs,
        })
    }
}
