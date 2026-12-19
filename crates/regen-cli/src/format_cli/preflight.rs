// SPDX-License-Identifier: Apache-2.0
//! Check the directories a run will write before reading its inputs.
use super::{Error, Path, Result, evidence};
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

fn writable(directory: &Path, setting: &str, code: &'static str) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let probe = directory.join(format!(
        ".regen-write-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let check = || -> std::io::Result<()> {
        drop(fs::File::create_new(&probe)?);
        fs::remove_file(probe)
    };
    check().map_err(|error| {
        Error::invalid(
            code,
            format!(
                "{setting} requires a writable directory at {} ({error}). Choose an existing writable directory.",
                directory.display()
            ),
        )
    })
}

pub(crate) fn temporary<'a>(
    level: &evidence::Level,
    mut formats: impl Iterator<Item = &'a str>,
) -> Result<()> {
    let sort = cfg!(feature = "sql") && formats.any(|name| matches!(name, "sql-pg" | "sql-sqlite"));
    if sort || level.name == "complete" {
        let code = if sort {
            "sort_directory"
        } else {
            "directory_io"
        };
        writable(&std::env::temp_dir(), "TMPDIR, TMP or TEMP", code)?;
    }
    Ok(())
}

pub(crate) fn trace(directory: &Path, level: &evidence::Level) -> Result<()> {
    if level.recording.is_none() {
        return Ok(());
    }
    if !fs::symlink_metadata(directory).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(Error::invalid(
            "usage",
            format!(
                "--output {} is not an existing directory",
                directory.display()
            ),
        ));
    }
    for name in super::COMPANION_FILES {
        let path = directory.join(name);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(_) if crate::kept_cli::own(&path, "regen.trace") => continue,
            _ => {
                return Err(Error::invalid(
                    "companion_conflict",
                    format!(
                        "{} is not a record of regen.trace. Choose another directory with --output.",
                        path.display()
                    ),
                ));
            }
        }
    }
    writable(directory, "--output", "directory_io")
}
