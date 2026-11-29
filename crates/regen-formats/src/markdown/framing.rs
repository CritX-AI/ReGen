// SPDX-License-Identifier: Apache-2.0
//! Exact raw-byte framing shared by contiguous parsing and diagnostic reads.
use super::{Delimiters, Frontmatter};
use regen_core::{Error, Result};

pub(crate) struct Scanner {
    delimiter: &'static [u8; 3],
    position: usize,
    line_start: usize,
    line_bytes: usize,
    prefix: [u8; 4],
    opening_end: Option<usize>,
    closed: Option<Delimiters>,
    finished: bool,
}
impl Scanner {
    pub(crate) fn new(mode: Frontmatter) -> Option<Self> {
        let delimiter = match mode {
            Frontmatter::None => return None,
            Frontmatter::Yaml => b"---",
            Frontmatter::Toml => b"+++",
        };
        Some(Self {
            delimiter,
            position: 0,
            line_start: 0,
            line_bytes: 0,
            prefix: [0; 4],
            opening_end: None,
            closed: None,
            finished: false,
        })
    }
    #[cfg(feature = "yaml")]
    pub(crate) fn finished(&self) -> bool {
        self.finished
    }
    pub(crate) fn feed(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() && !self.finished {
            let newline = bytes.iter().position(|byte| *byte == b'\n');
            let length = newline.unwrap_or(bytes.len());
            if self.line_bytes < self.prefix.len() {
                let copied = length.min(self.prefix.len() - self.line_bytes);
                self.prefix[self.line_bytes..self.line_bytes + copied]
                    .copy_from_slice(&bytes[..copied]);
            }
            self.line_bytes += length;
            self.position += length;
            if newline.is_some() {
                self.position += 1;
                self.close_line(true);
                bytes = &bytes[length + 1..];
            } else {
                break;
            }
        }
    }
    fn close_line(&mut self, newline: bool) {
        let matches = (self.line_bytes == 3
            || (newline && self.line_bytes == 4 && self.prefix[3] == b'\r'))
            && &self.prefix[..3] == self.delimiter;
        if let Some(opening_end) = self.opening_end {
            if matches {
                self.closed = Some(Delimiters {
                    opening: 0..opening_end,
                    metadata: opening_end..self.line_start,
                    closing: self.line_start..self.position,
                });
                self.finished = true;
            }
        } else if matches {
            self.opening_end = Some(self.position);
        } else {
            self.finished = true;
        }
        self.line_start = self.position;
        self.line_bytes = 0;
    }
    pub(crate) fn finish(mut self) -> Result<Option<Delimiters>> {
        if !self.finished && self.line_bytes != 0 {
            self.close_line(false);
        }
        if self.closed.is_none() && self.opening_end.is_some() {
            return Err(Error::invalid(
                "frontmatter_unterminated",
                "selected frontmatter opening has no matching closing delimiter",
            )
            .at(0));
        }
        Ok(self.closed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_first_closer_and_eof_rules_survive_every_pair_of_read_cuts() {
        type Regions = Option<([usize; 2], [usize; 2], [usize; 2])>;
        let cases: &[(Frontmatter, &[u8], std::result::Result<Regions, &str>)] = &[
            (
                Frontmatter::Yaml,
                b"---\r\nx\n---\r\nbody",
                Ok(Some(([0, 5], [5, 7], [7, 12]))),
            ),
            (
                Frontmatter::Yaml,
                b"---\n---",
                Ok(Some(([0, 4], [4, 4], [4, 7]))),
            ),
            (
                Frontmatter::Yaml,
                b"---\n---\n---\n",
                Ok(Some(([0, 4], [4, 4], [4, 8]))),
            ),
            (
                Frontmatter::Yaml,
                b"---\n---\r",
                Err("frontmatter_unterminated"),
            ),
            (Frontmatter::Yaml, b"---", Err("frontmatter_unterminated")),
            (Frontmatter::Yaml, b"\xef\xbb\xbf---\n---\n", Ok(None)),
            (Frontmatter::Toml, b"---\n---\n", Ok(None)),
            (
                Frontmatter::Toml,
                b"+++\r\n\x00\n+++\n",
                Ok(Some(([0, 5], [5, 7], [7, 11]))),
            ),
        ];
        for (mode, bytes, expected) in cases {
            for first in 0..=bytes.len() {
                for second in first..=bytes.len() {
                    let mut scanner = Scanner::new(*mode).unwrap();
                    scanner.feed(&bytes[..first]);
                    scanner.feed(&bytes[first..second]);
                    scanner.feed(&bytes[second..]);
                    let actual = scanner
                        .finish()
                        .map(|delimiters| {
                            delimiters.map(|d| {
                                (
                                    [d.opening.start, d.opening.end],
                                    [d.metadata.start, d.metadata.end],
                                    [d.closing.start, d.closing.end],
                                )
                            })
                        })
                        .map_err(|error| error.code);
                    assert_eq!(&actual, expected, "{bytes:?} cuts {first}/{second}");
                }
            }
        }
    }
}
