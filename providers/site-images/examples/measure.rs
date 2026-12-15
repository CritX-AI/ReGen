// SPDX-License-Identifier: Apache-2.0
//! Make the variants of every JPEG or PNG original in a directory with the
//! helper's engine, one original at a time, as the helper does inside a
//! batch: `measure ORIGINALS_DIR OUT_DIR|- WIDTHS QUALITY WORKERS`, with
//! WIDTHS separated by commas. Prints one JSON line with the counts, bytes and
//! wall time; run it under a process timer for its peak memory.
use regen_site_images::{engine::Engine, recipe::Recipe};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [source, out, widths, quality, workers] = arguments.as_slice() else {
        return Err("usage: measure ORIGINALS_DIR OUT_DIR|- WIDTHS QUALITY WORKERS".into());
    };
    let mut names: Vec<String> = std::fs::read_dir(source)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| {
            std::path::Path::new(name)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["jpg", "jpeg", "png"]
                        .iter()
                        .any(|e| extension.eq_ignore_ascii_case(e))
                })
        })
        .collect();
    names.sort();
    let widths: Vec<u32> = widths
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    let recipe = Recipe::from_value(&serde_json::json!({
        "format": "regen.site-images.recipe/1", "name": "measure", "originals": names,
        "widths": widths, "output": {"type": "image/jpeg", "quality": quality.parse::<u8>()?}}))?;
    let mut engine = Engine::new(recipe.spec.clone());
    engine.workers = workers.parse()?;
    let started = std::time::Instant::now();
    let (mut variants, mut bytes, mut refused) = (0usize, 0usize, 0usize);
    for name in &recipe.originals {
        let original = std::fs::read(std::path::Path::new(source).join(name))?;
        match engine.make(&original, 1 << 30) {
            Ok(made) => {
                for variant in made.variants {
                    variants += 1;
                    bytes += variant.data.len();
                    if out != "-" {
                        let path = std::path::Path::new(out)
                            .join(recipe.variant_name(name, variant.width));
                        std::fs::write(path, &variant.data)?;
                    }
                }
            }
            Err(refusal) => {
                refused += 1;
                eprintln!("{}", refusal.text(name));
            }
        }
    }
    println!(
        "{}",
        serde_json::json!({"originals": recipe.originals.len(), "refused": refused, "variants": variants,
            "variant_bytes": bytes, "wall_s": started.elapsed().as_secs_f64(), "workers": engine.workers})
    );
    Ok(())
}
