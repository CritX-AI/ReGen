// SPDX-License-Identifier: Apache-2.0
//! What the JSON, YAML and TOML readers request from the allocator while they
//! parse, counted by a global allocator on the parsing thread, against the
//! memory budget they were given. Each reader charges the input it borrows
//! first, so whatever it allocates must fit in the rest: a parse that succeeds
//! or refuses under a budget of `m` bytes allocated at most `m` minus the
//! input's length. A passing test describes these shapes, not every document.
use regen_core::contracts::{Disposition, Limits};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    fmt::Write as _,
};

/// Counts the requested bytes (`Layout::size`) live on each thread and their
/// peak. Allocator metadata, alignment padding and RSS are not counted. The
/// default `realloc` allocates, copies and frees, so a reallocation holds both
/// buffers at its peak, as the readers' charges assume.
struct Counting;
thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    #[cfg(debug_assertions)]
    static ADMISSION: Cell<Option<(isize, u64)>> = const { Cell::new(None) };
}
fn add(bytes: usize) {
    let bytes = isize::try_from(bytes).unwrap_or(isize::MAX);
    let _ = LIVE.try_with(|live| {
        let now = live.get().saturating_add(bytes);
        live.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
        #[cfg(debug_assertions)]
        let _ = ADMISSION.try_with(|sample| {
            if let Some((base, gap)) = sample.get() {
                let live = u64::try_from(now - base).unwrap_or(0);
                sample.set(Some((
                    base,
                    gap.max(live.saturating_sub(regen_formats::source::last_budget_charge())),
                )));
            }
        });
    });
}
fn subtract(bytes: usize) {
    let bytes = isize::try_from(bytes).unwrap_or(isize::MAX);
    let _ = LIVE.try_with(|live| live.set(live.get().saturating_sub(bytes)));
}
#[expect(
    unsafe_code,
    reason = "J-TEST: measure the readers' peak live allocations without changing their allocator semantics"
)]
// SAFETY: every call is forwarded unchanged to `System`; only counters change.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the caller's valid layout to the system allocator.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the caller's valid layout to the system allocator.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: free the original system allocation with its original layout.
        unsafe { System.dealloc(pointer, layout) };
        subtract(layout.size());
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most bytes `run` held at once on this thread above what it began with,
/// and what it held when it returned (its result included).
fn peak<T>(run: impl FnOnce() -> T) -> (u64, u64, T) {
    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let value = run();
    let held = LIVE.with(Cell::get) - start;
    (
        u64::try_from(PEAK.with(Cell::get) - start).unwrap_or(0),
        u64::try_from(held).unwrap_or(0),
        value,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Json,
    Yaml,
    Toml,
}
/// Parse and drop, as the plain path's format check does; the error's disposition where it refuses.
fn parse(format: Format, bytes: &[u8], limits: &Limits) -> Result<(), Disposition> {
    let result = match format {
        Format::Json => regen_formats::json::Document::parse(bytes, limits).map(drop),
        Format::Yaml => regen_formats::yaml::Document::parse(bytes, limits).map(drop),
        Format::Toml => regen_formats::toml::Document::parse(bytes, limits).map(drop),
    };
    result.map_err(|error| error.disposition)
}
fn plain() -> Limits {
    Limits::bounded().without_unit_ceiling()
}

/// The generator's record (`examples/transformations/scale_inputs.py`): an
/// identifier, a module, a text (every 31st long), a priority, links, a
/// nested sample of `depth` levels, a flag and a reading.
struct Record {
    id: String,
    module: usize,
    text: String,
    priority: usize,
    verifies: Vec<String>,
    value: usize,
    valid: bool,
    reading: f64,
}
fn records(count: usize) -> impl Iterator<Item = Record> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    (0..count).map(move |i| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let value = usize::try_from(state % 1000).unwrap_or(0);
        let mut text = format!(
            "Module {}, channel Δ{}: verify the sensor output at {value} °C.",
            i / 50,
            value % 13
        );
        if i % 31 == 0 {
            text.push_str(&" Repeat the calibration with the reference load connected.".repeat(16));
        }
        Record {
            id: format!("R{i:07}"),
            module: i / 50,
            text,
            priority: value % 10,
            verifies: [1, 13]
                .iter()
                .filter(|step| i >= **step)
                .map(|step| format!("R{:07}", i - step))
                .collect(),
            value,
            valid: value % 7 != 0,
            reading: f64::from(u32::try_from(value).unwrap_or(0)) / 4.0,
        }
    })
}
fn json_records(count: usize, depth: usize) -> Vec<u8> {
    let mut out = String::from("{\"module\":{\"requirements\":[");
    for (i, r) in records(count).enumerate() {
        let verifies: Vec<String> = r.verifies.iter().map(|v| format!("\"{v}\"")).collect();
        let _ = writeln!(
            out,
            "{}{{\"id\":\"{}\",\"module\":{},\"text\":\"{}\",\"priority\":{},\"verifies\":[{}],\"samples\":{}{}{},\"valid\":{},\"reading\":{}}}",
            if i > 0 { "," } else { "" },
            r.id,
            r.module,
            r.text,
            r.priority,
            verifies.join(","),
            "[".repeat(depth),
            r.value,
            "]".repeat(depth),
            r.valid,
            r.reading
        );
    }
    out.push_str("]}}\n");
    out.into_bytes()
}
fn yaml_records(count: usize, depth: usize) -> Vec<u8> {
    let mut out = String::from("module:\n  requirements:\n");
    for r in records(count) {
        let verifies = if r.verifies.is_empty() {
            "verifies: []".to_owned()
        } else {
            let mut list = String::from("verifies:");
            for v in &r.verifies {
                let _ = write!(list, "\n        - {v}");
            }
            list
        };
        let _ = write!(
            out,
            "    - id: {}\n      module: {}\n      text: |-\n        {}\n      priority: {}\n      {verifies}\n      samples:\n        {}{}\n      valid: {}\n      reading: {}\n",
            r.id,
            r.module,
            r.text,
            r.priority,
            "- ".repeat(depth),
            r.value,
            r.valid,
            r.reading
        );
    }
    out.into_bytes()
}
fn toml_records(count: usize, depth: usize) -> Vec<u8> {
    let mut out = String::new();
    for r in records(count) {
        let verifies: Vec<String> = r.verifies.iter().map(|v| format!("\"{v}\"")).collect();
        let _ = write!(
            out,
            "[[module.requirements]]\nid=\"{}\"\nmodule={}\ntext=\"{}\"\npriority={}\nverifies=[{}]\nsamples={}{}{}\nvalid={}\nreading={}\n",
            r.id,
            r.module,
            r.text,
            r.priority,
            verifies.join(","),
            "[".repeat(depth),
            r.value,
            "]".repeat(depth),
            r.valid,
            r.reading
        );
    }
    out.into_bytes()
}

