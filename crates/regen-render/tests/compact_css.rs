// SPDX-License-Identifier: Apache-2.0
//! Stylesheet compaction: the fixtures of the rules, removals the check has to
//! reject, and a generated property test.
#![cfg(feature = "site")]
mod compact_support;
use compact_support::{Random, compacted, gap, rejected, unchanged};
use regen_core::contracts::Limits;
use regen_render::compact::{Construct, Language, Unchanged, css::stylesheet_guard};

fn css(input: &str) -> Result<String, String> {
    compacted(Language::Css, input)
}

fn same(input: &str, expected: &str) -> Result<(), String> {
    let output = css(input)?;
    if output == expected {
        Ok(())
    } else {
        Err(format!("{input:?} gave {output:?}, expected {expected:?}"))
    }
}

#[test]
fn the_whitespace_guard_only_ignores_proven_protected_selector_lists() {
    for selector in [
        "pre",
        "pre code",
        "pre.code > span#sample",
        "textarea, listing code, svg > text, math > mtext",
        "aside + pre > code",
        ":not(.other) pre > code",
        "pre:lang(en, de) > code:nth-child(2n+1)",
        "pre[lang|='en' i] > code[data-name='a, b > c']",
        "pre/**/.sample > /* x */ code",
        "*|pre > code, |svg text",
    ] {
        let sheet = format!("{selector} {{ white-space: pre-wrap }}");
        assert_eq!(stylesheet_guard(sheet.as_bytes()), None, "{sheet}");
    }

    for selector in [
        ".fig-code",
        "#pre",
        "[data-pre]",
        "[name='pre']",
        "*",
        "noscript",
        "pre + p",
        "pre ~ p",
        "pre || p",
        "pre + p code",
        "pre, .fig-code",
        "pre,",
        "pre/**/code",
        "pre[data-pre=]",
        "pre|p",
        "pre|*",
        "PRE",
        "pr\\65",
        ":not(pre)",
        ":is(pre, textarea)",
        ":has(pre)",
        "pre:where(.fig-code)",
        "pre code:is(.fig-code)",
        "pre:has(code) > code",
        "pre code:nth-child(2 of .fig-code)",
        "pre:nth-last-child(odd \\6f f code)",
        "pre code:unrecognized(.fig-code)",
    ] {
        let sheet = format!("{selector} {{ white-space: pre-wrap }}");
        assert_eq!(
            stylesheet_guard(sheet.as_bytes()).and_then(|range| sheet.get(range)),
            Some("white-space: pre-wrap"),
            "{sheet}"
        );
    }
}

#[test]
fn the_whitespace_guard_distinguishes_grouping_and_nesting_from_scope() {
    for sheet in [
        "@media screen { @supports (display: grid) { pre code { white-space: pre } } }",
        "@layer base { pre { white-space: pre-wrap } }",
        "pre { code { white-space: pre } }",
        "pre, textarea { & > code, > span { white-space: pre } }",
        ".fig-code { pre > code { white-space: pre } }",
        "pre { @media screen { white-space: pre } }",
    ] {
        assert_eq!(stylesheet_guard(sheet.as_bytes()), None, "{sheet}");
    }
    for sheet in [
        "@scope (pre) { p { white-space: pre-line } }",
        "@sco\\70 e (main) { pre { white-space: pre-line } }",
        "pre { @scope (&) { white-space: pre-line } }",
        "@unrecognized (pre) { pre { white-space: pre-line } }",
        ".fig-code { & > code { white-space: pre-line } }",
        "pre, p { code { white-space: pre-line } }",
        "pre { & + p { white-space: pre-line } }",
        "pre { ~ p > pre { white-space: pre-line } }",
        "p + pre { code { white-space: pre-line } }",
        "p + pre { @media screen { white-space: pre-line } }",
        "pre? { pre { white-space: pre-line } }",
        "pre { :is(&, p) { white-space: pre-line } }",
        "pre :is(p + div) { white-space: pre-line }",
        ":is(p + div) { pre & { white-space: pre-line } }",
    ] {
        assert_eq!(
            stylesheet_guard(sheet.as_bytes()).and_then(|range| sheet.get(range)),
            Some("white-space: pre-line"),
            "{sheet}"
        );
    }
}

