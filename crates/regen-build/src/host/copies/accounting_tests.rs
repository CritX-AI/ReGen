// SPDX-License-Identifier: Apache-2.0
#![expect(
    unsafe_code,
    reason = "test allocator delegates to System and measures its retained blocks"
)]
use super::{BTreeSet, CopyBinding, InstalledCopy, Slot, accounting, copy_stage_cost};
use crate::{
    DeclarationStorage, PayloadStore,
    host::{EntryKind, FileEntry, entry_binding_strings, tree_entry_cost},
};
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, capacity::SiteCapacity};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};

// Track only the test thread; unrelated tests can allocate concurrently. On
// Linux use the release allocator's usable block size, including rounding.
// Elsewhere the portable observation is the bytes requested from System.
thread_local! { static LIVE: Cell<Option<i128>> = const { Cell::new(None) }; }
struct Retained;
#[global_allocator]
static ALLOCATOR: Retained = Retained;

fn account(pointer: *mut u8, layout: Layout, allocate: bool) {
    if pointer.is_null() {
        return;
    }
    let _ = LIVE.try_with(|tracked| {
        if let Some(live) = tracked.get() {
            #[cfg(target_os = "linux")]
            let size = {
                unsafe extern "C" {
                    fn malloc_usable_size(pointer: *mut std::ffi::c_void) -> usize;
                }
                // SAFETY: the System allocation is live, both after alloc and
                // before dealloc, and Linux System uses the C allocator.
                let size = unsafe { malloc_usable_size(pointer.cast()) };
                size.max(layout.size())
            };
            #[cfg(not(target_os = "linux"))]
            let size = layout.size();
            let size = i128::from(size as u64);
            tracked.set(Some(if allocate { live + size } else { live - size }));
        }
    });
}

// SAFETY: forwards the original layout and pointer to System; observing a
// successful allocation's usable size does not alter its contents or lifetime.
unsafe impl GlobalAlloc for Retained {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplies the GlobalAlloc layout contract.
        let pointer = unsafe { System.alloc(layout) };
        account(pointer, layout, true);
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        account(pointer, layout, false);
        // SAFETY: pointer and layout came from the corresponding System allocation.
        unsafe { System.dealloc(pointer, layout) };
    }
}

struct Measure;
impl Measure {
    fn start() -> Self {
        LIVE.set(Some(0));
        Self
    }

    fn finish(self) -> Result<u64> {
        let retained = LIVE.get().unwrap_or_default();
        drop(self);
        u64::try_from(retained)
            .map_err(|error| Error::invalid("allocator_bytes", error.to_string()))
    }
}
impl Drop for Measure {
    fn drop(&mut self) {
        LIVE.set(None);
    }
}

fn platform_count(count: u64) -> Result<usize> {
    usize::try_from(count).map_err(|error| Error::invalid("fixture_count", error.to_string()))
}

fn path(prefix: &str, index: usize, maximum: usize) -> String {
    let short = format!("{prefix}/{index:07}.html");
    if !index.is_multiple_of(1024) {
        return short;
    }
    // The full count includes both ordinary paths and the 4,096-byte lexical
    // boundary. Common long prefixes exercise the retained path copies without
    // turning the fixture into an independent all-long-path byte-budget test.
    let mut path = String::with_capacity(maximum);
    let padding = maximum - short.len() - 1;
    for i in 0..padding {
        path.push(if i % 256 == 255 { '/' } else { 'p' });
    }
    path.push('/');
    path.push_str(&short);
    path
}

fn route_fields(id: String, path: &str) -> [String; 7] {
    [
        id,
        "en".into(),
        format!("/{path}"),
        path.into(),
        format!("/{path}"),
        format!("https://example.test/{path}"),
        "text/html".into(),
    ]
}

