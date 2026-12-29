// SPDX-License-Identifier: Apache-2.0
//! Approved intermediate representations. A JSON array of records, an ordered
//! XML tree and a requirements view are not interchangeable just because all
//! three have JSON writers. No input bytes participate in selecting a route.
use super::Route;
use crate::{Context, Profile, source};
use regen_core::{Cancellation, Error, Result, StreamHasher, contracts::Limits};

/// A checked path between distinct profiles without a direct conversion.
#[derive(Debug)]
pub struct Chain {
    source: Profile,
    target: Profile,
    steps: Vec<Route>,
}

/// The bytes that entered one adapter. Only this binding survives the step.
#[derive(Debug)]
pub struct Input {
    pub bytes: usize,
    pub sha256: String,
}

/// The product and the ordered inputs, starting with the original artifact.
#[derive(Debug)]
pub struct Converted {
    pub bytes: Vec<u8>,
    pub inputs: Vec<Input>,
}

/// The first failed step (one-based), its cause and the inputs observed so far.
#[derive(Debug)]
pub struct Stopped {
    pub step: usize,
    pub error: Error,
    pub inputs: Vec<Input>,
}

impl Chain {
    /// Resolve only the declared shape-compatible path, using the default
    /// checked adapter at each boundary. Never substitute a different mode.
    #[must_use]
    pub fn select(source: Profile, target: Profile) -> Option<Self> {
        let via = super::formal::select(source, target)?;
        Self::connect(source, target, via.as_slice())
    }

    /// Resolve an explicit caller-requested `--via` path (`via != "auto"`):
    /// admits every canonical `Chain::select` path as well as explicit multi-hop
    /// chains within shape-compatible families (deployment `critx.workload-spec/2`,
    /// markup `AsciiDoc`/`CommonMark`/`Rst`/`Html`/`Xhtml`, and `Reqif --via json --to Toml`
    /// requirement view symmetry).
    #[must_use]
    pub fn select_explicit(source: Profile, target: Profile, via: &[Profile]) -> Option<Self> {
        if source == target || via.is_empty() || via.len() >= 15 {
            return None;
        }
        for (i, &hop) in via.iter().enumerate() {
            if hop == source
                || hop == target
                || via.get(..i).is_some_and(|prev| prev.contains(&hop))
            {
                return None;
            }
        }
        if super::formal::select(source, target).is_some_and(|path| path.as_slice() == via) {
            return Self::connect(source, target, via);
        }
        // A table belongs to a single application domain. Do not launder
        // a workload into a requirements view via several generic writers.
        let nodes = || {
            std::iter::once(source)
                .chain(via.iter().copied())
                .chain([target])
        };
        let has_workload = nodes().any(crate::is_workload);
        let has_requirements = nodes().any(crate::is_requirements);
        let has_foundation = nodes().any(|p| crate::is_foundation(p) || crate::is_cert(p));
        let general = |p| matches!(p, Profile::Json | Profile::Yaml | Profile::Toml);
        let special = matches!(
            (source, via, target),
            (
                Profile::Yaml,
                [Profile::Json, Profile::Jsonl],
                Profile::Csv | Profile::Tsv
            ) | (
                Profile::Csv | Profile::Tsv,
                [Profile::Jsonl, Profile::Json],
                Profile::Yaml
            ) | (Profile::Reqif, [Profile::Json], Profile::Toml)
        );
        if !special
            && ((has_workload && has_requirements)
                || (nodes().any(general) && !(has_workload || has_foundation)))
        {
            return None;
        }
        // A caller can deliberately choose a non-default view, e.g.
        // ReqIF -> JSON -> TOML instead of the direct configuration export.
        // Every junction still has to carry the previous adapter's shape.
        Self::connect(source, target, via)
    }

    fn connect(source: Profile, target: Profile, via: &[Profile]) -> Option<Self> {
        let mut steps = Vec::with_capacity(via.len() + 1);
        let mut previous = None;
        let mut from = source;
        for to in via.iter().copied().chain([target]) {
            if previous.is_some_and(|p| !super::formal::compatible(p, from, to)) {
                return None;
            }
            let route = Route::select(None, from, to)?;
            route.plain()?;
            steps.push(route);
            previous = Some(from);
            from = to;
        }
        Some(Self {
            source,
            target,
            steps,
        })
    }

