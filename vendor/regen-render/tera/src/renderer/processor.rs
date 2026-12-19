use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::convert::TryFrom;
use std::io::Write;

use serde_json::{Number, Value};

use crate::context::{ValueRender, ValueTruthy};
use crate::errors::{Error, ErrorKind, Result};
use crate::parser::ast::*;
use crate::renderer::call_stack::CallStack;
use crate::renderer::for_loop::ForLoop;
use crate::renderer::macros::MacroCollection;
use crate::renderer::square_brackets::pull_out_square_bracket;
use crate::renderer::stack_frame::{FrameContext, FrameType, Val};
use crate::template::Template;
use crate::tera::Tera;
use crate::utils::render_to_string_bounded as render_to_string;
use crate::Context;

fn integer(n: &Number) -> Option<i128> {
    n.as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from))
}

fn compare_numbers(left: &Number, right: &Number) -> Result<Ordering> {
    // All JSON integers are strictly inside i128. A finite float outside i128
    // saturates beyond either integer bound. Only a tied truncation needs its fraction.
    fn mixed(i: i128, f: f64) -> Ordering {
        i.cmp(&(f as i128)).then_with(|| {
            if f.fract() > 0.0 {
                Ordering::Less
            } else if f.fract() < 0.0 {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
    }
    let float = |n: &Number| n.as_f64().ok_or_else(|| Error::msg("Invalid number"));
    match (integer(left), integer(right)) {
        (Some(l), Some(r)) => Ok(l.cmp(&r)),
        (Some(l), None) => Ok(mixed(l, float(right)?)),
        (None, Some(r)) => Ok(mixed(r, float(left)?).reverse()),
        (None, None) => float(left)?
            .partial_cmp(&float(right)?)
            .ok_or_else(|| Error::msg("Comparison to NaN")),
    }
}

fn divide(left: &Number, right: &Number) -> Result<Number> {
    if integer(right) == Some(0) || right.as_f64() == Some(0.0) {
        return Err(Error::msg("Division by zero"));
    }
    if let (Some(l), Some(r)) = (integer(left), integer(right)) {
        if l % r == 0 {
            return Number::from_i128(l / r)
                .ok_or_else(|| Error::msg("Integer quotient outside JSON integer range"));
        }
    }
    let float = |n: &Number| n.as_f64().ok_or_else(|| Error::msg("Invalid number"));
    let quotient = float(left)? / float(right)?;
    if quotient.fract() == 0.0 {
        if let Some(number) = Number::from_i128(quotient as i128) {
            return Ok(number);
        }
    }
    Number::from_f64(quotient).ok_or_else(|| Error::msg("Nonfinite quotient"))
}

fn modulo(left: &Number, right: &Number) -> Result<Number> {
    if right.as_f64() == Some(0.0) {
        return Err(Error::msg("Modulo by zero"));
    }
    if let (Some(l), Some(r)) = (integer(left), integer(right)) {
        // Widen both 64-bit operands before taking even i64::MIN % -1.
        return Number::from_i128(l % r)
            .ok_or_else(|| Error::msg("Integer remainder outside JSON integer range"));
    }
    let float = |n: &Number| n.as_f64().ok_or_else(|| Error::msg("Invalid number"));
    Number::from_f64(float(left)? % float(right)?).ok_or_else(|| Error::msg("Nonfinite remainder"))
}

/// Special string indicating request to dump context
static MAGICAL_DUMP_VAR: &str = "__tera_context";

/// Visit the upstream map's winning arguments in a reproducible order, before
/// evaluating anything. This also works for ASTs without source locations.
/// Zero/one arguments need no ordering storage; larger maps borrow their entries
/// and sort in place, without cloning expressions or changing duplicate winners.
fn for_each_named_argument<'a, V>(
    args: &'a HashMap<String, V>,
    observer: Option<&dyn crate::observation::Observer>,
    mut visit: impl FnMut(&'a String, &'a V) -> Result<()>,
) -> Result<()> {
    if args.len() < 2 {
        for (name, value) in args {
            visit(name, value)?;
        }
        return Ok(());
    }
    let bytes = args
        .len()
        .checked_mul(std::mem::size_of::<(&String, &V)>())
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or_else(|| Error::resource_limit("named argument ordering bytes"))?;
    if let Some(observer) = observer {
        observer.budget(bytes)?;
    }
    let mut ordered = Vec::new();
    ordered
        .try_reserve_exact(args.len())
        .map_err(|_| Error::resource_limit("named argument ordering allocation"))?;
    ordered.extend(args.iter());
    ordered.sort_unstable_by(|a, b| a.0.cmp(b.0));
    for (name, value) in ordered {
        visit(name, value)?;
    }
    Ok(())
}

/// This will convert a Tera variable to a json pointer if it is possible by replacing
/// the index with their evaluated stringified value
fn evaluate_sub_variables(key: &str, call_stack: &CallStack) -> Result<String> {
    let sub_vars_to_calc = pull_out_square_bracket(key);
    let mut new_key = key.to_string();

    for sub_var in &sub_vars_to_calc {
        // Translate from variable name to variable value
        match process_path(sub_var.as_ref(), call_stack) {
            Err(e) => {
                let message = format!("Variable {} can not be evaluated because: {}", key, e);
                return Err(match e.kind {
                    ErrorKind::MissingVariable { .. } => Error::missing_variable(message),
                    _ => Error::msg(message),
                });
            }
            Ok(post_var) => {
                let post_var_as_str = match *post_var {
                    Value::String(ref s) => format!(r#""{}""#, s),
                    Value::Number(ref n) => n.to_string(),
                    _ => {
                        return Err(Error::msg(format!(
                            "Only variables evaluating to String or Number can be used as \
                             index (`{}` of `{}`)",
                            sub_var, key,
                        )));
                    }
                };

                // Rebuild the original key String replacing variable name with value
                let nk = new_key.clone();
                let divider = "[".to_string() + sub_var + "]";
                let mut the_parts = nk.splitn(2, divider.as_str());

                new_key = the_parts.next().unwrap().to_string()
                    + "."
                    + post_var_as_str.as_ref()
                    + the_parts.next().unwrap_or("");
            }
        }
    }

    Ok(new_key
        .replace('/', "~1") // https://tools.ietf.org/html/rfc6901#section-3
        .replace("['", ".\"")
        .replace("[\"", ".\"")
        .replace('[', ".")
        .replace("']", "\"")
        .replace("\"]", "\"")
        .replace(']', ""))
}

fn process_path<'a>(path: &str, call_stack: &CallStack<'a>) -> Result<Val<'a>> {
    if !path.contains('[') {
        match call_stack.lookup(path) {
            Some(v) => Ok(v),
            None => Err(Error::missing_variable(format!(
                "Variable `{}` not found in context while rendering '{}'",
                path,
                call_stack.active_template().name
            ))),
        }
    } else {
        let full_path = evaluate_sub_variables(path, call_stack)?;

        match call_stack.lookup(&full_path) {
            Some(v) => Ok(v),
            None => Err(Error::missing_variable(format!(
                "Variable `{}` not found in context while rendering '{}': \
                 the evaluated version was `{}`. Maybe the index is out of bounds?",
                path,
                call_stack.active_template().name,
                full_path,
            ))),
        }
    }
}

/// Processes the ast and renders the output
pub struct Processor<'a> {
    /// The template we're trying to render
    template: &'a Template,
    /// Root template of template to render - contains ast to use for rendering
    /// Can be the same as `template` if a template has no inheritance
    template_root: &'a Template,
    /// The Tera object with template details
    tera: &'a Tera,
    /// The call stack for processing
    call_stack: CallStack<'a>,
    /// The macros organised by template and namespaces
    macros: MacroCollection<'a>,
    /// If set, rendering should be escaped
    should_escape: bool,
    /// Used when super() is used in a block, to know where we are in our stack of
    /// definitions and for which block
    /// Vec<(block name, tpl_name, level)>
    blocks: Vec<(&'a str, &'a str, usize)>,
    observer: Option<&'a dyn crate::observation::Observer>,
}

