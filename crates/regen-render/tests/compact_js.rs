// SPDX-License-Identifier: Apache-2.0
//! Script compaction: the fixtures of the rules, one test per line-end class,
//! removals the check has to reject, the uncertain readings, and a generated
//! property test.
#![cfg(feature = "site")]
mod compact_support;
use compact_support::{Random, compacted, gap, rejected, unchanged};
use regen_core::contracts::Limits;
use regen_render::compact::{Construct, Language, Unchanged};

fn js(input: &str) -> Result<String, String> {
    compacted(Language::Js, input)
}

fn same(input: &str, expected: &str) -> Result<(), String> {
    let output = js(input)?;
    if output == expected {
        Ok(())
    } else {
        Err(format!("{input:?} gave {output:?}, expected {expected:?}"))
    }
}

/// The output equals the input from the first occurrence of `from` on.
fn kept_from(input: &str, from: &str) -> Result<(), String> {
    kept(input, from, false)
}

/// The output equals the input from the first occurrence of `from` to the
/// end of its line.
fn kept_in_line(input: &str, from: &str) -> Result<(), String> {
    kept(input, from, true)
}

fn kept(input: &str, from: &str, line: bool) -> Result<(), String> {
    let output = js(input)?;
    let tail = |text: &str| {
        let rest = text.get(text.find(from)?..)?;
        let end = if line {
            rest.find('\n').unwrap_or(rest.len())
        } else {
            rest.len()
        };
        rest.get(..end).map(str::to_owned)
    };
    match (tail(input), tail(&output)) {
        (Some(a), Some(b)) if a == b => Ok(()),
        _ => Err(format!("{input:?} gave {output:?}: not kept from {from:?}")),
    }
}

#[test]
fn removes_comments_and_whitespace() -> Result<(), String> {
    same(
        "// header\nfunction f ( a , b ) {\n  /* body */\n  return a + b ;\n}\n",
        "function f(a,b){return a+b;}",
    )?;
    same("let a = 1 ;  let b = 2", "let a=1;let b=2")?;
    same("a /* x */ b", "a b")?;
    same("a/**/b", "a b")
}

#[test]
fn restricted_productions_and_statement_boundaries_keep_line_ends() -> Result<(), String> {
    // Automatic semicolon insertion and the restricted productions.
    same("function f(){return\n(x)}", "function f(){return\n(x)}")?;
    same("a\n++b", "a\n++b")?;
    same("\"use strict\"\nf()", "\"use strict\"\nf()")?;
    same("throw\n(x)", "throw\n(x)")?;
    same("function* g(){yield\nx}", "function*g(){yield\nx}")?;
    same("function* g(){yield\n*x}", "function*g(){yield\n*x}")?;
    same("class A{get\nfoo(){}}", "class A{get\nfoo(){}}")?;
    same("a:for(;;){continue\na}", "a:for(;;){continue\na}")?;
    same("async\nfunction f(){}", "async\nfunction f(){}")?;
    same("a++\nb", "a++\nb")
}

#[test]
fn conservative_expression_continuations_keep_line_ends() -> Result<(), String> {
    same("x\n(y)", "x\n(y)")?;
    same("x\n[y]", "x\n[y]")?;
    same("x\n`y`", "x\n`y`")?;
    same("a\n-b", "a\n-b")?;
    same("a\n+b", "a\n+b")?;
    assert_eq!(
        unchanged(Language::Js, b"a\n/b/g", &Limits::bounded()),
        Some(Unchanged::UncertainReading { offset: 2 })
    );
    same("a\n!b", "a\n!b")?;
    same("a\n~b", "a\n~b")?;
    same("x\n=> 1", "x\n=>1")
}

#[test]
fn line_end_before_member_access_stays_if_the_number_would_grow() -> Result<(), String> {
    same("x=1\n.toString()", "x=1\n.toString()")?;
    same("x = 1\n  .toString()", "x=1\n.toString()")?;
    same("x = a\n  .toString()", "x=a.toString()")
}

