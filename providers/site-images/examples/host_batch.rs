// SPDX-License-Identifier: Apache-2.0
//! Run the JPEG originals of a directory as one batch through the real `regen`
//! executable transport (Linux x86-64), the calls a site build makes:
//! `host_batch HELPER ORIGINALS_DIR SCRATCH_DIR WIDTHS QUALITY WORKERS [OUT_DIR]`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "../tests/host/run.rs"]
mod run;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [helper, source, scratch, widths, quality, workers, rest @ ..] = arguments.as_slice()
    else {
        return Err(
            "usage: host_batch HELPER ORIGINALS_DIR SCRATCH_DIR WIDTHS QUALITY WORKERS [OUT_DIR]"
                .into(),
        );
    };
    let mut names: Vec<String> = std::fs::read_dir(source)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().ends_with(".jpg"))
        .collect();
    names.sort();
    let mut widths: Vec<u32> = widths
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    let recipe = serde_json::json!({"format": "regen.site-images.recipe/1", "name": "gallery",
        "originals": names, "widths": widths, "output": {"type": "image/jpeg", "quality": quality.parse::<u8>()?}});
    widths.sort_unstable();
    widths.dedup();
    let mut originals = Vec::with_capacity(names.len());
    for name in &names {
        originals.push((
            "image/jpeg",
            std::fs::read(std::path::Path::new(source).join(name))?,
        ));
    }
    let batch = run::Batch {
        originals,
        recipe: recipe.to_string().into_bytes(),
        widths,
        output: "image/jpeg",
        workers: workers.parse()?,
        memory_bytes: 268_435_456,
        open_streams: regen_core::contracts::Limits::bounded().open_streams,
        declared_bytes: 16_777_216,
    };
    let started = std::time::Instant::now();
    let observed = run::run(
        std::path::Path::new(helper),
        std::path::Path::new(scratch),
        &batch,
    )?;
    let wall = started.elapsed().as_secs_f64();
    let record: serde_json::Value =
        serde_json::from_slice(observed.outputs.get("record").ok_or("no record")?)?;
    if let Some(out) = rest.first() {
        std::fs::create_dir_all(out)?;
        let text = |value: &serde_json::Value, key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let list = |value: &serde_json::Value, key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        for original in list(&record, "originals") {
            for variant in list(&original, "variants") {
                let name = text(&variant, "name").ok_or("name")?;
                let file = name.rsplit('/').next().unwrap_or(&name);
                let bytes = observed
                    .outputs
                    .get(&text(&variant, "artifact").ok_or("artifact")?)
                    .ok_or("output")?;
                std::fs::write(std::path::Path::new(out).join(file), bytes)?;
            }
        }
        std::fs::write(
            std::path::Path::new(out).join("record.json"),
            observed.outputs.get("record").ok_or("record")?,
        )?;
    }
    let variant_bytes: usize = observed
        .outputs
        .iter()
        .filter(|(id, _)| id.as_str() != "record")
        .map(|(_, bytes)| bytes.len())
        .sum();
    println!(
        "{}",
        serde_json::json!({"disposition": format!("{:?}", observed.disposition), "wall_s": wall,
            "outputs": observed.outputs.len(), "variant_bytes": variant_bytes,
            "diagnostics": observed.diagnostics, "failure": observed.observation.get("failure_message")})
    );
    Ok(())
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    eprintln!("host_batch runs the Linux x86-64 confined process cell only");
}
