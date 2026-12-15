// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::Cancellation;
use regen_render::{
    compact::{Language, Outcome, Unchanged, css::stylesheet_guard},
    site::{
        Minify,
        processing::{Binding, Derived, Edit, Notice, Record},
    },
};

const DOMAIN: &str = "regen.derived/1";
pub(super) const PREFIX: &str = "derived\0";

#[derive(Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Cached {
    Compacted {
        key: String,
        input: Binding,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edits: Option<Vec<Edit>>,
    },
    Unchanged {
        key: String,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memory_bytes: Option<u64>,
    },
}

impl Cached {
    fn witness(&self, hash: &mut regen_core::StreamHasher, receipt_key: &str, copy: &CopyBinding) {
        let (outcome, key, detail, number) = match self {
            Self::Compacted { key, input, .. } => {
                ("compacted", key, &input.sha256, Some(input.bytes))
            }
            Self::Unchanged {
                key,
                reason,
                memory_bytes,
            } => ("unchanged", key, reason, *memory_bytes),
        };
        for field in [
            outcome,
            receipt_key,
            key,
            detail,
            &copy.resource,
            &copy.destination,
            &copy.sha256,
        ] {
            hash.update(&(field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
        hash.update(&copy.length.to_be_bytes());
        hash.update(&[u8::from(number.is_some())]);
        if let Some(number) = number {
            hash.update(&number.to_be_bytes());
        }
    }
}

pub(super) type Witness<'a> = (&'a Cached, &'a str, &'a CopyBinding);

pub(super) fn witness<'a>(rows: impl Iterator<Item = Witness<'a>>) -> Option<[u8; 32]> {
    let mut rows = rows.peekable();
    rows.peek()?;
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.derived-receipts/2\n");
    for (cached, key, copy) in rows {
        cached.witness(&mut hash, key, copy);
    }
    Some(hash.finish_bytes())
}

pub(super) struct Reuse<'a> {
    pub(super) root: &'a HostRoot,
    pub(super) output: &'a str,
    pub(super) limits: &'a Limits,
    pub(super) complete: bool,
    pub(super) verify: bool,
    pub(super) witnessed: bool,
}

pub(super) fn selected(plan: &Planned, minify: &Minify) -> Option<Language> {
    match (plan.asset, plan.media) {
        (true, "text/css") if minify.css => Some(Language::Css),
        (true, "text/javascript" | "application/javascript") if minify.js => Some(Language::Js),
        _ => None,
    }
}

const fn name(language: Language) -> &'static str {
    match language {
        Language::Css => "css",
        Language::Js => "js",
    }
}

pub(super) struct Attempt {
    language: Language,
    key: String,
    installed_key: String,
    pub(super) input: Binding,
    cached: Option<Cached>,
    reused: bool,
    fault: Option<String>,
}

