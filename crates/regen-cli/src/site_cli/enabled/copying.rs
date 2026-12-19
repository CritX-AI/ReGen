// SPDX-License-Identifier: Apache-2.0
//! Stage the copies, derive checked assets and address the final bytes before
//! rendering. A private input index and installation inventory let unchanged
//! inputs and outputs be reused without staging another copy.
use super::*;
use build::host::{CopyReport, CopyStage, InputIndex, InstallObservation, InstalledCopy, NoFault};
use regen_core::CopyBinding;
use regen_render::site::{
    AssetAddresses, CopiedFile, Copies, MarkupReader, addressed, asset_group_digest,
    processing::Processing,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod derive;
mod image_batch;
mod images;

/// Where the private state of an output's copies is kept, relative to the root.
fn private(output: &str, name: &str) -> String {
    format!(".regen/cache/site/{output}/{name}")
}
const RECEIPTS: &str = "installed.json";
const INDEX: &str = "inputs.json";
const RECEIPTS_FORMAT: &str = "regen.installed-copies/1";
/// The largest private index or receipt file read back.
const PRIVATE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    key: String,
    copy: InstalledCopy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compaction: Option<derive::Cached>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipts {
    format: String,
    copies: Vec<Receipt>,
    #[serde(default)]
    generated: Vec<InstalledCopy>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    images: images::Records,
}

struct Planned {
    key: String,
    resource: String,
    source: String,
    /// The destination the configuration declares, relative to the mount.
    declared: String,
    media: &'static str,
    asset: bool,
    derive: Option<derive::Attempt>,
}

/// What a build trusted and what it read, as the summary line and `--json` state it.
#[derive(Default, Clone, Copy, Debug, Serialize)]
pub(crate) struct Trust {
    pub(crate) inputs_by_signature: u64,
    pub(crate) inputs_read: u64,
    pub(crate) installed_recognized: u64,
    pub(crate) installed_read: u64,
    pub(crate) cloned: u64,
    pub(crate) streamed: u64,
    pub(crate) kept: u64,
    pub(crate) renamed: u64,
}
impl Trust {
    pub(crate) fn json(&self) -> Value {
        json!({"inputs":{"by_signature":self.inputs_by_signature,"read":self.inputs_read},
            "installed":{"recognized":self.installed_recognized,"read":self.installed_read},
            "copies":{"cloned":self.cloned,"streamed":self.streamed,"kept":self.kept,"renamed":self.renamed}})
    }
    pub(crate) fn line(&self) -> String {
        format!(
            "Inputs: {} taken by signature, {} read. Installed files: {} recognized by identity, {} read. Copies: {} cloned, {} streamed, {} kept, {} renamed.",
            self.inputs_by_signature,
            self.inputs_read,
            self.installed_recognized,
            self.installed_read,
            self.cloned,
            self.streamed,
            self.kept,
            self.renamed
        )
    }
    /// The summary line of a build's `trust` record, as `--json` gives it.
    pub(crate) fn line_of(value: &Value) -> Option<String> {
        let n = |pointer: &str| value.pointer(pointer).and_then(Value::as_u64);
        Some(
            Self {
                inputs_by_signature: n("/inputs/by_signature")?,
                inputs_read: n("/inputs/read")?,
                installed_recognized: n("/installed/recognized")?,
                installed_read: n("/installed/read")?,
                cloned: n("/copies/cloned")?,
                streamed: n("/copies/streamed")?,
                kept: n("/copies/kept")?,
                renamed: n("/copies/renamed")?,
            }
            .line(),
        )
    }
    fn report(&mut self, report: &CopyReport) {
        self.installed_recognized = report.recognized;
        self.installed_read = report.read;
        self.cloned = report.cloned;
        self.streamed = report.streamed;
        self.kept = report.kept;
        self.renamed = report.renamed;
    }
}

pub(crate) struct Options<'a> {
    pub(crate) components: &'a components::Plan,
    pub(crate) verify: bool,
    pub(crate) complete: bool,
    pub(crate) package: &'a str,
}

/// The staged copies of one build, from staging to their installation.
pub(crate) struct Copier<'r> {
    root: &'r HostRoot,
    output: String,
    stage: CopyStage<'r>,
    planned: Vec<Planned>,
    previous: Vec<CopyBinding>,
    index: InputIndex,
    pub(crate) trust: Trust,
    pub(crate) processing: Processing,
    pub(crate) whitespace_guard: Option<(String, usize)>,
    assets: Vec<CopiedFile>,
    files: Vec<CopiedFile>,
    images: images::Images,
    asset_root: String,
    input_bindings: Vec<CopyBinding>,
    markup_slots: BTreeMap<String, usize>,
}