impl<'a> Processor<'a> {
    /// Create a new `Processor` that will do the rendering
    pub fn new(
        template: &'a Template,
        tera: &'a Tera,
        context: &'a Context,
        should_escape: bool,
    ) -> Self {
        // Gets the root template if we are rendering something with inheritance or just return
        // the template we're dealing with otherwise
        let template_root = template
            .parents
            .last()
            .map(|parent| tera.get_template(parent).unwrap())
            .unwrap_or(template);

        let call_stack = CallStack::new(context, template);

        Processor {
            template,
            template_root,
            tera,
            call_stack,
            macros: MacroCollection::from_original_template(template, tera),
            should_escape,
            blocks: Vec::new(),
            observer: None,
        }
    }

    /// Attach invocation-scoped source observations to the actual evaluator.
    pub fn observe(&mut self, observer: &'a dyn crate::observation::Observer) {
        self.observer = Some(observer);
        self.call_stack.observer = Some(observer);
    }

    fn render_body(&mut self, body: &'a [Node], write: &mut impl Write) -> Result<()> {
        for n in body {
            self.render_node(n, write)?;

            if self.call_stack.should_break_body() {
                break;
            }
        }

        Ok(())
    }

    fn render_for_loop(&mut self, for_loop: &'a Forloop, write: &mut impl Write) -> Result<()> {
        let container_name = match for_loop.container.val {
            ExprVal::Ident(ref ident) => ident,
            ExprVal::FunctionCall(FunctionCall { ref name, .. }) => name,
            ExprVal::Array(_) => "an array literal",
            _ => return Err(Error::msg(format!(
                "Forloop containers have to be an ident or a function call (tried to iterate on '{:?}')",
                for_loop.container.val,
            ))),
        };

        let for_loop_name = &for_loop.value;
        let for_loop_body = &for_loop.body;
        let for_loop_empty_body = &for_loop.empty_body;

        let container_val = self.safe_eval_expression(&for_loop.container)?;

        let for_loop = match *container_val {
            Value::Array(_) => {
                if for_loop.key.is_some() {
                    return Err(Error::msg(format!(
                        "Tried to iterate using key value on variable `{}`, but it isn't an object/map",
                        container_name,
                    )));
                }
                ForLoop::from_array(&for_loop.value, container_val)
            }
            Value::String(_) => {
                if for_loop.key.is_some() {
                    return Err(Error::msg(format!(
                        "Tried to iterate using key value on variable `{}`, but it isn't an object/map",
                        container_name,
                    )));
                }
                ForLoop::from_string(&for_loop.value, container_val)
            }
            Value::Object(_) => {
                if for_loop.key.is_none() {
                    return Err(Error::msg(format!(
                        "Tried to iterate using key value on variable `{}`, but it is missing a key",
                        container_name,
                    )));
                }
                match container_val {
                    Cow::Borrowed(c) => {
                        ForLoop::from_object(for_loop.key.as_ref().unwrap(), &for_loop.value, c)
                    }
                    Cow::Owned(c) => ForLoop::from_object_owned(
                        for_loop.key.as_ref().unwrap(),
                        &for_loop.value,
                        c,
                    ),
                }
            }
            _ => {
                return Err(Error::msg(format!(
                    "Tried to iterate on a container (`{}`) that has a unsupported type",
                    container_name,
                )));
            }
        };

        let len = for_loop.len();
        match (len, for_loop_empty_body) {
            (0, Some(empty_body)) => self.render_body(empty_body, write),
            (0, _) => Ok(()),
            (_, _) => {
                self.call_stack.push_for_loop_frame(for_loop_name, for_loop);

                for _ in 0..len {
                    self.render_body(for_loop_body, write)?;

                    if self.call_stack.should_break_for_loop() {
                        break;
                    }

                    self.call_stack.increment_for_loop()?;
                }

                self.call_stack.pop();

                Ok(())
            }
        }
    }

