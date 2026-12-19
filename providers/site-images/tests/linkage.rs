// SPDX-License-Identifier: Apache-2.0
//! The CLI never links the site helper or its codec forks. PNG rendering
//! for diagrams shares some registry dependencies, but only when selected.
use std::{collections::BTreeSet, process::Command};

/// Packages that entered `Cargo.lock` with the helper.
const HELPER_ONLY: [&str; 7] = [
    "regen-site-images",
    "regen-vendor-image",
    "regen-vendor-zune-jpeg",
    "zune-core",
    "moxcms",
    "pxfm",
    "byteorder-lite",
];
const DIAGRAM_PNG: [&str; 6] = [
    "png",
    "fdeflate",
    "bytemuck",
    "simd-adler32",
    "adler2",
    "miniz_oxide",
];

#[test]
fn the_regen_program_links_none_of_the_helper() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let overlay = root.join(".dd-12/.cargo/config.toml");
    for (features, png) in [
        (&[][..], true),
        (&["--no-default-features"][..], false),
        (
            &["--no-default-features", "--features", "diagram-png"][..],
            true,
        ),
        (&["--all-features"][..], true),
    ] {
        let mut command = Command::new(env!("CARGO"));
        command.current_dir(&root);
        if overlay.is_file() {
            command.arg("--config").arg(&overlay);
        }
        let output = command
            .args([
                "tree",
                "--offline",
                "--locked",
                "-p",
                "regen-cli",
                "-e",
                "normal,build",
            ])
            .args(["--target", "all", "--prefix", "none", "--format", "{p}"])
            .args(features)
            .output()?;
        assert!(
            output.status.success(),
            "cargo tree failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8(output.stdout)?;
        assert!(
            tree.lines().any(|line| line.starts_with("regen-cli ")),
            "{tree}"
        );
        let packages: BTreeSet<_> = tree
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        for name in HELPER_ONLY {
            assert!(
                !packages.contains(name),
                "regen-cli {features:?} depends on {name}"
            );
        }
        for name in DIAGRAM_PNG {
            assert_eq!(
                packages.contains(name),
                png,
                "regen-cli {features:?}: {name}"
            );
        }
    }
    Ok(())
}
