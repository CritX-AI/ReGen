// SPDX-License-Identifier: Apache-2.0
//! Exact state-model subset of regen.contract-signatures/1.
pub use crate::store_contracts::*;
pub use regen_core::contracts::*;
use regen_core::{ArtifactReader, Cancellation, OutputSink};

#[derive(serde::Serialize)]
pub struct ModelIdentity<'a> {
    pub model: &'a Binding<'a>,
    pub state_schema: &'a Binding<'a>,
    pub command_schema: &'a Binding<'a>,
    pub projection_schema: &'a Binding<'a>,
    pub snapshot_schema: &'a Binding<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'a ByteBinding<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<&'a Binding<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_provider: Option<&'a Binding<'a>>,
    pub wasm_module: Option<&'a ByteBinding<'a>>,
    pub abi: ModelIdentityAbi,
    pub numeric_policy: &'a Binding<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependency_inventory: Option<&'a ByteBinding<'a>>,
}
impl std::fmt::Debug for ModelIdentity<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelIdentity")
            .field("model", &self.model.id.0)
            .field("version", &self.model.version.0)
            .field("abi", &self.abi)
            .finish_non_exhaustive()
    }
}
macro_rules! constant {
    ($name:ident, $wire:literal) => {
        #[derive(Clone, Copy, Debug)]
        pub struct $name;
        impl $name {
            pub const fn as_str(self) -> &'static str {
                $wire
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str($wire)
            }
        }
    };
}
constant!(ModelIdentityAbi, "regen.model.linear-memory/1");
constant!(ModelCallFormat, "regen.model-call/1");
constant!(ModelResultFormat, "regen.model-result/1");
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelCallOperation {
    Validate,
    Reduce,
    Project,
    Snapshot,
    ClassifyChange,
}
#[derive(Debug, serde::Serialize)]
pub struct ModelCall<'a> {
    pub format: ModelCallFormat,
    pub operation: ModelCallOperation,
    pub model: &'a ModelIdentity<'a>,
    pub state: &'a BoundDocument<'a>,
    pub command: Option<&'a BoundDocument<'a>>,
    pub prior_snapshot: Option<&'a BoundDocument<'a>>,
    pub resources: &'a ResourceSet<'a>,
    pub limits: &'a Limits,
}
#[derive(Debug)]
pub struct ModelResult<'a> {
    pub format: ModelResultFormat,
    pub disposition: &'a Disposition,
    pub state: Option<&'a BoundDocument<'a>>,
    pub projection: Option<&'a BoundDocument<'a>>,
    pub snapshot: Option<&'a BoundDocument<'a>>,
    pub semantic_changed: &'a Bool,
    pub invalidated_snapshots: &'a [&'a Id<'a>],
    pub diagnostics: &'a [&'a Diagnostic<'a>],
}
#[derive(Debug)]
pub struct Head<'a> {
    pub workspace: &'a Id<'a>,
    pub epoch: &'a Id<'a>,
    pub lineage: &'a Id<'a>,
    pub revision: &'a Count,
    pub state_sha256: &'a Digest<'a>,
    pub metadata_revision: &'a Count,
    pub head_sha256: &'a Digest<'a>,
    pub predecessor: Option<&'a Digest<'a>>,
    pub checkpoint: Option<&'a ByteBinding<'a>>,
    pub model: &'a ModelIdentity<'a>,
    pub receipt_inventory_sha256: &'a Digest<'a>,
}
#[derive(Debug)]
pub struct Snapshot<'a> {
    pub format: SnapshotFormat,
    pub id: &'a Id<'a>,
    pub head: &'a Head<'a>,
    pub model: &'a ModelIdentity<'a>,
    pub semantic_dependencies: &'a [&'a ArtifactRef<'a>],
    pub recipe: &'a Binding<'a>,
    pub payload: &'a BoundDocument<'a>,
    pub selection: SnapshotSelection,
    pub domain_status: &'a Id<'a>,
}
constant!(SnapshotFormat, "regen.snapshot/1");
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotSelection {
    Preview,
    Selected,
}
pub trait PureModel {
    fn identity(&self) -> &ModelIdentity<'_>;
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition;
}
