// SPDX-License-Identifier: Apache-2.0
//! Explicit local consumer, not an assurance/installation provider or release gate.
use regen_core::{Error, NeverCancel, Result, contracts::Limits, sha256};
use regen_render::exploration;
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
fn io(error: std::io::Error) -> Error {
    Error::invalid("exploration_consumer_io", error.to_string())
}
fn write(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(name))
        .map_err(io)?;
    file.write_all(bytes).map_err(io)
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err(Error::invalid(
            "usage",
            "exploration_consumer INPUT.json NEW_OUTPUT_DIRECTORY",
        ));
    }
    let mut source = Vec::new();
    fs::File::open(&args[0])
        .map_err(io)?
        .take(1_048_577)
        .read_to_end(&mut source)
        .map_err(io)?;
    let limits = Limits::bounded();
    let fragment = exploration::render_fragment(&source, "exploration", &limits, &NeverCancel)?;
    let mut html = Vec::from(b"<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Authored exploration</title><link rel=\"stylesheet\" href=\"fonts.css\"><link rel=\"stylesheet\" href=\"exploration.css\"><link rel=\"stylesheet\" href=\"viewport.css\"><link rel=\"stylesheet\" href=\"shell.css\"><script src=\"viewport.js\" defer></script><script src=\"exploration.js\" defer></script><body><main>".as_slice());
    html.extend_from_slice(&fragment);
    html.extend_from_slice("</main><footer><a href=\"source.json\">Exact input</a>, <a href=\"render-identity.json\">Render identity (not assurance)</a>, <a href=\"font-notices.txt\">Font notices</a></footer></body></html>".as_bytes());
    const FONTS: &str = "@font-face{font-family:'Space Grotesk';src:url('space-grotesk.woff2')}@font-face{font-family:'Exo 2';src:url('exo-2.woff2')}";
    const SHELL: &str = "body{margin:0;background:#f5f3f7;color:#21222b;font:17px/1.65 'Exo 2',sans-serif}main,footer{max-width:78rem;margin:auto;padding:clamp(20px,4vw,64px)}footer{padding-top:0}a{color:#225f59}@media(prefers-color-scheme:dark){body{background:#191d20;color:#f5f7fa}a{color:#92d8cf}}";
    let payloads: [(&str, &[u8]); 12] = [
        ("index.html", &html),
        ("source.json", &source),
        ("exploration.css", exploration::COMPONENT_CSS.as_bytes()),
        ("exploration.js", exploration::COMPONENT_JS.as_bytes()),
        (
            "viewport.css",
            regen_render::viewport::COMPONENT_CSS.as_bytes(),
        ),
        (
            "viewport.js",
            regen_render::viewport::COMPONENT_JS.as_bytes(),
        ),
        ("schema.json", exploration::DATA_SCHEMA),
        ("fonts.css", FONTS.as_bytes()),
        ("shell.css", SHELL.as_bytes()),
        (
            "space-grotesk.woff2",
            include_bytes!("../src/fonts/space-grotesk-variable.woff2"),
        ),
        (
            "exo-2.woff2",
            include_bytes!("../src/fonts/exo-2-variable.woff2"),
        ),
        (
            "font-notices.txt",
            concat!(
                include_str!("../src/fonts/space-grotesk-OFL.txt"),
                "\n",
                include_str!("../src/fonts/exo-2-OFL.txt")
            )
            .as_bytes(),
        ),
    ];
    let identity = json!({"format":"regen.exploration-render-identity/1","input":{"bytes":source.len(),"sha256":sha256(&source)},
        "schema_sha256":sha256(exploration::DATA_SCHEMA),
        "payloads":payloads.iter().map(|(name,bytes)|json!({"path":name,"bytes":bytes.len(),"sha256":sha256(bytes)})).collect::<Vec<_>>(),
        "boundary":"Local rendering observation only. No source authenticity, model simulation, teaching competence, assurance acceptance or release authority is established."});
    let identity = serde_json::to_vec_pretty(&identity)
        .map_err(|e| Error::invalid("identity", e.to_string()))?;
    let root = Path::new(&args[1]);
    fs::create_dir(root).map_err(io)?;
    for (name, bytes) in payloads {
        write(root, name, bytes)?;
    }
    write(root, "render-identity.json", &identity)?;
    println!("{}", root.join("index.html").display());
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:?}");
        std::process::exit(1);
    }
}