#[test]
fn line_end_removed_after_each_class_of_previous_token() -> Result<(), String> {
    // `{ ( [ , ; : ? . ?.`, assignment and binary punctuators.
    same("if(a){\nb}", "if(a){b}")?;
    same("f(\na)", "f(a)")?;
    same("x=[\na]", "x=[a]")?;
    same("f(a,\nb)", "f(a,b)")?;
    same("a;\nb", "a;b")?;
    same("x={a:\n1}", "x={a:1}")?;
    same("x=a?\nb:c", "x=a?b:c")?;
    same("a.\nb", "a.b")?;
    same("a?.\nb", "a?.b")?;
    same("a=\nb", "a=b")?;
    same("a+=\nb", "a+=b")?;
    same("a??=\nb", "a??=b")?;
    same("a+\nb", "a+b")?;
    same("a*\nb", "a*b")?;
    same("a/\nb", "a/b")?;
    same("a&&\nb", "a&&b")?;
    same("a<\nb", "a<b")?;
    same("a>>>\nb", "a>>>b")
}

#[test]
fn line_end_removed_before_each_class_of_next_token() -> Result<(), String> {
    // `} ) ] , ; : ? . ?.`, assignment, comparison and logical punctuators.
    same("if(a){b\n}", "if(a){b}")?;
    same("f(a\n)", "f(a)")?;
    same("x=[a\n]", "x=[a]")?;
    same("f(a\n,b)", "f(a,b)")?;
    same("a\n;b", "a;b")?;
    same("x={a\n:1}", "x={a:1}")?;
    same("x=a\n?b:c", "x=a?b:c")?;
    same("a\n.b", "a.b")?;
    same("a\n?.b", "a?.b")?;
    same("a\n=b", "a=b")?;
    same("a\n-=b", "a-=b")?;
    same("a\n===b", "a===b")?;
    same("a\n<=b", "a<=b")?;
    same("a\n&&b", "a&&b")?;
    same("a\n??b", "a??b")
}

#[test]
fn tokens_that_would_join_stay_apart() -> Result<(), String> {
    same("a - -b", "a- -b")?;
    same("a + ++b", "a+ ++b")?;
    same("a - --b", "a- --b")?;
    same("1 .toString()", "1 .toString()")?;
    same("x = a ? .5 : 1", "x=a?.5:1")?;
    same("x < !--y", "x< !--y")?;
    same("a-- > b", "a-- >b")?;
    same("return / 1 /", "return/ 1 /")?;
    same("a = b / /re/.source", "a=b/ /re/.source")?;
    same("typeof x", "typeof x")?;
    same("a in b", "a in b")?;
    same("x = /a/g in y", "x=/a/g in y")
}

#[test]
fn regular_expressions_and_divisions() -> Result<(), String> {
    same("if (a) /re/ .test(b)", "if(a)/re/.test(b)")?;
    same("x = (a) / 2", "x=(a)/2")?;
    same("x = a.if(b) / 2", "x=a.if(b)/2")?;
    same(
        "for await (x of y) /a b/.test(x)",
        "for await(x of y)/a b/.test(x)",
    )?;
    same("x = [1] / 2", "x=[1]/2")?;
    same("x = y.return / 2", "x=y.return/2")?;
    same("x = /[/ ]/g", "x=/[/ ]/g")?;
    same("x = /a\\/ b/", "x=/a\\/ b/")
}

#[test]
fn uncertain_readings_keep_the_rest_of_the_line() -> Result<(), String> {
    // After `}`, `++`, `--` and the contextual words the reading is uncertain.
    same(
        "if (a) {} / re /.test( b )\nc = 1",
        "if(a){} / re /.test( b )\nc=1",
    )?;
    kept_in_line("if (a) {} / re /.test( b )\nc = 1", "/ re /.test( b )")?;
    same("x = a++ / 2 / 3\ny = 1", "x=a++ / 2 / 3\ny=1")?;
    kept_in_line("x = a++ / 2 / 3\ny = 1", "/ 2 / 3")?;
    same("x = let / 2\ny = 1", "x=let / 2\ny=1")?;
    // A quote, backtick or comment delimiter on that line: the rest of the
    // file stays.
    kept_from("x = {} / `/ y\nz = ( 1 )", "/ `/ y\nz = ( 1 )")?;
    kept_from("x = {} / 'a' / 2\nz = ( 1 )", "/ 'a' / 2\nz = ( 1 )")?;
    // One reading does not tokenize: the other one goes on.
    same("x = {} / ( / ; y\nz = ( 1 )", "x={} / ( / ; y\nz=(1)")?;
    // Two readings that end in different states: the rest of the file stays.
    kept_from(
        "f( {} / a ) ( / 2 /\n )\nz = ( 1 )",
        "/ a ) ( / 2 /\n )\nz = ( 1 )",
    )?;
    Ok(())
}