#[test]
fn removes_comments_and_whitespace_where_the_rules_allow() -> Result<(), String> {
    same(
        "/* header */\n.a .b ,\n.c > .d ~ .e {\n  color : red ;\n  margin : 0 auto ;\n}\n",
        ".a .b,.c>.d~.e{color:red;margin:0 auto}",
    )?;
    same("a { }  b { c : d }", "a{}b{c:d}")?;
    same("a{b:c;}", "a{b:c}")?;
    same("a { b : c ; /* x */ }", "a{b:c}")
}

#[test]
fn descendant_combinator_keeps_its_space() -> Result<(), String> {
    same(".a  .b{}", ".a .b{}")?;
    same(".a\n\n.b {}", ".a .b{}")
}

#[test]
fn colon_outside_a_leaf_block_keeps_its_space() -> Result<(), String> {
    same("a :hover { color : red }", "a :hover{color:red}")?;
    same(
        "@media screen { a :hover { color : red } }",
        "@media screen{a :hover{color:red}}",
    )
}

#[test]
fn calc_keeps_spaces_around_plus_and_minus() -> Result<(), String> {
    same(
        ".a { width : calc( 1px  +  2px ) }",
        ".a{width:calc( 1px + 2px ) }",
    )?;
    same(
        ".a{width:calc(var(--a) + var(--b))}",
        ".a{width:calc(var(--a) + var(--b))}",
    )?;
    same(
        ".a { width : calc(var(--a) - var(--b)) }",
        ".a{width:calc(var(--a) - var(--b)) }",
    )
}

#[test]
fn and_before_a_parenthesis_stays_apart() -> Result<(), String> {
    same(
        "@media screen and (min-width: 10px) { .a { color: red } }",
        "@media screen and (min-width: 10px) {.a{color:red}}",
    )?;
    same(
        "@supports not (display:grid) {a{b:c}}",
        "@supports not (display:grid) {a{b:c}}",
    )
}

#[test]
fn nested_rules_keep_declaration_colons_apart() -> Result<(), String> {
    same(".a{ b:hover{} c: d; }", ".a{b:hover{}c: d}")?;
    same(
        ".a { color : red; &:hover { color : blue } }",
        ".a{color : red;&:hover{color:blue}}",
    )
}

#[test]
fn custom_property_values_are_untouched() -> Result<(), String> {
    same(
        ".a { --x:  a   b ; color : red }",
        ".a{--x:  a   b ;color:red}",
    )?;
    // A value holding a block: the enclosing block is no leaf block either.
    same(
        ".a { --x : { a  b } ; color : red ; }",
        ".a{--x : { a  b } ;color : red}",
    )?;
    same(
        ".a{--empty: ;--y:/* c */ 1 }",
        ".a{--empty: ;--y:/* c */ 1 }",
    )
}

const ESCAPED_NAMES: [&str; 5] = [r"\--x", r"-\-x", r"\2d -x", r"-\00002Dx", "\\2D\r\n\\-x"];

#[test]
fn escaped_custom_property_values_and_terminators_stay_exact() -> Result<(), String> {
    for name in ESCAPED_NAMES {
        let input = format!("a{{{name}:a  b;}}");
        for bad in [input.replace("  ", " "), input.replace(';', "")] {
            assert!(rejected(Language::Css, &input, &bad), "{input:?}");
        }
        same(&input, &input)?;
    }
    Ok(())
}

#[test]
fn urls_names_numbers_and_escapes_are_untouched() -> Result<(), String> {
    same(".a { background : url( x ) }", ".a{background:url( x )}")?;
    same(
        ".a{background:url( \"x y\" )}",
        ".a{background:url( \"x y\" )}",
    )?;
    same(".\\31 0 { color : red }", ".\\31 0{color:red}")?;
    same(".a { content : \"a  b\" }", ".a{content:\"a  b\"}")
}

#[test]
fn comments_that_join_neighbours_stay() -> Result<(), String> {
    same("a/**/b {}", "a/**/b{}")?;
    same(".a/**/.b {}", ".a.b{}")?;
    same("a{b:1/**/px}", "a{b:1/**/px}")
}