fn retained_population(capacity: SiteCapacity, margin: u64) -> Result<()> {
    let limits = capacity.limits();
    let counts = capacity
        .counts()
        .ok_or_else(|| Error::invalid("fixture_capacity", "expected a v2 site population"))?;
    let generated = platform_count(counts.generated)?;
    let copied = platform_count(counts.copied)?;
    let sources = platform_count(counts.sources)?;
    let maximum_path = platform_count(accounting::MAX_PATH_BYTES)?;
    let digest = "2eac8988b4a43f9cd0555b29edd9ea3db2bb014ff845954a3f9189405cb03f4c";
    let profile = BindingStorage::new("html", "1.0.0", digest)?;
    let store = PayloadStore::memory_bounded(&limits);
    let measure = Measure::start();
    let mut entries = Vec::with_capacity(generated + copied);
    let mut bindings = Vec::with_capacity(copied);
    let mut slots = Vec::with_capacity(copied);
    let mut receipts = Vec::with_capacity(copied);
    let mut reused = BTreeSet::new();
    let mut declarations = Vec::with_capacity(generated);
    let mut producers = std::collections::BTreeMap::new();
    // The public render Route contains these seven owned strings; keeping the
    // layout here avoids making regen-build depend on its renderer consumer.
    let mut routes = Vec::<[String; 7]>::with_capacity(generated);
    let mut payloads = Vec::with_capacity(generated + sources);
    let mut charge = Charges::default();
    for i in 0..generated {
        let path = path("pages", i, maximum_path);
        let id = format!("page-{i}");
        let metadata =
            ArtifactStorage::capture("page", "primary", "text/html", profile.clone(), b"page")?;
        entries.push(FileEntry {
            kind: EntryKind::File,
            path: path.clone(),
            artifact: Some(metadata),
            copy: None,
            identity: None,
            bytes: 4,
            sha256: digest.into(),
        });
        let output = DeclarationStorage::new(&id, "primary", "text/html", profile.clone(), 32)?;
        charge.declarations += output.retained_charge();
        producers.insert(id.clone(), i);
        declarations.push(output);
        let fields = route_fields(id, &path);
        charge.routes += accounting::route_charge(
            size_of::<[String; 7]>() as u64,
            fields.iter().map(|field| field.capacity() as u64).sum(),
        );
        routes.push(fields);
    }
    for i in 0..copied {
        let destination = path("assets", i, maximum_path);
        let resource = path("source", i, maximum_path);
        charge.copies += copy_stage_cost(&resource, &destination);
        let binding = CopyBinding::new(destination.clone(), 1, digest.into(), resource)?;
        entries.push(FileEntry {
            kind: EntryKind::File,
            path: destination.clone(),
            artifact: None,
            copy: Some(binding.clone()),
            identity: None,
            bytes: 1,
            sha256: digest.into(),
        });
        let receipt = InstalledCopy {
            binding: binding.clone(),
            identity: None,
            witnessed: true,
            generated: false,
        };
        slots.push(Slot {
            identity: None,
            installed: Some(receipt.clone()),
            method: None,
            control: false,
            unchanged: false,
        });
        receipts.push(receipt);
        bindings.push(binding);
        reused.insert(destination);
    }
    for _ in 0..generated + sources {
        let (handle, _) = store.begin(&limits)?.finish()?;
        charge.payloads += accounting::payload_handle_charge(size_of_val(&handle) as u64, 0);
        payloads.push(handle);
    }
    charge.tree = entries
        .iter()
        .map(|entry| tree_entry_cost(&entry.path, entry_binding_strings(entry)))
        .sum();
    let retained = measure.finish()?;
    black_box((&entries, &bindings, &slots, &receipts, &reused));
    black_box((&declarations, &producers, &routes, &payloads));
    validate_charges(
        capacity,
        margin,
        [generated, copied, sources],
        retained,
        charge,
    );
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Charges {
    tree: u64,
    copies: u64,
    declarations: u64,
    routes: u64,
    payloads: u64,
}

fn validate_charges(
    capacity: SiteCapacity,
    margin: u64,
    [generated, copied, sources]: [usize; 3],
    retained: u64,
    charge: Charges,
) {
    let limits = capacity.limits();
    for (name, charge, share) in [
        (
            "installed tree",
            charge.tree,
            accounting::tree_share(&limits),
        ),
        (
            "copy receipts",
            charge.copies,
            accounting::copy_receipt_share(&limits),
        ),
        (
            "declarations",
            charge.declarations,
            accounting::declaration_share(&limits),
        ),
        ("routes", charge.routes, accounting::route_share(&limits)),
        (
            "payload handles",
            charge.payloads,
            accounting::payload_handle_share(&limits),
        ),
        (
            "site DAG",
            accounting::dag_admission_charge(1, 0, limits.resources, 1, 0),
            accounting::dag_admission_share(&limits),
        ),
    ] {
        assert!(
            charge * margin <= share,
            "{} {name}: {charge} × {margin} > {share}",
            capacity.id()
        );
    }
    let accounted =
        charge.tree + charge.copies + charge.declarations + charge.routes + charge.payloads;
    eprintln!(
        "{}: {generated} generated, {copied} copied, {sources} source handles; retained {retained} bytes, charged {accounted} bytes",
        capacity.id()
    );
    assert!(
        retained <= accounted,
        "retained {retained} exceeds charged {accounted}"
    );
    if cfg!(all(target_os = "linux", not(debug_assertions))) {
        assert!(
            accounted <= retained * 2,
            "charged {accounted} exceeds 2× retained {retained}"
        );
    }
}

#[test]
fn aggregate_allocator_bounded_v2() -> Result<()> {
    retained_population(SiteCapacity::BoundedV2, 2)
}

#[test]
fn aggregate_allocator_large_v2() -> Result<()> {
    retained_population(SiteCapacity::LargeV2, 1)
}

#[test]
fn v2_resource_closure_keeps_the_digest_beyond_the_v1_byte_bound() -> Result<()> {
    use regen_core::contracts::{
        Digest, Path, Resource, ResourceKind, ResourceSet, ResourceSetFormat, ResourceSetResolution,
    };
    let v1 = SiteCapacity::BoundedV1.limits();
    let v2 = SiteCapacity::BoundedV2.limits();
    let profile = BindingStorage::new("bytes", "1.0.0", crate::PROFILES_SHA256)?;
    let metadata =
        ArtifactStorage::capture("bytes", "data", "application/octet-stream", profile, b"")?;
    let names = (0..768)
        .map(|i| format!("{}{i}", "prefix-part/".repeat(155)))
        .collect::<Vec<_>>();
    let paths = names.iter().map(|name| Path(name)).collect::<Vec<_>>();
    metadata.with_view(|artifact| {
        let resources = paths
            .iter()
            .map(|logical_id| Resource {
                logical_id,
                artifact,
                kind: ResourceKind::Data,
                base: None,
            })
            .collect::<Vec<_>>();
        let refs = resources.iter().collect::<Vec<_>>();
        let mut closure = ResourceSet {
            format: ResourceSetFormat,
            resolution: ResourceSetResolution,
            resources: &refs,
            closure_sha256: &Digest(crate::PROFILES_SHA256),
        };
        let error = crate::resource_closure_bounded(&closure, &v1)
            .err()
            .ok_or_else(|| Error::missing("expected a refusal over one MiB"))?;
        assert!(
            error
                .message
                .contains("resource closure metadata bytes: observed "),
            "{error}"
        );
        assert!(error.message.contains(", allowed 1048576;"), "{error}");
        let digest = crate::resource_closure_bounded(&closure, &v2)?;
        assert_eq!(digest, crate::resource_closure_sha256(&closure)?);
        (_, closure.resources) = refs
            .split_first()
            .ok_or_else(|| Error::missing("fixture resources"))?;
        assert_ne!(digest, crate::resource_closure_bounded(&closure, &v2)?);
        Ok(())
    })
}
