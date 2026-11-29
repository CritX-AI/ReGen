use std::collections::HashMap;

use lazy_static::lazy_static;
use pest::iterators::Pair;
use pest::pratt_parser::{Assoc, Op, PrattParser};
#[cfg(test)]
use pest::Parser;
use pest_derive::Parser;

use crate::errors::{Error, Result as TeraResult};
use crate::storage::Budget;

// This include forces recompiling this source file if the grammar file changes.
// Uncomment it when doing changes to the .pest file
const _GRAMMAR: &str = include_str!("tera.pest");

#[derive(Parser)]
#[grammar = "parser/tera.pest"]
pub struct TeraParser;

/// The AST of Tera
pub mod ast;
mod whitespace;

#[cfg(test)]
mod tests;

use self::ast::*;
pub use self::whitespace::remove_whitespace;

lazy_static! {
    static ref MATH_PARSER: PrattParser<Rule> = PrattParser::new()
        .op(Op::infix(Rule::op_plus, Assoc::Left) | Op::infix(Rule::op_minus, Assoc::Left)) // +, -
        .op(Op::infix(Rule::op_times, Assoc::Left)
            | Op::infix(Rule::op_slash, Assoc::Left)
            | Op::infix(Rule::op_modulo, Assoc::Left)); // *, /, %

    static ref COMPARISON_EXPR_PARSER: PrattParser<Rule> = PrattParser::new()
        .op(Op::infix(Rule::op_lt, Assoc::Left) | Op::infix(Rule::op_lte, Assoc::Left) | Op::infix(Rule::op_gt, Assoc::Left)
            | Op::infix(Rule::op_gte, Assoc::Left)
            | Op::infix(Rule::op_eq, Assoc::Left)| Op::infix(Rule::op_ineq, Assoc::Left)); // <, <=, >, >=, ==, !=

    static ref LOGIC_EXPR_PARSER: PrattParser<Rule> = PrattParser::new()
        .op(Op::infix(Rule::op_or, Assoc::Left)).op(Op::infix(Rule::op_and, Assoc::Left));
}

/// Strings are delimited by double quotes, single quotes and backticks
/// We need to remove those before putting them in the AST
fn replace_string_markers(input: &str, budget: &Budget<'_>) -> TeraResult<String> {
    let marker = input.chars().next().unwrap();
    let mut result = budget.string(input)?;
    match marker {
        '"' | '\'' | '`' => result.retain(|c| c != marker),
        _ => unreachable!("How did you even get there"),
    }
    Ok(result)
}

fn parse_kwarg(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<(String, Expr)> {
    let mut name = None;
    let mut val = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::ident => name = Some(budget.string(p.as_str())?),
            Rule::logic_expr => val = Some(parse_logic_expr(p, budget)?),
            Rule::array_filter => val = Some(parse_array_with_filters(p, budget)?),
            _ => unreachable!("{:?} not supposed to get there (parse_kwarg)!", p.as_rule()),
        };
    }

    Ok((name.unwrap(), val.unwrap()))
}

fn parse_fn_call(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<FunctionCall> {
    let mut name = None;
    let mut args = HashMap::new();

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::ident => name = Some(budget.string(p.as_str())?),
            Rule::kwarg => {
                let (name, val) = parse_kwarg(p, budget)?;
                budget.insert(&mut args, name, val)?;
            }
            _ => unreachable!(
                "{:?} not supposed to get there (parse_fn_call)!",
                p.as_rule()
            ),
        };
    }

    Ok(FunctionCall {
        name: name.unwrap(),
        args,
    })
}

fn parse_filter(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<FunctionCall> {
    let mut name = None;
    let mut args = HashMap::new();
    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::ident => name = Some(budget.string(p.as_str())?),
            Rule::kwarg => {
                let (name, val) = parse_kwarg(p, budget)?;
                budget.insert(&mut args, name, val)?;
            }
            Rule::fn_call => {
                return parse_fn_call(p, budget);
            }
            _ => unreachable!(
                "{:?} not supposed to get there (parse_filter)!",
                p.as_rule()
            ),
        };
    }

    Ok(FunctionCall {
        name: name.unwrap(),
        args,
    })
}

fn parse_test_call(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<(String, Vec<Expr>)> {
    let mut name = None;
    let mut args = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::ident => name = Some(budget.string(p.as_str())?),
            Rule::test_arg =>
            // iterate on the test_arg rule
            {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::logic_expr => {
                            budget.push(&mut args, parse_logic_expr(p2, budget)?)?;
                        }
                        Rule::array => {
                            budget.push(&mut args, Expr::new(parse_array(p2, budget)?))?;
                        }
                        _ => unreachable!("Invalid arg type for test {:?}", p2.as_rule()),
                    }
                }
            }
            _ => unreachable!(
                "{:?} not supposed to get there (parse_test_call)!",
                p.as_rule()
            ),
        };
    }

    Ok((name.unwrap(), args))
}

fn parse_test(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Test> {
    let mut ident = None;
    let mut name = None;
    let mut args = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::dotted_square_bracket_ident => ident = Some(budget.string(p.as_str())?),
            Rule::test_call => {
                let (_name, _args) = parse_test_call(p, budget)?;
                name = Some(_name);
                args = _args;
            }
            _ => unreachable!("{:?} not supposed to get there (parse_ident)!", p.as_rule()),
        };
    }

    Ok(Test {
        ident: ident.unwrap(),
        negated: false,
        name: name.unwrap(),
        args,
    })
}