#[test]
fn licence_comments_stay() -> Result<(), String> {
    same("/*! keep */ a { }", "/*! keep */ a{}")?;
    same(
        "a{}\n/* @license MIT */\nb{}",
        "a{}\n/* @license MIT */\nb{}",
    )?;
    same("a{} /* @preserve */", "a{} /* @preserve */")
}

#[test]
fn cdo_and_cdc_stay_tokens() -> Result<(), String> {
    same("<!-- a { color : red } -->", "<!-- a{color:red}-->")?;
    // `--` and `>` would join into `-->`.
    same("a -- > b{}", "a -- >b{}")
}

#[test]
fn charset_and_byte_order_mark_keep_their_place() -> Result<(), String> {
    same("@charset \"utf-8\";  a { }", "@charset \"utf-8\";a{}")?;
    same("  @charset \"x\";a{ }", "  @charset \"x\";a{}")?;
    same("\u{feff} a { }", "\u{feff}a{}")
}

#[test]
fn semicolons_before_a_brace() -> Result<(), String> {
    same("a{b:c;;}", "a{b:c;;}")?;
    same("a{;}", "a{}")?;
    same("a{--x:1;}", "a{--x:1;}")
}

#[test]
fn relational_media_features_stay_apart() -> Result<(), String> {
    same(
        "@media (width >= 1px) {a{b:c}}",
        "@media (width>= 1px) {a{b:c}}",
    )?;
    same("@media (width > = 1px) {}", "@media (width> = 1px) {}")
}

#[test]
fn files_kept_unchanged_name_their_reason() {
    let limits = Limits::bounded();
    let reason = |input: &[u8]| unchanged(Language::Css, input, &limits);
    assert_eq!(
        reason(b"a{}/*# sourceMappingURL=a.css.map */"),
        Some(Unchanged::SourceMap { offset: 3 })
    );
    assert_eq!(
        reason(b"a{b:\"x\n\"}"),
        Some(Unchanged::BadString { offset: 4 })
    );
    assert_eq!(
        reason(b"a{b:url(x y)}"),
        Some(Unchanged::BadUrl { offset: 4 })
    );
    assert_eq!(
        reason(b"a{} /* open"),
        Some(Unchanged::Unterminated {
            offset: 4,
            construct: Construct::Comment
        })
    );
    assert_eq!(
        reason(b"a{b:\"open"),
        Some(Unchanged::Unterminated {
            offset: 4,
            construct: Construct::String
        })
    );
    assert_eq!(reason(b"a {}\xff"), Some(Unchanged::NotUtf8 { offset: 4 }));
    assert_eq!(reason(b"a{b:c}"), Some(Unchanged::NothingToRemove));
    let mut small = Limits::bounded();
    small.memory_bytes = 64;
    assert_eq!(
        unchanged(Language::Css, b"a { b : c }   ", &small),
        Some(Unchanged::TooLarge {
            observed: 14,
            allowed: 8
        })
    );
    small.memory_bytes = 128;
    assert_eq!(
        unchanged(Language::Css, b"a { b : c }   ", &small),
        Some(Unchanged::MemoryBound { allowed: 32 })
    );
}

