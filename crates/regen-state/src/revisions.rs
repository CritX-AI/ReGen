// SPDX-License-Identifier: Apache-2.0
//! Pure freshness/dependency checks. These values are not a store or an execution history.
use crate::{contracts::*, metadata_json, wire};
use regen_core::{ArtifactReader, Error, Result};
macro_rules! revision {
    ($($name:ident),+) => { $(
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);
        impl $name {
            pub fn next(self) -> Result<Self> {
                if self.0 >= crate::example::MAX_REVISION { return Err(Error::limit(concat!(stringify!($name), " exhausted"))); }
                Ok(Self(self.0 + 1))
            }
        }
    )+ };
}
revision!(
    AuthoredRevision,
    ModelRevision,
    MetadataRevision,
    SnapshotRevision,
    ProjectionRevision,
    DraftEditGeneration,
    BuildAttempt,
    InstalledGeneration,
    EngineRevision
);
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RevisionTracks {
    pub authored: AuthoredRevision,
    pub model: ModelRevision,
    pub metadata: MetadataRevision,
    pub snapshot: SnapshotRevision,
    pub projection: ProjectionRevision,
    pub draft: DraftEditGeneration,
    pub build: BuildAttempt,
    pub installed: InstalledGeneration,
    pub engine: EngineRevision,
}
/// Reopening/importing invalidates live presentation eligibility. It never selects or accepts anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationBinding {
    pub workspace: String,
    pub epoch: String,
    pub lineage: String,
    pub authored: AuthoredRevision,
    pub model: wire::Identity,
    pub snapshot: SnapshotRevision,
    pub projection: ProjectionRevision,
    pub draft: DraftEditGeneration,
    pub installed: InstalledGeneration,
}
impl PresentationBinding {
    pub fn matches(&self, current: &Self) -> bool {
        self == current
    }
}
/// Host-side pure projection bookkeeping. Generation is not copied from authored/store revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionBinding {
    pub revision: ProjectionRevision,
    pub authored: AuthoredRevision,
    pub model: wire::Identity,
    pub bytes: wire::BytesIdentity,
}
impl ProjectionBinding {
    pub fn observe(
        prior: Option<&Self>,
        authored: AuthoredRevision,
        model: &wire::Identity,
        bytes: &[u8],
    ) -> Result<Self> {
        model.validate()?;
        let observed = wire::BytesIdentity::capture(bytes);
        let revision = match prior {
            Some(prior) if prior.model == *model && prior.bytes == observed => prior.revision,
            Some(prior) => prior.revision.next()?,
            None => ProjectionRevision(1),
        };
        Ok(Self {
            revision,
            authored,
            model: model.clone(),
            bytes: observed,
        })
    }
}
/// Exact noncircular head digest, independent of store/database serialization.
pub fn head_sha256(head: &Head<'_>) -> Result<String> {
    #[derive(serde::Serialize)]
    struct Body<'a> {
        workspace: &'a Id<'a>,
        epoch: &'a Id<'a>,
        lineage: &'a Id<'a>,
        revision: u64,
        state_sha256: &'a Digest<'a>,
        metadata_revision: u64,
        predecessor: Option<&'a Digest<'a>>,
        checkpoint: Option<&'a ByteBinding<'a>>,
        model: &'a ModelIdentity<'a>,
        receipt_inventory_sha256: &'a Digest<'a>,
    }
    let body = Body {
        workspace: head.workspace,
        epoch: head.epoch,
        lineage: head.lineage,
        revision: head.revision.0,
        state_sha256: head.state_sha256,
        metadata_revision: head.metadata_revision.0,
        predecessor: head.predecessor,
        checkpoint: head.checkpoint,
        model: head.model,
        receipt_inventory_sha256: head.receipt_inventory_sha256,
    };
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.state.head/1\n");
    hash.update(&metadata_json(&body)?);
    Ok(hash.finish())
}
fn validate_head(head: &Head<'_>) -> Result<()> {
    if ![head.workspace.0, head.epoch.0, head.lineage.0]
        .into_iter()
        .all(regen_core::valid_id)
        || ![
            head.state_sha256.0,
            head.head_sha256.0,
            head.receipt_inventory_sha256.0,
        ]
        .into_iter()
        .all(regen_core::valid_digest)
        || head
            .predecessor
            .is_some_and(|d| !regen_core::valid_digest(d.0))
        || head
            .checkpoint
            .is_some_and(|b| !regen_core::valid_digest(b.sha256.0) || b.bytes > 2_147_483_648)
        || head.revision.0 > crate::example::MAX_REVISION
        || head.metadata_revision.0 > crate::example::MAX_REVISION
        || head_sha256(head)? != head.head_sha256.0
    {
        return Err(Error::invalid(
            "head_identity",
            "head byte identity mismatch",
        ));
    }
    wire::Identity::from_view(head.model)?.validate()
}
/// Checks revision/recipe/model/byte dependency validity only. Selection is not Domain Acceptance,
/// permission, engine admission or action authority. Payload schema validation remains the selected
/// PureModel's job (the example validates its closed payload in every call).
pub fn validate_snapshot_binding(
    snapshot: &Snapshot<'_>,
    current: &Head<'_>,
    expected_model: &ModelIdentity<'_>,
    expected_recipe: &Binding<'_>,
    recipe_bytes: &[u8],
    current_dependencies: &[&ArtifactRef<'_>],
    reader: &dyn ArtifactReader,
) -> Result<()> {
    validate_snapshot_binding_with_profile(
        snapshot,
        current,
        expected_model,
        expected_recipe,
        recipe_bytes,
        current_dependencies,
        reader,
        crate::capacity::CapacityProfile::BoundedV1,
    )
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: public API: validate_snapshot_binding's arguments plus the capacity profile"
)]
pub fn validate_snapshot_binding_with_profile(
    snapshot: &Snapshot<'_>,
    current: &Head<'_>,
    expected_model: &ModelIdentity<'_>,
    expected_recipe: &Binding<'_>,
    recipe_bytes: &[u8],
    current_dependencies: &[&ArtifactRef<'_>],
    reader: &dyn ArtifactReader,
    capacity: crate::capacity::CapacityProfile,
) -> Result<()> {
    validate_head(snapshot.head)?;
    validate_head(current)?;
    if snapshot.semantic_dependencies.len() > 1024 || current_dependencies.len() > 1024 {
        return Err(Error::limit("snapshot dependency count"));
    }
    let expected = wire::Identity::from_view(expected_model)?;
    expected.validate()?;
    if !regen_core::valid_id(expected_recipe.id.0)
        || !regen_core::valid_version(expected_recipe.version.0)
        || !regen_core::valid_digest(expected_recipe.sha256.0)
        || regen_core::sha256(recipe_bytes) != expected_recipe.sha256.0
    {
        return Err(Error::invalid(
            "snapshot_recipe",
            "recipe byte identity mismatch",
        ));
    }
    if wire::Identity::from_view(snapshot.model)? != expected
        || wire::Identity::from_view(snapshot.head.model)? != expected
        || wire::Identity::from_view(current.model)? != expected
    {
        return Err(wire::mismatch());
    }
    if !regen_core::valid_id(snapshot.id.0)
        || !regen_core::valid_id(snapshot.domain_status.0)
        || snapshot.head.workspace.0 != current.workspace.0
        || snapshot.head.epoch.0 != current.epoch.0
        || snapshot.head.lineage.0 != current.lineage.0
        || snapshot.head.revision.0 > current.revision.0
        || snapshot.head.metadata_revision.0 > current.metadata_revision.0
        || (snapshot.head.revision.0 == current.revision.0
            && (snapshot.head.state_sha256.0 != current.state_sha256.0
                || (snapshot.head.metadata_revision.0 == current.metadata_revision.0
                    && snapshot.head.head_sha256.0 != current.head_sha256.0)))
        || snapshot.recipe.id.0 != expected_recipe.id.0
        || snapshot.recipe.version.0 != expected_recipe.version.0
        || snapshot.recipe.sha256.0 != expected_recipe.sha256.0
        || snapshot.payload.schema.id.0 != expected.snapshot_schema.id()
        || snapshot.payload.schema.version.0 != expected.snapshot_schema.version()
        || snapshot.payload.schema.sha256.0 != expected.snapshot_schema.digest()
    {
        return Err(Error::invalid(
            "snapshot_binding",
            "stale snapshot lineage/recipe/schema",
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for dependency in snapshot.semantic_dependencies {
        if !ids.insert(dependency.id.0) {
            return Err(Error::invalid(
                "snapshot_dependency",
                "duplicate dependency",
            ));
        }
        let mut matching = current_dependencies
            .iter()
            .filter(|d| d.id.0 == dependency.id.0);
        let current = matching.next().ok_or_else(|| {
            Error::invalid("snapshot_dependency", "dependency no longer available")
        })?;
        if matching.next().is_some()
            || !regen_core::ArtifactStorage::from_view(current)?.matches(dependency)
        {
            return Err(Error::invalid(
                "snapshot_dependency",
                "dependent bytes or identity changed",
            ));
        }
        crate::verify_exact(
            current,
            reader,
            capacity.resource_bytes() as u64,
            capacity.limits().memory_bytes,
            &regen_core::NeverCancel,
        )?;
    }
    crate::verify_exact(
        snapshot.payload.artifact,
        reader,
        capacity.resource_bytes() as u64,
        capacity.limits().memory_bytes,
        &regen_core::NeverCancel,
    )?;
    Ok(())
}