fn parse_string_concat(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<ExprVal> {
    let mut values = vec![];
    let mut current_str = String::new();

    // Can we fold it into a simple string?
    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::string => {
                budget.append(
                    &mut current_str,
                    &replace_string_markers(p.as_str(), budget)?,
                )?;
            }
            Rule::int => {
                if !current_str.is_empty() {
                    budget.push(&mut values, ExprVal::String(current_str))?;
                    current_str = String::new();
                }
                budget.push(
                    &mut values,
                    ExprVal::Int(p.as_str().parse().map_err(|_| {
                        Error::msg(format!("Integer out of bounds: `{}`", p.as_str()))
                    })?),
                )?;
            }
            Rule::float => {
                if !current_str.is_empty() {
                    budget.push(&mut values, ExprVal::String(current_str))?;
                    current_str = String::new();
                }
                budget.push(
                    &mut values,
                    ExprVal::Float(p.as_str().parse().map_err(|_| {
                        Error::msg(format!("Float out of bounds: `{}`", p.as_str()))
                    })?),
                )?;
            }
            Rule::dotted_square_bracket_ident => {
                if !current_str.is_empty() {
                    budget.push(&mut values, ExprVal::String(current_str))?;
                    current_str = String::new();
                }
                budget.push(&mut values, ExprVal::Ident(budget.string(p.as_str())?))?;
            }
            Rule::fn_call => {
                if !current_str.is_empty() {
                    budget.push(&mut values, ExprVal::String(current_str))?;
                    current_str = String::new();
                }
                budget.push(
                    &mut values,
                    ExprVal::FunctionCall(parse_fn_call(p, budget)?),
                )?;
            }
            _ => unreachable!("Got {:?} in parse_string_concat", p),
        };
    }

    if values.is_empty() {
        // we only got a string
        return Ok(ExprVal::String(current_str));
    }

    if !current_str.is_empty() {
        budget.push(&mut values, ExprVal::String(current_str))?;
    }

    Ok(ExprVal::StringConcat(StringConcat { values }))
}

fn parse_basic_expression(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<ExprVal> {
    let primary = |pair| parse_basic_expression(pair, budget);

    let infix = |lhs: TeraResult<ExprVal>, op: Pair<Rule>, rhs: TeraResult<ExprVal>| {
        Ok(ExprVal::Math(MathExpr {
            lhs: budget.boxed(Expr::new(lhs?))?,
            operator: match op.as_rule() {
                Rule::op_plus => MathOperator::Add,
                Rule::op_minus => MathOperator::Sub,
                Rule::op_times => MathOperator::Mul,
                Rule::op_slash => MathOperator::Div,
                Rule::op_modulo => MathOperator::Modulo,
                _ => unreachable!(),
            },
            rhs: budget.boxed(Expr::new(rhs?))?,
        }))
    };

    let expr = match pair.as_rule() {
        Rule::int => ExprVal::Int(
            pair.as_str()
                .parse()
                .map_err(|_| Error::msg(format!("Integer out of bounds: `{}`", pair.as_str())))?,
        ),
        Rule::float => ExprVal::Float(
            pair.as_str()
                .parse()
                .map_err(|_| Error::msg(format!("Float out of bounds: `{}`", pair.as_str())))?,
        ),
        Rule::boolean => match pair.as_str() {
            "true" => ExprVal::Bool(true),
            "True" => ExprVal::Bool(true),
            "false" => ExprVal::Bool(false),
            "False" => ExprVal::Bool(false),
            _ => unreachable!(),
        },
        Rule::test => ExprVal::Test(parse_test(pair, budget)?),
        Rule::test_not => {
            let mut test = parse_test(pair, budget)?;
            test.negated = true;
            ExprVal::Test(test)
        }
        Rule::fn_call => ExprVal::FunctionCall(parse_fn_call(pair, budget)?),
        Rule::macro_call => ExprVal::MacroCall(parse_macro_call(pair, budget)?),
        Rule::dotted_square_bracket_ident => ExprVal::Ident(budget.string(pair.as_str())?),
        Rule::basic_expr => MATH_PARSER
            .map_primary(primary)
            .map_infix(infix)
            .parse(pair.into_inner())?,
        _ => unreachable!(
            "Got {:?} in parse_basic_expression: {}",
            pair.as_rule(),
            pair.as_str()
        ),
    };
    Ok(expr)
}

/// A basic expression with optional filters
fn parse_basic_expr_with_filters(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut expr_val = None;
    let mut filters = vec![];
    let mut location = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::basic_expr => {
                location = Some(budget.location(p.as_span().start(), p.as_span().end())?);
                expr_val = Some(parse_basic_expression(p, budget)?);
            }
            Rule::filter => budget.push(&mut filters, parse_filter(p, budget)?)?,
            _ => unreachable!("Got {:?}", p),
        };
    }

    Ok(Expr {
        val: expr_val.unwrap(),
        negated: false,
        filters,
        location,
    })
}

