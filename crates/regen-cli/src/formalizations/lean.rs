// SPDX-License-Identifier: Apache-2.0
//! Retain Lean names and propositions alongside their presentation. The
//! translation is lexical and never runs a tactic or elaborates a term.
use super::{
    Result, invalid,
    model::*,
    syntax::{self, Kind, Token},
};

fn closing(token: &str) -> Option<&'static str> {
    match token {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        "⟨" => Some("⟩"),
        "⦃" => Some("⦄"),
        _ => None,
    }
}

fn display(token: &Token<'_>) -> String {
    let value = token.text;
    let symbol = match value {
        "∀" => r"\forall",
        "∃" => r"\exists",
        "∧" | "&&" => r"\land",
        "∨" | "||" => r"\lor",
        "¬" | "!" => r"\lnot",
        "→" | "->" => r"\implies",
        "↔" | "<->" => r"\iff",
        "⇒" | "=>" => r"\Rightarrow",
        "≤" | "<=" => r"\le",
        "≥" | ">=" => r"\ge",
        "≠" | "!=" => r"\neq",
        "∈" => r"\in",
        "∉" => r"\notin",
        "⊆" => r"\subseteq",
        "⊂" => r"\subset",
        "⊔" => r"\sqcup",
        "⊓" => r"\sqcap",
        "×" => r"\times",
        "∪" => r"\cup",
        "∩" => r"\cap",
        "Nat" | "ℕ" => r"\mathbb{N}",
        "Int" | "ℤ" => r"\mathbb{Z}",
        "Bool" => r"\mathbb{B}",
        "True" => r"\top",
        "False" => r"\bot",
        "==" => "=",
        ":=" => ": =",
        "{" | "⦃" => r"\{",
        "}" | "⦄" => r"\}",
        "|" => r"\mid",
        "%" => r"\%",
        "#" => r"\#",
        "_" => r"\_",
        "⟨" | "⟩" | "(" | ")" | "[" | "]" | "=" | "+" | "-" | "*" | "/" | ">" | "<" | "," | ";"
        | ":" => value,
        _ if value.bytes().all(|b| b.is_ascii_digit())
            || value.len() == 1 && value.starts_with(|c: char| c.is_ascii_alphabetic()) =>
        {
            value
        }
        _ => {
            let name = value
                .replace('\\', " backslash ")
                .replace('$', " dollar ")
                .replace('|', " vertical bar ")
                .replace('_', r"\_")
                .replace('{', r"\{")
                .replace('}', r"\}")
                .replace(['\n', '\r', '\t'], " ");
            let op = if token.kind == Kind::Quoted {
                "text"
            } else if value.contains('.') || value.len() > 1 {
                "operatorname"
            } else {
                "mathrm"
            };
            return format!(r"\{op}{{{name}}}");
        }
    };
    symbol.to_owned()
}