impl<'r> Copier<'r> {
    pub(crate) fn remaining_limits(&self) -> Limits {
        self.stage.remaining_limits()
    }

    pub(crate) fn page_store(&mut self, limits: &Limits) -> Result<Option<build::PayloadStore>> {
        self.stage
            .generated_store(limits, regen_core::ByteLedger::new(limits.spool_bytes))
    }

    pub(crate) fn stage_sitemap(
        &mut self,
        product: &site::Product,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<()> {
        self.stage
            .stage_control_bytes(&product.destination, &product.bytes, cancel)
    }

    /// Keep the output lock and inventory even when the last copy was removed.
    pub(crate) fn stage(
        root: &'r HostRoot,
        args: &Args,
        config: &Config,
        limits: &Limits,
        options: Options<'_>,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<Self> {
        let Options {
            components,
            verify,
            complete,
            package,
        } = options;
        regen_render::site::check_files(config)?;
        site_accounting::admit_count(
            "copied site files (assets and exact files)",
            (config.assets.len() + config.files.len()) as u64,
            limits,
            site_accounting::copy_count,
        )?;
        if !config.minify.disabled() || !config.images.is_empty() {
            site::check_processing_destinations(config, limits)?;
        }
        let helper = (!config.images.is_empty())
            .then(image_batch::Helper::load)
            .transpose()?;
        let output = args.get("--output")?;
        let mut planned = Vec::with_capacity(config.assets.len() + config.files.len());
        let entries = config
            .assets
            .iter()
            .map(|a| (true, &a.resource, &a.destination))
            .chain(
                config
                    .files
                    .iter()
                    .map(|f| (false, &f.resource, &f.destination)),
            );
        let mut receipt_storage = 0u64;
        for (asset, resource, declared) in entries {
            let source = source_path(args, resource)?;
            if delivery::private_path(&source) {
                return Err(Error::invalid(
                    "site_resource",
                    "private .regen state is not a site resource",
                ));
            }
            simple::protect_sources(
                Some(args.root_path()),
                output,
                std::iter::once(source.as_str()),
            )?;
            let plan = Planned {
                key: format!(
                    "{}\0{resource}\0{declared}",
                    if asset { "asset" } else { "file" }
                ),
                resource: resource.clone(),
                source,
                declared: declared.clone(),
                media: asset_media(declared),
                asset,
                derive: None,
            };
            let strings = [&plan.key, &plan.resource, &plan.source, &plan.declared]
                .into_iter()
                .map(|s| s.capacity() as u64)
                .sum();
            charge_receipt(
                &mut receipt_storage,
                size_of::<Planned>() as u64,
                strings,
                limits,
            )?;
            planned.push(plan);
        }
        let mut stage = root.stage_copies(output, limits)?;
        if verify {
            stage.verify_all()?;
        }
        let derive_assets = config.minify.css || config.minify.js || helper.is_some();
        let (receipts, previous, prior_images, witnessed) =
            load_receipts(root, output, &mut stage, derive_assets);
        let reuse = derive::Reuse {
            root,
            output,
            limits,
            complete,
            verify,
            witnessed,
        };
        let mut index = if verify {
            InputIndex::empty()
        } else {
            root.load_input_index(&private(output, INDEX), PRIVATE_BYTES)
        };
        let mut trust = Trust::default();
        let by_key: BTreeMap<_, _> = receipts.iter().map(|r| (r.key.as_str(), r)).collect();
        let by_resource: BTreeMap<_, _> = by_key
            .values()
            .filter(|r| !r.key.starts_with(derive::PREFIX))
            .map(|&r| (r.copy.binding().resource.as_str(), r))
            .collect();
        let have_derived =
            derive_assets && receipts.iter().any(|r| r.key.starts_with(derive::PREFIX));
        for plan in &mut planned {
            let destination = mounted(config, &plan.declared);
            let language = if components.assets.contains_key(&plan.resource)
                && plan.resource.contains("/notices/")
            {
                None
            } else {
                derive::selected(plan, &config.minify)
            };
            if let Some(bytes) = components
                .assets
                .get(&plan.resource)
                .or_else(|| args.rendering.staged.files.get(&plan.source))
            {
                let binding = stage.stage_stream(
                    &plan.resource,
                    &destination,
                    Some(bytes.len() as u64),
                    cancel,
                    |writer| {
                        writer
                            .write_all(bytes)
                            .map_err(|e| Error::invalid("component_stage", e.to_string()))
                    },
                )?;
                plan.derive = language.map(|language| {
                    derive::Attempt::new(
                        language,
                        binding.length,
                        &binding.sha256,
                        package,
                        &destination,
                    )
                });
                trust.inputs_read += 1;
                continue;
            }
            let named = |error: Error| {
                Error::new(
                    error.disposition,
                    error.code,
                    format!(
                        "site resource {:?} at {:?}: {}; supply --source {}=FILE (FILE is root-relative)",
                        plan.resource, plan.source, error.message, plan.resource
                    ),
                )
            };
            let receipt = by_key
                .get(plan.key.as_str())
                .copied()
                .or_else(|| by_resource.get(plan.resource.as_str()).copied());
            let mut known = if verify {
                None
            } else {
                root.indexed_input(&index, &plan.source).map_err(named)?
            };
            let mut read = false;
            if verify
                || (known.is_none() && (receipt.is_some() || language.is_some() && have_derived))
            {
                let (length, sha256, signature) =
                    root.hash_input(&plan.source, cancel).map_err(named)?;
                index.record(&plan.source, signature, &sha256);
                known = Some((length, sha256));
                read = true;
            }
            if let Some((length, sha256)) = &known {
                let mut attempt = language.map(|language| {
                    derive::Attempt::new(language, *length, sha256, package, &destination)
                });
                let derived = attempt.as_ref().and_then(|attempt| {
                    by_key.get(attempt.installed_key()).copied().filter(|r| {
                        r.copy.binding().resource == plan.resource
                            && attempt.usable(r, &plan.source, &reuse)
                    })
                });
                let source = receipt.filter(|r| {
                    let binding = r.copy.binding();
                    binding.length == *length
                        && binding.sha256 == *sha256
                        && binding.resource == plan.resource
                });
                let mut installed = false;
                for prior in derived.into_iter().chain(source) {
                    if stage.stage_installed(&prior.copy, cancel)? {
                        if let Some(attempt) = &mut attempt {
                            attempt.reuse(prior, &reuse);
                        }
                        installed = true;
                        break;
                    }
                }
                if installed {
                    if read {
                        trust.inputs_read += 1;
                    } else {
                        trust.inputs_by_signature += 1;
                    }
                    plan.derive = attempt;
                    continue;
                }
            }
            let (binding, signature) = stage
                .stage_file_observed(&plan.source, &plan.resource, &destination, cancel)
                .map_err(named)?;
            index.record(&plan.source, signature, &binding.sha256);
            plan.derive = language.map(|language| {
                derive::Attempt::new(
                    language,
                    binding.length,
                    &binding.sha256,
                    package,
                    &destination,
                )
            });
            trust.inputs_read += 1;
        }
        let plain_slots = planned.len();
        let mut processing = Processing::default();
        let mut input_bindings = Vec::new();
        let images = if let Some(helper) = helper {
            images::Build {
                args,
                reuse: &reuse,
                stage: &mut stage,
                index: &mut index,
                trust: &mut trust,
                processing: &mut processing,
                inputs: &mut input_bindings,
                planned: &mut planned,
                receipts: &by_key,
                cancel,
            }
            .run(&helper, &config.images, prior_images)?
        } else {
            images::Images::default()
        };
        let mut guard = None;
        if !config.minify.disabled() {
            for (slot, plan) in planned.iter_mut().enumerate() {
                let scan =
                    config.minify.html && guard.is_none() && plan.asset && plan.media == "text/css";
                let offset = if let Some(attempt) = &mut plan.derive {
                    attempt.run(&mut stage, slot, limits, complete, scan, cancel)?
                } else if scan {
                    derive::guard(&stage, slot, limits.memory_bytes / 8)?
                } else {
                    None
                };
                if let Some(offset) = offset {
                    guard = Some((slot, offset));
                }
            }
        }
        // Content addresses name the group by its staged bytes; stable
        // addresses compute no group hash at all.
        let digest = (config.asset_addresses == AssetAddresses::Content).then(|| {
            let entries: Vec<_> = planned
                .iter()
                .zip(stage.bindings())
                .filter(|(plan, _)| plan.asset)
                .map(|(plan, b)| (plan.declared.as_str(), b.length, b.sha256.as_str()))
                .collect();
            asset_group_digest(&entries)
        });
        let mut assets = Vec::new();
        let mut files = Vec::new();
        let mut whitespace_guard = None;
        let mut markup_slots = BTreeMap::new();
        for (slot, plan) in planned.iter().enumerate() {
            let destination = if plan.asset {
                mounted(config, &addressed(&plan.declared, digest.as_deref()))
            } else {
                mounted(config, &plan.declared)
            };
            if stage
                .bindings()
                .get(slot)
                .is_some_and(|b| b.destination != destination)
            {
                stage.retarget(slot, &destination)?;
            }
            let binding = stage
                .bindings()
                .get(slot)
                .ok_or_else(|| Error::missing("staged copy"))?;
            if let Some(attempt) = &plan.derive {
                attempt.observe(binding, complete, &mut processing);
            }
            // The component plan binds the original files, before Sass or asset derivation.
            if verify
                && slot < plain_slots
                && !components.assets.contains_key(&plan.resource)
                && !args.rendering.staged.files.contains_key(&plan.source)
            {
                let mut input = binding.clone();
                if let Some(attempt) = &plan.derive {
                    input.length = attempt.input.bytes;
                    input.sha256.clone_from(&attempt.input.sha256);
                }
                input_bindings.push(input);
            }
            if let Some((guard_slot, offset)) = guard
                && guard_slot == slot
            {
                whitespace_guard = Some((destination.clone(), offset));
            }
            if slot >= plain_slots {
                continue;
            }
            let copied = CopiedFile {
                resource: plan.resource.clone(),
                destination,
                media_type: plan.media.to_owned(),
                length: binding.length,
                sha256: binding.sha256.clone(),
            };
            let mut strings: u64 = [
                &copied.resource,
                &copied.destination,
                &copied.media_type,
                &copied.sha256,
            ]
            .into_iter()
            .map(|s| s.capacity() as u64)
            .sum();
            let mut fixed = size_of::<CopiedFile>() as u64;
            if matches!(plan.media, "text/html" | "image/svg+xml") {
                markup_slots.insert(copied.destination.clone(), slot);
                fixed += size_of::<(String, usize)>() as u64;
                strings += copied.destination.len() as u64;
            }
            charge_receipt(&mut receipt_storage, fixed, strings, limits)?;
            if plan.asset {
                assets.push(copied);
            } else {
                files.push(copied);
            }
        }
        if derive_assets
            && let Some(digest) = images::witness(
                derive::witness(planned.iter().zip(stage.bindings()).filter_map(
                    |(plan, binding)| plan.derive.as_ref()?.witness(&plan.key, binding),
                )),
                &images.records,
            )
        {
            stage.bind_derivations(digest);
        }
        let current: BTreeSet<&str> = planned.iter().map(|p| p.source.as_str()).collect();
        index.retain(|source| current.contains(source));
        Ok(Self {
            root,
            output: output.to_owned(),
            stage,
            planned,
            previous,
            index,
            trust,
            processing,
            whitespace_guard,
            assets,
            files,
            images,
            asset_root: mounted(config, &addressed("assets/", digest.as_deref())),
            input_bindings,
            markup_slots,
        })
    }

    /// Move the renderer's copy inventory out of the stage once.
    pub(crate) fn take_copy_data(&mut self) -> CopyData {
        CopyData {
            assets: std::mem::take(&mut self.assets),
            files: std::mem::take(&mut self.files),
            asset_root: std::mem::take(&mut self.asset_root),
            images: std::mem::take(&mut self.images.context),
            whitespace_guard: self.whitespace_guard.take(),
        }
    }

    /// Reads the bound delivered bytes for a copied fragment.
    pub(crate) fn reader(&self) -> impl Fn(&CopiedFile, u64) -> Result<Vec<u8>> + '_ {
        move |copied, maximum| {
            let slot = self
                .markup_slots
                .get(&copied.destination)
                .ok_or_else(|| Error::missing("staged markup"))?;
            self.stage.read_slot(*slot, maximum)
        }
    }

