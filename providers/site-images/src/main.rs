// SPDX-License-Identifier: Apache-2.0
//! Generate JPEG or PNG variants at the widths a site requests without enlarging the originals.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
//!
//! `regen-site-images DESCRIPTOR [--workers N]`: serve one batch on standard
//! input and output for a `regen` host. Standard output carries only protocol
//! frames.
//! `regen-site-images --write-descriptor OUT_PATH`: bind this executable for
//! packaging or registration by the host.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};

use regen_site_images::{descriptor, recipe::hex};
use sha2::{Digest, Sha256};

fn write_descriptor(path: &Path) -> io::Result<()> {
    let mut executable = fs::File::open(std::env::current_exe()?)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let count = executable.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(buffer.split_at(count).0);
    }
    fs::write(path, descriptor::descriptor(&hex(&digest.finalize())))
}

fn usage() -> ExitCode {
    let _ = writeln!(
        io::stderr().lock(),
        "usage: regen-site-images --write-descriptor OUT_PATH\n       regen-site-images DESCRIPTOR [--workers N] (run by a ReGen host)"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let Some(descriptor) = arguments.next() else {
        return usage();
    };
    if descriptor == "--write-descriptor" {
        let Some(path) = arguments.next() else {
            return usage();
        };
        if arguments.next().is_some() {
            return usage();
        }
        return match write_descriptor(Path::new(&path)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                let _ = writeln!(
                    io::stderr().lock(),
                    "regen-site-images: cannot write descriptor: {error}; check the output path and permissions"
                );
                ExitCode::from(1)
            }
        };
    }
    let mut workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    while let Some(argument) = arguments.next() {
        let value = arguments.next().and_then(|v| v.into_string().ok());
        match (
            argument.to_str(),
            value.and_then(|v| v.parse::<usize>().ok()),
        ) {
            (Some("--workers"), Some(count)) if (1..=64).contains(&count) => workers = count,
            _ => {
                let _ = writeln!(
                    io::stderr().lock(),
                    "regen-site-images: --workers takes a number from 1 to 64"
                );
                return ExitCode::from(2);
            }
        }
    }
    let descriptor = match fs::read(&descriptor) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = writeln!(
                io::stderr().lock(),
                "regen-site-images: cannot read the registered descriptor: {error}; check the descriptor path and permissions"
            );
            return ExitCode::from(2);
        }
    };
    let stdout = io::stdout().lock();
    match regen_site_images::protocol::serve(
        &descriptor,
        workers,
        io::stdin(),
        io::BufWriter::with_capacity(1 << 16, stdout),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(
                io::stderr().lock(),
                "{}",
                regen_site_images::refusal::protocol_failure(&message)
            );
            ExitCode::from(1)
        }
    }
}
