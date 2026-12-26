//! ReGen source-local observation patch over the sole Tera 1.20.1 renderer.
#![allow(missing_docs)]
use crate::{ast::Node, Result};
pub use pest::ParseGuard;
use std::sync::Arc;
/// Admission before native AST allocation or cloning. `bytes` is the
/// cumulative requested payload layout in this one construction operation.
/// The caller separately retains its parser queue and previous templates.
pub trait StorageGuard: std::fmt::Debug {
    fn admit(&self, bytes: usize) -> Result<()>;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub source: Arc<str>,
    pub start: usize,
    pub end: usize,
}
impl Location {
    pub fn new(start: usize, end: usize) -> Self {
        Self {
            source: Arc::from(""),
            start,
            end,
        }
    }
}
pub enum Event<'a> {
    Enter(&'a Location, &'a Node),
    Exit,
    Lookup {
        key: &'a str,
        whole_key: bool,
        frame: Option<usize>,
        kind: &'a str,
        iteration: Option<usize>,
        loop_key: Option<String>,
        value_id: Option<usize>,
        found: bool,
    },
    Assignment {
        key: &'a str,
        global: bool,
        frame: usize,
    },
    Iteration {
        frame: usize,
    },
    Frame {
        kind: &'a str,
        name: &'a str,
        template: &'a str,
    },
    Pop,
    Expression {
        safe: bool,
        location: Option<&'a Location>,
        executed: bool,
    },
    Function {
        name: &'a str,
        args: &'a std::collections::HashMap<String, serde_json::Value>,
    },
    MacroArguments,
    ArgumentBegin,
    ArgumentEnd {
        key: &'a str,
        defaulted: bool,
        location: Option<&'a Location>,
    },
}

impl core::fmt::Debug for Event<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Enter(..) => "Enter(..)",
            Self::Exit => "Exit",
            Self::Lookup { .. } => "Lookup(..)",
            Self::Assignment { .. } => "Assignment(..)",
            Self::Iteration { .. } => "Iteration(..)",
            Self::Frame { .. } => "Frame(..)",
            Self::Pop => "Pop",
            Self::Expression { .. } => "Expression(..)",
            Self::Function { .. } => "Function(..)",
            Self::MacroArguments => "MacroArguments",
            Self::ArgumentBegin => "ArgumentBegin",
            Self::ArgumentEnd { .. } => "ArgumentEnd(..)",
        })
    }
}
pub trait Observer: std::fmt::Debug {
    fn event(&self, event: Event<'_>);
    fn checkpoint(&self) -> Result<()>;
    fn expansion_limit(&self) -> u64 {
        u64::MAX
    }
    fn temporary_limit(&self) -> u64 {
        u64::MAX
    }
    fn budget(&self, bytes: u64) -> Result<()> {
        self.checkpoint()?;
        if bytes > self.temporary_limit() {
            Err(crate::Error::resource_limit("temporary value budget"))
        } else {
            Ok(())
        }
    }
    fn value_bytes(&self, value: &serde_json::Value) -> Result<u64> {
        use serde_json::Value;
        let bytes = match value {
            Value::String(text) => text.len() as u64 + 32,
            Value::Array(values) => {
                let mut bytes = 32u64;
                for value in values {
                    bytes = bytes.saturating_add(self.value_bytes(value)?);
                }
                bytes
            }
            Value::Object(values) => {
                let mut bytes = 64u64;
                for (key, value) in values {
                    bytes = bytes
                        .saturating_add(key.len() as u64 + 64)
                        .saturating_add(self.value_bytes(value)?);
                }
                bytes
            }
            _ => 32,
        };
        self.budget(bytes)?;
        Ok(bytes)
    }
    fn before_call(
        &self,
        name: &str,
        input: Option<&serde_json::Value>,
        args: &std::collections::HashMap<String, serde_json::Value>,
    ) -> Result<()> {
        let mut bytes = input
            .map(|value| self.value_bytes(value))
            .transpose()?
            .unwrap_or(0);
        for (key, value) in args {
            bytes = bytes
                .saturating_add(key.len() as u64)
                .saturating_add(self.value_bytes(value)?);
        }
        // Fixed-factor enabled transforms: Unicode case conversion, escaping,
        // addslashes, linebreaks, split headers, concat, group_by and sorting.
        // Cardinality products and JSON indentation need actual admission.
        self.budget(bytes.saturating_mul(64))?;
        let text = input.and_then(serde_json::Value::as_str).unwrap_or("");
        match name {
            "join" => {
                if let Some(values) = input.and_then(serde_json::Value::as_array) {
                    let separator = args
                        .get("sep")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let separators =
                        (values.len().saturating_sub(1) as u64).checked_mul(separator.len() as u64);
                    let Some(separators) = separators else {
                        return self.budget(u64::MAX);
                    };
                    let mut writer = AdmissionWriter {
                        observer: self,
                        bytes: separators,
                    };
                    self.budget(separators)?;
                    for value in values {
                        crate::context::ValueRender::render(value, &mut writer)?;
                    }
                }
            }
            "replace" => {
                let from = args
                    .get("from")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let to = args
                    .get("to")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let count = text.matches(from).count() as u64;
                self.budget(
                    count
                        .checked_mul(to.len() as u64)
                        .and_then(|size| size.checked_add(text.len() as u64))
                        .unwrap_or(u64::MAX),
                )?;
            }
            "indent" => {
                let lines = text.bytes().filter(|byte| *byte == b'\n').count() as u64 + 1;
                let prefix = args
                    .get("prefix")
                    .and_then(serde_json::Value::as_str)
                    .map_or(4, str::len) as u64;
                self.budget(
                    lines
                        .checked_mul(prefix)
                        .and_then(|size| size.checked_add(text.len() as u64))
                        .unwrap_or(u64::MAX),
                )?;
            }
            "json_encode" => {
                if let Some(value) = input {
                    let mut writer = AdmissionWriter {
                        observer: self,
                        bytes: 0,
                    };
                    if args
                        .get("pretty")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false)
                    {
                        serde_json::to_writer_pretty(&mut writer, value)?;
                    } else {
                        serde_json::to_writer(&mut writer, value)?;
                    }
                }
            }
            "range" => {
                let start = args
                    .get("start")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let end = args
                    .get("end")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let step = args
                    .get("step_by")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1);
                if step == 0 {
                    return Err(crate::Error::msg("range step_by must be positive"));
                }
                let count = end.saturating_sub(start).div_ceil(step);
                if count > self.expansion_limit() {
                    return Err(crate::Error::resource_limit("range expansion nodes"));
                }
                self.budget(count.checked_mul(32).unwrap_or(u64::MAX))?;
            }
            _ => {}
        }
        Ok(())
    }
}
pub(crate) struct AdmissionWriter<'a, O: Observer + ?Sized> {
    pub(crate) observer: &'a O,
    pub(crate) bytes: u64,
}
impl<O: Observer + ?Sized> std::io::Write for AdmissionWriter<'_, O> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.observer.checkpoint().map_err(std::io::Error::other)?;
        self.bytes = self.bytes.checked_add(bytes.len() as u64).ok_or_else(|| {
            std::io::Error::other(crate::Error::resource_limit("expansion byte overflow"))
        })?;
        self.observer
            .budget(self.bytes)
            .map_err(std::io::Error::other)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// A real Pest source occurrence; parent IDs refer only to this inventory.