/// A string expression with optional filters
fn parse_string_expr_with_filters(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut expr_val = None;
    let mut filters = vec![];
    let mut location = None;

    for p in pair.into_inner() {
        if matches!(p.as_rule(), Rule::string | Rule::string_concat) {
            location = Some(budget.location(p.as_span().start(), p.as_span().end())?);
        }
        match p.as_rule() {
            Rule::string => {
                expr_val = Some(ExprVal::String(replace_string_markers(p.as_str(), budget)?))
            }
            Rule::string_concat => expr_val = Some(parse_string_concat(p, budget)?),
            Rule::filter => budget.push(&mut filters, parse_filter(p, budget)?)?,
            _ => unreachable!("Got {:?}", p),
        };
    }

    Ok(Expr {
        val: expr_val.unwrap(),
        negated: false,
        filters,
        location,
    })
}

/// An array with optional filters
fn parse_array_with_filters(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut array = None;
    let mut filters = vec![];
    let mut location = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::array => {
                location = Some(budget.location(p.as_span().start(), p.as_span().end())?);
                array = Some(parse_array(p, budget)?);
            }
            Rule::filter => budget.push(&mut filters, parse_filter(p, budget)?)?,
            _ => unreachable!("Got {:?}", p),
        };
    }

    Ok(Expr {
        val: array.unwrap(),
        negated: false,
        filters,
        location,
    })
}

fn parse_in_condition_container(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut expr = None;
    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::array_filter => expr = Some(parse_array_with_filters(p, budget)?),
            Rule::dotted_square_bracket_ident => {
                let mut value = Expr::new(ExprVal::Ident(budget.string(p.as_str())?));
                value.location = Some(budget.location(p.as_span().start(), p.as_span().end())?);
                expr = Some(value);
            }
            Rule::string_expr_filter => expr = Some(parse_string_expr_with_filters(p, budget)?),
            _ => unreachable!("Got {:?} in parse_in_condition_container", p),
        };
    }
    Ok(expr.unwrap())
}

fn parse_in_condition(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut lhs = None;
    let mut rhs = None;
    let mut negated = false;

    for p in pair.into_inner() {
        match p.as_rule() {
            // lhs
            Rule::string_expr_filter => lhs = Some(parse_string_expr_with_filters(p, budget)?),
            Rule::basic_expr_filter => lhs = Some(parse_basic_expr_with_filters(p, budget)?),
            // rhs
            Rule::in_cond_container => rhs = Some(parse_in_condition_container(p, budget)?),
            Rule::op_not => negated = true,
            _ => unreachable!("Got {:?} in parse_in_condition", p),
        };
    }

    Ok(Expr::new(ExprVal::In(In {
        lhs: budget.boxed(lhs.unwrap())?,
        rhs: budget.boxed(rhs.unwrap())?,
        negated,
    })))
}

/// A basic expression with optional filters with prece
fn parse_comparison_val(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let primary = |pair| parse_comparison_val(pair, budget);

    let infix = |lhs: TeraResult<Expr>, op: Pair<Rule>, rhs: TeraResult<Expr>| {
        Ok(Expr::new(ExprVal::Math(MathExpr {
            lhs: budget.boxed(lhs?)?,
            operator: match op.as_rule() {
                Rule::op_plus => MathOperator::Add,
                Rule::op_minus => MathOperator::Sub,
                Rule::op_times => MathOperator::Mul,
                Rule::op_slash => MathOperator::Div,
                Rule::op_modulo => MathOperator::Modulo,
                _ => unreachable!(),
            },
            rhs: budget.boxed(rhs?)?,
        })))
    };

    let expr = match pair.as_rule() {
        Rule::basic_expr_filter => parse_basic_expr_with_filters(pair, budget)?,
        Rule::comparison_val => MATH_PARSER
            .map_primary(primary)
            .map_infix(infix)
            .parse(pair.into_inner())?,
        _ => unreachable!("Got {:?} in parse_comparison_val", pair.as_rule()),
    };
    Ok(expr)
}

fn parse_comparison_expression(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let primary = |pair| parse_comparison_expression(pair, budget);

    let infix = |lhs: TeraResult<Expr>, op: Pair<Rule>, rhs: TeraResult<Expr>| {
        Ok(Expr::new(ExprVal::Logic(LogicExpr {
            lhs: budget.boxed(lhs?)?,
            operator: match op.as_rule() {
                Rule::op_lt => LogicOperator::Lt,
                Rule::op_lte => LogicOperator::Lte,
                Rule::op_gt => LogicOperator::Gt,
                Rule::op_gte => LogicOperator::Gte,
                Rule::op_ineq => LogicOperator::NotEq,
                Rule::op_eq => LogicOperator::Eq,
                _ => unreachable!(),
            },
            rhs: budget.boxed(rhs?)?,
        })))
    };

    let expr = match pair.as_rule() {
        Rule::comparison_val => parse_comparison_val(pair, budget)?,
        Rule::string_expr_filter => parse_string_expr_with_filters(pair, budget)?,
        Rule::comparison_expr => COMPARISON_EXPR_PARSER
            .map_primary(primary)
            .map_infix(infix)
            .parse(pair.into_inner())?,
        _ => unreachable!("Got {:?} in parse_comparison_expression", pair.as_rule()),
    };
    Ok(expr)
}