impl Attempt {
    pub(super) fn new(
        language: Language,
        bytes: u64,
        sha256: &str,
        package: &str,
        destination: &str,
    ) -> Self {
        let language_name = name(language);
        let mut hash = regen_core::StreamHasher::new();
        for field in [DOMAIN, language_name, package, language_name, sha256] {
            hash.update(&(field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
        let key = hash.finish();
        let installed_key = format!("{PREFIX}{key}\0{destination}");
        Self {
            language,
            key,
            installed_key,
            input: Binding {
                bytes,
                sha256: sha256.to_owned(),
            },
            cached: None,
            reused: false,
            fault: None,
        }
    }

    pub(super) fn installed_key(&self) -> &str {
        &self.installed_key
    }

    pub(super) fn usable(&self, receipt: &Receipt, path: &str, reuse: &Reuse<'_>) -> bool {
        let Some(Cached::Compacted { key, input, edits }) = &receipt.compaction else {
            return false;
        };
        let delivered = receipt.copy.binding();
        let maximum = reuse.limits.memory_bytes / 8;
        if *key != self.key
            || input.bytes != self.input.bytes
            || input.sha256 != self.input.sha256
            || delivered.length >= input.bytes
            || self.input.bytes > maximum
        {
            return false;
        }
        if reuse.witnessed && !reuse.complete {
            return true;
        }
        let Ok(bytes) = reuse.root.capture(path, maximum.min(input.bytes)) else {
            return false;
        };
        if bytes.len() as u64 != input.bytes || sha256(&bytes) != input.sha256 {
            return false;
        }
        if reuse.complete
            && !edits
                .as_ref()
                .filter(|edits| !edits.is_empty())
                .is_some_and(|edits| {
                    replay(&bytes, edits).is_some_and(|(len, digest)| {
                        len == delivered.length && digest == delivered.sha256
                    })
                })
        {
            return false;
        }
        // Without a local witness, an untrusted cache does not establish
        // that these bytes passed the language relation.
        reuse.witnessed
            || reuse
                .root
                .capture(
                    &format!("{}/{}", reuse.output, delivered.destination),
                    maximum.min(delivered.length),
                )
                .is_ok_and(|output| {
                    output.len() as u64 == delivered.length
                        && sha256(&output) == delivered.sha256
                        && self.language.check(&bytes, &output, reuse.limits).is_ok()
                })
    }

    pub(super) fn reuse(&mut self, receipt: &Receipt, reuse: &Reuse<'_>) {
        self.cached = match &receipt.compaction {
            Some(Cached::Compacted { key, input, edits }) if receipt.key == self.installed_key => {
                Some(Cached::Compacted {
                    key: key.clone(),
                    input: input.clone(),
                    edits: if reuse.complete { edits.clone() } else { None },
                })
            }
            Some(Cached::Unchanged {
                key,
                reason,
                memory_bytes,
            }) if reuse.witnessed
                && !reuse.verify
                && *key == self.key
                && memory_bytes.is_none_or(|old| old == reuse.limits.memory_bytes) =>
            {
                Some(Cached::Unchanged {
                    key: key.clone(),
                    reason: reason.clone(),
                    memory_bytes: *memory_bytes,
                })
            }
            _ => None,
        };
        self.reused = self.cached.is_some();
    }

    pub(super) fn run(
        &mut self,
        stage: &mut CopyStage<'_>,
        slot: usize,
        limits: &Limits,
        complete: bool,
        scan: bool,
        cancel: &dyn Cancellation,
    ) -> Result<Option<usize>> {
        let maximum = limits.memory_bytes / 8;
        if self.reused {
            return if scan {
                guard(stage, slot, maximum)
            } else {
                Ok(None)
            };
        }
        if self.input.bytes > maximum {
            self.unchanged(
                Unchanged::TooLarge {
                    observed: self.input.bytes,
                    allowed: maximum,
                },
                limits,
            );
            return Ok(scan.then_some(0));
        }
        let bytes = stage.read_slot(slot, maximum)?;
        let outcome = self.language.compact(&bytes, limits);
        let delivered = self.check(&bytes, outcome, limits);
        let offset = scan
            .then(|| stylesheet_guard(delivered.as_ref().map_or(bytes.as_slice(), |c| c.bytes())))
            .flatten()
            .map(|r| r.start);
        if let Some(compacted) = delivered {
            stage.replace_slot(slot, compacted.bytes(), cancel)?;
            self.cached = Some(Cached::Compacted {
                key: self.key.clone(),
                input: self.input.clone(),
                edits: complete.then(|| {
                    compacted
                        .edits()
                        .iter()
                        .map(|e| Edit::new(e.range(), e.replacement().bytes()))
                        .collect()
                }),
            });
        }
        Ok(offset)
    }

    fn check(
        &mut self,
        input: &[u8],
        outcome: Outcome,
        limits: &Limits,
    ) -> Option<regen_render::compact::Compacted> {
        let compacted = match outcome {
            Outcome::Unchanged(reason) => {
                self.unchanged(reason, limits);
                return None;
            }
            Outcome::Compacted(compacted) => compacted,
        };
        if let Err(difference) = self.language.check(input, compacted.bytes(), limits) {
            self.fault = Some(difference.to_string());
            return None;
        }
        if input == compacted.bytes() {
            self.unchanged(Unchanged::NothingToRemove, limits);
            return None;
        }
        Some(compacted)
    }

    fn unchanged(&mut self, reason: Unchanged, limits: &Limits) {
        let (reason, memory_bytes) = match reason {
            Unchanged::NothingToRemove => ("nothing_to_remove".into(), None),
            Unchanged::TooLarge { .. } | Unchanged::MemoryBound { .. } => {
                let name = if matches!(reason, Unchanged::TooLarge { .. }) {
                    "too_large"
                } else {
                    "memory_bound"
                };
                let remedy = reason.remedy(limits).unwrap_or_default();
                (
                    format!("{name}: {reason}. {remedy}"),
                    Some(limits.memory_bytes),
                )
            }
            Unchanged::NotUtf8 { .. } => ("not_utf8".into(), None),
            Unchanged::SourceMap { .. } => ("source_map".into(), None),
            Unchanged::UncertainReading { .. } => ("uncertain_reading".into(), None),
            Unchanged::Unterminated { .. } => ("unterminated".into(), None),
            Unchanged::BadString { .. } => ("bad_string".into(), None),
            Unchanged::BadUrl { .. } => ("bad_url".into(), None),
            Unchanged::Unrecognized { .. } => ("unrecognized".into(), None),
            Unchanged::Unbalanced { .. } => ("unbalanced".into(), None),
        };
        self.cached = Some(Cached::Unchanged {
            key: self.key.clone(),
            reason,
            memory_bytes,
        });
    }

    pub(super) fn observe(
        &self,
        binding: &CopyBinding,
        complete: bool,
        processing: &mut Processing,
    ) {
        let processor = name(self.language);
        let counts = processing.processors.entry(processor).or_default();
        counts.bytes_before += self.input.bytes;
        counts.bytes_after += binding.length;
        counts.processed += u64::from(!self.reused);
        let notice = |reason: &String| Notice {
            path: binding.destination.clone(),
            reason: reason.clone(),
        };
        if let Some(fault) = &self.fault {
            counts.discarded.push(notice(fault));
        }
        let edits = match &self.cached {
            Some(Cached::Compacted { edits, .. }) => {
                counts.derived_created += u64::from(!self.reused);
                counts.derived_reused += u64::from(self.reused);
                edits.as_ref()
            }
            Some(Cached::Unchanged { reason, .. }) => {
                counts.unchanged.push(notice(reason));
                None
            }
            None => None,
        };
        if complete {
            processing.records.push(Record {
                path: binding.destination.clone(),
                processor: processor.into(),
                input: self.input.clone(),
                delivered: Binding {
                    bytes: binding.length,
                    sha256: binding.sha256.clone(),
                },
                edits: edits.cloned().unwrap_or_default(),
                derived: Some(Derived {
                    key: self.key.clone(),
                    inputs: vec![self.input.sha256.clone()],
                    recipe: processor.into(),
                }),
            });
        }
    }

    pub(super) fn witness<'a>(
        &'a self,
        source_key: &'a str,
        binding: &'a CopyBinding,
    ) -> Option<Witness<'a>> {
        let cached = self.cached.as_ref()?;
        let receipt_key = if matches!(cached, Cached::Compacted { .. }) {
            &self.installed_key
        } else {
            source_key
        };
        Some((cached, receipt_key, binding))
    }

    pub(super) fn receipt(self, source_key: String, copy: InstalledCopy) -> Receipt {
        Receipt {
            key: if matches!(self.cached, Some(Cached::Compacted { .. })) {
                self.installed_key
            } else {
                source_key
            },
            copy,
            compaction: self.cached,
        }
    }
}

fn replay(input: &[u8], edits: &[Edit]) -> Option<(u64, String)> {
    let mut hash = regen_core::StreamHasher::new();
    let mut end = 0;
    let mut length = input.len() as u64;
    for edit in edits {
        let removed = edit.end.checked_sub(edit.start)?;
        let replacement = edit.replacement.as_bytes();
        if !matches!(replacement, b"" | b" " | b"\n") || replacement.len() >= removed {
            return None;
        }
        hash.update(input.get(end..edit.start)?);
        hash.update(replacement);
        length = length.checked_sub((removed - replacement.len()) as u64)?;
        end = edit.end;
    }
    hash.update(input.get(end..)?);
    Some((length, hash.finish()))
}

pub(super) fn guard(stage: &CopyStage<'_>, slot: usize, maximum: u64) -> Result<Option<usize>> {
    let binding = stage
        .bindings()
        .get(slot)
        .ok_or_else(|| Error::missing("staged stylesheet"))?;
    if binding.length > maximum {
        // An unscanned stylesheet may preserve whitespace anywhere.
        return Ok(Some(0));
    }
    Ok(stylesheet_guard(&stage.read_slot(slot, maximum)?).map(|range| range.start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unwitnessed_unchanged_receipt_cannot_skip_compaction()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir =
            std::env::temp_dir().join(format!("regen-derive-unchanged-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let fixture = Fixture(dir);
        let root = HostRoot::authorize(&fixture.0)?;
        let limits = Limits::bounded();
        let input = b"p { color: blue }";
        let destination = "assets/style.css";
        let input_digest = sha256(input);
        let package = sha256(b"package");
        let new_attempt = || {
            Attempt::new(
                Language::Css,
                input.len() as u64,
                &input_digest,
                &package,
                destination,
            )
        };
        let source_key = "asset\0style.css\0assets/style.css";
        let receipts = json!({
            "format": RECEIPTS_FORMAT,
            "copies": [{
                "key": source_key,
                "copy": {"binding": CopyBinding::new(
                    destination.into(), input.len() as u64, input_digest.clone(), "style.css".into(),
                )?, "identity": null},
                "compaction": {"outcome": "unchanged", "key": new_attempt().key, "reason": "source_map"}
            }]
        });
        root.write_private(&private("out", RECEIPTS), &serde_json::to_vec(&receipts)?)?;
        std::fs::write(fixture.0.join("style.css"), input)?;
        for verify in [false, true] {
            let mut stage = root.stage_copies("out", &limits)?;
            let (receipts, _, _, witnessed) = load_receipts(&root, "out", &mut stage, true);
            let prior = receipts.first().ok_or_else(|| Error::missing("receipt"))?;
            let cached = prior
                .compaction
                .as_ref()
                .ok_or_else(|| Error::missing("compaction"))?;
            let binding = prior.copy.binding();
            let digest = |cached| witness(std::iter::once((cached, prior.key.as_str(), binding)));
            let other = Cached::Unchanged {
                key: new_attempt().key,
                reason: "nothing_to_remove".into(),
                memory_bytes: None,
            };
            assert_ne!(digest(cached), digest(&other));
            let mut attempt = new_attempt();
            attempt.reuse(
                prior,
                &Reuse {
                    root: &root,
                    output: "out",
                    limits: &limits,
                    complete: false,
                    // Verify must also rerun an unchanged result with a valid witness.
                    witnessed: witnessed || verify,
                    verify,
                },
            );
            stage.stage_file_observed("style.css", "style.css", destination, &NeverCancel)?;
            attempt.run(&mut stage, 0, &limits, false, false, &NeverCancel)?;
            assert_eq!(stage.read_slot(0, 1024)?, b"p{color:blue}");
        }
        Ok(())
    }

    #[test]
    fn a_witnessed_compaction_must_fit_the_current_capacity()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = HostRoot::authorize(&std::env::current_dir()?)?;
        let bounded = Limits::bounded();
        let large = Limits::native_documentation();
        let digest = sha256(b"input");
        let destination = "assets/style.css";
        let attempt = Attempt::new(
            Language::Css,
            bounded.memory_bytes / 8 + 1,
            &digest,
            &sha256(b"package"),
            destination,
        );
        let receipt: Receipt = serde_json::from_value(json!({
            "key": attempt.installed_key(),
            "copy": {"binding": CopyBinding::new(
                destination.into(), 12, sha256(b"p{color:red}"), "style.css".into(),
            )?, "identity": null},
            "compaction": {"outcome": "compacted", "key": attempt.key, "input": attempt.input}
        }))?;
        let mut reuse = Reuse {
            root: &root,
            output: "out",
            limits: &large,
            complete: false,
            witnessed: true,
            verify: false,
        };
        assert!(attempt.usable(&receipt, "style.css", &reuse));
        reuse.limits = &bounded;
        assert!(!attempt.usable(&receipt, "style.css", &reuse));
        Ok(())
    }

    #[test]
    fn a_changed_token_is_discarded_with_its_first_difference() -> Result<()> {
        let input = b"p { color: blue }";
        let limits = Limits::bounded();
        let binding = CopyBinding::new(
            "assets/style.css".into(),
            input.len() as u64,
            sha256(input),
            "style.css".into(),
        )?;
        let mut attempt = Attempt::new(
            Language::Css,
            binding.length,
            &binding.sha256,
            &sha256(b"package"),
            &binding.destination,
        );
        let wrong = Language::Css.compact(b"p { color: red }", &limits);
        assert!(attempt.check(input, wrong, &limits).is_none());
        let mut processing = Processing::default();
        attempt.observe(&binding, true, &mut processing);
        let counts = processing
            .processors
            .get("css")
            .ok_or_else(|| Error::missing("css processing counts"))?;
        assert!(counts.discarded.iter().any(|entry| {
            entry.path == binding.destination && entry.reason.contains("token differs")
        }));
        assert!(processing.records.iter().any(|record| {
            record.delivered.sha256 == binding.sha256 && record.edits.is_empty()
        }));
        Ok(())
    }
}