#[test]
fn check_rejects_every_forbidden_removal() {
    let cases = [
        // A descendant combinator.
        (".a .b{}", ".a.b{}"),
        (".a\t.b {}", ".a .b{}"),
        // A colon outside a leaf block.
        ("a :hover{}", "a:hover{}"),
        (".a{b:hover{}c: d}", ".a{b:hover{}c:d}"),
        (
            "@media x{a{b : c}a :hover{}}",
            "@media x{a{b : c}a:hover{}}",
        ),
        // Next to `+`, `-` and `!`, and next to parentheses.
        ("a{b:calc(1px + 2px)}", "a{b:calc(1px +2px)}"),
        ("a{b:calc(1px + 2px)}", "a{b:calc(1px+ 2px)}"),
        ("a{b:calc(1px - 2px)}", "a{b:calc(1px -2px)}"),
        ("a{b:c !important}", "a{b:c!important}"),
        ("@media screen and (x){}", "@media screen and(x){}"),
        ("@media (x) {}", "@media (x){}"),
        ("a{b:f( 1 )}", "a{b:f(1 )}"),
        // Between `>` and `=`.
        ("@media (w > = 1px){}", "@media (w >= 1px){}"),
        // Inside a custom property.
        ("a{--x:  a   b}", "a{--x: a b}"),
        ("a{--x: a;}", "a{--x: a}"),
        // Comments that stay.
        ("/*! k */a{}", "a{}"),
        ("a{} /* @license */", "a{}"),
        ("a/**/b{}", "ab{}"),
        // A semicolon that is not the last one, and one inside a block.
        ("a{b:c;;}", "a{b:c;}"),
        ("a{b:c;d:e}", "a{b:cd:e}"),
        // Tokens joining.
        ("a -- > b{}", "a -->b{}"),
        ("a{b:1 px}", "a{b:1px}"),
        // The `@charset` rule, the byte order mark and strings.
        ("  @charset \"x\";", "@charset \"x\";"),
        ("\u{feff}a{}", "a{}"),
        ("a{content:\"a  b\"}", "a{content:\"a b\"}"),
        // Whitespace removed between two ordinary tokens.
        ("a{margin:0 auto}", "a{margin:0auto}"),
        ("a{b:c d}", "a{b:cd}"),
    ];
    for (input, output) in cases {
        assert!(
            rejected(Language::Css, input, output),
            "{input:?} -> {output:?} was accepted"
        );
    }
}

/// One generated stylesheet: rules with selectors, declarations, custom
/// properties, nested rules and at-rules, and random whitespace and comments
/// between all tokens.
fn generated(random: &mut Random, depth: usize) -> String {
    const SELECTOR: [&str; 16] = [
        ".a",
        "#b",
        "a",
        ":hover",
        "::before",
        ">",
        "~",
        "+",
        ",",
        "*",
        "[x=\"y\"]",
        "[x~=y]",
        ":is(",
        ")",
        "\\31 0",
        "-",
    ];
    const VALUE: [&str; 20] = [
        "red",
        "1px",
        "-1px",
        "+1",
        "1e3",
        "50%",
        "calc(",
        ")",
        "+",
        "-",
        "url(x.png)",
        "url( \"x\" )",
        "\"s\"",
        "'t'",
        "#fff",
        "!important",
        "rgb(",
        ",",
        "var(--a)",
        "a/b",
    ];
    let mut out = String::new();
    let piece = |out: &mut String, random: &mut Random, text: &str| {
        out.push_str(text);
        out.push_str(&gap(random, false));
    };
    for _ in 0..=random.below(4) {
        if random.chance(15) {
            piece(&mut out, random, "@media");
            piece(&mut out, random, "screen");
            piece(&mut out, random, "and");
            piece(&mut out, random, "(min-width:1px)");
        } else {
            for _ in 0..=random.below(4) {
                let text = random.pick(&SELECTOR);
                piece(&mut out, random, text);
            }
        }
        piece(&mut out, random, "{");
        for _ in 0..random.below(4) {
            if depth < 3 && random.chance(15) {
                out.push_str(&generated(random, depth + 1));
                continue;
            }
            let name = match random.below(5) {
                0 => random.pick(&ESCAPED_NAMES),
                1 => "--x",
                _ => "color",
            };
            piece(&mut out, random, name);
            piece(&mut out, random, ":");
            for _ in 0..=random.below(4) {
                let text = random.pick(&VALUE);
                piece(&mut out, random, text);
            }
            if random.chance(80) {
                piece(&mut out, random, ";");
            }
        }
        piece(&mut out, random, "}");
    }
    out
}

#[test]
fn generated_stylesheets_compact_check_and_stay_stable() -> Result<(), String> {
    let mut random = Random::new(0x05ee_dc55);
    let mut changed = 0;
    for _ in 0..4000 {
        let input = generated(&mut random, 0);
        let output = css(&input)?;
        if output != input {
            changed += 1;
        }
    }
    assert!(
        changed > 3000,
        "only {changed} of 4000 generated stylesheets changed"
    );
    Ok(())
}
