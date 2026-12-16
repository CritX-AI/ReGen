// SPDX-License-Identifier: Apache-2.0
//! Execution limits and the output intervals required for insertion safety. No source graph.
use super::{
    Cancellation, Context, Environment, Error, Event, InsertionChecks, Limits, Observer,
    OutputContext, Policy, RefCell, Result, Write, ast, check, fmt, tera_error,
};
use std::ops::Range;

struct Active {
    direct: bool,
    enclosing: Option<usize>,
    first_write: usize,
    safe: bool,
}
struct Insertion {
    bytes: Range<usize>,
    enclosing: Option<usize>,
    direct: bool,
    safe: bool,
}
#[derive(Default)]
struct Execution {
    active: Vec<Active>,
    /// Frames pushed by the evaluator; `true` marks a macro frame.
    frames: Vec<bool>,
    macro_depth: usize,
    /// The observations a complete build's recorder would hold at this point.
    observations: u64,
    bytes: usize,
    expansions: Vec<Range<usize>>,
    insertions: Vec<Insertion>,
    last: Option<tera::observation::Location>,
    error: Option<Error>,
}
struct Guard<'a> {
    state: RefCell<Execution>,
    limits: &'a Limits,
    policy: &'a Policy,
    cancel: &'a dyn Cancellation,
}
impl fmt::Debug for Guard<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("TemplateExecutionGuard")
    }
}
impl Guard<'_> {
    /// Admit one more observation with the recorder's own comparisons over the
    /// same state: the observation count, the active depth, the pushed frames
    /// and the macro frames, each checked before the observation is counted.
    /// A complete build refuses exactly where this does; only the recorder's
    /// charge for retaining the observations is its own.
    fn admit(&self, s: &mut Execution) -> bool {
        if s.error.is_some() {
            return false;
        }
        if s.observations >= self.limits.units
            || s.active.len() as u64 > self.limits.depth
            || s.frames.len() as u64 > self.limits.alias_depth
            || s.macro_depth > 32
        {
            s.error = Some(Error::limit("template observation/recursion budget"));
            return false;
        }
        s.observations += 1;
        true
    }
}
impl Guard<'_> {
    /// The recorder's observation of entering `node`, then this guard's own
    /// insertion ranges and trust check for it.
    fn enter(&self, s: &mut Execution, loc: &tera::observation::Location, node: &ast::Node) {
        s.last = Some(loc.clone());
        self.admit(s);
        let mut enclosing = s.active.last().and_then(|a| a.enclosing);
        let direct = matches!(
            node,
            ast::Node::VariableBlock(..) | ast::Node::FilterSection(..)
        );
        if self.policy.context == OutputContext::HtmlText
            && matches!(node, ast::Node::VariableBlock(..))
        {
            enclosing = Some(s.expansions.len());
            let at = s.bytes;
            if (s.expansions.len() as u64 + 1) * size_of::<Range<usize>>() as u64
                > self.limits.memory_bytes / 8
            {
                s.error = Some(Error::limit("template insertion ranges"));
                return;
            }
            s.expansions.push(at..at);
        }
        let first_write = s.insertions.len();
        s.active.push(Active {
            direct,
            enclosing,
            first_write,
            safe: false,
        });
        if matches!(node, ast::Node::FilterSection(_, f, _) if f.filter.name == "safe")
            && !self.policy.trusted_safe
        {
            s.error = Some(Error::invalid(
                "untrusted_safe",
                "safe filter section requires explicit template-and-value trust",
            ));
        }
    }
}
impl Observer for Guard<'_> {
    fn checkpoint(&self) -> tera::Result<()> {
        if self.cancel.is_cancelled() || self.state.borrow().error.is_some() {
            Err(tera::Error::msg("template execution interrupted"))
        } else {
            Ok(())
        }
    }
    fn temporary_limit(&self) -> u64 {
        self.limits.output_bytes.min(self.limits.memory_bytes / 128)
    }
    fn expansion_limit(&self) -> u64 {
        self.limits
            .expansion_nodes
            .min(self.limits.memory_bytes / 128)
    }
    fn event(&self, event: Event<'_>) {
        let mut s = self.state.borrow_mut();
        if s.error.is_some() {
            return;
        }
        // Each arm admits the observations the recorder pushes for the event, in
        // the same order relative to its own state changes.
        match event {
            Event::Enter(loc, node) => self.enter(&mut s, loc, node),
            Event::Exit => {
                if let Some(active) = s.active.pop() {
                    let end = s.bytes;
                    if let Some(expansion) =
                        active.enclosing.and_then(|id| s.expansions.get_mut(id))
                    {
                        expansion.end = end;
                    }
                    if active.safe {
                        for insertion in s.insertions.iter_mut().skip(active.first_write) {
                            insertion.safe = true;
                        }
                    }
                    self.admit(&mut s);
                }
            }
            Event::Lookup { .. }
            | Event::Assignment { .. }
            | Event::Iteration { .. }
            | Event::Function { .. }
            | Event::ArgumentEnd { .. } => {
                self.admit(&mut s);
            }
            Event::Expression { safe, location, .. } => {
                if location.is_some() {
                    self.admit(&mut s);
                }
                if safe {
                    self.admit(&mut s);
                    if !self.policy.trusted_safe {
                        s.error = Some(Error::invalid(
                            "untrusted_safe",
                            "safe interpolation requires explicit template-and-value trust",
                        ));
                    } else if let Some(a) = s.active.last_mut() {
                        a.safe = true;
                    }
                }
            }
            Event::Frame { kind, .. } => {
                self.admit(&mut s);
                let is_macro = kind == "macro";
                s.frames.push(is_macro);
                if is_macro {
                    s.macro_depth += 1;
                    if s.macro_depth > 32 {
                        s.error = Some(Error::limit("selected Tera macro recursion depth 32"));
                        return;
                    }
                }
                if kind == "loop" {
                    self.admit(&mut s);
                }
            }
            Event::Pop => {
                if let Some(is_macro) = s.frames.pop() {
                    s.macro_depth -= usize::from(is_macro);
                    self.admit(&mut s);
                }
            }
            Event::MacroArguments | Event::ArgumentBegin => {}
        }
    }
}
struct Writer<'a, 'b> {
    guard: &'a Guard<'b>,
    bytes: Vec<u8>,
}
impl Write for Writer<'_, '_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let mut s = self.guard.state.borrow_mut();
        let limits = self.guard.limits;
        let start = self.bytes.len();
        let end = start.saturating_add(data.len());
        if end as u64 > limits.output_bytes.min(limits.memory_bytes / 4) {
            s.error = Some(Error::limit("rendered output bytes"));
        }
        if s.error.is_some() || self.guard.cancel.is_cancelled() {
            return Err(std::io::Error::other("bounded output interrupted"));
        }
        // The recorder records every write as one observation.
        if !self.guard.admit(&mut s) {
            return Err(std::io::Error::other("bounded output interrupted"));
        }
        if self.guard.policy.context == OutputContext::HtmlText
            && let Some(a) = s.active.last()
            && (a.direct || a.enclosing.is_some())
        {
            let insertion = Insertion {
                bytes: start..end,
                enclosing: a.enclosing,
                direct: a.direct,
                safe: false,
            };
            if (s.insertions.len() as u64 + 1) * size_of::<Insertion>() as u64
                > limits.memory_bytes / 8
            {
                s.error = Some(Error::limit("template insertion ranges"));
                return Err(std::io::Error::other("bounded output interrupted"));
            }
            s.insertions.push(insertion);
        }
        self.bytes
            .try_reserve(data.len())
            .map_err(std::io::Error::other)?;
        self.bytes.extend_from_slice(data);
        s.bytes = end;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn render(
    engine: &Environment<'_>,
    entry: &str,
    context: &Context,
    cancel: &dyn Cancellation,
    page: super::PageCheck<'_>,
) -> Result<(Vec<u8>, Option<crate::html::DomNode>)> {
    let guard = Guard {
        state: RefCell::default(),
        limits: engine.limits,
        policy: engine.policy,
        cancel,
    };
    let mut output = Writer {
        guard: &guard,
        bytes: Vec::new(),
    };
    let template = engine.tera.get_template(entry).map_err(tera_error)?;
    let result =
        tera::Renderer::new(template, &engine.tera, context).render_observed(&guard, &mut output);
    check(cancel)?;
    if let Some(error) = guard.state.borrow_mut().error.take() {
        return Err(error);
    }
    result.map_err(|native| {
        let mut error = tera_error(native);
        if let Some(loc) = &guard.state.borrow().last {
            error.message = format!(
                "{} (last evaluated {}, bytes {}..{})",
                error.message, loc.source, loc.start, loc.end
            );
        }
        error
    })?;
    if engine.policy.context == OutputContext::HtmlText {
        let doc = page.parse(&output.bytes, engine.limits, cancel)?;
        let scripts = if page.site {
            context.get("library_scripts")
        } else {
            None
        };
        let checks = InsertionChecks::new(&doc, engine.policy, engine.limits, cancel, scripts);
        let s = guard.state.borrow();
        for i in &s.insertions {
            let expansion = i
                .enclosing
                .and_then(|index| s.expansions.get(index))
                .cloned();
            if checks.forbidden(&doc, i.bytes.clone(), i.direct, expansion, i.safe) {
                return Err(Error::invalid(
                    "unsafe_html_context",
                    format!(
                        "interpolation at output UTF-8 bytes {}..{} requires HTML text or an explicitly selected safe quoted site attribute",
                        i.bytes.start, i.bytes.end
                    ),
                ));
            }
        }
        let finished = page.finish(doc, &mut [])?;
        return Ok((finished.replacement.unwrap_or(output.bytes), finished.tree));
    }
    Ok((output.bytes, None))
}