#[test]
fn html_like_comments_keep_the_rest_of_the_file() -> Result<(), String> {
    kept_from("a = 1\n--> note\nb = 2", "\n--> note\nb = 2")?;
    kept_from("a = 1 <!-- b\nc = 2", " <!-- b\nc = 2")?;
    same("x = a-->b", "x=a-->b")
}

#[test]
fn templates_hashbang_and_special_whitespace() -> Result<(), String> {
    same("x = `a${ `b${ c }d` }e`", "x=`a${`b${c}d`}e`")?;
    same("x = `a  ${ b }  c`", "x=`a  ${b}  c`")?;
    same(
        "#!/usr/bin/env node\nlet a = 1",
        "#!/usr/bin/env node\nlet a=1",
    )?;
    same("x = \"a\u{2028}b\" ;", "x=\"a\u{2028}b\";")?;
    same("a\u{2028}b = 1", "a\u{2028}b=1")?;
    same("a\u{a0}=\u{a0}b", "a\u{a0}=\u{a0}b")?;
    same("\u{feff}a = 1", "\u{feff}a=1")?;
    same("x = '\\\nb'", "x='\\\nb'")
}

#[test]
fn licence_and_conditional_comments_stay() -> Result<(), String> {
    same("/*! keep */\na = 1", "/*! keep */\na=1")?;
    same("a = 1 /* @license MIT */ + 2", "a=1 /* @license MIT */ +2")?;
    same("/*@cc_on @*/ a = 1", "/*@cc_on @*/ a=1")?;
    same("a()\n//# sourceURL=x.js", "a()\n//# sourceURL=x.js")
}

#[test]
fn numbers_names_and_escapes() -> Result<(), String> {
    same(
        "x = 1_000 + 0x1F + 1n + .5 + 1e-3",
        "x=1_000+0x1F+1n+.5+1e-3",
    )?;
    same("x = \\u0061 + \\u{62}", "x=\\u0061+\\u{62}")?;
    same("x = #y in z", "x=#y in z")?;
    same("x = a ?. b", "x=a?.b")?;
    same("x = a ?? b", "x=a??b")
}

#[test]
fn files_kept_unchanged_name_their_reason() {
    let limits = Limits::bounded();
    let reason = |input: &[u8]| unchanged(Language::Js, input, &limits);
    assert_eq!(
        reason(b"a()\n//# sourceMappingURL=a.js.map"),
        Some(Unchanged::SourceMap { offset: 4 })
    );
    assert_eq!(
        reason(b"x = 'a"),
        Some(Unchanged::Unterminated {
            offset: 4,
            construct: Construct::String
        })
    );
    assert_eq!(
        reason(b"x = `a"),
        Some(Unchanged::Unterminated {
            offset: 4,
            construct: Construct::Template
        })
    );
    assert_eq!(
        reason(b"x = 1 /* a"),
        Some(Unchanged::Unterminated {
            offset: 6,
            construct: Construct::Comment
        })
    );
    assert_eq!(
        reason(b"x = /a\n/"),
        Some(Unchanged::Unterminated {
            offset: 4,
            construct: Construct::RegularExpression
        })
    );
    assert_eq!(reason(b"x = 1)"), Some(Unchanged::Unbalanced { offset: 5 }));
    assert_eq!(
        reason(b"x = @a"),
        Some(Unchanged::Unrecognized { offset: 4 })
    );
    assert_eq!(
        reason(b"x = 1a"),
        Some(Unchanged::Unrecognized { offset: 4 })
    );
    assert_eq!(
        reason(b"x = 1 \xff"),
        Some(Unchanged::NotUtf8 { offset: 6 })
    );
    assert_eq!(reason(b"x=1"), Some(Unchanged::NothingToRemove));
    // A source map named inside a region kept to the end still keeps the file.
    assert_eq!(
        reason(b"x = {} / `/\n//# sourceMappingURL=a.map"),
        Some(Unchanged::SourceMap { offset: 16 })
    );
}

