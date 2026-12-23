// SPDX-License-Identifier: Apache-2.0
//! The assembly's primary page is another native site product over the same computed case.
use super::*;
use regen_render::diagram;

pub(super) struct Landing {
    pub products: Vec<site::Product>,
    /// The landing's exact inputs, kept only with the guide's records.
    pub inputs: Vec<(String, Vec<u8>)>,
}

/// A host mount gives a serving occurrence its own identity while preserving
/// the native product binding in guide-mounts.json. No payload is transformed,
/// copied, rehashed or represented as a newly native-generated guide product.
fn mount_guide_product(product: &site::Product) -> Result<(String, ArtifactStorage)> {
    let destination = format!("guide/{}", product.destination);
    let identity = site::artifact_id(&destination);
    let artifact = product.artifact.with_view(|original| {
        ArtifactStorage::from_view(&regen_core::contracts::ArtifactRef {
            id: &regen_core::contracts::Id(&identity),
            role: original.role,
            media_type: original.media_type,
            profile: original.profile,
            bytes: original.bytes,
            sha256: original.sha256,
            display_name: original.display_name,
        })
    })?;
    Ok((destination, artifact))
}

/// Assembly products the outer assembler may place in the stage before the
/// guide, which the landing links when present.
pub(super) const ASSEMBLY_LINKS: [(&str, &str); 5] = [
    ("source.tar.gz", "Exact public source archive"),
    ("SOURCE.json", "Public source inventory"),
    (
        "api/index.html",
        "Complete package and dependency API references",
    ),
    (
        "licenses/inventory.json",
        "Dependency and license inventory",
    ),
    ("THIRD-PARTY-NOTICES.txt", "Third-party notices"),
];
/// Where the landing's own inputs are retained in the stage, one file each.
pub(super) const INPUT_PREFIX: &str = "native-inputs/landing/";
pub(super) const ASSETS: &str = "guide/assets/showcase/deployment-review";

