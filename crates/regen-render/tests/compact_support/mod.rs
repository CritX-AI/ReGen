// SPDX-License-Identifier: Apache-2.0
//! Shared helpers of the compaction tests: running a compactor with its check,
//! and a small generator of token sequences with a fixed seed.
use regen_core::contracts::Limits;
use regen_render::compact::{Language, Outcome, Unchanged};

/// Compacts `input`, checks the output, compacts the output again and
/// requires that nothing changes. Returns the output (the input when it was
/// kept unchanged) or a message.
pub fn compacted(language: Language, input: &str) -> Result<String, String> {
    let limits = Limits::bounded();
    match language.compact(input.as_bytes(), &limits) {
        Outcome::Unchanged(Unchanged::NothingToRemove) => Ok(input.to_owned()),
        Outcome::Unchanged(reason) => Err(format!("unchanged: {reason} for {input:?}")),
        Outcome::Compacted(compacted) => {
            let output = compacted.bytes();
            if output.len() >= input.len() {
                return Err(format!("not shorter: {input:?}"));
            }
            let mut rebuilt = Vec::new();
            let mut at = 0;
            for edit in compacted.edits() {
                let range = edit.range();
                if range.start < at || range.len() <= edit.replacement().bytes().len() {
                    return Err(format!("edit out of order or not shorter: {input:?}"));
                }
                rebuilt
                    .extend_from_slice(input.as_bytes().get(at..range.start).unwrap_or_default());
                rebuilt.extend_from_slice(edit.replacement().bytes());
                at = range.end;
            }
            rebuilt.extend_from_slice(input.as_bytes().get(at..).unwrap_or_default());
            if rebuilt != output {
                return Err(format!("edits do not give the output: {input:?}"));
            }
            language
                .check(input.as_bytes(), output, &limits)
                .map_err(|difference| format!("check: {difference} for {input:?}"))?;
            match language.compact(output, &limits) {
                Outcome::Unchanged(Unchanged::NothingToRemove) => {}
                _ => return Err(format!("not stable: {input:?}")),
            }
            String::from_utf8(output.to_vec()).map_err(|error| error.to_string())
        }
    }
}

/// The reason an input stays unchanged, if it does.
pub fn unchanged(language: Language, input: &[u8], limits: &Limits) -> Option<Unchanged> {
    match language.compact(input, limits) {
        Outcome::Unchanged(reason) => Some(reason),
        Outcome::Compacted(_) => None,
    }
}

/// Whether the check rejects `output` as a compaction of `input`.
pub fn rejected(language: Language, input: &str, output: &str) -> bool {
    language
        .check(input.as_bytes(), output.as_bytes(), &Limits::bounded())
        .is_err()
}

/// A xorshift generator with a fixed seed: the same sequence on every run.
pub struct Random(u64);

impl Random {
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n.max(1) as u64)).unwrap_or(0)
    }
    pub fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        let index = self.below(items.len());
        items.get(index).copied().unwrap_or_default()
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// Whitespace and comments between two tokens, in the given language's
/// comment syntax. Line comments are only produced when `line` is true.
pub fn gap(random: &mut Random, line: bool) -> String {
    let mut gap = String::new();
    for _ in 0..random.below(3) {
        let piece = match random.below(9) {
            0 => " ",
            1 => "  ",
            2 => "\n",
            3 => "\t",
            4 => "\r\n",
            5 => "/* c */",
            6 => "/*\n*/",
            7 if line => "// c\n",
            _ => "",
        };
        gap.push_str(piece);
    }
    gap
}
