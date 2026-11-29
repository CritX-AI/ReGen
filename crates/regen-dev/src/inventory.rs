// SPDX-License-Identifier: Apache-2.0
use regen_build::{
    AcceptedGeneration,
    host::{HostRoot, InstallObservation},
};
use regen_core::{Cancellation, Error, Result, sha256};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Route {
    pub artifact_id: String,
    /// Canonical ASCII relative URL; index.html is explicit, never a directory fallback.
    pub path: String,
    pub destination: String,
}

/// Deliberately narrow URL grammar: no decoding, Unicode normalization, aliases,
/// hidden components, source maps, backslashes, empty components or dot segments.
pub fn validate_route(path: &str) -> Result<()> {
    if path.is_empty()
        || path
            .split('/')
            .next()
            .is_some_and(|p| p.eq_ignore_ascii_case("descriptor.json"))
        || path.len() > 512
        || path
            .rsplit_once('.')
            .is_some_and(|(_, p)| p.eq_ignore_ascii_case("map"))
        || path.split('/').any(|p| {
            p.is_empty()
                || p.starts_with('.')
                || p.ends_with('.')
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err(Error::invalid(
            "view_route",
            "noncanonical or unreviewed route",
        ));
    }
    Ok(())
}

pub(crate) fn validate_routes(routes: &[Route]) -> Result<()> {
    if routes.is_empty() || routes.len() > 256 {
        return Err(Error::limit("served route count"));
    }
    for route in routes {
        validate_route(&route.path)?;
        validate_route(&route.destination)?;
    }
    // Reuse ordinary installation's portable-device, trailing-dot, case-fold,
    // duplicate-ID and file/directory collision rules for both namespaces.
    let mut destinations: Vec<_> = routes
        .iter()
        .map(|r| (r.artifact_id.clone(), r.path.clone()))
        .collect();
    regen_build::host::validate_destinations(&destinations)?;
    for (entry, route) in destinations.iter_mut().zip(routes) {
        entry.1.clone_from(&route.destination);
    }
    regen_build::host::validate_destinations(&destinations)
}

#[derive(Clone, Debug, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub path: String,
    pub media_type: String,
    pub bytes: u64,
    pub sha256: String,
    #[serde(skip)]
    pub(crate) body: Arc<[u8]>,
}
impl Resource {
    pub fn body(&self) -> &[u8] {
        &self.body
    }
    /// Share the already admitted immutable payload without copying its contents.
    pub fn shared_body(&self) -> Arc<[u8]> {
        Arc::clone(&self.body)
    }
}
#[derive(Clone, Debug)]
pub struct Generation {
    pub(crate) build_id: String,
    pub(crate) inventory_sha256: String,
    pub(crate) resources: Vec<Resource>,
    pub(crate) descriptor: Arc<[u8]>,
    pub(crate) descriptor_sha256: String,
}
/// Caller-authorized installed location and its native observation.
pub struct Installation<'a> {
    pub host: &'a HostRoot,
    pub output: &'a str,
    pub receipt: &'a InstallObservation,
}
impl Generation {
    pub fn build_id(&self) -> &str {
        &self.build_id
    }
    pub fn inventory_sha256(&self) -> &str {
        &self.inventory_sha256
    }
    pub fn descriptor_sha256(&self) -> &str {
        &self.descriptor_sha256
    }
    pub fn resources(&self) -> &[Resource] {
        &self.resources
    }
    /// Admit only a complete ordinary accepted inventory, successful selected
    /// installation receipt, and exact installed readback. No receipt is invented.
    pub fn admit(
        build_id: &str,
        accepted: &AcceptedGeneration,
        routes: &[Route],
        installation: Installation<'_>,
        maximum: u64,
        cancellation: &dyn Cancellation,
    ) -> Result<Self> {
        let Installation {
            host,
            output,
            receipt,
        } = installation;
        let maximum = maximum.min(crate::MAX_GENERATION_BYTES);
        if !crate::view_id(build_id) || !regen_core::portable_path(output) {
            return Err(Error::invalid(
                "view_generation",
                "invalid generation identity",
            ));
        }
        if !receipt.outcome.holds_accepted() || !receipt.synchronized || receipt.cleanup_pending {
            return Err(Error::invalid(
                "view_install_uncertain",
                "installation not completely observed",
            ));
        }
        if routes.is_empty() || routes.len() > 256 || routes.len() != accepted.outputs().len() {
            return Err(Error::invalid(
                "view_inventory",
                "complete bounded inventory required",
            ));
        }
        validate_routes(routes)?;
        let mut resources = Vec::with_capacity(routes.len());
        let mut total = 0u64;
        for route in routes {
            let artifact = accepted
                .get(&route.artifact_id)
                .ok_or_else(|| Error::invalid("view_inventory", "missing artifact"))?;
            // Content types are selected native metadata, never guessed from disk.
            let mime = artifact.metadata.media_type();
            if mime.len() > 128
                || !mime
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-+.;= ".contains(&b))
            {
                return Err(Error::invalid("view_mime", "invalid MIME"));
            }
            total = total
                .checked_add(artifact.metadata.len())
                .ok_or_else(|| Error::limit("view bytes"))?;
            if total > maximum {
                return Err(Error::limit("view bytes"));
            }
            if cancellation.is_cancelled() {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Cancelled,
                    "view_cancelled",
                    "cancelled",
                ));
            }
            artifact.verify(cancellation)?;
            let bytes = host.capture(
                &format!("{output}/{}", route.destination),
                artifact.metadata.len(),
            )?;
            artifact.metadata.verify(&bytes)?;
            resources.push(Resource {
                path: route.path.clone(),
                media_type: mime.into(),
                bytes: bytes.len() as u64,
                sha256: sha256(&bytes),
                body: bytes.into(),
            });
        }
        resources.sort_by(|a, b| a.path.cmp(&b.path));
        let inventory_sha256 = sha256(&accepted.inventory_json()?);
        let descriptor = serde_json::to_vec(&serde_json::json!({
            "format":"regen.disposable-generation/1", "build_id":build_id,
            "inventory_sha256":inventory_sha256, "resources":resources,
        }))
        .map_err(|_| Error::invalid("view_descriptor", "descriptor encoding failed"))?;
        if descriptor.len() > 262_144 {
            return Err(Error::limit("view descriptor"));
        }
        Ok(Self {
            build_id: build_id.into(),
            inventory_sha256,
            resources,
            descriptor_sha256: sha256(&descriptor),
            descriptor: descriptor.into(),
        })
    }
    pub fn descriptor(&self) -> &[u8] {
        &self.descriptor
    }
    pub fn verify(&self) -> Result<()> {
        if sha256(&self.descriptor) != self.descriptor_sha256
            || self
                .resources
                .iter()
                .any(|r| r.body.len() as u64 != r.bytes || sha256(&r.body) != r.sha256)
        {
            return Err(Error::invalid(
                "view_changed",
                "held generation identity changed",
            ));
        }
        Ok(())
    }
}
