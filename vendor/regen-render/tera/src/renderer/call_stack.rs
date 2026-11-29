use serde::{ser::SerializeMap, Serialize, Serializer};
use serde_json::Value;
use std::borrow::Cow;
use std::convert::TryFrom;
use unicode_segmentation::UnicodeSegmentation;

use crate::context::dotted_pointer;
use crate::errors::{Error, Result};
use crate::renderer::for_loop::{ForLoop, ForLoopState, ForLoopValues};
use crate::renderer::stack_frame::{FrameContext, FrameType, StackFrame, Val};
use crate::template::Template;
use crate::Context;

// A borrowed snapshot preserves the dump's native merge order without cloning
// frame values, the user context or even keys. Only the admitted Vec is retained.
#[derive(Clone, Copy)]
enum DumpValue<'a> {
    Value(&'a Value),
    String(&'a str),
}
impl Serialize for DumpValue<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Value(value) => value.serialize(serializer),
            Self::String(value) => value.serialize(serializer),
        }
    }
}
struct DumpEntry<'a> {
    key: &'a str,
    value: DumpValue<'a>,
    order: usize,
    frame: Option<usize>,
    kind: &'static str,
    iteration: Option<usize>,
    loop_key: Option<&'a str>,
}
struct DumpContext<'a, 'b>(&'a [DumpEntry<'b>]);
impl Serialize for DumpContext<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for entry in self.0 {
            map.serialize_entry(entry.key, &entry.value)?;
        }
        map.end()
    }
}

/// Contains the user data and allows no mutation
#[derive(Debug)]
pub struct UserContext<'a> {
    /// Read-only context
    inner: &'a Context,
}

impl<'a> UserContext<'a> {
    /// Create an immutable user context to be used in the call stack
    pub fn new(context: &'a Context) -> Self {
        UserContext { inner: context }
    }

    pub fn find_value(&self, key: &str) -> Option<&'a Value> {
        self.inner.get(key)
    }

    pub fn find_value_by_dotted_pointer(&self, pointer: &str) -> Option<&'a Value> {
        let root = pointer
            .split('.')
            .next()
            .unwrap()
            .replace("~1", "/")
            .replace("~0", "~");
        let rest = &pointer[root.len() + 1..];
        self.inner
            .get(&root)
            .and_then(|val| dotted_pointer(val, rest))
    }
}

/// Contains the stack of frames
#[derive(Debug)]
pub struct CallStack<'a> {
    /// The stack of frames
    stack: Vec<StackFrame<'a>>,
    /// User supplied context for the render
    context: UserContext<'a>,
    pub observer: Option<&'a dyn crate::observation::Observer>,
}