/// The assembly products already present in the stage, which the landing links.
/// These are explicitly supplied assembly-stage paths, not source discovery.
/// The outer assembly binds their complete bytes and checks its complete links.
pub(super) fn assembly_links(stage: &Path) -> Result<Vec<(&'static str, &'static str)>> {
    let mut present = Vec::new();
    for (path, title) in ASSEMBLY_LINKS {
        if stage.join(path).try_exists().map_err(io)? {
            present.push((path, title));
        }
    }
    Ok(present)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the independent inputs of the landing page"
)]
pub(super) fn render(
    template: &[u8],
    case: &documentation_showcase::Case,
    format_matrix: &str,
    palette: &diagram::palette::Palette,
    pages: &[Page],
    guide: &[site::Product],
    evidence: Records,
    stage: &Path,
    public_url: Option<&str>,
    selection: &site::Generation,
    live: bool,
    cancellation: &dyn Cancellation,
) -> Result<Landing> {
    let limits = &selection.limits;
    let model = case.presentation("index.html", ASSETS)?;
    let fragment = regen_render::showcase::render_fragment(
        &encode(&model)?,
        "landing-showcase",
        limits,
        cancellation,
    )?;
    let fragment = String::from_utf8(fragment)
        .map_err(|_| Error::invalid("docs_landing", "non-UTF-8 fragment"))?;
    let mut links = Vec::new();
    let mut external = [
        "adapter.json",
        "native-inputs/landing/landing.json",
        "native-inputs/landing/landing.html.txt",
        "native-inputs/landing/site.json",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    for (path, title) in assembly_links(stage)? {
        links.push(json!({"href":path,"title":title}));
        external.push(path.to_owned());
    }
    let guides = pages
        .iter()
        .filter(|page| {
            [
                "home",
                "map",
                "deployment",
                "orchestration",
                "diagrams",
                "architecture",
                "documentation",
                "format-profiles",
                "license",
            ]
            .contains(&page.id.as_str())
        })
        .map(|page| json!({"title":page.title,"href":format!("guide/{}",route(page))}))
        .collect::<Vec<_>>();
    let mut entries = Vec::with_capacity(guide.len());
    let mut mounts = Vec::with_capacity(guide.len());
    let mut exchange = BTreeMap::new();
    for product in guide {
        // Show the exact source available for download, never a second transcription.
        if let Some(name) = product
            .destination
            .strip_prefix("assets/source/examples/documentation/exchange/")
        {
            let key = match name {
                "review.mmd.txt" => Some("mermaid"),
                "review.puml.txt" => Some("plantuml"),
                "review.json" => Some("regen"),
                _ => None,
            };
            if let Some(key) = key {
                let text = std::str::from_utf8(&product.bytes)
                    .map_err(|error| Error::invalid("docs_landing", format!("{name}: {error}")))?;
                exchange.insert(key, text);
            }
        }
        let (destination, artifact) = mount_guide_product(product)?;
        let fragments = if matches!(
            product.destination.as_str(),
            "map/index.html"
                | "verify/index.html"
                | "convert/index.html"
                | "diagrams/index.html"
                | "deployment/index.html"
                | "qualification/index.html"
        ) {
            regen_render::html::fragment_identifiers(
                &product.bytes,
                product.artifact.id(),
                &regen_render::html::ParsePolicy::document_recovery(),
                limits,
                cancellation,
            )?
            .identifiers
        } else {
            Vec::new()
        };
        mounts.push(json!({"relation":"host_mount_same_bytes",
            "original":{"destination":product.destination,"artifact":product.artifact},
            "mounted":{"destination":destination,"artifact":artifact}}));
        entries.push(json!({"destination":destination,"artifact":artifact,"fragments":fragments}));
    }
    // Partial guides omit the exchange panel along with the format matrix.
    let preview;
    if !format_matrix.is_empty() {
        let source = exchange
            .get("regen")
            .ok_or_else(|| Error::missing("review.json"))?;
        let book = diagram::decode(source.as_bytes(), limits, cancellation)?;
        preview = diagram::render_inline_preview(&book, palette, limits, cancellation)?;
        let preview = std::str::from_utf8(&preview)
            .map_err(|error| Error::invalid("docs_landing", error.to_string()))?;
        exchange.insert("preview", preview);
    }
    // The mount bindings are kept with the landing's inputs, beside the
    // guide's records; the page itself links content only.
    external.push("native-inputs/landing/guide-mounts.json".to_owned());
    let mut closure = Closure {
        blobs: Vec::new(),
        total: 0,
    };
    closure.add(
        "landing.html",
        ResourceKind::Template,
        "text/x-tera",
        template.to_vec(),
        limits,
    )?;
    closure.add("landing.json", ResourceKind::Data, "application/json", encode(&json!({"title":"ReGen: document transformation engine",
        "description":"Reproducible transformations between supported formats, with baked-in traceability, coverage, and reversibility assessment.","data":{"showcase":fragment,"format_matrix":format_matrix,"exchange":exchange,"guides":guides,"assembly_links":links,"records":evidence == Records::Complete && !live}}))?, limits)?;
    closure.add(
        "language.json",
        ResourceKind::Data,
        "application/json",
        encode(&json!({}))?,
        limits,
    )?;
    closure.add(
        "shared.json",
        ResourceKind::Data,
        "application/json",
        encode(&json!({"public_url": public_url}))?,
        limits,
    )?;
    // The static declaration names host serving occurrences, not the original
    // unmounted native IDs (which would collide with this root site's outputs).
    closure.add("guide-mounts.json", ResourceKind::Asset, "application/json",
        encode(&json!({"format":"regen.documentation-guide-mounts/1","mount":"guide","entries":mounts}))?, limits)?;
    closure.add(
        "guide-inventory.json",
        ResourceKind::StaticInventory,
        "application/json",
        encode(&json!({"format":"regen.site-static-inventory/1","entries":entries}))?,
        limits,
    )?;
    let id = "documentation-landing-configuration";
    let trusted = std::iter::once(id.to_owned())
        .chain(
            closure
                .blobs
                .iter()
                .filter(|blob| matches!(blob.kind, ResourceKind::Template | ResourceKind::Data))
                .map(|blob| blob.artifact.id().to_owned()),
        )
        .collect::<Vec<_>>();
    let config = encode(
        &json!({"format":"regen.site-config/1","site_id":"regen-documentation-landing",
        "site":{"title":"ReGen","base_url":public_url.unwrap_or("https://example.invalid/regen-documentation/"),"default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],
        "pages":[{"translation_id":"home","language":"en","slug":"","template":"landing.html","data":"landing.json"}],
        "shared":"shared.json","assets":[],"mode":"deployed","external_navigation":external,
        "static_inventory":"guide-inventory.json","trusted_safe_inputs":trusted,"adapted_origins":[]}),
    )?;
    let artifact = ArtifactStorage::capture(
        id,
        "configuration",
        "application/json",
        BindingStorage::new(site::CONFIG_ID, "1.0.0", sha256(site::CONFIG_SCHEMA))?,
        &config,
    )?;
    // The entry page keeps records exactly when the guide it introduces does.
    let configuration = Resource {
        name: "landing-site.json",
        kind: ResourceKind::Data,
        artifact: &artifact,
        bytes: &config,
    };
    let products = match evidence {
        Records::Complete => {
            site::inspect(configuration, &closure.resources(), selection, cancellation)?.products
        }
        Records::None => {
            site::render_with(
                configuration,
                &closure.resources(),
                &site::Generation::site(limits, false),
                cancellation,
            )?
            .products
        }
    };
    if evidence == Records::None {
        return Ok(Landing {
            products,
            inputs: Vec::new(),
        });
    }
    let mut inputs = closure
        .blobs
        .into_iter()
        .map(|blob| {
            (
                format!(
                    "{INPUT_PREFIX}{}{}",
                    blob.name,
                    if blob.kind == ResourceKind::Template {
                        ".txt"
                    } else {
                        ""
                    }
                ),
                blob.bytes,
            )
        })
        .collect::<Vec<_>>();
    inputs.push((format!("{INPUT_PREFIX}site.json"), config));
    Ok(Landing { products, inputs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_mount_preserves_native_bindings_and_root_collision_guard() {
        let limits = Limits::bounded();
        let profile =
            BindingStorage::new("fixture-output-profile", "1.0.0", sha256(b"fixture")).unwrap();
        let mut original_entries = Vec::new();
        let mut mounted_entries = Vec::new();
        for (destination, media, bytes) in [
            ("index.html", "text/html", b"<p>Guide</p>".as_slice()),
            ("regen-site.json", "application/json", b"{}".as_slice()),
            ("sitemap.xml", "application/xml", b"<urlset/>".as_slice()),
        ] {
            let identity = site::artifact_id(destination);
            let product = site::Product {
                destination: destination.into(),
                artifact: ArtifactStorage::capture(
                    &identity,
                    &identity,
                    media,
                    profile.clone(),
                    bytes,
                )
                .unwrap(),
                bytes: bytes.to_vec(),
            };
            let (mounted_destination, mounted) = mount_guide_product(&product).unwrap();
            assert_eq!(mounted_destination, format!("guide/{destination}"));
            assert_eq!(mounted.id(), site::artifact_id(&mounted_destination));
            assert_ne!(mounted.id(), product.artifact.id());
            assert_eq!(mounted.role(), product.artifact.role());
            assert_eq!(mounted.digest(), product.artifact.digest());
            assert_eq!(mounted.len(), product.artifact.len());
            assert_eq!(mounted.media_type(), product.artifact.media_type());
            assert_eq!(mounted.profile(), product.artifact.profile());
            mounted.verify(&product.bytes).unwrap();
            original_entries.push(json!({"destination":mounted_destination,"artifact":product.artifact,"fragments":[]}));
            mounted_entries
                .push(json!({"destination":mounted_destination,"artifact":mounted,"fragments":[]}));
        }
        let config = site::Config::decode(&encode(&json!({
            "format":"regen.site-config/1","site_id":"root-fixture",
            "site":{"title":"Root","base_url":"https://example.invalid/","default_language":"en"},
            "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],
            "pages":[{"translation_id":"home","language":"en","slug":"","template":"root.html","data":"root.json"}],
            "shared":"shared.json","assets":[],"mode":"deployed","static_inventory":"guide-inventory.json",
            "adapted_origins":[]
        })).unwrap(), &limits, &NeverCancel).unwrap();
        for (entries, should_succeed) in [(original_entries, false), (mounted_entries, true)] {
            let mut closure = Closure {
                blobs: Vec::new(),
                total: 0,
            };
            closure
                .add(
                    "guide-inventory.json",
                    ResourceKind::StaticInventory,
                    "application/json",
                    encode(&json!({"format":"regen.site-static-inventory/1","entries":entries}))
                        .unwrap(),
                    &limits,
                )
                .unwrap();
            let result = site::plan_outputs_with(
                &config,
                &closure.resources(),
                &site::Generation::full(&limits),
            );
            if should_succeed {
                assert!(result.is_ok());
            } else {
                assert!(
                    result
                        .unwrap_err()
                        .message
                        .contains("external artifact identity collides with native output")
                );
            }
        }
    }
}
