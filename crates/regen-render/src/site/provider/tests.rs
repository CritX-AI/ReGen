// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::{BorrowedReader, NeverCancel, contracts as c};

const PAGE: &[u8] = b"<!doctype html><html><head><title>x</title></head><body></body></html>";
const CONFIG: &[u8] = br#"{"format":"regen.site-config/1","site_id":"sample","site":{"title":"Sample","base_url":"https://example.org","default_language":"en"},"languages":[{"code":"en","name":"English","direction":"ltr","data":"values.json"}],"pages":[{"language":"en","translation_id":"home","slug":"","template":"page.html","data":"values.json"},{"language":"en","translation_id":"second","slug":"second","template":"page.html","data":"values.json"}],"shared":"values.json","assets":[],"mode":"deployed","adapted_origins":[]}"#;

fn declarations() -> Result<Vec<regen_build::DeclarationStorage>> {
    let config = Config::decode(CONFIG, &Limits::bounded(), &NeverCancel)?;
    plan_outputs(&config, &[], &Limits::bounded())?
        .into_iter()
        .map(|planned| {
            regen_build::DeclarationStorage::new(
                &planned.id,
                &planned.id,
                &planned.media_type,
                planned.profile,
                65536,
            )
        })
        .collect()
}

fn policy<'a>(
    op: &'a c::OperationBinding<'a>,
    eq: &'a c::EquivalencePolicy<'a>,
) -> c::EvaluationPolicy<'a> {
    c::EvaluationPolicy {
        dimensions: &[],
        equivalence: eq,
        inverse_mode: &c::InverseMode::PrimaryOutputOnly,
        inverse: None,
        comparator: None,
        extractor: op,
        expected_relation: None,
        isolation: c::EvaluationPolicyIsolation::TrustedInProcess,
        payload_disclosure_required: &Bool(false),
    }
}