    #[must_use]
    pub fn steps(&self) -> &[Route] {
        &self.steps
    }

    pub fn via(&self) -> impl Iterator<Item = Profile> + '_ {
        self.steps.iter().skip(1).map(|step| step.key().1)
    }

    #[must_use]
    pub const fn endpoints(&self) -> (Profile, Profile) {
        (self.source, self.target)
    }

    /// Check the roles before opening any supplied resources. A mapping for
    /// plain SQL rows or a table of requirements cannot replace a default mode.
    ///
    /// # Errors
    /// A named resource has no consumer on this path.
    pub fn resources(&self, [config, mapping, loss]: [bool; 3]) -> Result<()> {
        use Profile::{
            CertAssuranceCase, CritxInventory, Json, NeedsJson, Reqif, Rst, RstNeeds, Sysml,
            SysmlJson,
        };
        let uses = |p| self.source == p || self.target == p || self.via().any(|via| via == p);
        if config && !uses(RstNeeds) {
            return Err(Error::invalid(
                "usage",
                "--needs-config requires an rst-needs step",
            ));
        }
        if mapping
            && !self.steps.iter().any(|r| {
                matches!(
                    r.key(),
                    (_, CertAssuranceCase, CritxInventory)
                        | (_, Reqif, Json | RstNeeds)
                        | (_, Json | RstNeeds, Reqif)
                        | (_, RstNeeds, Sysml | SysmlJson)
                        | (_, Sysml | SysmlJson, RstNeeds)
                )
            })
        {
            return Err(Error::invalid(
                "usage",
                "no step reads this --mapping; use a direct conversion with the matching mode",
            ));
        }
        if loss
            && !uses(NeedsJson)
            && !matches!(self.target, Reqif | RstNeeds | Sysml)
            && !(self.target == Rst && uses(Json))
            && !self.steps.iter().any(|r| {
                matches!(
                    r.key(),
                    (_, Reqif | Sysml | SysmlJson, RstNeeds)
                        | (_, RstNeeds, Reqif | Sysml | Profile::Csv)
                ) || (crate::is_requirements(r.key().1) && r.key().2 == Profile::CertPolicy)
            })
        {
            return Err(Error::invalid(
                "usage",
                "no step reads a requirements --loss selection; omit it",
            ));
        }
        Ok(())
    }

    /// Admit the retained metadata and resources before capturing the source.
    ///
    /// # Errors
    /// No room for the bindings or resources at this capacity.
    pub fn input_limit(&self, limits: &Limits, resources: u64) -> Result<u64> {
        let memory = self.working_memory(limits, resources)?;
        Ok(limits
            .input_resource_bytes
            .min(memory)
            .min(limits.stream_bytes.saturating_sub(resources)))
    }

    fn working_memory(&self, limits: &Limits, resources: u64) -> Result<u64> {
        // Vec storage plus one 64-byte hexadecimal SHA-256 per input. The
        // current artifact is charged separately by the reader of each step.
        let overhead = self.steps.capacity() * size_of::<Route>()
            + self.steps.len() * (size_of::<Input>() + 64);
        remaining(
            "memory_bytes",
            limits.memory_bytes,
            resources.saturating_add(overhead as u64),
            "chain bindings and resources",
        )
    }

    /// Run on adjacent encoded artifacts, retaining no previous product and
    /// building no evidence. `stream_bytes` covers the resource, source and
    /// product bytes together; `output_bytes` covers all products, `spool_bytes`
    /// the final one. Each adapter also enforces its own plain parser limits.
    ///
    /// # Errors
    /// The first refused admission, adapter error or cancellation, with its step.
    pub fn convert(
        &self,
        mut bytes: Vec<u8>,
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> std::result::Result<Converted, Box<Stopped>> {
        let mut inputs = Vec::new();
        let mut step = 1;
        let run = || -> Result<Vec<u8>> {
            #[cfg(feature = "sql")]
            if context.sql.options.tables.is_some()
                || (context.sql.options.strict && !crate::sql::is_dump(self.source))
            {
                return Err(Error::invalid(
                    "usage",
                    "a chain uses typed dumps without a table mapping; strict requires a dump source",
                ));
            }
            let resources = [context.needs_configuration, context.mapping, context.loss];
            self.resources(resources.map(|r| r.is_some()))?;
            let retained = resources
                .into_iter()
                .flatten()
                .map(|r| r.len() as u64)
                .sum();
            let memory = self.working_memory(limits, retained)?;
            let mut stream = remaining(
                "stream_bytes",
                limits.stream_bytes,
                retained.saturating_add(bytes.len() as u64),
                "chain inputs and resources",
            )?;
            let mut output = limits.output_bytes;
            source::Budget::new(
                limits,
                cancel,
                bytes.capacity() as u64 + (limits.memory_bytes - memory),
            )?;
            inputs.reserve_exact(self.steps.len());
            for (index, route) in self.steps.iter().enumerate() {
                step = index + 1;
                let (mode, from, to) = route.key();
                let mut digest = StreamHasher::new();
                for chunk in bytes.chunks(64 << 10) {
                    source::check_cancel(cancel)?;
                    digest.update(chunk);
                }
                inputs.push(Input {
                    bytes: bytes.len(),
                    sha256: digest.finish(),
                });
                // The reader charges the borrowed length, not spare capacity.
                // Limit the writer before spending the remaining aggregate.
                let mut stage = *limits;
                stage.memory_bytes = memory.saturating_sub((bytes.capacity() - bytes.len()) as u64);
                let (limit, allowed, available) = output_bound(
                    limits,
                    output,
                    stream,
                    memory.saturating_sub(bytes.capacity() as u64),
                    step == self.steps.len(),
                );
                if available == 0 {
                    // A stage needs a positive writer budget. Its actual size is not yet known.
                    return Err(source::Refusal {
                        limit,
                        what: "chain output budget",
                        observed: allowed.saturating_add(1),
                        allowed,
                        quantity: source::Quantity::Bytes,
                        exact: false,
                    }
                    .record());
                }
                stage.output_bytes = available;
                source::check_cancel(cancel)?;
                let default_needs_context;
                let step_context = if context.needs_configuration.is_none()
                    && (from == Profile::RstNeeds || to == Profile::RstNeeds)
                    && (to == Profile::CertPolicy || self.target == Profile::CertPolicy)
                {
                    default_needs_context = Context {
                        needs_configuration: Some(crate::DEFAULT_CERT_NEEDS_CONFIG),
                        ..*context
                    };
                    &default_needs_context
                } else if context.needs_configuration.is_none()
                    && (from == Profile::RstNeeds || to == Profile::RstNeeds)
                    && (matches!(
                        self.source,
                        Profile::Csv
                            | Profile::Tsv
                            | Profile::Jsonl
                            | Profile::CritxPlan
                            | Profile::CertAssuranceCase
                            | Profile::CertExamination
                    ) || self.via().any(|p| p == Profile::Csv)
                        || matches!(self.target, Profile::Csv | Profile::Tsv | Profile::Jsonl))
                {
                    default_needs_context = Context {
                        needs_configuration: Some(crate::DEFAULT_NEEDS_CONFIG),
                        ..*context
                    };
                    &default_needs_context
                } else {
                    context
                };
                #[cfg(feature = "requirements")]
                check_resources(from, to, step_context, &stage)?;
                let produced = crate::convert_plain(
                    mode,
                    from,
                    to,
                    &bytes,
                    step_context,
                    &stage,
                    cancel,
                    true,
                )
                .map_err(|error| source::bind_output(error, limit, allowed, available))?;
                // Also cover adapters that return a buffer directly (CSV).
                let mut live = source::Budget::new(&stage, cancel, bytes.len() as u64)?;
                live.charge_named(produced.capacity(), "retained chain output")?;
                stream -= produced.len() as u64;
                output -= produced.len() as u64;
                bytes = produced;
            }
            source::check_cancel(cancel)?;
            Ok(bytes)
        };
        match run() {
            Ok(bytes) => Ok(Converted { bytes, inputs }),
            Err(error) => Err(Box::new(Stopped {
                step,
                error,
                inputs,
            })),
        }
    }
}

