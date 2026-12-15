// SPDX-License-Identifier: Apache-2.0
//! Sass preprocessing over an explicit, caller-owned virtual filesystem.
pub use grass_compiler::Fs;
use regen_core::{Error, Result, capacity::product_bytes, contracts::Limits};

/// Compile one entry before compaction and content addressing.
///
/// # Errors
/// Refuses unresolved imports, invalid Sass and oversized CSS.
pub fn compile(entry: &str, paths: &[String], fs: &dyn Fs, limits: &Limits) -> Result<Vec<u8>> {
    let options = grass_compiler::Options::default()
        .fs(fs)
        .quiet(true)
        .load_paths(paths);
    let css = grass_compiler::from_path(entry, &options)
        .map_err(|error| Error::invalid("scss_compile", error.to_string()))?;
    if css.len() as u64 > limits.output_bytes {
        return Err(Error::limit(
            "Sass output exceeds limits.output_bytes; use --limit output_bytes=VALUE",
        ));
    }
    if css.len() as u64 > product_bytes(limits) {
        return Err(Error::limit(
            "Sass product exceeds limits.memory_bytes / 8; use --limit memory_bytes=VALUE",
        ));
    }
    Ok(css.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::{Fs, Limits, compile};
    use std::{io, path::Path};

    #[derive(Debug)]
    struct Styles;
    impl Fs for Styles {
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
        fn is_file(&self, path: &Path) -> bool {
            path == Path::new("style.scss")
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            if !self.is_file(path) {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(b"@for $i from 1 through 5 { .n-#{$i} { padding: $i * 2px; } }".to_vec())
        }
    }
    #[test]
    fn expanded_css_must_fit_the_output_budget() -> regen_core::Result<()> {
        let mut limits = Limits::bounded();
        let bytes = compile("style.scss", &[], &Styles, &limits)?;
        assert!(bytes.windows(4).any(|s| s == b"10px"));
        limits.output_bytes = bytes.len() as u64 - 1;
        assert!(
            matches!(compile("style.scss",&[],&Styles,&limits),Err(e) if e.message.contains("--limit output_bytes"))
        );
        Ok(())
    }
}