/// `count` repetitions of what `item` writes for each index, one after the other.
fn repeated(count: usize, item: impl Fn(&mut String, usize)) -> String {
    (0..count).fold(String::new(), |mut text, index| {
        item(&mut text, index);
        text
    })
}

/// Ordinary and adversarial shapes of each format, each a few hundred kilobytes at most.
fn shapes() -> Vec<(&'static str, Format, Vec<u8>)> {
    let wide_json = {
        let mut out = String::from("{");
        for i in 0..20_000 {
            let _ = write!(out, "{}\"key{i}\":{i}", if i > 0 { "," } else { "" });
        }
        out.push('}');
        out
    };
    let wide_yaml = repeated(20_000, |out, i| {
        let _ = writeln!(out, "key{i}: {i}");
    });
    let wide_toml = repeated(20_000, |out, i| {
        let _ = writeln!(out, "key{i} = {i}");
    });
    let escaped = format!("[\"{}\"]", "\\u00e9\\n".repeat(40_000));
    let anchors = repeated(5_000, |out, i| {
        let _ = write!(out, "a{i}: &x{i} [1, 2, 3]\nb{i}: *x{i}\n");
    });
    let folded = format!("text: >\n{}", "  folded line of text\n".repeat(20_000));
    let quoted = format!("text: \"{}\"\n", "escaped \\t text ".repeat(20_000));
    vec![
        ("records", Format::Json, json_records(1_000, 8)),
        ("records-deep", Format::Json, json_records(300, 16)),
        ("wide-object", Format::Json, wide_json.into_bytes()),
        ("escaped-strings", Format::Json, escaped.into_bytes()),
        (
            "tiny-arrays",
            Format::Json,
            format!("[{}[]]", "[0],".repeat(50_000)).into_bytes(),
        ),
        ("records", Format::Yaml, yaml_records(600, 8)),
        ("records-deep", Format::Yaml, yaml_records(200, 16)),
        ("wide-mapping", Format::Yaml, wide_yaml.into_bytes()),
        ("anchors", Format::Yaml, anchors.into_bytes()),
        ("tag-directives", Format::Yaml, {
            let mut source = repeated(256, |s, i| {
                let _ = writeln!(s, "%TAG !p{i}! tag:yaml.org,2002:");
            });
            source.push_str("--- !p255!str tagged\n");
            source.into_bytes()
        }),
        (
            "scalar-whitespace",
            Format::Yaml,
            format!("[first{}last, next]", " ".repeat(8192)).into_bytes(),
        ),
        (
            "queued-flow-sequence",
            Format::Yaml,
            format!("[[{}x], 0]", "x, ".repeat(128)).into_bytes(),
        ),
        ("folded-scalar", Format::Yaml, folded.into_bytes()),
        ("quoted-scalar", Format::Yaml, quoted.into_bytes()),
        (
            "flow",
            Format::Yaml,
            format!("[{}0]", "{a: [1, \"x\"]}, ".repeat(20_000)).into_bytes(),
        ),
        ("records", Format::Toml, toml_records(800, 8)),
        ("records-deep", Format::Toml, toml_records(300, 16)),
        ("wide-table", Format::Toml, wide_toml.into_bytes()),
        (
            "inline-tables",
            Format::Toml,
            repeated(10_000, |out, i| {
                let _ = writeln!(out, "t{i} = {{ a = {i}, b = \"x\", c = [1, 2] }}");
            })
            .into_bytes(),
        ),
        (
            "dotted-keys",
            Format::Toml,
            repeated(10_000, |out, i| {
                let _ = writeln!(out, "a.b{i}.c.d = {i}");
            })
            .into_bytes(),
        ),
    ]
}