fn equivalence<'a>(binding: &'a c::Binding<'a>) -> c::EquivalencePolicy<'a> {
    c::EquivalencePolicy {
        id: binding,
        object_order: c::EquivalencePolicyObjectOrder::Significant,
        number: c::EquivalencePolicyNumber::ExactValue,
        negative_zero: c::EquivalencePolicyNegativeZero::Distinct,
        nan: c::EquivalencePolicyNan::Unsupported,
        unicode: c::EquivalencePolicyUnicode,
        absence: c::EquivalencePolicyAbsence,
        record_order: c::EquivalencePolicyRecordOrder,
        multiplicity: c::EquivalencePolicyMultiplicity,
        trivia: c::EquivalencePolicyTrivia::Significant,
        datetime: c::EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}

fn operands(
    parse: bool,
    mode: &str,
    page: &[u8],
    roles: &[&str],
) -> Result<Vec<(ArtifactStorage, Vec<u8>)>> {
    let html = page_profile(HTML)?;
    let config = serde_json::to_vec(&serde_json::json!({"format":"regen.parse-config/1", "mode":mode,"profile":html,"frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).map_err(|e| invalid(e.to_string()))?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES),
    )?;
    let mut blobs = Vec::new();
    let mut add = |id: &str, role: &str, media: &str, profile, bytes: &[u8]| -> Result<()> {
        blobs.push((
            ArtifactStorage::capture(id, role, media, profile, bytes)?,
            bytes.to_vec(),
        ));
        Ok(())
    };
    add(
        "config",
        "config",
        "application/json",
        common.clone(),
        if parse { &config } else { CONFIG },
    )?;
    let page_id = artifact_id("index.html");
    add(&page_id, &page_id, HTML, html, page)?;
    add(
        "values.json",
        "data",
        "application/json",
        json_profile()?,
        br#"{"title":"t","description":""}"#,
    )?;
    add(
        "page.html",
        "template",
        "text/x-tera",
        BindingStorage::new("tera-pinned-renderer", "1.0.0", profiles_digest())?,
        PAGE,
    )?;
    add(
        "evidence",
        "site-evidence",
        "application/json",
        json_profile()?,
        br#""none""#,
    )?;
    let schemas: &[&[u8]] = &[
        CONFIG_SCHEMA,
        RESULT_SCHEMA,
        STATIC_INVENTORY_SCHEMA,
        crate::provider::CONFIG_SCHEMA,
        crate::provider::RESULT_SCHEMA,
    ];
    for (i, bytes) in schemas.iter().enumerate() {
        add(
            &format!("schema-{i}"),
            "schema",
            "application/json",
            common.clone(),
            bytes,
        )?;
    }
    let mut table = Vec::new();
    for declaration in declarations()? {
        serde_json::to_writer(&mut table, &declaration).map_err(|e| invalid(e.to_string()))?;
        table.push(b'\n');
    }
    let roles = if roles.is_empty() {
        &["output-declaration-table"][..]
    } else {
        roles
    };
    for (i, role) in roles.iter().enumerate() {
        add(
            &format!("declaration-{i}"),
            role,
            if *role == "output-declaration-table" {
                "application/x-ndjson"
            } else {
                "application/json"
            },
            common.clone(),
            &table,
        )?;
    }
    Ok(blobs)
}

fn with_resources(
    rest: &[c::ArtifactRef<'_>],
    run: impl FnOnce(&c::ResourceSet<'_>) -> Result<()>,
) -> Result<()> {
    let names: Vec<_> = rest.iter().map(|a| c::Path(a.id.0)).collect();
    let resources: Vec<_> = names
        .iter()
        .zip(rest)
        .map(|(name, a)| c::Resource {
            logical_id: name,
            artifact: a,
            base: None,
            kind: if a.role.0 == "schema" {
                c::ResourceKind::Schema
            } else if a.role.0 == "template" {
                c::ResourceKind::Template
            } else {
                c::ResourceKind::Data
            },
        })
        .collect();
    let members: Vec<_> = resources.iter().collect();
    let set = c::ResourceSet {
        format: c::ResourceSetFormat,
        resolution: c::ResourceSetResolution,
        resources: &members,
        closure_sha256: &Digest("closure"),
    };
    let closure = regen_build::resource_closure_sha256(&set)?;
    let set = c::ResourceSet {
        closure_sha256: &Digest(&closure),
        ..set
    };
    run(&set)
}

fn call(
    provider: &SiteProvider<'_>,
    operation: Operation,
    mode: &str,
    page: &[u8],
    roles: &[&str],
) -> Result<()> {
    let limits = Limits::bounded();
    let descriptor = provider
        .descriptor
        .operations
        .iter()
        .find(|op| *op.operation == operation)
        .ok_or_else(|| Error::missing("test operation"))?;
    let blobs = operands(operation == Operation::Parse, mode, page, roles)?;
    let parse = operation == Operation::Parse;
    let profile = if parse {
        page_profile(HTML)?
    } else {
        profile()?
    };
    let mut reader = BorrowedReader::default();
    for (metadata, bytes) in &blobs {
        reader.insert(metadata, bytes)?;
    }
    let refs: Vec<_> = blobs.iter().map(|(metadata, _)| metadata).collect();
    regen_core::with_artifact_views(&refs, |views| {
        profile.with_view(|binding| {
            let [config, page, rest @ ..] = views else {
                return Err(invalid("test operands"));
            };
            with_resources(rest, |set| {
                let implementation = c::Implementation {
                    adapter_id: provider.descriptor.id,
                    version: provider.descriptor.version,
                    package_sha256: provider.descriptor.package_sha256,
                    descriptor_sha256: provider.descriptor.package_sha256,
                    runtime_closure: &c::ByteBinding {
                        sha256: provider.descriptor.package_sha256,
                        bytes: 0,
                    },
                };
                let op = c::OperationBinding {
                    implementation: &implementation,
                    operation: &operation,
                    config: &c::BoundDocument {
                        artifact: config,
                        schema: descriptor.config_schema,
                    },
                    profile: binding,
                };
                let eq = equivalence(binding);
                let evaluation = policy(&op, &eq);
                let input = [page];
                let invocation = c::Invocation {
                    format: c::InvocationFormat,
                    contract_major: c::InvocationContractMajor,
                    contract_minor: c::InvocationContractMinor,
                    request_id: &Id("request"),
                    operation: &op,
                    resources: set,
                    inputs: if parse { &input } else { &[] },
                    expected_outputs: &[],
                    evaluation: &evaluation,
                    limits: &limits,
                };
                let context = InvocationContext {
                    invocation: &invocation,
                    reader: &reader,
                    cancellation: &NeverCancel,
                };
                let declarations = if parse { Vec::new() } else { declarations()? };
                let mut sink = regen_build::StagingSink::new(&declarations, &limits)?;
                provider.execute(&context, &mut sink)?;
                if !parse {
                    let accepted = sink.finish("request")?;
                    let page = accepted
                        .get(&artifact_id("index.html"))
                        .ok_or_else(|| Error::missing("installed page"))?;
                    assert_eq!(page.metadata.digest(), regen_core::sha256(PAGE));
                }
                Ok(())
            })
        })
    })
}

#[test]
fn direct_operations_check_exclusivity_parse_mode_and_failed_render_scope() -> Result<()> {
    with_descriptor(
        &regen_core::sha256(b"test package"),
        &[],
        |descriptor| -> Result<()> {
            let provider = SiteProvider::new(descriptor)?;
            let render = || call(&provider, Operation::Render, "strict", PAGE, &[]);
            let count = || {
                provider.checked.borrow().as_ref().map(|checks| {
                    checks
                        .pages
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .len()
                })
            };
            parallel::TEST_WORKERS.set(Some(2));
            let result = render();
            parallel::TEST_WORKERS.set(None);
            result?;
            assert_eq!(count(), Some(2));
            collection_tests::COUNTS.take();
            call(&provider, Operation::Parse, "recovery_preview", PAGE, &[])?;
            assert_eq!(count(), Some(2));
            assert_eq!(collection_tests::COUNTS.take().html_reparses, 1);
            call(&provider, Operation::Parse, "strict", PAGE, &[])?;
            assert_eq!(count(), Some(1));
            assert_eq!(collection_tests::COUNTS.take().html_reparses, 0);
            assert!(call(&provider, Operation::Parse, "strict", b"<p>no doctype", &[]).is_err());
            for second in ["output-declaration", "output-declaration-table"] {
                render()?;
                let error = call(
                    &provider,
                    Operation::Render,
                    "strict",
                    PAGE,
                    &["output-declaration-table", second],
                )
                .err()
                .ok_or_else(|| invalid("accepted conflicting declarations"))?;
                assert!(error.message.contains("never both"), "{error}");
                assert_eq!(count(), None);
            }
            Ok(())
        },
    )?
}