fn remaining(limit: &'static str, allowed: u64, used: u64, what: &'static str) -> Result<u64> {
    source::Ceiling {
        limit,
        allowed,
        quantity: source::Quantity::Bytes,
    }
    .admit(used, what)?;
    Ok(allowed - used)
}

// Keep the name and total alongside the writer's remaining allowance. Prefer
// a fixed ceiling on ties: more memory cannot admit a byte past that ceiling.
fn output_bound(
    limits: &Limits,
    output: u64,
    stream: u64,
    memory: u64,
    last: bool,
) -> (&'static str, u64, u64) {
    let (file, bytes) = if last {
        ("spool_bytes", limits.spool_bytes)
    } else {
        ("input_resource_bytes", limits.input_resource_bytes)
    };
    let mut bound = ("output_bytes", limits.output_bytes, output);
    for candidate in [
        ("stream_bytes", limits.stream_bytes, stream),
        (file, bytes, bytes),
        ("memory_bytes", limits.memory_bytes, memory),
    ] {
        if candidate.2 < bound.2 {
            bound = candidate;
        }
    }
    bound
}

// The JSON writers for these views inspect only individual resource fields.
// Admit the closed documents first; never accept an unrelated mapping as a
// no-op. Cross-format requirements adapters already parse both in full.
#[cfg(feature = "requirements")]
fn check_resources(
    from: Profile,
    to: Profile,
    context: &Context<'_>,
    limits: &Limits,
) -> Result<()> {
    use crate::requirements::{loss::Loss, mapping::Mapping};
    use Profile::{Json, Reqif, Sysml};
    if matches!((from, to), (Json, Reqif | Sysml))
        && let Some(loss) = context.loss
    {
        Loss::parse(loss, limits)?;
    }
    if matches!((from, to), (Json, Reqif) | (Reqif, Json))
        && let Some(bytes) = context.mapping
    {
        let mut mapping = Mapping::parse(bytes, limits)?;
        let defaults = Mapping::default();
        mapping
            .reqif
            .text_attribute
            .clone_from(&defaults.reqif.text_attribute);
        mapping
            .reqif
            .title_attribute
            .clone_from(&defaults.reqif.title_attribute);
        if mapping != defaults {
            return Err(Error::invalid(
                "requirements_mapping",
                "a ReqIF view reads only reqif.text_attribute and reqif.title_attribute; use a requirements pair for other mappings",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, contracts::Disposition};

    #[test]
    fn adjacent_buffers_and_aggregate_boundaries()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let pair = (Profile::Yaml, Profile::Jsonl);
        let selected = Chain::select(pair.0, pair.1);
        assert_eq!(
            selected.is_some(),
            cfg!(all(feature = "yaml", feature = "jsonl"))
        );
        let Some(path) = selected else { return Ok(()) };
        assert_eq!(path.endpoints(), pair);
        assert_eq!(
            path.steps().first().map(|r| r.key().0),
            Some("yaml-to-json-checked")
        );
        // Source [1], intermediate [1] LF, result 1 LF.
        let exact = Limits {
            output_bytes: 6,
            stream_bytes: 9,
            spool_bytes: 2,
            ..Limits::bounded()
        };
        let run = |limits: &Limits| {
            path.convert(b"[1]".to_vec(), &Context::default(), limits, &NeverCancel)
        };
        assert_eq!(path.input_limit(&exact, 7)?, 2);
        let converted = run(&exact).map_err(|stop| stop.error)?;
        assert_eq!(converted.bytes, b"1\n");
        assert_eq!(converted.inputs.last().map(|b| b.bytes), Some(4));
        for (limit, allowed) in [("output_bytes", 5), ("stream_bytes", 8), ("spool_bytes", 1)] {
            let mut limits = exact;
            match limit {
                "output_bytes" => limits.output_bytes = allowed,
                "stream_bytes" => limits.stream_bytes = allowed,
                _ => limits.spool_bytes = allowed,
            }
            let failure = run(&limits).err().ok_or("accepted an excess")?;
            assert_eq!(failure.step, 2);
            assert_eq!(failure.error.disposition, Disposition::LimitExceeded);
            assert_eq!(
                failure.inputs.last().map(|b| b.sha256.as_str()),
                Some(regen_core::sha256(b"[1]\n").as_str())
            );
            let refusal = source::Refusal::of(&failure.error).ok_or("missing byte refusal")?;
            assert_eq!(refusal.limit, limit);
            assert_eq!(refusal.quantity, source::Quantity::Bytes);
            assert_eq!((refusal.observed, refusal.allowed), (allowed + 1, allowed));
        }
        let limits = Limits {
            memory_bytes: 32768,
            ..Limits::bounded()
        };
        let mut input = Vec::with_capacity(32768);
        input.extend_from_slice(b"[1]");
        let stopped = path
            .convert(input, &Context::default(), &limits, &NeverCancel)
            .err()
            .ok_or("spare capacity not charged")?;
        assert_eq!(stopped.error.disposition, Disposition::LimitExceeded);
        assert_eq!(stopped.step, 1);
        Ok(())
    }

    #[cfg(all(feature = "yaml", feature = "jsonl"))]
    #[test]
    fn admission_and_exhaustion_charge_the_binding_budget()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let path = Chain::select(Profile::Yaml, Profile::Jsonl).ok_or("missing chain")?;
        let base = Limits::bounded();
        let held = base.memory_bytes - path.input_limit(&base, 0)?;
        let refused = |limits: Limits, step| {
            let stop = path
                .convert(b"[1]".to_vec(), &Context::default(), &limits, &NeverCancel)
                .err()
                .ok_or("accepted excess")?;
            assert_eq!(stop.step, step);
            let r = source::Refusal::of(&stop.error).ok_or("no refusal")?;
            assert_eq!(r.what, stop.error.message);
            assert_eq!(r.quantity, source::Quantity::Bytes);
            Ok::<_, &'static str>((r.limit, r.observed, r.allowed, r.exact))
        };
        let memory = |memory_bytes| Limits {
            memory_bytes,
            ..base
        };
        let stream = |stream_bytes| Limits {
            stream_bytes,
            ..base
        };
        assert_eq!(path.input_limit(&memory(held), 0)?, 0);
        assert_eq!(
            refused(memory(held - 1), 1)?,
            ("memory_bytes", held, held - 1, true)
        );
        assert_eq!(refused(stream(2), 1)?, ("stream_bytes", 3, 2, true));
        // A writer needs a positive budget. The product size is not yet known.
        assert_eq!(refused(stream(3), 1)?, ("stream_bytes", 4, 3, false));
        assert_eq!(
            refused(memory(held + 3), 1)?,
            ("memory_bytes", held + 4, held + 3, false)
        );
        let exhausted = Limits {
            output_bytes: 4,
            ..base
        };
        assert_eq!(refused(exhausted, 2)?, ("output_bytes", 5, 4, false));
        let intermediate = Limits {
            input_resource_bytes: 3,
            ..base
        };
        assert_eq!(
            refused(intermediate, 1)?,
            ("input_resource_bytes", 4, 3, true)
        );
        Ok(())
    }

    #[cfg(all(feature = "yaml", feature = "jsonl"))]
    #[test]
    fn cancellation_precedes_a_malformed_source() -> std::result::Result<(), &'static str> {
        struct Stop;
        impl Cancellation for Stop {
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        let path = Chain::select(Profile::Jsonl, Profile::Yaml).ok_or("missing chain")?;
        let stopped = path
            .convert(
                b"x".to_vec(),
                &Context::default(),
                &Limits::bounded(),
                &Stop,
            )
            .err()
            .ok_or("cancelled conversion ran")?;
        assert_eq!(stopped.error.disposition, Disposition::Cancelled);
        assert_eq!(stopped.step, 1);
        Ok(())
    }
}