fn math(prop: &[Token<'_>]) -> String {
    prop.iter().map(display).collect::<Vec<_>>().join(" ")
}

// A relational premise need not use Lean's conventional h prefix. Do not
// turn typed parameters such as (height : Nat) into assumptions.
fn hypothesis(name: &str, prop: &[Token<'_>]) -> bool {
    if prop.iter().any(|token| {
        matches!(
            token.text,
            "=" | "≠"
                | "!="
                | "<"
                | ">"
                | "≤"
                | "≥"
                | "<="
                | ">="
                | "∈"
                | "∉"
                | "⊆"
                | "⊂"
                | "∀"
                | "∃"
                | "∧"
                | "∨"
                | "¬"
                | "↔"
                | "<->"
                | "True"
                | "False"
        )
    }) {
        return true;
    }
    name.starts_with('h')
        && prop.first().is_some_and(|token| {
            !matches!(
                token.text,
                "Nat"
                    | "Int"
                    | "Bool"
                    | "String"
                    | "List"
                    | "Array"
                    | "Option"
                    | "Type"
                    | "Prop"
                    | "ℕ"
                    | "ℤ"
            )
        })
}

fn signature(path: &str, line: usize, tokens: &[Token<'_>]) -> Result<(String, String, usize)> {
    let fail = || {
        invalid(format!(
            "{path}:{line}: supply a balanced theorem signature followed by :=, where or | pattern =>"
        ))
    };
    let mut stack = Vec::new();
    let mut binder = 0;
    let mut hypotheses = Vec::new();
    let mut start = None;
    let mut arm = None;
    let mut lets = 0;
    let mut bytes = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        // Count before allocating translated names, including quoted literals.
        bytes = bytes.saturating_add(token.text.len());
        if bytes > 65_536 {
            return Err(invalid(format!(
                "{path}:{line}: shorten the theorem signature to 65536 token bytes"
            )));
        }
        let t = token.text;
        if let Some(end) = closing(t) {
            if stack.is_empty() {
                binder = i;
            }
            stack.push(end);
        } else if matches!(t, ")" | "]" | "}" | "⟩" | "⦄") {
            if stack.pop() != Some(t) {
                return Err(fail());
            }
            if stack.is_empty() && start.is_none() && t == ")" {
                let group = tokens.get(binder + 1..i).ok_or_else(fail)?;
                if let [name, colon, prop @ ..] = group
                    && colon.text == ":"
                    && hypothesis(name.text, prop)
                {
                    hypotheses.push(format!("({})", math(prop)));
                }
            }
        } else if stack.is_empty() {
            let end = match t {
                ":" if start.is_none() => {
                    start = Some(i + 1);
                    continue;
                }
                "let" => {
                    lets += 1;
                    continue;
                }
                ":=" if lets > 0 => {
                    lets -= 1;
                    continue;
                }
                // A bar alone can be notation. Only a top-level arrow after
                // a nonempty pattern establishes the first equation clause.
                "|" if start.is_some() && lets == 0 => {
                    arm = Some(i);
                    continue;
                }
                "=>" if arm.is_some() => arm.filter(|at| i > at + 1).ok_or_else(fail)?,
                ":=" | "where" => i,
                "theorem" | "def" | "structure" | "inductive" | "abbrev" => return Err(fail()),
                _ => continue,
            };
            let prop = tokens
                .get(start.ok_or_else(fail)?..end)
                .filter(|p| !p.is_empty())
                .ok_or_else(fail)?;
            let plain = prop.iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
            hypotheses.push(math(prop));
            let tex = hypotheses.join(r" \implies ");
            regen_render::mathml::render_inline(&tex)
                .map_err(|e| invalid(format!("{path}:{line}: {e}")))?;
            return Ok((plain, tex, i + 1));
        }
    }
    Err(fail())
}

pub(super) fn extract(path: &str, source: &str) -> Result<Lean> {
    let mut module = Lean {
        path: path.into(),
        ..Lean::default()
    };
    let tokens = syntax::tokens(path, source, true)?;
    if let Some(comment) = tokens.iter().find(|t| t.kind == Kind::Module) {
        module.scope = Scope::parse(comment.text);
    }
    let code: Vec<_> = tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Module | Kind::Comment))
        .collect();
    let mut rest = code.as_slice();
    let mut doc = String::new();
    while let Some((token, tail)) = rest.split_first() {
        rest = tail;
        if token.kind == Kind::Doc {
            doc = words(token.text);
            continue;
        }
        if token.kind != Kind::Code {
            continue;
        }
        match token.text {
            "import" => {
                let (names, tail) = rest.split_at(rest.partition_point(|t| t.line == token.line));
                module
                    .imports
                    .extend(names.iter().map(|t| t.text.to_owned()));
                rest = tail;
            }
            "namespace" => {
                if let Some(name) = rest.first() {
                    module.namespaces.push(name.text.into());
                }
            }
            "structure" | "inductive" | "abbrev" | "def" | "theorem" => {
                let (name, tail) = rest.split_first().ok_or_else(|| {
                    invalid(format!(
                        "{path}: name the {} on line {}",
                        token.text, token.line
                    ))
                })?;
                rest = tail;
                let mut decl = Declaration {
                    name: name.text.into(),
                    kind: token.text.into(),
                    line: token.line,
                    meaning: std::mem::take(&mut doc),
                    proposition: None,
                    proposition_math: None,
                    evidence: None,
                };
                if token.text == "theorem" {
                    let (plain, tex, used) = signature(path, token.line, rest)?;
                    decl.proposition = Some(plain);
                    decl.proposition_math = Some(tex);
                    rest = rest.split_at(used).1;
                }
                module.declarations.push(decl);
            }
            _ => {}
        }
    }
    Ok(module)
}

#[test]
fn equations_keep_nested_bars_and_proposition_arrows() -> Result<()> {
    let module = extract(
        "Lists.lean",
        r"
theorem clear (p : Nat → Prop) :
    ∀ xs : List Nat, xs.Pairwise fun x y => x ∈ { n | p n } → p y
  | [], _ => List.Pairwise.nil
  | x :: xs, h => by exact step x xs h
theorem nested : [(match x with | 0 => 0 | n => n)] = [x] := by simp
theorem built : Example where
  field := value
",
    )?;
    let props: Vec<_> = module
        .declarations
        .iter()
        .filter_map(|d| d.proposition.as_deref())
        .collect();
    assert_eq!(
        props,
        [
            "∀ xs : List Nat , xs.Pairwise fun x y => x ∈ { n | p n } → p y",
            "[ ( match x with | 0 => 0 | n => n ) ] = [ x ]",
            "Example"
        ]
    );
    assert!(extract("Lists.lean", "theorem unfinished : True\n  | []").is_err());
    Ok(())
}