    fn render_if_node(&mut self, if_node: &'a If, write: &mut impl Write) -> Result<()> {
        for (_, expr, body) in &if_node.conditions {
            if self.eval_as_bool(expr).map_err(Error::in_condition)? {
                return self.render_body(body, write);
            }
        }

        if let Some((_, ref body)) = if_node.otherwise {
            return self.render_body(body, write);
        }

        Ok(())
    }

    /// The way inheritance work is that the top parent will be rendered by the renderer so for blocks
    /// we want to look from the bottom (`level = 0`, the template the user is actually rendering)
    /// to the top (the base template).
    fn render_block(
        &mut self,
        block: &'a Block,
        level: usize,
        write: &mut impl Write,
    ) -> Result<()> {
        let level_template = match level {
            0 => self.call_stack.active_template(),
            _ => self
                .tera
                .get_template(&self.call_stack.active_template().parents[level - 1])
                .unwrap(),
        };

        let blocks_definitions = &level_template.blocks_definitions;

        // Can we find this one block in these definitions? If so render it
        if let Some(block_def) = blocks_definitions.get(&block.name) {
            let (_, Block { ref body, .. }) = block_def[0];
            self.blocks
                .push((&block.name[..], &level_template.name[..], level));
            return self.render_body(body, write);
        }

        // Do we have more parents to look through?
        if level < self.call_stack.active_template().parents.len() {
            return self.render_block(block, level + 1, write);
        }

        // Nope, just render the body we got
        self.render_body(&block.body, write)
    }