/// An expression that can be negated
fn parse_logic_val(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let mut negated = false;
    let mut expr = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::op_not => negated = true,
            Rule::in_cond => expr = Some(parse_in_condition(p, budget)?),
            Rule::comparison_expr => expr = Some(parse_comparison_expression(p, budget)?),
            Rule::string_expr_filter => expr = Some(parse_string_expr_with_filters(p, budget)?),
            Rule::logic_expr => expr = Some(parse_logic_expr(p, budget)?),
            _ => unreachable!(),
        };
    }

    let mut e = expr.unwrap();
    e.negated = negated;
    Ok(e)
}

fn parse_logic_expr(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Expr> {
    let primary = |pair| parse_logic_expr(pair, budget);

    let infix = |lhs: TeraResult<Expr>, op: Pair<Rule>, rhs: TeraResult<Expr>| match op.as_rule() {
        Rule::op_or => Ok(Expr::new(ExprVal::Logic(LogicExpr {
            lhs: budget.boxed(lhs?)?,
            operator: LogicOperator::Or,
            rhs: budget.boxed(rhs?)?,
        }))),
        Rule::op_and => Ok(Expr::new(ExprVal::Logic(LogicExpr {
            lhs: budget.boxed(lhs?)?,
            operator: LogicOperator::And,
            rhs: budget.boxed(rhs?)?,
        }))),
        _ => unreachable!(
            "{:?} not supposed to get there (infix of logic_expression)!",
            op.as_rule()
        ),
    };

    let expr = match pair.as_rule() {
        Rule::logic_val => parse_logic_val(pair, budget)?,
        Rule::logic_expr => LOGIC_EXPR_PARSER
            .map_primary(primary)
            .map_infix(infix)
            .parse(pair.into_inner())?,
        _ => unreachable!("Got {:?} in parse_logic_expr", pair.as_rule()),
    };
    Ok(expr)
}

fn parse_array(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<ExprVal> {
    let mut vals = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::logic_val => {
                budget.push(&mut vals, parse_logic_val(p, budget)?)?;
            }
            _ => unreachable!("Got {:?} in parse_array", p.as_rule()),
        }
    }

    Ok(ExprVal::Array(vals))
}

fn parse_string_array(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Vec<String>> {
    let mut vals = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::string => {
                budget.push(&mut vals, replace_string_markers(p.as_str(), budget)?)?;
            }
            _ => unreachable!("Got {:?} in parse_string_array", p.as_rule()),
        }
    }

    Ok(vals)
}

fn parse_macro_call(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<MacroCall> {
    let mut namespace = None;
    let mut name = None;
    let mut args = HashMap::new();

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::ident => {
                // namespace comes first
                if namespace.is_none() {
                    namespace = Some(budget.string(p.as_str())?);
                } else {
                    name = Some(budget.string(p.as_str())?);
                }
            }
            Rule::kwarg => {
                let (key, val) = parse_kwarg(p, budget)?;
                budget.insert(&mut args, key, val)?;
            }
            _ => unreachable!("Got {:?} in parse_macro_call", p.as_rule()),
        }
    }

    Ok(MacroCall {
        namespace: namespace.unwrap(),
        name: name.unwrap(),
        args,
    })
}

fn parse_variable_tag(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut expr = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::variable_start => {
                ws.left = p.as_span().as_str() == "{{-";
            }
            Rule::variable_end => {
                ws.right = p.as_span().as_str() == "-}}";
            }
            Rule::logic_expr => expr = Some(parse_logic_expr(p, budget)?),
            Rule::array_filter => expr = Some(parse_array_with_filters(p, budget)?),
            _ => unreachable!("unexpected {:?} rule in parse_variable_tag", p.as_rule()),
        }
    }
    Ok(Node::VariableBlock(ws, expr.unwrap()))
}

fn parse_import_macro(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut file = None;
    let mut ident = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::string => file = Some(replace_string_markers(p.as_str(), budget)?),
            Rule::ident => ident = Some(budget.string(p.as_str())?),
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            _ => unreachable!(),
        };
    }

    Ok(Node::ImportMacro(ws, file.unwrap(), ident.unwrap()))
}

fn parse_extends(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut file = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::string => file = Some(replace_string_markers(p.as_str(), budget)?),
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            _ => unreachable!(),
        };
    }

    Ok(Node::Extends(ws, file.unwrap()))
}

fn parse_include(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut files = vec![];
    let mut ignore_missing = false;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::string => {
                budget.push(&mut files, replace_string_markers(p.as_str(), budget)?)?;
            }
            Rule::string_array => budget.extend(&mut files, parse_string_array(p, budget)?)?,
            Rule::ignore_missing => ignore_missing = true,
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            _ => unreachable!(),
        };
    }

    Ok(Node::Include(ws, files, ignore_missing))
}

fn parse_set_tag(pair: Pair<Rule>, global: bool, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut key = None;
    let mut expr = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            Rule::ident => key = Some(budget.string(p.as_str())?),
            Rule::logic_expr => expr = Some(parse_logic_expr(p, budget)?),
            Rule::array_filter => expr = Some(parse_array_with_filters(p, budget)?),
            _ => unreachable!("unexpected {:?} rule in parse_set_tag", p.as_rule()),
        }
    }

    Ok(Node::Set(
        ws,
        Set {
            key: key.unwrap(),
            value: expr.unwrap(),
            global,
        },
    ))
}