    /// The copy bindings of this build, in staging order: what a record binds.
    pub(crate) fn bindings(&self) -> &[CopyBinding] {
        self.stage.bindings()
    }

    /// Original resource bindings for a verifying build's evidence.
    pub(crate) fn input_bindings(&self) -> &[CopyBinding] {
        &self.input_bindings
    }

    /// Install the generated output with the staged copies, under the stage's
    /// lock, verified once. After a synchronized success the receipts and the
    /// input index are kept for the next build; a failure to keep them only
    /// means the next build reads its copies again.
    pub(crate) fn install(
        self,
        generation: &build::AcceptedGeneration,
        destinations: &[(String, String)],
    ) -> (Result<InstallObservation>, Trust) {
        let Self {
            root,
            output,
            stage,
            planned,
            images,
            previous,
            index,
            mut trust,
            ..
        } = self;
        let result =
            stage.install_and_clean(generation, destinations, &previous, &NeverCancel, &NoFault);
        let observation = match result {
            Ok((observation, report)) => {
                trust.report(&report);
                if observation.synchronized
                    && observation.recovery.is_none()
                    && !(planned.is_empty() && previous.is_empty() && report.generated.is_empty())
                {
                    let kept = save_receipts(root, &output, planned, report, images.records)
                        .and_then(|()| root.save_input_index(&private(&output, INDEX), &index));
                    if let Err(error) = kept {
                        notice!(
                            "regen: warning: the site was installed; its copy receipts could not be kept ({}), so the next build reads its copies again",
                            error.diagnostic()
                        );
                    }
                }
                Ok(observation)
            }
            Err(error) => Err(error),
        };
        (observation, trust)
    }
}