impl<'a> CallStack<'a> {
    /// Create the initial call stack
    pub fn new(context: &'a Context, template: &'a Template) -> CallStack<'a> {
        CallStack {
            stack: vec![StackFrame::new(FrameType::Origin, "ORIGIN", template)],
            context: UserContext::new(context),
            observer: None,
        }
    }

    pub fn push_for_loop_frame(&mut self, name: &'a str, for_loop: ForLoop<'a>) {
        let tpl = self.stack.last().expect("Stack frame").active_template;
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Frame {
                kind: "loop",
                name,
                template: &tpl.name,
            });
        }
        self.stack
            .push(StackFrame::new_for_loop(name, tpl, for_loop));
    }

    pub fn push_macro_frame(
        &mut self,
        namespace: &'a str,
        name: &'a str,
        context: FrameContext<'a>,
        tpl: &'a Template,
    ) {
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Frame {
                kind: "macro",
                name,
                template: &tpl.name,
            });
        }
        self.stack
            .push(StackFrame::new_macro(name, tpl, namespace, context));
    }

    pub fn push_include_frame(&mut self, name: &'a str, tpl: &'a Template) {
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Frame {
                kind: "include",
                name,
                template: &tpl.name,
            });
        }
        self.stack.push(StackFrame::new_include(name, tpl));
    }

    /// Returns mutable reference to global `StackFrame`
    /// i.e gets first stack outside current for loops
    pub fn global_frame_mut(&mut self) -> &mut StackFrame<'a> {
        if self.current_frame().kind == FrameType::ForLoop {
            for stack_frame in self.stack.iter_mut().rev() {
                // walk up the parent stacks until we meet the current template
                if stack_frame.kind != FrameType::ForLoop {
                    return stack_frame;
                }
            }
            unreachable!("Global frame not found when trying to break out of for loop");
        } else {
            // Macro, Origin, or Include
            self.current_frame_mut()
        }
    }

    /// Returns mutable reference to current `StackFrame`
    pub fn current_frame_mut(&mut self) -> &mut StackFrame<'a> {
        self.stack.last_mut().expect("No current frame exists")
    }

    /// Returns immutable reference to current `StackFrame`
    pub fn current_frame(&self) -> &StackFrame<'a> {
        self.stack.last().expect("No current frame exists")
    }

    /// Pop the last frame
    pub fn pop(&mut self) {
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Pop);
        }
        self.stack.pop().expect("Mistakenly popped Origin frame");
    }

    pub fn lookup(&self, key: &str) -> Option<Val<'a>> {
        for (index, stack_frame) in self.stack.iter().enumerate().rev() {
            let found = stack_frame.find_value(key);
            if found.is_some() {
                if let Some(observer) = self.observer {
                    let loop_value = stack_frame.for_loop.as_ref();
                    observer.event(crate::observation::Event::Lookup {
                        key,
                        whole_key: false,
                        frame: Some(index),
                        kind: if stack_frame.find_value_in_frame(key).is_some() {
                            "binding"
                        } else {
                            "loop"
                        },
                        iteration: loop_value.map(|value| value.current),
                        loop_key: loop_value
                            .filter(|value| value.is_key_value())
                            .map(|value| value.get_current_key()),
                        value_id: match &found {
                            Some(Cow::Borrowed(value)) => Some(*value as *const Value as usize),
                            _ => None,
                        },
                        found: true,
                    });
                }
                return found;
            }

            // If we looked in a macro or origin frame, no point continuing
            // Origin is the last one and macro frame don't have access to parent frames
            if stack_frame.kind == FrameType::Macro || stack_frame.kind == FrameType::Origin {
                break;
            }
        }

        // Not in stack frame, look in user supplied context
        let found = if key.contains('.') {
            self.context.find_value_by_dotted_pointer(key)
        } else {
            self.context.find_value(key)
        };
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Lookup {
                key,
                whole_key: false,
                frame: None,
                kind: "context",
                iteration: None,
                loop_key: None,
                value_id: found.map(|value| value as *const Value as usize),
                found: found.is_some(),
            });
        }
        found.map(Cow::Borrowed)
    }

    /// Add an assignment value (via {% set ... %} and {% set_global ... %} )
    pub fn add_assignment(&mut self, key: &'a str, global: bool, value: Val<'a>) {
        if let Some(observer) = self.observer {
            let frame = if global {
                self.stack
                    .iter()
                    .rposition(|frame| frame.kind != FrameType::ForLoop)
                    .expect("origin frame")
            } else {
                self.stack.len() - 1
            };
            observer.event(crate::observation::Event::Assignment { key, global, frame });
        }
        if global {
            self.global_frame_mut().insert(key, value);
        } else {
            self.current_frame_mut().insert(key, value);
        }
    }

    /// Breaks current for loop
    pub fn break_for_loop(&mut self) -> Result<()> {
        match self.current_frame_mut().for_loop {
            Some(ref mut for_loop) => {
                for_loop.break_loop();
                Ok(())
            }
            None => Err(Error::msg("Attempted `break` while not in `for loop`")),
        }
    }

    /// Continues current for loop
    pub fn increment_for_loop(&mut self) -> Result<()> {
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::Iteration {
                frame: self.stack.len() - 1,
            });
        }
        let frame = self.current_frame_mut();
        frame.clear_context();
        match frame.for_loop {
            Some(ref mut for_loop) => {
                for_loop.increment();
                Ok(())
            }
            None => Err(Error::msg("Attempted `increment` while not in `for loop`")),
        }
    }

    /// Continues current for loop
    pub fn continue_for_loop(&mut self) -> Result<()> {
        match self.current_frame_mut().for_loop {
            Some(ref mut for_loop) => {
                for_loop.continue_loop();
                Ok(())
            }
            None => Err(Error::msg("Attempted `continue` while not in `for loop`")),
        }
    }

    /// True if should break body, applicable to `break` and `continue`
    pub fn should_break_body(&self) -> bool {
        match self.current_frame().for_loop {
            Some(ref for_loop) => {
                for_loop.state == ForLoopState::Break || for_loop.state == ForLoopState::Continue
            }
            None => false,
        }
    }

    /// True if should break loop, applicable to `break` only
    pub fn should_break_for_loop(&self) -> bool {
        match self.current_frame().for_loop {
            Some(ref for_loop) => for_loop.state == ForLoopState::Break,
            None => false,
        }
    }

    /// Grab the current frame template
    pub fn active_template(&self) -> &'a Template {
        self.current_frame().active_template
    }

    /// Exact native visible-frame dump, with admission before snapshot storage
    /// and before pretty serialization. The historical dump merge order (outer
    /// frames overwrite inner frames, loop values overwrite their frame's set)
    /// is intentionally not replaced with ordinary identifier lookup semantics.
    pub fn dump_context(&self) -> Result<String> {
        let macro_frame = self
            .stack
            .iter()
            .rposition(|frame| frame.kind == FrameType::Macro);
        let first = macro_frame.unwrap_or(0);
        let mut count = if macro_frame.is_none() {
            self.context.inner.iter().count()
        } else {
            0
        };
        for frame in &self.stack[first..] {
            if let Some(observer) = self.observer {
                observer.checkpoint()?;
            }
            let loop_count =
                frame
                    .for_loop
                    .as_ref()
                    .map_or(0, |value| if value.is_key_value() { 2 } else { 1 });
            count = count
                .checked_add(frame.context_values().len())
                .and_then(|count| count.checked_add(loop_count))
                .ok_or_else(|| Error::resource_limit("context dump population"))?;
        }
        let storage = (count as u64)
            .checked_mul(std::mem::size_of::<DumpEntry<'_>>() as u64)
            .ok_or_else(|| Error::resource_limit("context dump snapshot bytes"))?;
        if let Some(observer) = self.observer {
            observer.budget(storage)?;
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(count)
            .map_err(|_| Error::resource_limit("context dump snapshot allocation"))?;
        let mut insert = |key, value, frame, kind, iteration, loop_key| {
            let order = entries.len();
            entries.push(DumpEntry {
                key,
                value,
                order,
                frame,
                kind,
                iteration,
                loop_key,
            });
        };
        if macro_frame.is_none() {
            for (key, value) in self.context.inner.iter() {
                insert(key, DumpValue::Value(value), None, "context", None, None);
            }
        }
        for (index, frame) in self.stack.iter().enumerate().skip(first).rev() {
            for (key, value) in frame.context_values() {
                insert(
                    *key,
                    DumpValue::Value(value.as_ref()),
                    Some(index),
                    "binding",
                    None,
                    None,
                );
            }
            if let Some(value) = &frame.for_loop {
                let (current, key) = match &value.values {
                    ForLoopValues::Array(values) => (
                        DumpValue::Value(&values.as_array().expect("array loop")[value.current]),
                        None,
                    ),
                    ForLoopValues::String(values) => (
                        DumpValue::String(
                            values
                                .as_str()
                                .expect("string loop")
                                .graphemes(true)
                                .nth(value.current)
                                .expect("current grapheme"),
                        ),
                        None,
                    ),
                    ForLoopValues::Object(values) => {
                        let (key, value) = &values[value.current];
                        (DumpValue::Value(value.as_ref()), Some(key.as_str()))
                    }
                };
                insert(
                    &value.value_name,
                    current,
                    Some(index),
                    "loop",
                    Some(value.current),
                    key,
                );
                if let Some(key) = key {
                    insert(
                        value.key_name.as_deref().expect("key-value loop"),
                        DumpValue::String(key),
                        Some(index),
                        "loop",
                        Some(value.current),
                        Some(key),
                    );
                }
            }
        }
        // Sorting is in-place. Higher merge order wins for equal keys, exactly
        // as the former context.extend/insert route; serialization stays sorted.
        entries.sort_unstable_by(|a, b| a.key.cmp(b.key).then_with(|| b.order.cmp(&a.order)));
        entries.dedup_by(|a, b| a.key == b.key);
        if let Some(observer) = self.observer {
            for entry in &entries {
                observer.checkpoint()?;
                observer.event(crate::observation::Event::Lookup {
                    key: entry.key,
                    whole_key: true,
                    frame: entry.frame,
                    kind: entry.kind,
                    iteration: entry.iteration,
                    loop_key: entry.loop_key.map(str::to_owned),
                    value_id: match entry.value {
                        DumpValue::Value(value) => Some(value as *const Value as usize),
                        DumpValue::String(_) => None,
                    },
                    found: true,
                });
            }
            observer.checkpoint()?;
            let mut counter = crate::observation::AdmissionWriter {
                observer,
                bytes: storage,
            };
            serde_json::to_writer_pretty(&mut counter, &DumpContext(&entries))?;
            // Count the result Value header as well as the simultaneously live
            // snapshot and exact serialized bytes, before allocating the bytes.
            observer.budget(
                counter
                    .bytes
                    .checked_add(std::mem::size_of::<Value>() as u64)
                    .ok_or_else(|| Error::resource_limit("context dump bytes"))?,
            )?;
            let bytes = usize::try_from(counter.bytes - storage)
                .map_err(|_| Error::resource_limit("context dump bytes"))?;
            let mut buffer = Vec::new();
            buffer
                .try_reserve_exact(bytes)
                .map_err(|_| Error::resource_limit("context dump serialization allocation"))?;
            serde_json::to_writer_pretty(&mut buffer, &DumpContext(&entries))?;
            return crate::utils::buffer_to_string(|| "context dump".into(), buffer);
        }
        Ok(serde_json::to_string_pretty(&DumpContext(&entries))?)
    }
}