fn parse_raw_tag(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut start_ws = WS::default();
    let mut end_ws = WS::default();
    let mut text = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::raw_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => start_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => start_ws.right = p2.as_span().as_str() == "-%}",
                        _ => unreachable!(),
                    }
                }
            }
            Rule::raw_text => text = Some(budget.string(p.as_str())?),
            Rule::endraw_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        _ => unreachable!(),
                    }
                }
            }
            _ => unreachable!("unexpected {:?} rule in parse_raw_tag", p.as_rule()),
        };
    }

    Ok(Node::Raw(start_ws, text.unwrap(), end_ws))
}

fn parse_filter_section(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut start_ws = WS::default();
    let mut end_ws = WS::default();
    let mut filter = None;
    let mut body = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::filter_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => start_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => start_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::fn_call => filter = Some(parse_fn_call(p2, budget)?),
                        Rule::ident => {
                            filter = Some(FunctionCall {
                                name: budget.string(p2.as_str())?,
                                args: HashMap::new(),
                            });
                        }
                        _ => unreachable!("Got {:?} while parsing filter_tag", p2),
                    }
                }
            }
            Rule::content
            | Rule::macro_content
            | Rule::block_content
            | Rule::filter_section_content
            | Rule::for_content => {
                budget.extend(&mut body, parse_content(p, budget)?)?;
            }
            Rule::endfilter_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        _ => unreachable!(),
                    }
                }
            }
            _ => unreachable!("unexpected {:?} rule in parse_filter_section", p.as_rule()),
        };
    }
    Ok(Node::FilterSection(
        start_ws,
        FilterSection {
            filter: filter.unwrap(),
            body,
        },
        end_ws,
    ))
}

fn parse_block(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut start_ws = WS::default();
    let mut end_ws = WS::default();
    let mut name = None;
    let mut body = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::block_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => start_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => start_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::ident => name = Some(budget.string(p2.as_str())?),
                        _ => unreachable!(),
                    };
                }
            }
            Rule::block_content => budget.extend(&mut body, parse_content(p, budget)?)?,
            Rule::endblock_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::ident => (),
                        _ => unreachable!(),
                    };
                }
            }
            _ => unreachable!("unexpected {:?} rule in parse_filter_section", p.as_rule()),
        };
    }

    Ok(Node::Block(
        start_ws,
        Block {
            name: name.unwrap(),
            body,
        },
        end_ws,
    ))
}

fn parse_macro_arg(p: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<ExprVal> {
    let val = match p.as_rule() {
        Rule::int => Some(ExprVal::Int(p.as_str().parse().map_err(|_| {
            Error::msg(format!("Integer out of bounds: `{}`", p.as_str()))
        })?)),
        Rule::float => Some(ExprVal::Float(p.as_str().parse().map_err(|_| {
            Error::msg(format!("Float out of bounds: `{}`", p.as_str()))
        })?)),
        Rule::boolean => match p.as_str() {
            "true" => Some(ExprVal::Bool(true)),
            "True" => Some(ExprVal::Bool(true)),
            "false" => Some(ExprVal::Bool(false)),
            "False" => Some(ExprVal::Bool(false)),
            _ => unreachable!(),
        },
        Rule::string => Some(ExprVal::String(replace_string_markers(p.as_str(), budget)?)),
        _ => unreachable!("Got {:?} in parse_macro_arg: {}", p.as_rule(), p.as_str()),
    };

    Ok(val.unwrap())
}

fn parse_macro_fn(
    pair: Pair<Rule>,
    budget: &Budget<'_>,
) -> TeraResult<(String, HashMap<String, Option<Expr>>)> {
    let mut name = String::new();
    let mut args = HashMap::new();

    for p2 in pair.into_inner() {
        match p2.as_rule() {
            Rule::ident => name = budget.string(p2.as_str())?,
            Rule::macro_def_arg => {
                let mut arg_name = None;
                let mut default_val = None;
                for p3 in p2.into_inner() {
                    match p3.as_rule() {
                        Rule::ident => arg_name = Some(budget.string(p3.as_str())?),
                        _ => {
                            let span = p3.as_span();
                            let (start, end) = (span.start(), span.end());
                            let mut value = Expr::new(parse_macro_arg(p3, budget)?);
                            value.location = Some(budget.location(start, end)?);
                            default_val = Some(value);
                        }
                    };
                }
                budget.insert(&mut args, arg_name.unwrap(), default_val)?;
            }
            _ => continue,
        }
    }

    Ok((name, args))
}

fn parse_macro_definition(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut start_ws = WS::default();
    let mut end_ws = WS::default();
    let mut name = String::new();
    let mut args = HashMap::new();
    let mut body = vec![];

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::macro_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => start_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => start_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::macro_fn_wrapper => {
                            let macro_fn = parse_macro_fn(p2, budget)?;
                            name = macro_fn.0;
                            args = macro_fn.1;
                        }
                        _ => continue,
                    };
                }
            }
            Rule::macro_content => budget.extend(&mut body, parse_content(p, budget)?)?,
            Rule::endmacro_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::ident => (),
                        _ => unreachable!(),
                    };
                }
            }
            _ => unreachable!(
                "unexpected {:?} rule in parse_macro_definition",
                p.as_rule()
            ),
        }
    }

    Ok(Node::MacroDefinition(
        start_ws,
        MacroDefinition { name, args, body },
        end_ws,
    ))
}

