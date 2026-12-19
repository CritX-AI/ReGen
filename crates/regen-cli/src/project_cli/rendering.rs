// SPDX-License-Identifier: Apache-2.0
use super::*;

#[cfg_attr(
    not(feature = "site"),
    expect(
        dead_code,
        reason = "J-INTERFACE: non-site builds parse project options but cannot open rendering inputs"
    )
)]
#[derive(Clone)]
pub(crate) enum LibraryRoot {
    Tracked(String),
    External(PathBuf),
}
#[cfg(feature = "site")]
#[derive(Default, Clone)]
pub(crate) struct Staging {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) inputs: BTreeMap<String, (u64, String)>,
}
#[derive(Default, Clone)]
pub(crate) struct Rendering {
    #[cfg(feature = "site")]
    pub(crate) staged: Staging,
    pub(crate) limits: BTreeMap<String, u64>,
    pub(crate) libraries: BTreeMap<String, LibraryRoot>,
    pub(crate) shell: Option<String>,
}
pub(crate) fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
impl Rendering {
    pub(crate) fn option(&mut self, flag: &str, value: &str) -> Result<()> {
        let (key, value) = value
            .split_once('=')
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .ok_or_else(|| Error::invalid("usage", format!("{flag} requires NAME=VALUE")))?;
        if flag == "--library" {
            if !identifier(key)
                || self
                    .libraries
                    .insert(key.into(), LibraryRoot::External(value.into()))
                    .is_some()
            {
                return Err(Error::invalid(
                    "usage",
                    "invalid or duplicate --library ALIAS=PATH",
                ));
            }
        } else {
            let n = value.parse().map_err(|e| {
                Error::invalid("usage", format!("--limit requires KEY=INTEGER: {e}"))
            })?;
            if self.limits.insert(key.into(), n).is_some() {
                return Err(Error::invalid("usage", format!("duplicate --limit {key}")));
            }
        }
        Ok(())
    }
    pub(crate) fn limit(&self, key: &str, default: u64) -> u64 {
        self.limits.get(key).copied().unwrap_or(default)
    }
    pub(super) fn resolve(&self, mut limits: Limits) -> Result<Limits> {
        for (key, &value) in &self.limits {
            if value == 0 {
                return Err(Error::invalid(
                    "project_limit",
                    format!("limits.{key} must be positive"),
                ));
            }
            match key.as_str() {
                "memory_bytes" => limits.memory_bytes = value,
                "spool_bytes" => limits.spool_bytes = value,
                "output_bytes" => limits.output_bytes = value,
                "stream_bytes" => limits.stream_bytes = value,
                "input_resource_bytes" => limits.input_resource_bytes = value,
                "control_bytes" => limits.control_bytes = value,
                "report_bytes" => limits.report_bytes = value,
                "units" => limits.units = value,
                "depth" => limits.depth = value,
                "max_pages" => {
                    limits.outputs = limits.outputs.max(value);
                    limits.streams = limits
                        .streams
                        .max(value.saturating_add(regen_core::capacity::RESERVE));
                }
                "max_resources" => {
                    let slots = value
                        .saturating_mul(2)
                        .saturating_add(regen_core::capacity::RESERVE);
                    limits.resources = limits.resources.max(slots);
                    limits.artifacts = limits.artifacts.max(slots);
                }
                "markdown_bytes" | "attachment_bytes" | "normalized_bytes" => (),
                _ => {
                    return Err(Error::invalid(
                        "project_limit",
                        format!("unknown limits.{key}"),
                    ));
                }
            }
        }
        limits.validate()?;
        Ok(limits)
    }
    #[cfg(feature = "site")]
    pub(crate) fn pages(&self, count: usize, limits: &Limits) -> Result<()> {
        let maximum = self.limit("max_pages", limits.outputs);
        if count as u64 > maximum {
            return Err(hint(
                Error::limit(format!("{count} pages exceed {maximum}")),
                "max_pages",
            ));
        }
        Ok(())
    }
}

pub(crate) fn hint(mut error: Error, key: &str) -> Error {
    if error.disposition == Disposition::LimitExceeded && !error.message.contains("--limit ") {
        error
            .message
            .push_str(&format!("; raise limits.{key} or use --limit {key}=VALUE"));
    }
    error
}
pub(crate) fn limit_hint(error: Error) -> Error {
    if error.disposition != Disposition::LimitExceeded {
        return error;
    }
    // Do not infer a configurable budget from a filename or a fixed parser ceiling.
    if let Some((field, _)) = error.message.split_once(": ") {
        for key in [
            "memory_bytes",
            "spool_bytes",
            "report_bytes",
            "stream_bytes",
            "control_bytes",
            "input_resource_bytes",
            "output_bytes",
            "units",
        ] {
            if field == key {
                return hint(error, key);
            }
        }
    }
    error
}