pub(crate) struct CopyData {
    assets: Vec<CopiedFile>,
    files: Vec<CopiedFile>,
    asset_root: String,
    images: BTreeMap<String, Vec<site::CopiedImage>>,
    whitespace_guard: Option<(String, usize)>,
}

impl CopyData {
    pub(crate) fn with_markup<'a>(self, markup: &'a MarkupReader<'a>) -> Copies<'a> {
        Copies {
            assets: self.assets,
            files: self.files,
            asset_root: self.asset_root,
            images: self.images,
            markup,
            whitespace_guard: self.whitespace_guard,
        }
    }
}

fn charge_receipt(total: &mut u64, fixed: u64, strings: u64, limits: &Limits) -> Result<()> {
    *total = total.saturating_add(site_accounting::copy_receipt_charge(fixed, strings));
    let allowed = site_accounting::copy_receipt_share(limits);
    if *total > allowed {
        return Err(Error::limit(format!(
            "site copy receipt metadata: observed {} bytes, allowed {allowed} bytes; shorten copy paths or split the site; {}",
            *total,
            regen_core::capacity::admitting(limits, |l| *total
                <= site_accounting::copy_receipt_share(l)),
        )));
    }
    Ok(())
}

fn mounted(config: &Config, path: &str) -> String {
    if config.mount.is_empty() {
        path.to_owned()
    } else {
        format!("{}/{path}", config.mount)
    }
}