fn parse_forloop(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut start_ws = WS::default();
    let mut end_ws = WS::default();

    let mut key = None;
    let mut value = None;
    let mut container = None;
    let mut body = vec![];
    let mut empty_body: Option<Vec<Node>> = None;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::for_tag => {
                let mut idents = vec![];
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => start_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => start_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::ident => budget.push(&mut idents, budget.string(p2.as_str())?)?,
                        Rule::basic_expr_filter => {
                            container = Some(parse_basic_expr_with_filters(p2, budget)?);
                        }
                        Rule::array_filter => {
                            container = Some(parse_array_with_filters(p2, budget)?)
                        }
                        _ => unreachable!(),
                    };
                }

                if idents.len() == 1 {
                    value = Some(budget.string(&idents[0])?);
                } else {
                    key = Some(budget.string(&idents[0])?);
                    value = Some(budget.string(&idents[1])?);
                }
            }
            Rule::content
            | Rule::macro_content
            | Rule::block_content
            | Rule::filter_section_content
            | Rule::for_content => {
                match &mut empty_body {
                    Some(empty_body) => budget.extend(empty_body, parse_content(p, budget)?)?,
                    None => budget.extend(&mut body, parse_content(p, budget)?)?,
                };
            }
            Rule::else_tag => {
                empty_body = Some(vec![]);
            }
            Rule::endfor_tag => {
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::ident => (),
                        _ => unreachable!(),
                    };
                }
            }
            _ => unreachable!("unexpected {:?} rule in parse_forloop", p.as_rule()),
        };
    }

    Ok(Node::Forloop(
        start_ws,
        Forloop {
            key,
            value: value.unwrap(),
            container: container.unwrap(),
            body,
            empty_body,
        },
        end_ws,
    ))
}

fn parse_break_tag(pair: Pair<Rule>) -> Node {
    let mut ws = WS::default();

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            _ => unreachable!(),
        };
    }

    Node::Break(ws)
}

fn parse_continue_tag(pair: Pair<Rule>) -> Node {
    let mut ws = WS::default();

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::tag_start => {
                ws.left = p.as_span().as_str() == "{%-";
            }
            Rule::tag_end => {
                ws.right = p.as_span().as_str() == "-%}";
            }
            _ => unreachable!(),
        };
    }

    Node::Continue(ws)
}

fn parse_comment_tag(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    let mut ws = WS::default();
    let mut content = String::new();

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::comment_start => {
                ws.left = p.as_span().as_str() == "{#-";
            }
            Rule::comment_end => {
                ws.right = p.as_span().as_str() == "-#}";
            }
            Rule::comment_text => {
                content = budget.string(p.as_str())?;
            }
            _ => unreachable!(),
        };
    }

    Ok(Node::Comment(ws, content))
}

fn parse_if(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Node> {
    // the `endif` tag ws handling
    let mut end_ws = WS::default();
    let mut conditions = vec![];
    let mut otherwise = None;

    // the current node we're exploring
    let mut current_ws = WS::default();
    let mut expr = None;
    let mut current_body = vec![];
    let mut in_else = false;

    for p in pair.into_inner() {
        match p.as_rule() {
            Rule::if_tag | Rule::elif_tag => {
                // Reset everything for elifs
                if p.as_rule() == Rule::elif_tag {
                    budget.push(&mut conditions, (current_ws, expr.unwrap(), current_body))?;
                    expr = None;
                    current_ws = WS::default();
                    current_body = vec![];
                }

                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => current_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => current_ws.right = p2.as_span().as_str() == "-%}",
                        Rule::logic_expr => expr = Some(parse_logic_expr(p2, budget)?),
                        _ => unreachable!(),
                    };
                }
            }
            Rule::content
            | Rule::macro_content
            | Rule::block_content
            | Rule::for_content
            | Rule::filter_section_content => {
                budget.extend(&mut current_body, parse_content(p, budget)?)?
            }
            Rule::else_tag => {
                // had an elif before the else
                if expr.is_some() {
                    budget.push(&mut conditions, (current_ws, expr.unwrap(), current_body))?;
                    expr = None;
                    current_ws = WS::default();
                    current_body = vec![];
                }
                in_else = true;
                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => current_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => current_ws.right = p2.as_span().as_str() == "-%}",
                        _ => unreachable!(),
                    };
                }
            }
            Rule::endif_tag => {
                if in_else {
                    otherwise = Some((current_ws, current_body));
                } else {
                    // the last elif
                    budget.push(&mut conditions, (current_ws, expr.unwrap(), current_body))?;
                }

                for p2 in p.into_inner() {
                    match p2.as_rule() {
                        Rule::tag_start => end_ws.left = p2.as_span().as_str() == "{%-",
                        Rule::tag_end => end_ws.right = p2.as_span().as_str() == "-%}",
                        _ => unreachable!(),
                    };
                }
                break;
            }
            _ => unreachable!("unreachable rule in parse_if: {:?}", p.as_rule()),
        }
    }

    Ok(Node::If(
        If {
            conditions,
            otherwise,
        },
        end_ws,
    ))
}