/// What a refusal's diagnostic may allocate after the budget refused the storage it was asked for.
const REFUSAL_BYTES: u64 = 4096;
/// The memory budgets a shape is parsed under: from its own length up to
/// 256 times it, where every shape here is admitted, in steps of an eighth.
fn budgets(length: u64) -> impl Iterator<Item = u64> {
    std::iter::successors(Some(length + 1), |m| Some(m + m / 8 + 1))
        .take_while(move |m| *m < length * 256 + (1 << 20))
}

#[test]
fn sampled_reader_allocations_fit_the_budget_near_admission() {
    let mut failures = Vec::new();
    for (name, format, bytes) in shapes() {
        let length = bytes.len() as u64;
        let mut admitted = None;
        for memory in budgets(length) {
            let mut limits = plain();
            limits.memory_bytes = memory;
            let (peak, _, result) = peak(|| parse(format, &bytes, &limits));
            // A refusal allocates its own diagnostic once the budget refused: allow it that much.
            if peak > memory - length + if result.is_err() { REFUSAL_BYTES } else { 0 } {
                failures.push(format!(
                    "{format:?} {name}: {peak} bytes allocated under a budget of {memory} for {length} input bytes ({result:?})"
                ));
                break;
            }
            match result {
                Ok(()) => {
                    if admitted.replace(memory).is_some() {
                        break;
                    }
                }
                Err(disposition) => assert_eq!(
                    disposition,
                    Disposition::LimitExceeded,
                    "{format:?} {name} under {memory}"
                ),
            }
        }
        assert!(
            admitted.is_some() || !failures.is_empty(),
            "{format:?} {name}: {length} bytes not admitted below 256 times their length"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn json_normalization_and_readback_fit_the_sampled_budgets() {
    let input = format!("\"{}\"", "\\u0061".repeat(1_000));
    for (memory_bytes, fits) in [(12_500, false), (16_384, true)] {
        let limits = Limits {
            memory_bytes,
            ..plain()
        };
        let (live_peak, _, output) = peak(|| {
            regen_formats::json_support::serialize(
                input.as_bytes(),
                &limits,
                &regen_core::NeverCancel,
            )
        });
        assert_eq!(output.is_ok(), fits);
        assert!(
            live_peak + input.len() as u64 <= memory_bytes + if fits { 0 } else { REFUSAL_BYTES }
        );
        if let Ok(bytes) = output {
            let (live_peak, _, document) =
                peak(|| regen_formats::json::Document::parse(&bytes, &limits));
            assert!(document.is_ok());
            assert!(live_peak + bytes.len() as u64 <= memory_bytes);
        }
    }
}

/// Hundredths of `part` per byte of `whole`, for a printed ratio.
fn ratio(part: u64, whole: usize) -> String {
    let hundredths = part.saturating_mul(100) / u64::try_from(whole.max(1)).unwrap_or(u64::MAX);
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}
/// What each reader allocates at its peak and keeps in its document, per input
/// byte, and the smallest budget step that admits the shape, for the record of
/// the decision record; not a test of a bound.
#[test]
#[ignore = "a measurement for the decision record, run with --ignored --nocapture"]
fn measured_bytes_per_input_byte() {
    println!(
        "node bytes: JSON node {}, JSON member {}, YAML node {}",
        size_of::<regen_formats::json::Node<'_>>(),
        size_of::<regen_formats::json::Member<'_>>(),
        size_of::<regen_formats::yaml::Node<'_>>(),
    );
    for (name, format, bytes) in shapes() {
        let limits = plain();
        let (peak, held, result) = match format {
            Format::Json => {
                let (peak, held, document) =
                    peak(|| regen_formats::json::Document::parse(&bytes, &limits));
                (peak, held, document.map(drop).map_err(|e| e.disposition))
            }
            Format::Yaml => {
                let (peak, held, document) =
                    peak(|| regen_formats::yaml::Document::parse(&bytes, &limits));
                (peak, held, document.map(drop).map_err(|e| e.disposition))
            }
            Format::Toml => {
                let (peak, held, document) =
                    peak(|| regen_formats::toml::Document::parse(&bytes, &limits));
                (peak, held, document.map(drop).map_err(|e| e.disposition))
            }
        };
        let largest = budgets(bytes.len() as u64).last().unwrap_or(0);
        let mut limits = plain();
        limits.memory_bytes = largest;
        let refusal = match format {
            Format::Json => regen_formats::json::Document::parse(&bytes, &limits)
                .err()
                .map(|e| e.message),
            Format::Yaml => regen_formats::yaml::Document::parse(&bytes, &limits)
                .err()
                .map(|e| e.message),
            Format::Toml => regen_formats::toml::Document::parse(&bytes, &limits)
                .err()
                .map(|e| e.message),
        };
        let admitted = budgets(bytes.len() as u64).find(|memory| {
            let mut limits = plain();
            limits.memory_bytes = *memory;
            parse(format, &bytes, &limits).is_ok()
        });
        println!(
            "{format:?}\t{name}\t{}\tpeak {}\theld {}\tadmitted at {}\t{result:?}\t{refusal:?}",
            bytes.len(),
            ratio(peak, bytes.len()),
            ratio(held, bytes.len()),
            admitted.map_or_else(|| "-".to_owned(), |m| ratio(m, bytes.len())),
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn json_tree_growth_is_charged_at_the_time_of_allocation() {
    let bytes = json_records(512, 8);
    let base = LIVE.get() - isize::try_from(bytes.len()).unwrap_or(isize::MAX);
    ADMISSION.set(Some((base, 0)));
    let result = regen_formats::json::Document::parse(&bytes, &plain());
    let gap = ADMISSION.take().map(|(_, gap)| gap);
    assert!(result.is_ok());
    assert_eq!(
        gap,
        Some(0),
        "peak bytes live above the simultaneous charge"
    );
}