#[test]
fn check_rejects_every_forbidden_removal() {
    let cases = [
        // Line ends outside the classes.
        ("function f(){return\n(x)}", "function f(){return(x)}"),
        ("a\n++b", "a++b"),
        ("x\n(y)", "x(y)"),
        ("x\n[y]", "x[y]"),
        ("\"use strict\"\nf()", "\"use strict\"f()"),
        ("a\nb", "a b"),
        ("x\n=>1", "x=>1"),
        ("function* g(){yield\n*x}", "function* g(){yield*x}"),
        ("a++\nb", "a++ b"),
        // Tokens that would join.
        ("x=1\n.toString()", "x=1.toString()"),
        ("a - -b", "a--b"),
        ("a + ++b", "a+++b"),
        ("a in b", "ain b"),
        ("1 .toString()", "1.toString()"),
        // HTML-like comments.
        ("x < !--y", "x<!--y"),
        ("x < ! y", "x<! y"),
        ("a-- > b", "a-->b"),
        // Kept bytes.
        ("a /*! k */ b", "a b"),
        ("/*@cc_on @*/ a", " a"),
        ("x = \"a  b\"", "x=\"a b\""),
        ("a\u{a0}b", "a b"),
        ("x = {} / 2 /1\ny", "x={}/2/1\ny"),
        ("x = {} / `/ y\nz = ( 1 )", "x={}/ `/ y\nz=( 1 )"),
        ("a = 1\n--> note\nb = 2", "a=1\n--> note\nb=2"),
        ("#!/bin/node\na", "#!/bin/node a"),
        // A line terminator added where there was none.
        ("a = b", "a=\nb"),
    ];
    for (input, output) in cases {
        assert!(
            rejected(Language::Js, input, output),
            "{input:?} -> {output:?} was accepted"
        );
    }
}

const LABELLED: [&str; 4] = [
    "a:{break a\n/=x/}",
    "outer:{break outer\r\n/=a b/}",
    "loop:while(x){continue loop\n/=[a b]/g}",
    "again:for(;;){continue again/*\n*//=z/}",
];
const GAP_MOVES: [(&str, &str); 4] = [
    ("x=1 ;", "x =1;"),
    ("f(x) ;", "f( x);"),
    ("a+b ;", "a+ b;"),
    ("a\tb ;", "a b;"),
];
const DOTS: [&str; 4] = [". . .", ".\t. .", ". .\n.", "./**/. ."];
const OPEN_TEMPLATES: [&str; 5] = ["`a${1", "`${", "`t${({x: 1})", "`a${`b${2", "`a${1}tail"];
const AMBIGUOUS_LINES: [&str; 4] = ["x++ / 2,", "y-- / 3,", "let / 4,", "async / 5,"];

#[test]
fn slash_after_a_label_cannot_consume_the_line_terminator() {
    for input in LABELLED {
        let bad = input.replace("/*\n*/", "").replace(['\r', '\n'], "");
        assert!(rejected(Language::Js, input, &bad), "{input:?}");
        assert_eq!(
            unchanged(Language::Js, input.as_bytes(), &Limits::bounded()),
            Some(Unchanged::UncertainReading {
                offset: input.find("/=").unwrap_or_default()
            })
        );
    }
}

#[test]
fn each_changed_gap_shortens_and_separate_dots_do_not_join() {
    for (input, bad) in GAP_MOVES {
        assert!(rejected(Language::Js, input, bad), "{input:?}");
    }
    for input in DOTS {
        assert!(rejected(Language::Js, input, "..."));
        assert!(js(input).is_ok_and(|output| output != "..."));
    }
}

#[test]
fn eof_in_template_substitution_reports_its_opening() {
    for tail in OPEN_TEMPLATES {
        let input = format!("x = {tail}");
        assert!(rejected(Language::Js, &input, &format!("x={tail}")));
        assert_eq!(
            unchanged(Language::Js, input.as_bytes(), &Limits::bounded()),
            Some(Unchanged::Unterminated {
                offset: input.rfind('`').unwrap_or_default(),
                construct: Construct::Template,
            })
        );
    }
}

fn ambiguous(depth: usize, line: &str, count: usize) -> String {
    format!(
        "v = {}{}\n0{};",
        "(".repeat(depth),
        format!("{line}\n").repeat(count),
        ")".repeat(depth)
    )
}