#[derive(Clone, Debug)]
pub struct Occurrence {
    pub rule: String,
    pub start: usize,
    pub end: usize,
    pub parent: Option<usize>,
}
/// Observe the selected parser, including nonexecuted source and trivia gaps.
pub fn occurrences_bounded(
    input: &str,
    maximum: usize,
    depth: usize,
    guard: Option<&dyn ParseGuard>,
) -> Result<Vec<Occurrence>> {
    use crate::parser::{Rule, TeraParser};
    let parsed = TeraParser::parse_with_guard(Rule::template, input, guard)
        .map_err(|error| crate::Error::msg(error.to_string()))?;
    let mut out = Vec::new();
    visit_pairs(
        parsed,
        maximum,
        depth,
        guard,
        |pair, parent| {
            let span = pair.as_span();
            out.push(Occurrence {
                rule: format!("{:?}", pair.as_rule()),
                start: span.start(),
                end: span.end(),
                parent,
            });
            Ok(())
        },
        None,
    )?;
    Ok(out)
}
pub(crate) fn visit_pairs<'i>(
    pairs: pest::iterators::Pairs<'i, crate::parser::Rule>,
    maximum: usize,
    depth: usize,
    guard: Option<&dyn ParseGuard>,
    mut visit: impl FnMut(&pest::iterators::Pair<'i, crate::parser::Rule>, Option<usize>) -> Result<()>,
    budget: Option<&crate::storage::Budget<'_>>,
) -> Result<()> {
    use crate::parser::Rule;
    let mut pending = match budget {
        Some(budget) => budget.vector(1)?,
        None => Vec::with_capacity(1),
    };
    pending.push((pairs, None, 0usize, 0usize));
    let mut count = 0usize;
    while let Some((pairs, parent, level, operators)) = pending.last_mut() {
        let Some(pair) = pairs.next() else {
            pending.pop();
            continue;
        };
        if count >= maximum || level.saturating_add(*operators) > depth {
            if let Some(guard) = guard {
                guard.failed(pair.as_span().start(), "native occurrence/AST depth budget");
            }
            return Err(crate::Error::resource_limit(
                "native occurrence/AST depth budget",
            ));
        }
        visit(&pair, *parent)?;
        let id = count;
        count += 1;
        let level = *level;
        // Pratt's flat operator sequences own recursive boxed operands even
        // when their native rule depth is shallow. Charge their actual direct
        // operators along each native ancestry path before AST construction.
        let extra = if matches!(
            pair.as_rule(),
            Rule::basic_expr | Rule::comparison_val | Rule::comparison_expr | Rule::logic_expr
        ) {
            pair.clone()
                .into_inner()
                .filter(|p| {
                    matches!(
                        p.as_rule(),
                        Rule::op_plus
                            | Rule::op_minus
                            | Rule::op_times
                            | Rule::op_slash
                            | Rule::op_modulo
                            | Rule::op_lt
                            | Rule::op_lte
                            | Rule::op_gt
                            | Rule::op_gte
                            | Rule::op_eq
                            | Rule::op_ineq
                            | Rule::op_or
                            | Rule::op_and
                    )
                })
                .count()
        } else {
            0
        };
        let operators = operators.saturating_add(extra);
        let children = pair.into_inner();
        if children.len() > 0 {
            let next = (children, Some(id), level + 1, operators);
            match budget {
                Some(budget) => budget.push(&mut pending, next)?,
                None => pending.push(next),
            }
        }
    }
    Ok(())
}
