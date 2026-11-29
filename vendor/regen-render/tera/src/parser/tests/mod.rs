mod errors;
mod lexer;
mod parser;
mod whitespace;

// The original upstream assertions describe semantic ASTs, not instrumentation
// metadata. Exercise the same native parser, then project only the locations
// away for those assertions. Source-coordinate behavior has separate tests.
fn parse_semantics(input: &str) -> crate::Result<Vec<crate::parser::ast::Node>> {
    use crate::parser::ast::{Expr, ExprVal, Node};
    fn expression(value: &mut Expr) {
        value.location = None;
        match &mut value.val {
            ExprVal::Array(values) => {
                for value in values {
                    expression(value);
                }
            }
            ExprVal::Math(value) => {
                expression(&mut value.lhs);
                expression(&mut value.rhs);
            }
            ExprVal::Logic(value) => {
                expression(&mut value.lhs);
                expression(&mut value.rhs);
            }
            ExprVal::In(value) => {
                expression(&mut value.lhs);
                expression(&mut value.rhs);
            }
            ExprVal::FunctionCall(value) => {
                for value in value.args.values_mut() {
                    expression(value);
                }
            }
            ExprVal::MacroCall(value) => {
                for value in value.args.values_mut() {
                    expression(value);
                }
            }
            ExprVal::Test(value) => {
                for value in &mut value.args {
                    expression(value);
                }
            }
            ExprVal::StringConcat(value) => {
                for value in &mut value.values {
                    if let ExprVal::FunctionCall(call) = value {
                        for value in call.args.values_mut() {
                            expression(value);
                        }
                    }
                }
            }
            _ => {}
        }
        for filter in &mut value.filters {
            for value in filter.args.values_mut() {
                expression(value);
            }
        }
    }
    fn nodes(values: Vec<Node>) -> Vec<Node> {
        values
            .into_iter()
            .map(|mut node| {
                while let Node::Located(_, inner) = node {
                    node = *inner;
                }
                match &mut node {
                    Node::VariableBlock(_, value) => expression(value),
                    Node::Set(_, value) => expression(&mut value.value),
                    Node::Forloop(_, value, _) => {
                        expression(&mut value.container);
                        value.body = nodes(std::mem::take(&mut value.body));
                        if let Some(body) = &mut value.empty_body {
                            *body = nodes(std::mem::take(body));
                        }
                    }
                    Node::MacroDefinition(_, value, _) => {
                        for value in value.args.values_mut().flatten() {
                            expression(value);
                        }
                        value.body = nodes(std::mem::take(&mut value.body));
                    }
                    Node::FilterSection(_, value, _) => {
                        for value in value.filter.args.values_mut() {
                            expression(value);
                        }
                        value.body = nodes(std::mem::take(&mut value.body));
                    }
                    Node::Block(_, value, _) => value.body = nodes(std::mem::take(&mut value.body)),
                    Node::If(value, _) => {
                        for (_, value, body) in &mut value.conditions {
                            expression(value);
                            *body = nodes(std::mem::take(body));
                        }
                        if let Some((_, body)) = &mut value.otherwise {
                            *body = nodes(std::mem::take(body));
                        }
                    }
                    _ => {}
                }
                node
            })
            .collect()
    }
    crate::parser::parse(input).map(nodes)
}