#[test]
fn repeated_ambiguity_at_depth_uses_only_live_memory() -> Result<(), String> {
    let mut limits = Limits::bounded();
    limits.memory_bytes = 256 * 1024;
    for line in AMBIGUOUS_LINES {
        let input = ambiguous(256, line, 256);
        let regen_render::compact::Outcome::Compacted(candidate) =
            Language::Js.compact(input.as_bytes(), &limits)
        else {
            return Err(format!("expected a compacted prefix for {line}"));
        };
        Language::Js
            .check(input.as_bytes(), candidate.bytes(), &limits)
            .map_err(|error| error.to_string())?;
        assert!(rejected(
            Language::Js,
            &input,
            &input.replacen("/ ", "/", 1)
        ));
    }
    Ok(())
}

/// Tokens of one generated expression or statement list.
fn tokens(random: &mut Random, depth: usize, out: &mut Vec<String>) {
    const NAMES: [&str; 14] = [
        "a", "b", "return", "if", "typeof", "in", "x1", "$", "_y", "this", "of", "get", "yield",
        "\\u0061",
    ];
    const NUMBERS: [&str; 7] = ["1", "1.5", ".5", "0x1f", "1n", "1_000", "1e3"];
    const STRINGS: [&str; 4] = ["'s'", "\"t\"", "'a\\'b'", "\"\\\n\""];
    const PUNCTUATORS: [&str; 30] = [
        "+", "-", "*", "/", "%", "**", "<", ">", "<=", "===", "!==", "&&", "||", "??", "=", "+=",
        "?", ":", ".", "?.", ",", ";", "!", "~", "++", "--", "=>", "...", "&", "|",
    ];
    for _ in 0..=random.below(6) {
        let choice = random.below(12);
        match choice {
            0..=2 => out.push(random.pick(&NAMES).to_owned()),
            3 => out.push(random.pick(&NUMBERS).to_owned()),
            4 => out.push(random.pick(&STRINGS).to_owned()),
            5..=7 => out.push(random.pick(&PUNCTUATORS).to_owned()),
            8 if depth < 3 => {
                let (open, close) = match random.below(3) {
                    0 => ("(", ")"),
                    1 => ("[", "]"),
                    _ => ("{", "}"),
                };
                out.push(open.to_owned());
                tokens(random, depth + 1, out);
                out.push(close.to_owned());
            }
            9 if depth < 3 => {
                out.push("`a${".to_owned());
                tokens(random, depth + 1, out);
                out.push("}b`".to_owned());
            }
            10 if random.chance(50) => {
                out.push("(".to_owned());
                out.push("/r[/]e/g".to_owned());
                out.push(")".to_owned());
            }
            _ => out.push("`t`".to_owned()),
        }
    }
}

/// A generated script: tokens joined by random whitespace and comments, with
/// a space where two tokens would otherwise run together into one.
fn generated(random: &mut Random) -> String {
    let mut list = Vec::new();
    tokens(random, 0, &mut list);
    let word = |c: Option<char>| {
        c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '$' | '_' | '\\' | '.'))
    };
    let mut out = String::new();
    for (index, token) in list.iter().enumerate() {
        if index > 0 {
            let mut between = gap(random, true);
            let before = out.chars().last();
            if between.is_empty() && word(before) && word(token.chars().next()) {
                between.push(' ');
            }
            if before == Some('/') && between.starts_with('/') {
                between.insert(0, ' ');
            }
            out.push_str(&between);
        }
        out.push_str(token);
    }
    match random.below(32) {
        0 => out.push_str(random.pick(&LABELLED)),
        1 => out.push_str(random.pick(&OPEN_TEMPLATES)),
        2 => out.push_str(GAP_MOVES.get(random.below(4)).map_or("", |pair| pair.0)),
        3 => out.push_str(&ambiguous(
            random.below(16),
            random.pick(&AMBIGUOUS_LINES),
            3,
        )),
        4 => out.push_str(random.pick(&DOTS)),
        _ => {}
    }
    out
}

#[test]
fn generated_scripts_compact_check_and_stay_stable() -> Result<(), String> {
    let mut random = Random::new(0x005e_ed15);
    let (mut changed, mut kept) = (0, 0);
    for _ in 0..6000 {
        let input = generated(&mut random);
        match unchanged(Language::Js, input.as_bytes(), &Limits::bounded()) {
            Some(Unchanged::NothingToRemove) | None => {
                if js(&input)? != input {
                    changed += 1;
                }
            }
            Some(_) => kept += 1,
        }
    }
    assert!(
        changed > 4000,
        "only {changed} of 6000 generated scripts changed ({kept} kept)"
    );
    Ok(())
}
