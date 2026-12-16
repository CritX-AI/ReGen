// SPDX-License-Identifier: Apache-2.0
//! A refusal says what was refused, which limit applied, the observed and the
//! allowed quantity where there is one, and what the person can do.
use std::fmt::Write;

use serde_json::{Map, Value};

pub(crate) const SIZE_ADVICE: &str =
    ". Reduce or split the workload: https://regen.critx.ai/guide/workload-size/";

const MESSAGE_CHARACTERS: usize = 400;

// Count the characters that reach the host, never split an escape.
fn excerpt(out: &mut String, text: &str, mut room: usize) {
    let mut source = text.chars().peekable();
    while let Some(c) = source.next() {
        let escaped = c.escape_debug();
        let width = escaped.len();
        if width > room || (width == room && source.peek().is_some()) {
            out.push('…');
            break;
        }
        out.extend(escaped);
        room -= width;
    }
}

/// Bound a protocol error for stderr, keeping the cause or size advice at the end.
#[must_use]
pub fn protocol_failure(message: &str) -> String {
    const PREFIX: &str = "regen-site-images: protocol failure: ";
    let mut room = MESSAGE_CHARACTERS - PREFIX.len();
    let mut split = message.len();
    for (index, c) in message.char_indices().rev() {
        let width = c.escape_debug().len();
        // Keep at least 96 characters for the operation and its context.
        if room < 96 + width {
            break;
        }
        room -= width;
        split = index;
    }
    let (head, tail) = message.split_at(split);
    let mut line = String::from(PREFIX);
    excerpt(&mut line, head, room);
    line.extend(tail.chars().flat_map(char::escape_debug));
    line
}

#[test]
fn protocol_failure_preserves_the_tail_at_the_escaped_boundary() {
    let prefix = "regen-site-images: protocol failure: batch: ";
    let tail = format!(
        " observed {}, allowed 4096; reduce image dimensions{SIZE_ADVICE}",
        u64::MAX
    );
    let room = MESSAGE_CHARACTERS - prefix.len() - tail.len();
    let exact = "a".repeat(room - 2);
    assert_eq!(
        protocol_failure(&format!("batch: {exact}\n{tail}")),
        format!("{prefix}{exact}\\n{tail}")
    );
    for long in [format!("{exact}\na"), "\u{1b}\n\u{202e}é".repeat(1000)] {
        let line = protocol_failure(&format!("batch: {long}{tail}"));
        assert!(line.chars().count() <= 400 && !line.contains(['\n', '\u{1b}', '\u{202e}']));
        assert!(line.starts_with(prefix) && line.contains('…') && line.ends_with(&tail));
    }
}

/// How the host classifies a refusal when it ends an invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The bytes or the recipe are not acceptable as they are.
    InvalidInput,
    /// A stated limit would be exceeded.
    Limit,
    /// The helper or its host did not behave as the contract says.
    Protocol,
}
impl Kind {
    #[must_use]
    pub(crate) fn disposition(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::Limit => "limit_exceeded",
            Self::Protocol => "protocol_error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub kind: Kind,
    /// Stable short code, such as `truncated` or `pixels`.
    pub code: &'static str,
    /// The limit's name, for a refusal by a limit.
    pub limit: Option<&'static str>,
    pub observed: Option<u64>,
    pub allowed: Option<u64>,
    pub message: String,
    pub remedy: &'static str,
}

impl Refusal {
    #[must_use]
    pub fn input(code: &'static str, message: impl Into<String>, remedy: &'static str) -> Self {
        Self {
            kind: Kind::InvalidInput,
            code,
            limit: None,
            observed: None,
            allowed: None,
            message: message.into(),
            remedy,
        }
    }
    #[must_use]
    pub fn limit(
        limit: &'static str,
        observed: u64,
        allowed: u64,
        message: impl Into<String>,
        remedy: &'static str,
    ) -> Self {
        Self {
            kind: Kind::Limit,
            code: limit,
            limit: Some(limit),
            observed: Some(observed),
            allowed: Some(allowed),
            message: message.into(),
            remedy,
        }
    }
    #[must_use]
    pub fn recipe(message: impl Into<String>) -> Self {
        Self::input(
            "recipe",
            message,
            "correct the recipe: see the closed form regen.site-images.recipe/1",
        )
    }
    #[must_use]
    pub fn protocol(message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Protocol,
            code: "protocol",
            limit: None,
            observed: None,
            allowed: None,
            message: message.into(),
            remedy: "run the helper only through a ReGen host that speaks the executable protocol",
        }
    }

    /// One line for a person: what happened, the quantities and the remedy.
    #[must_use]
    pub fn text(&self, subject: &str) -> String {
        let mut tail = String::new();
        if let (Some(limit), Some(allowed)) = (self.limit, self.allowed) {
            tail.push_str(" (limit ");
            excerpt(&mut tail, limit, 40);
            tail.push_str(": ");
            if let Some(observed) = self.observed {
                let _ = write!(tail, "observed {observed}, ");
            }
            let _ = write!(tail, "allowed {allowed})");
        }
        tail.push_str("; ");
        excerpt(&mut tail, self.remedy, 120);
        if self.limit.is_some() {
            tail.push_str(SIZE_ADVICE);
        }
        let room = MESSAGE_CHARACTERS - tail.chars().count() - 2;
        let mut text = String::with_capacity(MESSAGE_CHARACTERS);
        excerpt(&mut text, subject, 96.min(room / 2));
        let remaining = room - text.chars().count();
        text.push_str(": ");
        excerpt(&mut text, &self.message, 128.min(remaining));
        text.push_str(&tail);
        text
    }

    /// The refusal as a record field.
    #[must_use]
    pub fn value(&self) -> Value {
        let mut value = Map::new();
        value.insert("code".into(), self.code.into());
        value.insert("limit".into(), self.limit.map_or(Value::Null, Value::from));
        value.insert(
            "observed".into(),
            self.observed.map_or(Value::Null, Value::from),
        );
        value.insert(
            "allowed".into(),
            self.allowed.map_or(Value::Null, Value::from),
        );
        value.insert("message".into(), self.message.clone().into());
        value.insert("remedy".into(), self.remedy.into());
        Value::Object(value)
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text(self.code))
    }
}
impl std::error::Error for Refusal {}