    fn get_default_value(&mut self, expr: &'a Expr) -> Result<Val<'a>> {
        if let Some(default_expr) = expr.filters[0].args.get("value") {
            self.eval_expression(default_expr)
        } else {
            Err(Error::msg(
                "The `default` filter requires a `value` argument.",
            ))
        }
    }

    fn eval_in_condition(&mut self, in_cond: &'a In) -> Result<bool> {
        let lhs = self.safe_eval_expression(&in_cond.lhs)?;
        let rhs = self.safe_eval_expression(&in_cond.rhs)?;

        let present = match *rhs {
            Value::Array(ref v) => v.contains(&lhs),
            Value::String(ref s) => match *lhs {
                Value::String(ref s2) => s.contains(s2),
                _ => {
                    return Err(Error::msg(format!(
                        "Tried to check if {:?} is in a string, but it isn't a string",
                        lhs
                    )))
                }
            },
            Value::Object(ref map) => match *lhs {
                Value::String(ref s2) => map.contains_key(s2),
                _ => {
                    return Err(Error::msg(format!(
                        "Tried to check if {:?} is in a object, but it isn't a string",
                        lhs
                    )))
                }
            },
            _ => {
                return Err(Error::msg(
                    "The `in` operator only supports strings, arrays and objects.",
                ))
            }
        };

        Ok(if in_cond.negated { !present } else { present })
    }

    fn eval_expression(&mut self, expr: &'a Expr) -> Result<Val<'a>> {
        if let Some(observer) = self.observer {
            observer.checkpoint()?;
            observer.event(crate::observation::Event::Expression {
                safe: expr.is_marked_safe(),
                location: expr.location.as_ref(),
                executed: expr.execution_covers_span(),
            });
        }
        let mut needs_escape = false;

        let mut res = match expr.val {
            ExprVal::Array(ref arr) => {
                needs_escape = true;
                let mut values = vec![];
                let mut bytes = 32u64;
                for v in arr {
                    let value = self.safe_eval_expression(v)?;
                    if let Some(observer) = self.observer {
                        bytes = bytes.saturating_add(observer.value_bytes(&value)?);
                        observer.budget(bytes)?;
                    }
                    values.push(value.into_owned());
                }
                Cow::Owned(Value::Array(values))
            }
            ExprVal::In(ref in_cond) => Cow::Owned(Value::Bool(self.eval_in_condition(in_cond)?)),
            ExprVal::String(ref val) => {
                needs_escape = true;
                Cow::Owned(Value::String(val.to_string()))
            }
            ExprVal::StringConcat(ref str_concat) => {
                needs_escape = true;
                let res = render_to_string(
                    self.observer
                        .map_or(u64::MAX, |observer| observer.temporary_limit()),
                    || "string concatenation".to_string(),
                    |write| -> Result<()> {
                        for value in &str_concat.values {
                            match value {
                                ExprVal::String(value) => write.write_all(value.as_bytes())?,
                                ExprVal::Int(value) => write!(write, "{value}")?,
                                ExprVal::Float(value) => write!(write, "{value}")?,
                                ExprVal::Ident(ident) => {
                                    let value = self.lookup_ident(ident)?;
                                    if !value.is_string() && !value.is_number() {
                                        return Err(Error::msg(
                                            "string concatenation requires strings or numbers",
                                        ));
                                    }
                                    value.render(write)?;
                                }
                                ExprVal::FunctionCall(call) => {
                                    let value = self.eval_tera_fn_call(call, &mut false)?;
                                    if !value.is_string() && !value.is_number() {
                                        return Err(Error::msg(
                                            "string concatenation requires strings or numbers",
                                        ));
                                    }
                                    value.render(write)?;
                                }
                                _ => unreachable!(),
                            }
                        }
                        Ok(())
                    },
                )?;
                Cow::Owned(Value::String(res))
            }
            ExprVal::Int(val) => Cow::Owned(Value::Number(val.into())),
            ExprVal::Float(val) => Cow::Owned(Value::Number(
                Number::from_f64(val).ok_or_else(|| Error::msg("Nonfinite number"))?,
            )),
            ExprVal::Bool(val) => Cow::Owned(Value::Bool(val)),
            ExprVal::Ident(ref ident) => {
                needs_escape = true;
                match self.lookup_ident(ident) {
                    Ok(val) => {
                        if val.is_null() && expr.has_default_filter() {
                            self.get_default_value(expr)?
                        } else {
                            val
                        }
                    }
                    Err(e) => {
                        if expr.has_default_filter() {
                            self.get_default_value(expr)?
                        } else {
                            return Err(e);
                        }
                    }
                }
            }
            ExprVal::FunctionCall(ref fn_call) => {
                self.eval_tera_fn_call(fn_call, &mut needs_escape)?
            }
            ExprVal::MacroCall(ref macro_call) => {
                let val = render_to_string(
                    self.observer
                        .map_or(u64::MAX, |observer| observer.temporary_limit()),
                    || format!("macro {}", macro_call.name),
                    |w| self.eval_macro_call(macro_call, w),
                )?;
                Cow::Owned(Value::String(val))
            }
            ExprVal::Test(ref test) => Cow::Owned(Value::Bool(self.eval_test(test)?)),
            ExprVal::Logic(_) => Cow::Owned(Value::Bool(self.eval_as_bool(expr)?)),
            ExprVal::Math(_) => match self.eval_as_number(&expr.val) {
                Ok(Some(n)) => Cow::Owned(Value::Number(n)),
                Ok(None) => Cow::Owned(Value::String("NaN".to_owned())),
                Err(e) => return Err(e),
            },
        };

        if let Some(observer) = self.observer {
            observer.value_bytes(&res)?;
        }
        for filter in &expr.filters {
            if filter.name == "safe" || filter.name == "default" {
                continue;
            }
            res = self.eval_filter(&res, filter, &mut needs_escape)?;
            if let Some(observer) = self.observer {
                observer.value_bytes(&res)?;
            }
        }

        // Lastly, we need to check if the expression is negated, thus turning it into a bool
        if expr.negated {
            return Ok(Cow::Owned(Value::Bool(!res.is_truthy())));
        }

        // Encode rendered arrays as text too; a context array may contain
        // arbitrary strings. Unfiltered macro bodies render directly at their
        // native node sites below, not as untrusted scalar interpolation.
        if self.should_escape
            && needs_escape
            && (res.is_string() || res.is_array())
            && !expr.is_marked_safe()
        {
            let text = if let Some(text) = res.as_str() {
                Cow::Borrowed(text)
            } else {
                Cow::Owned(render_to_string(
                    self.observer
                        .map_or(u64::MAX, |observer| observer.temporary_limit()),
                    || "array interpolation".into(),
                    |write| res.render(write),
                )?)
            };
            if let Some(observer) = self.observer {
                observer.budget((text.len() as u64).saturating_mul(6))?;
            }
            res = Cow::Owned(Value::String(self.tera.get_escape_fn()(&text)));
        }
        if let Some(observer) = self.observer {
            observer.value_bytes(&res)?;
        }

        Ok(res)
    }

    /// Render an expression and never escape its result
    fn safe_eval_expression(&mut self, expr: &'a Expr) -> Result<Val<'a>> {
        let should_escape = self.should_escape;
        self.should_escape = false;
        let res = self.eval_expression(expr);
        self.should_escape = should_escape;
        res
    }

    /// Evaluate a set tag and add the value to the right context
    fn eval_set(&mut self, set: &'a Set) -> Result<()> {
        let assigned_value = self.safe_eval_expression(&set.value)?;
        self.call_stack
            .add_assignment(&set.key[..], set.global, assigned_value);
        Ok(())
    }

    fn eval_test(&mut self, test: &'a Test) -> Result<bool> {
        let tester_fn = self.tera.get_tester(&test.name)?;
        let err_wrap = |e| Error::call_test(&test.name, e);

        let mut tester_args = vec![];
        for arg in &test.args {
            tester_args.push(
                self.safe_eval_expression(arg)
                    .map_err(err_wrap)?
                    .clone()
                    .into_owned(),
            );
        }

        let found = self
            .lookup_ident(&test.ident)
            .map(|found| found.clone().into_owned())
            .ok();

        let result = tester_fn
            .test(found.as_ref(), &tester_args)
            .map_err(err_wrap)?;
        if test.negated {
            Ok(!result)
        } else {
            Ok(result)
        }
    }

    fn eval_tera_fn_call(
        &mut self,
        function_call: &'a FunctionCall,
        needs_escape: &mut bool,
    ) -> Result<Val<'a>> {
        let tera_fn = self.tera.get_function(&function_call.name)?;
        *needs_escape = !tera_fn.is_safe();

        let err_wrap = |e| Error::call_function(&function_call.name, e);

        let mut args = HashMap::with_capacity(function_call.args.len());
        for_each_named_argument(&function_call.args, self.observer, |arg_name, expr| {
            args.insert(
                arg_name.to_string(),
                self.safe_eval_expression(expr)
                    .map_err(err_wrap)?
                    .clone()
                    .into_owned(),
            );
            Ok(())
        })?;

        if let Some(observer) = self.observer {
            observer.before_call(&function_call.name, None, &args)?;
        }
        let value = tera_fn.call(&args).map_err(err_wrap)?;
        if let Some(observer) = self.observer {
            observer.value_bytes(&value)?;
            observer.event(crate::observation::Event::Function {
                name: &function_call.name,
                args: &args,
            });
        }
        Ok(Cow::Owned(value))
    }

    fn eval_macro_call(&mut self, macro_call: &'a MacroCall, write: &mut impl Write) -> Result<()> {
        let active_template_name = if let Some(block) = self.blocks.last() {
            block.1
        } else if self.template.name != self.template_root.name {
            &self.template_root.name
        } else {
            &self.call_stack.active_template().name
        };

        let (macro_template_name, macro_definition) = self.macros.lookup_macro(
            active_template_name,
            &macro_call.namespace[..],
            &macro_call.name[..],
        )?;
        if let Some(observer) = self.observer {
            observer.event(crate::observation::Event::MacroArguments);
        }

        let mut frame_context = FrameContext::with_capacity(macro_definition.args.len());

        // Only declared parameters participate; unused supplied arguments stay
        // ignored, and each supplied winner still takes precedence over its default.
        for_each_named_argument(
            &macro_definition.args,
            self.observer,
            |arg_name, default_value| {
                if let Some(observer) = self.observer {
                    observer.event(crate::observation::Event::ArgumentBegin);
                }
                let selected = macro_call
                    .args
                    .get(arg_name)
                    .or(default_value.as_ref())
                    .ok_or_else(|| {
                        Error::msg(format!(
                            "Macro `{}` is missing the argument `{}`",
                            macro_call.name, arg_name
                        ))
                    })?;
                let value = self.safe_eval_expression(selected)?;
                if let Some(observer) = self.observer {
                    observer.event(crate::observation::Event::ArgumentEnd {
                        key: arg_name,
                        defaulted: !macro_call.args.contains_key(arg_name),
                        location: selected.location.as_ref(),
                    });
                }
                frame_context.insert(arg_name, value);
                Ok(())
            },
        )?;

        self.call_stack.push_macro_frame(
            &macro_call.namespace,
            &macro_call.name,
            frame_context,
            self.tera.get_template(macro_template_name)?,
        );

        self.render_body(&macro_definition.body, write)?;

        self.call_stack.pop();

        Ok(())
    }

    fn eval_filter(
        &mut self,
        value: &Val<'a>,
        fn_call: &'a FunctionCall,
        needs_escape: &mut bool,
    ) -> Result<Val<'a>> {
        let filter_fn = self.tera.get_filter(&fn_call.name)?;
        *needs_escape = !filter_fn.is_safe();

        let err_wrap = |e| Error::call_filter(&fn_call.name, e);

        let mut args = HashMap::with_capacity(fn_call.args.len());
        for_each_named_argument(&fn_call.args, self.observer, |arg_name, expr| {
            args.insert(
                arg_name.to_string(),
                self.safe_eval_expression(expr)
                    .map_err(err_wrap)?
                    .clone()
                    .into_owned(),
            );
            Ok(())
        })?;

        if let Some(observer) = self.observer {
            observer.before_call(&fn_call.name, Some(value), &args)?;
        }
        let result = if fn_call.name == "join" && self.observer.is_some() {
            crate::builtins::filters::array::join_bounded(
                value,
                &args,
                self.observer
                    .map_or(u64::MAX, |observer| observer.temporary_limit()),
            )
            .map_err(err_wrap)?
        } else {
            filter_fn.filter(value, &args).map_err(err_wrap)?
        };
        if let Some(observer) = self.observer {
            observer.value_bytes(&result)?;
        }
        Ok(Cow::Owned(result))
    }

    fn eval_as_bool(&mut self, bool_expr: &'a Expr) -> Result<bool> {
        if let Some(observer) = self.observer {
            observer.checkpoint()?;
            observer.event(crate::observation::Event::Expression {
                safe: false,
                location: bool_expr.location.as_ref(),
                executed: bool_expr.execution_covers_span(),
            });
        }
        let res = match bool_expr.val {
            ExprVal::Logic(LogicExpr {
                ref lhs,
                ref rhs,
                ref operator,
            }) => {
                match *operator {
                    LogicOperator::Or => self.eval_as_bool(lhs)? || self.eval_as_bool(rhs)?,
                    LogicOperator::And => self.eval_as_bool(lhs)? && self.eval_as_bool(rhs)?,
                    LogicOperator::Gt
                    | LogicOperator::Gte
                    | LogicOperator::Lt
                    | LogicOperator::Lte => {
                        let l = self.eval_expr_as_number(lhs)?;
                        let r = self.eval_expr_as_number(rhs)?;
                        let (ll, rr) = match (l, r) {
                            (Some(nl), Some(nr)) => (nl, nr),
                            _ => return Err(Error::msg("Comparison to NaN")),
                        };
                        let order = compare_numbers(&ll, &rr)?;
                        match *operator {
                            LogicOperator::Gte => order.is_ge(),
                            LogicOperator::Gt => order.is_gt(),
                            LogicOperator::Lte => order.is_le(),
                            LogicOperator::Lt => order.is_lt(),
                            _ => unreachable!(),
                        }
                    }
                    LogicOperator::Eq | LogicOperator::NotEq => {
                        let left = self.eval_expression(lhs)?;
                        let right = self.eval_expression(rhs)?;
                        match (&*left, &*right) {
                            (Value::Number(l), Value::Number(r)) => {
                                compare_numbers(l, r)?.is_eq() == (*operator == LogicOperator::Eq)
                            }
                            // Tera treats both comparisons across numeric domains as false.
                            (Value::Number(_), _) | (_, Value::Number(_)) => false,
                            _ => (left == right) == (*operator == LogicOperator::Eq),
                        }
                    }
                }
            }
            // eval_expression already applies negation, after any default.
            ExprVal::Ident(_) => return Ok(self.eval_expression(bool_expr)?.is_truthy()),
            ExprVal::Math(_) | ExprVal::Int(_) | ExprVal::Float(_) => {
                match self.eval_as_number(&bool_expr.val)? {
                    Some(n) => Value::Number(n).is_truthy(),
                    None => false,
                }
            }
            ExprVal::In(ref in_cond) => self.eval_in_condition(in_cond)?,
            ExprVal::Test(ref test) => self.eval_test(test)?,
            ExprVal::Bool(val) => val,
            ExprVal::String(ref string) => !string.is_empty(),
            ExprVal::FunctionCall(ref fn_call) => {
                let v = self.eval_tera_fn_call(fn_call, &mut false)?;
                match v.as_bool() {
                    Some(val) => val,
                    None => {
                        return Err(Error::msg(format!(
                            "Function `{}` was used in a logic operation but is not returning a bool",
                            fn_call.name,
                        )));
                    }
                }
            }
            ExprVal::StringConcat(_) => {
                let res = self.eval_expression(bool_expr)?;
                !res.as_str().unwrap().is_empty()
            }
            ExprVal::MacroCall(ref macro_call) => {
                let buf = render_to_string(
                    self.observer
                        .map_or(u64::MAX, |observer| observer.temporary_limit()),
                    || format!("condition macro {}", macro_call.name),
                    |write| self.eval_macro_call(macro_call, write),
                )?;
                !buf.is_empty()
            }
            _ => unreachable!("unimplemented logic operation for {:?}", bool_expr),
        };

        if bool_expr.negated {
            return Ok(!res);
        }

        Ok(res)
    }

    /// In some cases, we will have filters in lhs/rhs of a math expression
    /// `eval_as_number` only works on ExprVal rather than Expr
    fn eval_expr_as_number(&mut self, expr: &'a Expr) -> Result<Option<Number>> {
        if !expr.filters.is_empty() {
            match *self.eval_expression(expr)? {
                Value::Number(ref s) => Ok(Some(s.clone())),
                _ => Err(Error::msg(
                    "Tried to do math with an expression not resulting in a number",
                )),
            }
        } else {
            if let Some(observer) = self.observer {
                observer.checkpoint()?;
                observer.event(crate::observation::Event::Expression {
                    safe: false,
                    location: expr.location.as_ref(),
                    executed: expr.execution_covers_span(),
                });
            }
            self.eval_as_number(&expr.val)
        }
    }

    /// Return the value of an expression as a number
    fn eval_as_number(&mut self, expr: &'a ExprVal) -> Result<Option<Number>> {
        let result = match *expr {
            ExprVal::Ident(ref ident) => {
                let v = &*self.lookup_ident(ident)?;
                if v.is_i64() {
                    Some(Number::from(v.as_i64().unwrap()))
                } else if v.is_u64() {
                    Some(Number::from(v.as_u64().unwrap()))
                } else if v.is_f64() {
                    Some(Number::from_f64(v.as_f64().unwrap()).unwrap())
                } else {
                    return Err(Error::msg(format!(
                        "Variable `{}` was used in a math operation but is not a number",
                        ident
                    )));
                }
            }
            ExprVal::Int(val) => Some(Number::from(val)),
            ExprVal::Float(val) => {
                Some(Number::from_f64(val).ok_or_else(|| Error::msg("Nonfinite number"))?)
            }
            ExprVal::Math(MathExpr {
                ref lhs,
                ref rhs,
                ref operator,
            }) => {
                let (l, r) = match (
                    self.eval_expr_as_number(lhs)?,
                    self.eval_expr_as_number(rhs)?,
                ) {
                    (Some(l), Some(r)) => (l, r),
                    _ => return Ok(None),
                };

                match *operator {
                    MathOperator::Mul => {
                        if l.is_i64() && r.is_i64() {
                            let ll = l.as_i64().unwrap();
                            let rr = r.as_i64().unwrap();
                            let res = match ll.checked_mul(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} x {} results in an out of bounds i64",
                                        ll, rr
                                    )));
                                }
                            };

                            Some(Number::from(res))
                        } else if l.is_u64() && r.is_u64() {
                            let ll = l.as_u64().unwrap();
                            let rr = r.as_u64().unwrap();
                            let res = match ll.checked_mul(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} x {} results in an out of bounds u64",
                                        ll, rr
                                    )));
                                }
                            };
                            Some(Number::from(res))
                        } else {
                            let ll = l.as_f64().unwrap();
                            let rr = r.as_f64().unwrap();
                            Number::from_f64(ll * rr)
                        }
                    }
                    MathOperator::Div => Some(divide(&l, &r)?),
                    MathOperator::Add => {
                        if l.is_i64() && r.is_i64() {
                            let ll = l.as_i64().unwrap();
                            let rr = r.as_i64().unwrap();
                            let res = match ll.checked_add(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} + {} results in an out of bounds i64",
                                        ll, rr
                                    )));
                                }
                            };
                            Some(Number::from(res))
                        } else if l.is_u64() && r.is_u64() {
                            let ll = l.as_u64().unwrap();
                            let rr = r.as_u64().unwrap();
                            let res = match ll.checked_add(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} + {} results in an out of bounds u64",
                                        ll, rr
                                    )));
                                }
                            };
                            Some(Number::from(res))
                        } else {
                            let ll = l.as_f64().unwrap();
                            let rr = r.as_f64().unwrap();
                            Some(Number::from_f64(ll + rr).unwrap())
                        }
                    }
                    MathOperator::Sub => {
                        if l.is_i64() && r.is_i64() {
                            let ll = l.as_i64().unwrap();
                            let rr = r.as_i64().unwrap();
                            let res = match ll.checked_sub(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} - {} results in an out of bounds i64",
                                        ll, rr
                                    )));
                                }
                            };
                            Some(Number::from(res))
                        } else if l.is_u64() && r.is_u64() {
                            let ll = l.as_u64().unwrap();
                            let rr = r.as_u64().unwrap();
                            let res = match ll.checked_sub(rr) {
                                Some(s) => s,
                                None => {
                                    return Err(Error::msg(format!(
                                        "{} - {} results in an out of bounds u64",
                                        ll, rr
                                    )));
                                }
                            };
                            Some(Number::from(res))
                        } else {
                            let ll = l.as_f64().unwrap();
                            let rr = r.as_f64().unwrap();
                            Some(Number::from_f64(ll - rr).unwrap())
                        }
                    }
                    MathOperator::Modulo => Some(modulo(&l, &r)?),
                }
            }
            ExprVal::FunctionCall(ref fn_call) => {
                let v = self.eval_tera_fn_call(fn_call, &mut false)?;
                if v.is_i64() {
                    Some(Number::from(v.as_i64().unwrap()))
                } else if v.is_u64() {
                    Some(Number::from(v.as_u64().unwrap()))
                } else if v.is_f64() {
                    Some(Number::from_f64(v.as_f64().unwrap()).unwrap())
                } else {
                    return Err(Error::msg(format!(
                        "Function `{}` was used in a math operation but is not returning a number",
                        fn_call.name
                    )));
                }
            }
            ExprVal::String(ref val) => {
                return Err(Error::msg(format!(
                    "Tried to do math with a string: `{}`",
                    val
                )));
            }
            ExprVal::Bool(val) => {
                return Err(Error::msg(format!(
                    "Tried to do math with a boolean: `{}`",
                    val
                )));
            }
            ExprVal::StringConcat(ref val) => {
                return Err(Error::msg(format!(
                    "Tried to do math with a string concatenation: {}",
                    val.to_template_string()
                )));
            }
            ExprVal::Test(ref test) => {
                return Err(Error::msg(format!(
                    "Tried to do math with a test: {}",
                    test.name
                )));
            }
            _ => unreachable!("unimplemented math expression for {:?}", expr),
        };

        Ok(result)
    }

    /// Only called while rendering a block.
    /// This will look up the block we are currently rendering and its level and try to render
    /// the block at level + n, where would be the next template in the hierarchy the block is present
    fn do_super(&mut self, write: &mut impl Write) -> Result<()> {
        let &(block_name, _, level) = self.blocks.last().unwrap();
        let mut next_level = level + 1;

        while next_level <= self.template.parents.len() {
            let blocks_definitions = &self
                .tera
                .get_template(&self.template.parents[next_level - 1])
                .unwrap()
                .blocks_definitions;

            if let Some(block_def) = blocks_definitions.get(block_name) {
                let (ref tpl_name, Block { ref body, .. }) = block_def[0];
                self.blocks.push((block_name, tpl_name, next_level));

                self.render_body(body, write)?;
                self.blocks.pop();

                // Can't go any higher for that block anymore?
                if next_level >= self.template.parents.len() {
                    // then remove it from the stack, we're done with it
                    self.blocks.pop();
                }
                return Ok(());
            } else {
                next_level += 1;
            }
        }

        Err(Error::msg("Tried to use super() in the top level block"))
    }

    /// Looks up identifier and returns its value
    fn lookup_ident(&self, key: &str) -> Result<Val<'a>> {
        // Magical variable that just dumps the context
        if key == MAGICAL_DUMP_VAR {
            return Ok(Cow::Owned(Value::String(self.call_stack.dump_context()?)));
        }

        process_path(key, &self.call_stack)
    }

    /// Process the given node, appending the string result to the buffer
    /// if it is possible
    fn render_node(&mut self, node: &'a Node, write: &mut impl Write) -> Result<()> {
        if let Some(observer) = self.observer {
            observer.checkpoint()?;
        }
        if let Node::Located(location, inner) = node {
            if let Some(observer) = self.observer {
                observer.event(crate::observation::Event::Enter(location, inner.semantic()));
                observer.checkpoint()?;
            }
            let result = self.render_node(inner, write);
            if let Some(observer) = self.observer {
                observer.event(crate::observation::Event::Exit);
            }
            return result;
        }
        // A macro emits native template nodes, not a scalar value needing
        // reclassification. Stream unfiltered calls through the original sink
        // so their actual static text and child interpolation sites survive.
        if let Node::VariableBlock(_, expression) = node {
            if let ExprVal::MacroCall(call) = &expression.val {
                if expression.filters.is_empty() && !expression.negated {
                    return self.eval_macro_call(call, write);
                }
            }
        }
        match *node {
            Node::Located(_, _) => unreachable!("occurrence unwrapped above"),
            // Comments are ignored when rendering
            Node::Comment(_, _) => (),
            Node::Text(ref s) | Node::Raw(_, ref s, _) => write!(write, "{}", s)?,
            Node::VariableBlock(_, ref expr) => self.eval_expression(expr)?.render(write)?,
            Node::Set(_, ref set) => self.eval_set(set)?,
            Node::FilterSection(
                _,
                FilterSection {
                    ref filter,
                    ref body,
                },
                _,
            ) => {
                let body = render_to_string(
                    self.observer
                        .map_or(u64::MAX, |observer| observer.temporary_limit()),
                    || format!("filter {}", filter.name),
                    |w| self.render_body(body, w),
                )?;
                // the safe filter doesn't actually exist
                if filter.name == "safe" {
                    write!(write, "{}", body)?;
                } else {
                    self.eval_filter(&Cow::Owned(Value::String(body)), filter, &mut false)?
                        .render(write)?;
                }
            }
            // Macros have been imported at the beginning
            Node::ImportMacro(_, _, _) => (),
            Node::If(ref if_node, _) => self.render_if_node(if_node, write)?,
            Node::Forloop(_, ref forloop, _) => self.render_for_loop(forloop, write)?,
            Node::Break(_) => {
                self.call_stack.break_for_loop()?;
            }
            Node::Continue(_) => {
                self.call_stack.continue_for_loop()?;
            }
            Node::Block(_, ref block, _) => self.render_block(block, 0, write)?,
            Node::Super => self.do_super(write)?,
            Node::Include(_, ref tpl_names, ignore_missing) => {
                let mut found = false;
                for tpl_name in tpl_names {
                    let template = self.tera.get_template(tpl_name);
                    if template.is_err() {
                        continue;
                    }
                    let template = template.unwrap();
                    self.macros.add_macros_from_template(self.tera, template)?;
                    self.call_stack.push_include_frame(tpl_name, template);
                    self.render_body(&template.ast, write)?;
                    self.call_stack.pop();
                    found = true;
                    break;
                }
                if !found && !ignore_missing {
                    return Err(Error::template_not_found(
                        ["[", &tpl_names.join(", "), "]"].join(""),
                    ));
                }
            }
            Node::Extends(_, ref name) => {
                return Err(Error::msg(format!(
                    "Inheritance in included templates is currently not supported: extended `{}`",
                    name
                )));
            }
            // Macro definitions are ignored when rendering
            Node::MacroDefinition(_, _, _) => (),
        };

        Ok(())
    }

    /// Helper fn that tries to find the current context: are we in a macro? in a parent template?
    /// in order to give the best possible error when getting an error when rendering a tpl
    fn get_error_location(&self) -> String {
        let mut error_location = format!("Failed to render '{}'", self.template.name);

        // in a macro?
        if self.call_stack.current_frame().kind == FrameType::Macro {
            let frame = self.call_stack.current_frame();
            error_location += &format!(
                ": error while rendering macro `{}::{}`",
                frame.macro_namespace.expect("Macro namespace"),
                frame.name,
            );
        }

        // which template are we in?
        if let Some(&(name, _template, ref level)) = self.blocks.last() {
            let block_def = self
                .template
                .blocks_definitions
                .get(&name.to_string())
                .and_then(|b| b.get(*level));

            if let Some((tpl_name, _)) = block_def {
                if tpl_name != &self.template.name {
                    error_location += &format!(" (error happened in '{}').", tpl_name);
                }
            } else {
                error_location += " (error happened in a parent template)";
            }
        } else if let Some(parent) = self.template.parents.last() {
            // Error happened in the base template, outside of blocks
            error_location += &format!(" (error happened in '{}').", parent);
        }

        error_location
    }

    /// Entry point for the rendering
    pub fn render(&mut self, write: &mut impl Write) -> Result<()> {
        for node in &self.template_root.ast {
            self.render_node(node, write)
                .map_err(|e| Error::chain(self.get_error_location(), e))?;
        }

        Ok(())
    }
}
