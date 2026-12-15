// SPDX-License-Identifier: Apache-2.0
use super::{DescriptorStorage, ExecutableProvider};
use regen_core::{ArtifactReader, Error, Result, contracts::*};

/// Compose local executable and optional JSON/UTF-8 validators through one
/// registry. The plan selects the adapter by its exact identity; no fallback.
pub fn with_registry<T>(
    plan: &BuildPlan<'_>,
    compiled: &crate::ExecutionIdentity<'_>,
    reader: &dyn ArtifactReader,
    registration: &[u8],
    descriptor_bytes: &[u8],
    adapter_id: &str,
    use_registry: impl FnOnce(
        &crate::ProviderRegistry<'_>,
        &[crate::json::JsonProvider<'_>],
        &ExecutableProvider<'_>,
    ) -> Result<T>,
) -> Result<T> {
    let storage = DescriptorStorage::from_json(descriptor_bytes, plan.limits)?;
    storage.with_view(|descriptor| {
        if descriptor.id.0 != adapter_id
            || !plan
                .nodes
                .iter()
                .any(|n| n.operation.implementation.adapter_id.0 == adapter_id)
        {
            return Err(Error::invalid(
                "adapter_selection",
                "explicit adapter ID must match descriptor and at least one selected plan node",
            ));
        }
        let provider =
            ExecutableProvider::new(descriptor, registration, descriptor_bytes, plan.limits)?;
        let identity = provider.identity();
        crate::json::with_composition(
            plan,
            compiled,
            reader,
            &[],
            crate::json::Hosting::default(),
            Some((&provider, &identity)),
            |registry, json, _text| use_registry(registry, json, &provider),
        )
    })
}