fn parse_content(pair: Pair<Rule>, budget: &Budget<'_>) -> TeraResult<Vec<Node>> {
    let pairs = pair.into_inner();
    let mut nodes = budget.vector(pairs.len())?;

    for p in pairs {
        let span = p.as_span();
        let location = budget.location(span.start(), span.end())?;
        let node = match p.as_rule() {
            Rule::include_tag => parse_include(p, budget)?,
            Rule::comment_tag => parse_comment_tag(p, budget)?,
            Rule::super_tag => Node::Super,
            Rule::set_tag => parse_set_tag(p, false, budget)?,
            Rule::set_global_tag => parse_set_tag(p, true, budget)?,
            Rule::raw => parse_raw_tag(p, budget)?,
            Rule::variable_tag => parse_variable_tag(p, budget)?,
            Rule::forloop => parse_forloop(p, budget)?,
            Rule::break_tag => parse_break_tag(p),
            Rule::continue_tag => parse_continue_tag(p),
            Rule::content_if
            | Rule::macro_if
            | Rule::block_if
            | Rule::for_if
            | Rule::filter_section_if => parse_if(p, budget)?,
            Rule::filter_section => parse_filter_section(p, budget)?,
            Rule::text => Node::Text(budget.string(p.as_str())?),
            Rule::block => parse_block(p, budget)?,
            _ => unreachable!("unreachable content rule: {:?}", p.as_rule()),
        };
        budget.push(&mut nodes, Node::Located(location, budget.boxed(node)?))?;
    }

    Ok(nodes)
}

#[cfg(test)]
pub fn parse(input: &str) -> TeraResult<Vec<Node>> {
    parse_bounded(input, usize::MAX, usize::MAX, None, &Budget::new(None))
}

