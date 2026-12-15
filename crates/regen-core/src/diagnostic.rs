// SPDX-License-Identifier: Apache-2.0
//! Presentation of refusals. Keep the original error and provider records for evidence.
use crate::{Error, contracts::Disposition};
use std::fmt::{self, Write as _};

pub const MESSAGE_CHARACTERS: usize = 400;
pub const SIZE_ADVICE: &str =
    ". Reduce or split the workload: https://regen.critx.ai/guide/workload-size/";

fn escape(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Take whole escapes only. Return the number of source characters consumed.
fn push(out: &mut String, text: &str, mut room: usize) -> usize {
    let mut consumed = 0;
    for c in text.chars() {
        let width = if escape(c) {
            c.escape_default().len()
        } else {
            1
        };
        if width > room {
            break;
        }
        if width == 1 {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
        room -= width;
        consumed += 1;
    }
    consumed
}

/// One line, with the size of any omission. Keep both ends of a size refusal:
/// the operation often precedes a long filename and the quantities follow it.
fn bounded(text: &str, advice: &str) -> String {
    let room = MESSAGE_CHARACTERS - advice.len();
    let mut out = String::with_capacity(text.len().min(room) + advice.len());
    let total = text.chars().count();
    if total > room || push(&mut out, text, room) < total {
        out.clear();
        let tail = if advice.is_empty() { 0 } else { 140 };
        let head = push(&mut out, text, room - tail - 44);
        let mut rest = text.len();
        let mut left = tail;
        let mut kept = head;
        for (index, c) in text.char_indices().rev().take(tail) {
            let width = if escape(c) {
                c.escape_default().len()
            } else {
                1
            };
            if width > left {
                break;
            }
            left -= width;
            rest = index;
            kept += 1;
        }
        let _ = write!(out, "… ({} more characters)", total - kept);
        if let Some(end) = text.get(rest..) {
            push(&mut out, end, tail);
        }
    }
    out.push_str(advice);
    out
}

/// Escape controls without expanding a large quoted value into an unbounded allocation.
#[must_use]
pub fn bounded_message(text: &str) -> String {
    bounded(text, "")
}

/// Size advice for an aggregate refusal that retains its own disposition.
#[must_use]
pub fn size_message(text: &str) -> String {
    let text = text.strip_suffix(SIZE_ADVICE).unwrap_or(text);
    bounded(text.strip_suffix('.').unwrap_or(text), SIZE_ADVICE)
}

impl Error {
    /// A bounded message for a CLI or service reply, not a change to the recorded cause.
    #[must_use]
    pub fn diagnostic_message(&self) -> String {
        if self.count_depth_limit.is_some()
            || (self.disposition == Disposition::LimitExceeded && self.code != "busy")
        {
            size_message(&self.message)
        } else {
            bounded_message(&self.message)
        }
    }

    /// Human form with location and remedy outside the quoted message's budget.
    #[must_use]
    pub fn diagnostic(&self) -> impl fmt::Display + '_ {
        self.located(self.diagnostic_message())
    }

    /// The inner cause when the enclosing diagnostic already gives size advice.
    #[must_use]
    pub fn diagnostic_without_advice(&self) -> impl fmt::Display + '_ {
        self.located(bounded_message(&self.message))
    }

    fn located(&self, message: String) -> impl fmt::Display + '_ {
        fmt::from_fn(move |out| {
            write!(out, "{}: {message}", self.code)?;
            // Report mapping already states both locations at the start of its message.
            if let Some(offset) = self.offset
                && self.mapping_line.is_none()
            {
                write!(out, " (byte {offset})")?;
            }
            if let Some(hint) = self.hint {
                write!(out, ". {hint}")?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_advice_fits_at_the_boundary_without_modifying_the_recorded_cause() {
        let room = MESSAGE_CHARACTERS - SIZE_ADVICE.len();
        let cause = Error::limit("é".repeat(room)).at(71);
        let message = cause.diagnostic_message();
        assert_eq!(message.chars().count(), MESSAGE_CHARACTERS);
        assert!(message.starts_with(&cause.message));
        assert_eq!(size_message(&message), message);
        assert_eq!(
            cause.diagnostic_without_advice().to_string(),
            cause.to_string()
        );
        assert_eq!(
            cause.diagnostic().to_string(),
            format!("limit_exceeded: {message} (byte 71)")
        );

        let over = Error::limit(format!("{}\n", cause.message));
        let cut = over.diagnostic_message();
        assert!(cut.chars().count() <= MESSAGE_CHARACTERS && cut.ends_with(SIZE_ADVICE));
        assert!(cut.contains("more characters)") && cut.contains("\\n"));
        assert_eq!(
            bounded_message("a\u{1b}[3m\u{2028}b"),
            "a\\u{1b}[3m\\u{2028}b"
        );
    }
}