/// The receipts of the last synchronized installation by key, and their
/// bindings. A missing or damaged file gives none: the copies are then
/// staged from their sources, never refused.
fn load_receipts(
    root: &HostRoot,
    output: &str,
    stage: &mut CopyStage<'_>,
    derive_assets: bool,
) -> (Vec<Receipt>, Vec<CopyBinding>, images::Records, bool) {
    let loaded = root
        .capture(&private(output, RECEIPTS), PRIVATE_BYTES)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Receipts>(&bytes).ok())
        .filter(|r| {
            r.format == RECEIPTS_FORMAT
                && r.copies.iter().all(|c| c.copy.binding().validate().is_ok())
        });
    let Some(mut receipts) = loaded else {
        return (Vec::new(), Vec::new(), BTreeMap::new(), false);
    };
    let derivations = derive_assets
        .then(|| {
            images::witness(
                derive::witness(receipts.copies.iter().filter_map(|r| {
                    Some((r.compaction.as_ref()?, r.key.as_str(), r.copy.binding()))
                })),
                &receipts.images,
            )
        })
        .flatten();
    let witnessed = stage.witness_inventory_with_derivations(
        receipts
            .copies
            .iter_mut()
            .map(|r| &mut r.copy)
            .chain(&mut receipts.generated),
        derivations,
    ) && derivations.is_some();
    let previous = receipts
        .copies
        .iter()
        .map(|r| r.copy.binding().clone())
        .collect();
    (receipts.copies, previous, receipts.images, witnessed)
}

fn save_receipts(
    root: &HostRoot,
    output: &str,
    planned: Vec<Planned>,
    report: CopyReport,
    images: images::Records,
) -> Result<()> {
    if planned.len() != report.installed.len() {
        return root.remove_private(&private(output, RECEIPTS));
    }
    let receipts = Receipts {
        format: RECEIPTS_FORMAT.into(),
        generated: report.generated,
        images,
        copies: planned
            .into_iter()
            .zip(report.installed)
            .map(|(plan, copy)| match plan.derive {
                Some(attempt) => attempt.receipt(plan.key, copy),
                None => Receipt {
                    key: plan.key,
                    copy,
                    compaction: None,
                },
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&receipts)
        .map_err(|e| Error::invalid("copy_receipts", e.to_string()))?;
    root.write_private(&private(output, RECEIPTS), &bytes)
}