pub(crate) fn parse_bounded(
    input: &str,
    maximum: usize,
    depth: usize,
    guard: Option<&dyn pest::ParseGuard>,
    budget: &Budget<'_>,
) -> TeraResult<Vec<Node>> {
    let mut pairs = match TeraParser::parse_with_guard(Rule::template, input, guard) {
        Ok(p) => p,
        Err(e) => {
            let fancy_e = e.renamed_rules(|rule| {
                match *rule {
                    Rule::EOI => "end of input".to_string(),
                    Rule::int => "an integer".to_string(),
                    Rule::float => "a float".to_string(),
                    Rule::string
                    | Rule::double_quoted_string
                    | Rule::single_quoted_string
                    | Rule::backquoted_quoted_string => {
                        "a string".to_string()
                    }
                    Rule::string_concat => "a concatenation of strings".to_string(),
                    Rule::string_expr_filter => "a string or a concatenation of strings".to_string(),
                    Rule::all_chars => "a character".to_string(),
                    Rule::array => "an array of values".to_string(),
                    Rule::array_filter => "an array of values with an optional filter".to_string(),
                    Rule::string_array => "an array of strings".to_string(),
                    Rule::basic_val => "a value".to_string(),
                    Rule::basic_op => "a mathematical operator".to_string(),
                    Rule::comparison_op => "a comparison operator".to_string(),
                    Rule::boolean => "`true` or `false`".to_string(),
                    Rule::ident => "an identifier (must start with a-z)".to_string(),
                    Rule::dotted_ident => "a dotted identifier (identifiers separated by `.`)".to_string(),
                    Rule::dotted_square_bracket_ident => "a square bracketed identifier (identifiers separated by `.` or `[]`s)".to_string(),
                    Rule::square_brackets => "an identifier, string or integer inside `[]`s".to_string(),
                    Rule::basic_expr_filter => "an expression with an optional filter".to_string(),
                    Rule::comparison_val => "a comparison value".to_string(),
                    Rule::basic_expr | Rule::comparison_expr => "an expression".to_string(),
                    Rule::logic_val => "a value that can be negated".to_string(),
                    Rule::logic_expr => "any expressions".to_string(),
                    Rule::fn_call => "a function call".to_string(),
                    Rule::kwarg => "a keyword argument: `key=value` where `value` can be any expressions".to_string(),
                    Rule::kwargs => "a list of keyword arguments: `key=value` where `value` can be any expressions and separated by `,`".to_string(),
                    Rule::op_or => "`or`".to_string(),
                    Rule::op_and => "`and`".to_string(),
                    Rule::op_not => "`not`".to_string(),
                    Rule::op_lte => "`<=`".to_string(),
                    Rule::op_gte => "`>=`".to_string(),
                    Rule::op_lt => "`<`".to_string(),
                    Rule::op_gt => "`>`".to_string(),
                    Rule::op_ineq => "`!=`".to_string(),
                    Rule::op_eq => "`==`".to_string(),
                    Rule::op_plus => "`+`".to_string(),
                    Rule::op_minus => "`-`".to_string(),
                    Rule::op_times => "`*`".to_string(),
                    Rule::op_slash => "`/`".to_string(),
                    Rule::op_modulo => "`%`".to_string(),
                    Rule::filter => "a filter".to_string(),
                    Rule::test => "a test".to_string(),
                    Rule::test_not => "a negated test".to_string(),
                    Rule::test_call => "a test call".to_string(),
                    Rule::test_arg => "a test argument (any expressions including arrays)".to_string(),
                    Rule::test_args => "a list of test arguments (any expression including arrays)".to_string(),
                    Rule::macro_fn | Rule::macro_fn_wrapper => "a macro function".to_string(),
                    Rule::macro_call => "a macro function call".to_string(),
                    Rule::macro_def_arg => {
                        "an argument name with an optional default literal value: `id`, `key=1`".to_string()
                    }
                    Rule::macro_def_args => {
                        "a list of argument names with an optional default literal value: `id`, `key=1`".to_string()
                    }
                    Rule::endmacro_tag => "`{% endmacro %}`".to_string(),
                    Rule::macro_content => "the macro content".to_string(),
                    Rule::filter_section_content => "the filter section content".to_string(),
                    Rule::set_tag => "a `set` tag`".to_string(),
                    Rule::set_global_tag => "a `set_global` tag`".to_string(),
                    Rule::block_content | Rule::content | Rule::for_content => {
                        "some content".to_string()
                    },
                    Rule::text => "some text".to_string(),
                    // Pest will error an unexpected tag as Rule::tag_start
                    // and just showing `{%` is not clear as some other valid
                    // tags will also start with `{%`
                    Rule::tag_start => "tag".to_string(),
                    Rule::tag_end => "`%}` or `-%}`".to_string(),
                    Rule::super_tag => "`{{ super() }}`".to_string(),
                    Rule::raw_tag => "`{% raw %}`".to_string(),
                    Rule::raw_text => "some raw text".to_string(),
                    Rule::raw => "a raw block (`{% raw %}...{% endraw %}`".to_string(),
                    Rule::endraw_tag => "`{% endraw %}`".to_string(),
                    Rule::ignore_missing => "ignore missing mark for include tag".to_string(),
                    Rule::include_tag => r#"an include tag (`{% include "..." %}`)"#.to_string(),
                    Rule::comment_tag => "a comment tag (`{#...#}`)".to_string(),
                    Rule::comment_text => "the context of a comment (`{# ... #}`)".to_string(),
                    Rule::variable_tag => "a variable tag (`{{ ... }}`)".to_string(),
                    Rule::filter_tag | Rule::filter_section => {
                        "a filter section (`{% filter something %}...{% endfilter %}`)".to_string()
                    }
                    Rule::for_tag | Rule::forloop => {
                        "a forloop (`{% for i in something %}...{% endfor %}".to_string()
                    },
                    Rule::endfilter_tag => "an endfilter tag (`{% endfilter %}`)".to_string(),
                    Rule::endfor_tag => "an endfor tag (`{% endfor %}`)".to_string(),
                    Rule::if_tag
                    | Rule::content_if
                    | Rule::block_if
                    | Rule::macro_if
                    | Rule::for_if
                    | Rule::filter_section_if => {
                        "an `if` tag".to_string()
                    }
                    Rule::elif_tag => "an `elif` tag".to_string(),
                    Rule::else_tag => "an `else` tag".to_string(),
                    Rule::endif_tag => "an endif tag (`{% endif %}`)".to_string(),
                    Rule::WHITESPACE => "whitespace".to_string(),
                    Rule::variable_start => "a variable start (`{{`)".to_string(),
                    Rule::variable_end => "a variable end (`}}`)".to_string(),
                    Rule::comment_start => "a comment start (`{#`)".to_string(),
                    Rule::comment_end => "a comment end (`#}`)".to_string(),
                    Rule::block_start => "`{{`, `{%` or `{#`".to_string(),
                    Rule::import_macro_tag => r#"an import macro tag (`{% import "filename" as namespace %}`"#.to_string(),
                    Rule::block | Rule::block_tag => r#"a block tag (`{% block block_name %}`"#.to_string(),
                    Rule::endblock_tag => r#"an endblock tag (`{% endblock block_name %}`"#.to_string(),
                    Rule::macro_definition
                    | Rule::macro_tag => r#"a macro definition tag (`{% macro my_macro() %}`"#.to_string(),
                    Rule::extends_tag => r#"an extends tag (`{% extends "myfile" %}`"#.to_string(),
                    Rule::template => "a template".to_string(),
                    Rule::break_tag => "a break tag".to_string(),
                    Rule::continue_tag => "a continue tag".to_string(),
                    Rule::top_imports => "top imports".to_string(),
                    Rule::in_cond => "a `in` condition".to_string(),
                    Rule::in_cond_container => "a `in` condition container: a string, an array or an ident".to_string(),
                }
            });
            return Err(Error::msg(fancy_e));
        }
    };
    if maximum != usize::MAX || depth != usize::MAX {
        crate::observation::visit_pairs(
            pairs.clone(),
            maximum,
            depth,
            guard,
            |_, _| budget.reserve(0),
            Some(budget),
        )?;
    }

    let mut nodes = vec![];

    // We must have at least a `template` pair if we got there
    for p in pairs.next().unwrap().into_inner() {
        let span = p.as_span();
        let location = budget.location(span.start(), span.end())?;
        let before = nodes.len();
        match p.as_rule() {
            Rule::extends_tag => budget.push(&mut nodes, parse_extends(p, budget)?)?,
            Rule::import_macro_tag => budget.push(&mut nodes, parse_import_macro(p, budget)?)?,
            Rule::content => budget.extend(&mut nodes, parse_content(p, budget)?)?,
            Rule::macro_definition => {
                budget.push(&mut nodes, parse_macro_definition(p, budget)?)?
            }
            Rule::comment_tag => (),
            Rule::EOI => (),
            _ => unreachable!("unknown tpl rule: {:?}", p.as_rule()),
        }
        if nodes.len() == before + 1 && !matches!(nodes.last(), Some(Node::Located(_, _))) {
            let node = nodes.pop().expect("top-level node");
            budget.push(&mut nodes, Node::Located(location, budget.boxed(node)?))?;
        }
    }

    Ok(nodes)
}
