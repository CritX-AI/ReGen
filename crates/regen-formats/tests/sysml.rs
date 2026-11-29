// SPDX-License-Identifier: Apache-2.0
//! The SysML v2 profile (`sysml20-textual-requirements`): tokenizer, member skimmer, lexical name
//! resolution, the view, the canonical writer and the JSON pair, on fixtures written for ReGen under
//! `examples/transformations/inputs/requirements/sysml/`. Every expectation here was written before
//! the code ran: the JSON and the canonical notation of each fixture are authored files, and
//! `lock.sysml.json` is the design's own. Reader and writer share one understanding of the notation, so
//! nothing here shows that a file of another tool is read correctly: `tests/upstream_sysml.rs` and the
//! reference engine do.
#![cfg(feature = "sysml")]
use regen_core::{
    Cancellation, NeverCancel, Result,
    contracts::{Disposition, Limits, Universe},
};
use regen_formats::{
    Context, Profile,
    requirements::{
        self, kinds,
        tree::At,
        view::{Content, Format, Node, View},
    },
    rules::{Table, TableEffect},
    sysml::{self, Sysml, lex},
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/transformations/inputs/requirements")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn limits() -> Limits {
    Limits::bounded()
}
fn context() -> Context<'static> {
    Context::default()
}
fn view(text: &str) -> Result<View> {
    Sysml::to_view(text.as_bytes(), &context(), &limits(), &NeverCancel)
}
fn to_json(bytes: &[u8]) -> Result<Vec<u8>> {
    Sysml::to_json(bytes, &context(), &limits(), &NeverCancel)
}
fn from_json(bytes: &[u8]) -> Result<Vec<u8>> {
    Sysml::from_json(bytes, &context(), &limits(), &NeverCancel)
}
fn normal(bytes: &[u8]) -> Result<Vec<u8>> {
    Sysml::serialize(bytes, &context(), &limits(), &NeverCancel)
}
fn json(bytes: &[u8]) -> Vec<u8> {
    regen_formats::serialize(Profile::Json, bytes, &limits(), &NeverCancel, false).unwrap()
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
/// The JSON of a file, as text.
fn read(source: &str) -> String {
    text(
        to_json(source.as_bytes())
            .unwrap_or_else(|error| panic!("{}: {}\n{source}", error.code, error.message)),
    )
}
fn code<T>(result: Result<T>) -> (&'static str, Disposition, Option<u64>) {
    match result {
        Ok(_) => ("completed", Disposition::Completed, None),
        Err(error) => (error.code, error.disposition, error.offset),
    }
}
fn opaque(view: &View) -> Vec<String> {
    fn walk(nodes: &[Node], found: &mut Vec<String>) {
        for node in nodes {
            if let Content::Opaque(unit) = &node.content {
                found.push(unit.value.clone());
            }
            walk(&node.outline, found);
        }
    }
    let mut found = Vec::new();
    for document in &view.documents {
        walk(&document.outline, &mut found);
    }
    found
}
fn links(view: &View) -> Vec<(String, String, String)> {
    view.links
        .iter()
        .map(|link| {
            (
                link.kind.value.clone(),
                link.source.value.clone(),
                link.target.value.clone(),
            )
        })
        .collect()
}
const FIXTURES: [&str; 3] = ["sysml/lock", "sysml/trace", "sysml/carried"];
const REFUSED: [(&str, &str); 5] = [
    ("sysml/refused-shape.json", "json_sysml_shape"),
    ("sysml/refused-name.json", "json_sysml_name"),
    ("sysml/refused-opaque.json", "json_sysml_opaque"),
    ("sysml/refused-null.json", "json_sysml_null"),
    (
        "sysml/refused-comment-end.json",
        "req_sysml_text_comment_end",
    ),
];

fn tokens(source: &str) -> Vec<(lex::Kind, String)> {
    let lexed = lex::lex(source.as_bytes(), &limits(), &NeverCancel, |_, _| Ok(()))
        .unwrap_or_else(|error| panic!("{}: {source}", error.code));
    (0..lexed.tokens.len())
        .map(|index| (lexed.tokens[index].kind, lexed.text(index).to_owned()))
        .collect()
}
fn lexical(source: &[u8]) -> (&'static str, Option<u64>) {
    match lex::lex(source, &limits(), &NeverCancel, |_, _| Ok(())) {
        Ok(_) => ("completed", None),
        Err(error) => (error.code, error.offset),
    }
}

#[test]
fn the_tokenizer_reads_the_whole_lexical_grammar() {
    use lex::Kind::*;
    let kinds = |source: &str| {
        tokens(source)
            .into_iter()
            .map(|(kind, _)| kind)
            .collect::<Vec<_>>()
    };
    let texts = |source: &str| {
        tokens(source)
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
    };
    // KerML 8.2.2.7: the longest symbol wins; "a:::b" is a, ::, :, b.
    assert_eq!(texts("a:::b"), ["a", "::", ":", "b"]);
    assert_eq!(
        texts("x:>>y::>z:>w:=1==2===3!=4!==5<=6>=7=>8->9..10.?a??b**c"),
        [
            "x", ":>>", "y", "::>", "z", ":>", "w", ":=", "1", "==", "2", "===", "3", "!=", "4",
            "!==", "5", "<=", "6", ">=", "7", "=>", "8", "->", "9", "..", "10", ".?", "a", "??",
            "b", "**", "c"
        ]
    );
    assert_eq!(
        texts("( ) { } [ ] ; , ~ @ # % & ^ | * + - / $ . : < = > ?").len(),
        26
    );
    // 8.2.2.3: names; a reserved word of SysML 8.2.2.1.2 is no basic name, and an unrestricted name may spell one.
    assert_eq!(
        kinds("requirement Requirement _r1 'requirement' 'a b\\'c\\\\\\n'"),
        [Keyword, Name, Name, Quoted, Quoted]
    );
    assert_eq!(
        (
            lex::RESERVED.len(),
            lex::RESERVED.windows(2).all(|pair| pair[0] < pair[1])
        ),
        (128, true)
    );
    // 8.2.2.4: a decimal value, an exponential value; a real literal is three tokens of the expression syntax.
    assert_eq!(
        tokens("12 3e5 4E-6 7e 1.5 2.5e+3"),
        [
            (Decimal, "12".into()),
            (Exponential, "3e5".into()),
            (Exponential, "4E-6".into()),
            (Decimal, "7".into()),
            (Name, "e".into()),
            (Decimal, "1".into()),
            (Symbol, ".".into()),
            (Decimal, "5".into()),
            (Decimal, "2".into()),
            (Symbol, ".".into()),
            (Exponential, "5e+3".into())
        ]
    );
    // 8.2.2.5 and table 4: strings with the seven escape sequences.
    assert_eq!(
        kinds(r#""" "a\"b\'\b\f\t\n\\" 'x'"#),
        [String, String, Quoted]
    );
    // 8.2.2.2: notes are no tokens, a regular comment is one; "//*" opens a multiline note, "//" a line note.
    assert_eq!(
        texts("a // note */ b\nc //* note\n over lines */ d /* comment\n */ e"),
        ["a", "c", "d", "/* comment\n */", "e"]
    );
    assert_eq!(kinds("/**/ /* * / */"), [Comment, Comment]);
    // 8.2.2.1: space, tab, form feed and the line terminators LF, CR LF and CR separate tokens.
    assert_eq!(
        texts("a\tb\x0cc\r\nd\re\nf"),
        ["a", "b", "c", "d", "e", "f"]
    );
    // Tokens and trivia partition the input.
    let source = "package P { // n\n  part x; /* c */ //* m */ }\n";
    let mut covered = Vec::new();
    let lexed = lex::lex(source.as_bytes(), &limits(), &NeverCancel, |span, _| {
        covered.push(span);
        Ok(())
    })
    .unwrap();
    covered.extend(
        lexed
            .tokens
            .iter()
            .map(|token| token.start as usize..token.end as usize),
    );
    covered.sort_by_key(|span| span.start);
    assert!(
        covered.first().unwrap().start == 0
            && covered.last().unwrap().end == source.len()
            && covered.windows(2).all(|pair| pair[0].end == pair[1].start)
    );
}

#[test]
fn the_tokenizer_refuses_with_a_code_and_an_offset() {
    for (source, expected, offset) in [
        (&b"part x `"[..], "sysml_lexical", 7),
        (b"a ! b", "sysml_lexical", 2),
        (b"a \\ b", "sysml_lexical", 2),
        (b"/* open", "sysml_lexical", 0),
        (b"x //* open", "sysml_lexical", 2),
        (b"'open", "sysml_lexical", 0),
        (b"\"open", "sysml_lexical", 0),
        (b"'a\\qb'", "sysml_lexical", 2),
        (b"\"a\\u0041\"", "sysml_lexical", 2),
        (b"'two\nlines'", "sysml_lexical", 4),
        (b"\"tab\there\"", "sysml_lexical", 4),
        (b"\xef\xbb\xbfpackage P;", "sysml_lexical", 0),
        (b"part caf\xc3\xa9;", "sysml_lexical", 8),
        (b"a \x0b b", "sysml_lexical", 2),
        (b"a \x00 b", "sysml_lexical", 2),
        (b"part \xff;", "utf8", 5),
        (b"package P { ", "sysml_unbalanced", 10),
        (b"package P } ", "sysml_unbalanced", 10),
        (b"f(a]", "sysml_unbalanced", 3),
        (b"{ ( } )", "sysml_unbalanced", 4),
    ] {
        assert_eq!(
            lexical(source),
            (expected, Some(offset)),
            "{:?}",
            std::string::String::from_utf8_lossy(source)
        );
    }
    // Non-ASCII text stands inside names, strings, comments and notes.
    assert_eq!(
        lexical("part 'café' { doc /* Größe */ attribute a = \"µ\"; } // é".as_bytes()),
        ("completed", None)
    );
    // Bracket nesting is bounded by the depth limit.
    let deep = |levels: usize| format!("{}{}", "(".repeat(levels), ")".repeat(levels));
    assert_eq!(lexical(deep(64).as_bytes()).0, "completed");
    assert_eq!(lexical(deep(65).as_bytes()), ("limit_exceeded", Some(64)));
}

#[test]
fn the_tokenizer_is_total_on_generated_input() {
    // A fixed pseudo-random walk over an alphabet of every token start, delimiter and bracket: each input either
    // tokenizes with a partition of its bytes or is refused with one of three codes at an offset inside it.
    let alphabet: &[&[u8]] = &[
        b"a",
        b"Z",
        b"_",
        b"9",
        b"e",
        b"E",
        b"+",
        b"-",
        b"'",
        b"\"",
        b"\\",
        b"/",
        b"*",
        b"//",
        b"/*",
        b"*/",
        b"//*",
        b"\n",
        b"\r",
        b" ",
        b"\t",
        b"(",
        b")",
        b"{",
        b"}",
        b"[",
        b"]",
        b";",
        b":",
        b"::",
        b">",
        b"<",
        b"=",
        b"!",
        b".",
        b"?",
        b"#",
        b"@",
        b"$",
        b"`",
        b"\x00",
        b"\xc3\xa9",
        b"\xff",
        b"doc",
        b"requirement",
        b"n",
        b" verification ",
        b" part ",
        b" package ",
        b" def ",
        b" satisfy ",
        b" by ",
        b" attribute ",
        b" objective ",
        b" verify ",
        b" dependency ",
        b" to ",
        b" import ",
        b" private ",
        b" abstract ",
        b" end ",
        b"#derivation connection",
        b"#original",
        b"#derive",
        b"::>",
        b" n ",
        b" m ",
        b"{",
        b"}",
        b";",
        b";",
        b" = ",
    ];
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let (mut completed, mut refused) = (0, BTreeMap::new());
    for _ in 0..60_000 {
        let mut input = Vec::new();
        for _ in 0..next() % 24 {
            input.extend_from_slice(alphabet[(next() % alphabet.len() as u64) as usize]);
        }
        let mut covered = 0;
        match lex::lex(&input, &limits(), &NeverCancel, |span, _| {
            covered += span.len();
            Ok(())
        }) {
            Ok(lexed) => {
                covered += lexed
                    .tokens
                    .iter()
                    .map(|token| (token.end - token.start) as usize)
                    .sum::<usize>();
                assert_eq!(covered, input.len(), "{input:?}");
                completed += 1;
                // What tokenizes is read or refused by the member layer, never a panic.
                let outcome = code(Sysml::to_view(&input, &context(), &limits(), &NeverCancel)).0;
                assert!(
                    matches!(outcome, "completed" | "sysml_syntax" | "sysml_item_key"),
                    "{outcome}: {input:?}"
                );
                if outcome == "completed" {
                    assert_eq!(code(normal(&input)).0, "completed", "{input:?}");
                }
            }
            Err(error) => {
                assert!(
                    matches!(error.code, "utf8" | "sysml_lexical" | "sysml_unbalanced")
                        && error
                            .offset
                            .is_some_and(|offset| offset <= input.len() as u64),
                    "{}: {input:?}",
                    error.code
                );
                *refused.entry(error.code).or_insert(0) += 1;
            }
        }
    }
    assert!(
        completed > 1000 && refused.len() == 3,
        "{completed} {refused:?}"
    );
}

#[test]
fn the_lock_example_reads_as_the_view_the_design_wrote() {
    // `lock.sysml` and `lock.sysml.json` are the design's hand-made pair, written before any reader existed.
    assert_eq!(
        to_json(&fixture("lock.sysml")).unwrap(),
        json(&fixture("lock.sysml.json"))
    );
    // Its canonical spelling quotes every name and is the fixture `sysml/lock.sysml`.
    assert_eq!(
        text(normal(&fixture("lock.sysml")).unwrap()),
        text(fixture("sysml/lock.sysml"))
    );
}

#[test]
fn fixtures_convert_as_authored() {
    for name in FIXTURES {
        let (source, expected) = (
            fixture(&format!("{name}.sysml")),
            json(&fixture(&format!("{name}.json"))),
        );
        let canonical = if name == "sysml/lock" {
            source.clone()
        } else {
            fixture(&format!("{name}.canonical.sysml"))
        };
        assert_eq!(
            text(to_json(&source).unwrap()),
            text(expected.clone()),
            "{name}: sysml-to-json-checked"
        );
        assert_eq!(
            text(normal(&source).unwrap()),
            text(canonical.clone()),
            "{name}: same-profile"
        );
        assert_eq!(
            text(from_json(&expected).unwrap()),
            text(canonical),
            "{name}: json-to-sysml-checked"
        );
    }
}

#[test]
fn round_trip_laws_hold_on_the_fixtures() {
    let policy = regen_formats::measure::laws::value_relation(Profile::Sysml);
    assert_eq!(
        (policy, <Sysml as Format>::VALUE_RELATION),
        ("sysml-values", "sysml-values")
    );
    let equal = |left: &[u8], right: &[u8]| {
        regen_formats::measure::laws::values_equal(
            Profile::Sysml,
            left,
            right,
            &limits(),
            &NeverCancel,
        )
        .unwrap()
    };
    let mut outputs = BTreeSet::new();
    for name in FIXTURES {
        let source = fixture(&format!("{name}.sysml"));
        let (forward, normalized) = (to_json(&source).unwrap(), normal(&source).unwrap());
        // Repetition: two runs, equal bytes.
        assert_eq!(
            (to_json(&source).unwrap(), normal(&source).unwrap()),
            (forward.clone(), normalized.clone()),
            "{name}"
        );
        // N(N(a)) = N(a); a and N(a) hold equal values; the JSON of N(a) is the JSON of a.
        assert_eq!(
            normal(&normalized).unwrap(),
            normalized,
            "{name}: normalize.idempotent"
        );
        assert!(
            equal(&source, &normalized),
            "{name}: same-profile keeps sysml-values"
        );
        assert_eq!(to_json(&normalized).unwrap(), forward, "{name}");
        // The JSON written is the JSON profile's normal form: N(F(a)) = F(a).
        assert_eq!(
            json(&forward),
            forward,
            "{name}: normalize.canonical_output of sysml-to-json-checked"
        );
        // Declared round trip of sysml-to-json-checked: bytes for preformatted input, sysml-values otherwise.
        let back = from_json(&forward).unwrap();
        assert_eq!(
            back, normalized,
            "{name}: G(F(a)) is the canonical spelling of a"
        );
        assert!(
            equal(&source, &back),
            "{name}: roundtrip.source_restored under sysml-values"
        );
        assert_eq!(
            from_json(&to_json(&normalized).unwrap()).unwrap(),
            normalized,
            "{name}: bytes for preformatted input"
        );
        // The notation written is the SysML profile's normal form, and the lossy direction is a fixed point.
        assert_eq!(
            normal(&back).unwrap(),
            back,
            "{name}: normalize.canonical_output of json-to-sysml-checked"
        );
        assert_eq!(
            to_json(&back).unwrap(),
            forward,
            "{name}: F(G(F(a))) = F(a), and json-values of the inverse"
        );
        // Identifier law and link law: keys and (type, source, target) character for character.
        let (before, after) = (
            view(std::str::from_utf8(&source).unwrap()).unwrap(),
            view(std::str::from_utf8(&back).unwrap()).unwrap(),
        );
        assert_eq!(
            before
                .items
                .iter()
                .map(|item| &item.id.value)
                .collect::<Vec<_>>(),
            after
                .items
                .iter()
                .map(|item| &item.id.value)
                .collect::<Vec<_>>(),
            "{name}"
        );
        assert_eq!(links(&before), links(&after), "{name}");
        assert!(
            outputs.insert(forward),
            "{name}: two different sources, one output"
        );
    }
    // The declared exception of json-to-sysml-checked: fixed members return in the profile's order, every value the same.
    let reordered = br#"{"documents":[{"outline":[{"item":"R1"},{"item":"T1"}],"title":"P","id":"D"}],"links":{"verifies":{"T1":{"R1":{}}}},"items":{"R1":{"sysml":{"abstract":true,"visibility":"private"},"title":"r","type":"requirement def"},"T1":{"type":"verification"}}}"#;
    let returned = text(to_json(&from_json(reordered).unwrap()).unwrap());
    assert_eq!(
        returned,
        r#"{"items":{"R1":{"type":"requirement def","title":"r","sysml":{"visibility":"private","abstract":true}},"T1":{"type":"verification"}},"links":{"verifies":{"T1":{"R1":{}}}},"documents":[{"id":"D","title":"P","outline":[{"item":"R1"},{"item":"T1"}]}]}"#
    );
    assert_ne!(returned.as_bytes(), json(reordered));
}

/// The (source kind, target kind) of every typed value of `source` and the JSON value at its address.
fn kind_pairs(source: &[u8], output: &[u8]) -> BTreeSet<(String, String)> {
    let tree =
        requirements::tree(Profile::Sysml, source, &context(), &limits(), &NeverCancel).unwrap();
    let document: serde_json::Value = serde_json::from_slice(output).unwrap();
    let mut pairs = BTreeSet::from([("document".to_owned(), "document".to_owned())]);
    for (index, node) in tree.nodes.iter().enumerate() {
        let address = tree.address(index);
        let value = document
            .pointer(&address)
            .unwrap_or_else(|| panic!("no JSON value at {address}"));
        let target = match (&node.at, value) {
            (At::Name(_), _) => "json/string-key",
            (_, serde_json::Value::Object(_)) => "json/object",
            (_, serde_json::Value::Array(_)) => "json/array",
            (_, serde_json::Value::String(_)) => "json/string",
            (_, serde_json::Value::Number(_)) => "json/number",
            (_, serde_json::Value::Bool(_)) => "json/boolean",
            (_, serde_json::Value::Null) => "json/null",
        };
        // A leaf holds the same value on both sides; a name is its member's key.
        match value {
            _ if matches!(node.at, At::Name(_)) => assert_eq!(
                node.text.as_deref(),
                address
                    .rsplit('/')
                    .next()
                    .map(|key| key.replace("~1", "/").replace("~0", "~"))
                    .as_deref(),
                "{address}"
            ),
            serde_json::Value::String(text) => {
                assert_eq!(node.text.as_deref(), Some(text.as_str()), "{address}")
            }
            serde_json::Value::Number(number) => assert_eq!(
                node.text.as_deref(),
                Some(number.to_string().as_str()),
                "{address}"
            ),
            serde_json::Value::Bool(flag) => assert_eq!(node.boolean, Some(*flag), "{address}"),
            _ => {}
        }
        pairs.insert((node.kind.to_owned(), target.to_owned()));
    }
    pairs
}
fn kind(path: &[String]) -> String {
    if path.is_empty() {
        "document".to_owned()
    } else {
        path.join("/")
    }
}

#[test]
fn tables_agree_with_the_conversions() {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/requirements/rules");
    // The compiled tables are their JSON twins.
    for adapter in [&sysml::SYSML_TO_JSON, &sysml::JSON_TO_SYSML] {
        let (compiled, twin) = (
            Table::of(adapter),
            Table::parse(
                &std::fs::read(contracts.join(format!("{}.rules.json", adapter.id))).unwrap(),
            )
            .unwrap(),
        );
        assert_eq!(twin, compiled, "{}", adapter.id);
    }
    assert_eq!(
        <Sysml as Format>::tables()
            .iter()
            .map(|adapter| (adapter.id, adapter.rules.len()))
            .collect::<Vec<_>>(),
        [
            ("same-profile", 40),
            ("sysml-to-json-checked", 40),
            ("json-to-sysml-checked", 45)
        ]
    );
    for adapter in <Sysml as Format>::tables() {
        assert_eq!(Table::of(adapter).conflicts(), Vec::new(), "{}", adapter.id);
    }
    // Every kind pair the conversions produce on the fixtures is a rule, and every rule is produced.
    let (mut out, mut same) = (BTreeSet::new(), BTreeSet::new());
    for name in FIXTURES {
        let source = fixture(&format!("{name}.sysml"));
        out.extend(kind_pairs(&source, &to_json(&source).unwrap()));
        // Same-profile: the tree of the output has the kinds and addresses of the tree of the input.
        let (before, after) = (
            requirements::tree(Profile::Sysml, &source, &context(), &limits(), &NeverCancel)
                .unwrap(),
            requirements::tree(
                Profile::Sysml,
                &normal(&source).unwrap(),
                &context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap(),
        );
        assert_eq!(before.nodes.len(), after.nodes.len(), "{name}");
        for (index, (left, right)) in before.nodes.iter().zip(&after.nodes).enumerate() {
            assert_eq!(
                (before.address(index), &left.at, &left.text, left.boolean),
                (after.address(index), &right.at, &right.text, right.boolean),
                "{name}"
            );
            same.insert((left.kind.to_owned(), right.kind.to_owned()));
        }
    }
    same.insert(("document".to_owned(), "document".to_owned()));
    let declared = |adapter: &regen_formats::rules::Adapter, reverse: bool| {
        Table::of(adapter)
            .rules
            .iter()
            .filter_map(|rule| match (&rule.source, &rule.effect) {
                (Some(source), TableEffect::Mapped { target }) => Some(if reverse {
                    (kind(target), kind(source))
                } else {
                    (kind(source), kind(target))
                }),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        out,
        declared(&sysml::SYSML_TO_JSON, false),
        "sysml-to-json-checked: observed kind pairs are the mapped rules"
    );
    assert_eq!(
        same,
        declared(&sysml::SYSML_FORMAT, false),
        "same-profile: observed kind pairs are the mapped rules"
    );
    // json-to-sysml-checked writes the notation whose tree has those kinds at the same addresses: the mapped rules reversed.
    assert_eq!(out, declared(&sysml::JSON_TO_SYSML, true));
    for name in FIXTURES {
        let document = json(&fixture(&format!("{name}.json")));
        assert!(
            kind_pairs(&from_json(&document).unwrap(), &document).is_subset(&out),
            "{name}"
        );
    }
    // Every refusal of json-to-sysml-checked has its witness: the declared code, no output, an offset in the input.
    let mut refusals = BTreeSet::new();
    for (name, expected) in REFUSED {
        let input = fixture(name);
        let (found, disposition, offset) = code(from_json(&input));
        assert_eq!(
            (found, disposition),
            (expected, Disposition::Unsupported),
            "{name}"
        );
        assert!(
            offset.is_some_and(|offset| offset < input.len() as u64)
                && Table::of(&sysml::JSON_TO_SYSML).refusal(found).is_some(),
            "{name}"
        );
        refusals.insert(found);
    }
    let table = Table::of(&sysml::JSON_TO_SYSML);
    assert_eq!(
        refusals.len(),
        table
            .rules
            .iter()
            .filter(|rule| matches!(rule.effect, TableEffect::Refused { .. }))
            .count()
    );
    // sysml-to-json-checked and same-profile declare no refusal: a file the profile reads converts.
    assert!(
        [&sysml::SYSML_TO_JSON, &sysml::SYSML_FORMAT]
            .iter()
            .all(|adapter| adapter
                .rules
                .iter()
                .all(|rule| !matches!(rule.effect, regen_formats::rules::Effect::Refused { .. })))
    );
}

#[test]
fn the_model_is_what_the_view_holds() {
    // Every kind of the frozen model has a witness on the fixtures and no other kind occurs.
    let mut seen = BTreeSet::from(["document"]);
    let mut opaque_members = 0;
    for name in FIXTURES {
        let source = fixture(&format!("{name}.sysml"));
        seen.extend(
            requirements::tree(Profile::Sysml, &source, &context(), &limits(), &NeverCancel)
                .unwrap()
                .nodes
                .iter()
                .map(|node| node.kind),
        );
        // The units of the artifact: lexical leaves that partition the bytes, syntax units, and the tree as typed values.
        // The shared inventory groups the leaves of a run and the syntax units of a type path, each with its count.
        let (mut leaves, mut typed, mut syntax) = (Vec::new(), 0, BTreeSet::new());
        regen_formats::source_units(
            Profile::Sysml,
            &source,
            "fixture",
            &limits(),
            &NeverCancel,
            |unit| {
                let path: Vec<&str> = unit.path.iter().map(|part| part.0).collect();
                match unit.universe {
                    Universe::LexicalTrivia => {
                        leaves.push(unit.span.map(|span| (span.start, span.end)).unwrap())
                    }
                    Universe::TypedValues if !path.is_empty() => typed += 1,
                    Universe::Syntax if path.first() == Some(&"sysml") => {
                        let (role, count) = match path.iter().position(|part| *part == "units") {
                            Some(at) => {
                                (path[..at].join("/"), path[at + 1].parse::<usize>().unwrap())
                            }
                            None => (path.join("/"), 1),
                        };
                        if role == "sysml/member/opaque" {
                            opaque_members += count;
                        }
                        syntax.insert(role);
                    }
                    _ => {}
                }
                Ok(())
            },
        )
        .unwrap();
        leaves.sort_unstable();
        assert!(
            leaves.first().unwrap().0 == 0
                && leaves.last().unwrap().1 == source.len() as u64
                && leaves.windows(2).all(|pair| pair[0].1 == pair[1].0),
            "{name}: lexical leaves partition the bytes"
        );
        assert_eq!(
            typed,
            requirements::tree(Profile::Sysml, &source, &context(), &limits(), &NeverCancel)
                .unwrap()
                .nodes
                .len(),
            "{name}"
        );
        assert!(
            [
                "sysml/keyword",
                "sysml/name",
                "sysml/symbol",
                "sysml/member/package",
                "sysml/member/item"
            ]
            .iter()
            .all(|role| syntax.contains(*role)),
            "{name}: {syntax:?}"
        );
    }
    assert_eq!(
        seen,
        kinds::SYSML
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<BTreeSet<_>>()
    );
    // The delimited opaque regions of `carried.sysml` are syntax units of their own: fifteen members.
    assert_eq!(opaque_members, 15);
    assert!(
        sysml::VALIDITY
            .contains("an opaque member is delimited and not checked against the SysML grammar")
    );
}

#[test]
fn what_the_example_projects_need() {
    // Identifiers verbatim, also where they are no basic name; nothing invented; absent stays absent.
    let document = r#"{"items":{"REQ-R01":{"type":"requirement","text":[{"e":"p","c":["The payload shall survive 14 g."]}]},"AUTO-SW-001":{"type":"requirement"},"RT-OS-004":{"type":"requirement","attributes":{"class":"B"}},"AMR-R09":{"type":"requirement"},"it's \"9\"\\ a\tb":{"type":"requirement"},"test_sat_shock":{"type":"verification"},"test_sat_vibration":{"type":"verification"},"test_med_boot":{"type":"verification"},"test_amr_stop":{"type":"verification"},"test_amr_all":{"type":"verification"}},"links":{"verifies":{"test_sat_shock":{"REQ-R01":{}},"test_sat_vibration":{"REQ-R01":{}},"test_med_boot":{"REQ-R01":{},"RT-OS-004":{}},"test_amr_stop":{"REQ-R01":{}},"test_amr_all":{"AMR-R09":{},"AUTO-SW-001":{}}}},"documents":[{"id":"SPEC","outline":[{"item":"REQ-R01"},{"item":"AUTO-SW-001"},{"item":"RT-OS-004"},{"item":"AMR-R09"},{"item":"it's \"9\"\\ a\tb"}]},{"id":"TESTS","outline":[{"item":"test_sat_shock"},{"item":"test_sat_vibration"},{"item":"test_med_boot"},{"item":"test_amr_stop"},{"item":"test_amr_all"}]}]}"#;
    let written = text(from_json(document.as_bytes()).unwrap());
    assert_eq!(
        text(to_json(written.as_bytes()).unwrap()),
        text(json(document.as_bytes()))
    );
    // No title, no text and no attribute where the source has none: the requirement is its declaration alone.
    assert!(
        written.contains("    requirement <'AUTO-SW-001'>;\n")
            && written.contains("    requirement <'it\\'s \"9\"\\\\ a\\tb'>;\n"),
        "{written}"
    );
    assert!(
        written.contains(
            "    requirement <'RT-OS-004'> {\n        attribute 'class' = \"B\";\n    }\n"
        )
    );
    // Requirements, cases and relations are elements of their own with their multiplicity: one requirement
    // verified by four cases, one case verifying two requirements, one address a requirement.
    let read = view(&written).unwrap();
    assert_eq!(
        links(&read)
            .iter()
            .filter(|link| link.2 == "REQ-R01")
            .count(),
        4
    );
    assert_eq!(
        links(&read)
            .iter()
            .filter(|link| link.1 == "test_amr_all")
            .map(|link| link.2.as_str())
            .collect::<Vec<_>>(),
        ["AMR-R09", "AUTO-SW-001"]
    );
    let tree = requirements::tree(
        Profile::Sysml,
        written.as_bytes(),
        &context(),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let addresses: Vec<String> = (0..tree.nodes.len())
        .filter(|index| !matches!(tree.nodes[*index].at, At::Name(_)))
        .map(|index| tree.address(index))
        .collect();
    assert_eq!(
        addresses
            .iter()
            .filter(|address| *address == "/items/REQ-R01/text")
            .count(),
        1
    );
    assert!(addresses.contains(&"/links/verifies/test_med_boot/RT-OS-004".to_owned()));
    // The writer has no verdict, result or method construct: recorded evidence becomes a case and a relation, no outcome.
    for word in ["VerdictKind", "return", "verdict", "PassIf", "result"] {
        assert!(!written.contains(word), "{word}");
    }
    // A text the notation cannot carry is refused with its code, on both routes, and nothing is written.
    let holds = r#"{"items":{"R1":{"type":"requirement","text":[{"e":"p","c":["a */ b"]}]}},"documents":[{"outline":[{"item":"R1"}],"id":"D"}]}"#;
    assert_eq!(
        code(from_json(holds.as_bytes())).0,
        "req_sysml_text_comment_end"
    );
    let as_view = requirements::json::read(
        holds.as_bytes(),
        "sysml",
        "json_sysml_shape",
        false,
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        code(Sysml::from_view(
            &as_view,
            &context(),
            &limits(),
            &NeverCancel
        )),
        (
            "req_sysml_text_comment_end",
            Disposition::Unsupported,
            holds.find("\"a */ b\"").map(|offset| offset as u64)
        )
    );
    // A star or a slash alone is carried; so is a paragraph that begins with a star.
    let stars = r#"{"items":{"R1":{"type":"requirement","text":[{"e":"p","c":["* a / b * c /* d"]},{"e":"p","c":["* second"]}]}},"documents":[{"id":"D","outline":[{"item":"R1"}]}]}"#;
    assert_eq!(
        text(to_json(&from_json(stars.as_bytes()).unwrap()).unwrap()),
        stars
    );
    // What the other routes refuse by name.
    let with = |items: &str, links: &str, outline: &str| {
        format!(
            r#"{{"items":{{{items}}}{links},"documents":[{{"id":"D","outline":[{outline}]}}]}}"#
        )
    };
    let route = |document: &str| {
        let view = requirements::json::read(
            document.as_bytes(),
            "sysml",
            "json_sysml_shape",
            false,
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        code(Sysml::from_view(&view, &context(), &limits(), &NeverCancel)).0
    };
    for (document, expected, by_json) in [
        (
            with(
                r#""R1":{"type":"requirement","attributes":{"tags":["a","b"]}}"#,
                "",
                r#"{"item":"R1"}"#,
            ),
            "req_sysml_list",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement"},"P1":{"type":"part"}"#,
                r#","links":{"verifies":{"P1":{"R1":{}}}}"#,
                r#"{"item":"R1"},{"item":"P1"}"#,
            ),
            "req_sysml_verify_source",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement"},"T1":{"type":"verification"}"#,
                r#","links":{"verifies":{"T1":{"R9":{}}}}"#,
                r#"{"item":"R1"},{"item":"T1"}"#,
            ),
            "req_sysml_reference_undeclared",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement"}"#,
                "",
                r#"{"item":"R1"},{"item":"R1"}"#,
            ),
            "req_sysml_item_placement",
            "json_sysml_shape",
        ),
        (
            with(r#""R1":{"type":"req"}"#, "", r#"{"item":"R1"}"#),
            "req_sysml_type",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement"},"R2":{"type":"requirement"}"#,
                r#","links":{"blocks":{"R1":{"R2":{}}}}"#,
                r#"{"item":"R1"},{"item":"R2"}"#,
            ),
            "req_sysml_link_type",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement","title":"same"},"R2":{"type":"requirement","title":"same"}"#,
                "",
                r#"{"item":"R1"},{"item":"R2"}"#,
            ),
            "req_sysml_name",
            "json_sysml_name",
        ),
        (
            with(
                r#""R1":{"type":"requirement","text":[{"e":"p","c":["a ",{"e":"strong","c":["b"]}]}]}"#,
                "",
                r#"{"item":"R1"}"#,
            ),
            "req_sysml_view",
            "json_sysml_shape",
        ),
        (
            with(
                r#""R1":{"type":"requirement","text":[{"e":"p","c":["two\nlines"]}]}"#,
                "",
                r#"{"item":"R1"}"#,
            ),
            "req_sysml_view",
            "json_sysml_shape",
        ),
    ] {
        assert_eq!(
            (route(&document), code(from_json(document.as_bytes())).0),
            (expected, by_json),
            "{document}"
        );
    }
    // An order the notation cannot keep, an empty member and a member of another format are not the document shape.
    for document in [
        with(
            r#""R2":{"type":"requirement"},"R1":{"type":"requirement"}"#,
            "",
            r#"{"item":"R1"},{"item":"R2"}"#,
        ),
        with(
            r#""R1":{"type":"requirement","attributes":{}}"#,
            "",
            r#"{"item":"R1"}"#,
        ),
        with(
            r#""R1":{"type":"requirement","rst":{"x":"y"}}"#,
            "",
            r#"{"item":"R1"}"#,
        ),
    ] {
        assert_eq!(
            code(from_json(document.as_bytes())).0,
            "json_sysml_shape",
            "{document}"
        );
    }
    // The loss selection excludes what only another format has; the rest converts.
    let foreign = with(
        r#""R1":{"type":"requirement","rst":{"x":"y"}}"#,
        "",
        r#"{"item":"R1"}"#,
    );
    let loss = br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse"}"#;
    let excluded = Sysml::from_json(
        foreign.as_bytes(),
        &Context {
            loss: Some(loss),
            ..Context::default()
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        text(excluded),
        "package <'D'> {\n    requirement <'R1'>;\n}\n"
    );
}

#[test]
fn references_resolve_only_where_lookup_is_certain() {
    let pairs = |source: &str| {
        links(&view(source).unwrap())
            .into_iter()
            .map(|(kind, from, to)| format!("{from} {kind} {to}"))
            .collect::<Vec<_>>()
    };
    let carried = |source: &str| opaque(&view(source).unwrap());
    // An owned member of an enclosing namespace, and a qualified name from a top-level package.
    assert_eq!(
        pairs(
            "package P { requirement <'R1'>; verification T1 { objective { verify R1; } } part S { satisfy P::'R1'; } }"
        ),
        ["P::S satisfies R1", "P::T1 verifies R1"]
    );
    // The nearest owner wins: the inner R, not the outer one.
    assert_eq!(
        pairs(
            "package P { requirement <'A'> R; package Q { requirement <'B'> R; verification <'T'> { objective { verify R; } } } }"
        ),
        ["T verifies B"]
    );
    // A namespace on the way that imports, specializes or holds an unread member may supply the name: the statement stays.
    for blocked in [
        "package P { requirement <'R1'>; } package Q { private import X::*; verification <'T'> { objective { verify P::'R1'; } } }",
        "package P { requirement <'R1'>; verification <'T'> : Base { objective { verify R1; } } }",
        "package P { requirement <'R1'>; verification <'T'> { subject s; objective { verify R1; } } }",
        "package P { requirement <'R1'>; } package Q { alias R1 for P::R1; verification <'T'> { objective { verify R1; } } }",
    ] {
        let read = view(blocked).unwrap();
        assert!(
            read.links.is_empty()
                && opaque(&read)
                    .iter()
                    .any(|unit| unit.starts_with("objective")),
            "{blocked}"
        );
        assert_eq!(sysml::opaque_requirements(&read).len(), 1, "{blocked}");
        assert_eq!(
            text(normal(blocked.as_bytes()).unwrap()),
            text(normal(&normal(blocked.as_bytes()).unwrap()).unwrap()),
            "{blocked}"
        );
    }
    // An owned member is found even there: an imported membership of that name is hidden (KerML 7.2.5.4).
    assert_eq!(
        pairs(
            "package P { private import X::*; requirement <'R1'>; verification <'T'> { objective { verify R1; } } }"
        ),
        ["T verifies R1"]
    );
    // A private member is not visible through a qualified name; a missing one, a package and a global-scope name are no item.
    for unresolved in [
        "package P { private requirement <'R1'>; } package Q { part S { satisfy P::'R1'; } }",
        "package P { part S { satisfy Missing; } }",
        "package P { package R { } part S { satisfy R; } }",
        "package P { requirement <'R1'>; part S { satisfy $::P::'R1'; } }",
        "package P { requirement <'R1'>; requirement <'R2'> R1; part S { satisfy R1; } }",
    ] {
        assert!(
            view(unresolved).unwrap().links.is_empty()
                && carried(unresolved)
                    .iter()
                    .any(|unit| unit.starts_with("satisfy")),
            "{unresolved}"
        );
    }
    // A feature nested in another definition or usage is not accessible from outside it (KerML 8.3.3.3.10): satisfy,
    // verify and a derivation end do not reach it through `::`; a dependency, whose ends are elements, does; inside its
    // owner the simple name is the reference. Found by the Pilot Implementation rejecting an earlier canonical file.
    let nested = "package P { requirement def G { requirement <'N'>; } part <'S'> { requirement <'M'>; satisfy M; satisfy G::'N'; } dependency S to G::'N'; verification <'T'> { objective { verify G::'N'; } } }";
    assert_eq!(
        (pairs(nested), carried(nested)),
        (
            vec!["S satisfies M".to_owned(), "S dependency N".to_owned()],
            vec![
                "satisfy G::'N';".to_owned(),
                "objective { verify G::'N'; }".to_owned()
            ]
        )
    );
    let outside = r#"{"items":{"G":{"type":"requirement def"},"N":{"type":"requirement"},"T":{"type":"verification"}},"links":{"verifies":{"T":{"N":{}}}},"documents":[{"id":"D","outline":[{"item":"G","outline":[{"item":"N"}]},{"item":"T"}]}]}"#;
    assert_eq!(code(from_json(outside.as_bytes())).0, "json_sysml_shape");
    assert_eq!(
        code(Sysml::from_view(
            &requirements::json::read(
                outside.as_bytes(),
                "sysml",
                "json_sysml_shape",
                false,
                &limits(),
                &NeverCancel
            )
            .unwrap(),
            &context(),
            &limits(),
            &NeverCancel
        ))
        .0,
        "req_sysml_reference_undeclared"
    );
    // `by` is written inside the satisfy usage, which inherits the requirement's members: a member of that name, or a
    // requirement whose body was not read whole, leaves it open.
    assert_eq!(
        pairs("package P { requirement <'R1'> { attribute x = 1; } part S; satisfy R1 by S; }"),
        ["P::S satisfies R1"]
    );
    assert!(
        pairs("package P { requirement <'R1'> { attribute S = 1; } part S; satisfy R1 by S; }")
            .is_empty()
    );
    assert!(pairs("package P { requirement <'R1'> : Base; part S; satisfy R1 by S; }").is_empty());
    // A satisfy without its feature outside a part, a negated one and a verify outside an objective are no link.
    assert_eq!(
        carried(
            "package P { requirement <'R1'> { verify R1; } satisfy R1; not satisfy R1 by P; assert satisfy R1 by Q; }"
        ),
        [
            "verify R1;",
            "satisfy R1;",
            "not satisfy R1 by P;",
            "assert satisfy R1 by Q;"
        ]
    );
    // Derivation, refinement and dependency; two statements with one triple both stay, since the view names a link once.
    let relations = "package P { requirement <'A'>; requirement <'B'>; requirement <'C'>; #derivation connection { end #derive ::> B; end #original ::> A; end #derive references C; }\n #refinement dependency B to A; dependency C to A; }";
    assert_eq!(
        pairs(relations),
        [
            "B derives A",
            "C derives A",
            "B refines A",
            "C dependency A"
        ]
    );
    assert_eq!(
        view(relations)
            .unwrap()
            .links
            .iter()
            .map(|link| link.residue.len())
            .collect::<Vec<_>>(),
        [0, 1, 0, 0]
    );
    let twice = "package P { requirement <'A'>; part <'S'> { satisfy A; } satisfy A by S; dependency S to A; dependency S, S to A; #derivation connection d { end #original ::> A; end #derive ::> A; } }";
    assert_eq!(
        (pairs(twice), carried(twice)),
        (
            vec!["S dependency A".to_owned()],
            vec![
                "satisfy A;".to_owned(),
                "satisfy A by S;".to_owned(),
                "dependency S, S to A;".to_owned(),
                "#derivation connection d { end #original ::> A; end #derive ::> A; }".to_owned()
            ]
        )
    );
    assert_eq!(
        text(normal(twice.as_bytes()).unwrap()),
        text(normal(&normal(twice.as_bytes()).unwrap()).unwrap())
    );
    // Where a statement stands is spelling: both files are one view and one canonical file.
    let (inside, outside) = (
        "package P { requirement <'A'>; part <'S'> { satisfy A; } }",
        "package P { satisfy A by S; part <'S'>; requirement <'A'>; }",
    );
    assert_eq!(pairs(inside), pairs(outside));
    assert_eq!(
        text(normal(outside.as_bytes()).unwrap()),
        "package 'P' {\n    part <'S'> {\n        satisfy 'A';\n    }\n    requirement <'A'>;\n}\n"
    );
}

#[test]
fn members_outside_the_subset_are_carried_and_delimited() {
    // The key: a short name, else the qualified name; without either the member is carried, never an item.
    let keyed = view("package 'my pkg' { part def Wheel; requirement <'1.1'> 'Max mass'; requirement { doc /* anonymous */ } package { part hidden; } }").unwrap();
    assert_eq!(
        keyed
            .items
            .iter()
            .map(|item| item.id.value.as_str())
            .collect::<Vec<_>>(),
        ["'my pkg'::Wheel", "1.1"]
    );
    assert_eq!(
        opaque(&keyed),
        [
            "requirement { doc /* anonymous */ }",
            "package { part hidden; }"
        ]
    );
    assert_eq!(
        sysml::opaque_requirements(&keyed)
            .iter()
            .map(|unit| unit.value.as_str())
            .collect::<Vec<_>>(),
        ["requirement { doc /* anonymous */ }"]
    );
    // Members at the root form a document of their own; packages keep their place between them.
    assert_eq!(
        read_documents("part a; package P; part b; requirement <'r'>;"),
        r#"[{"outline":[{"item":"a"}],"sysml":{"root":true}},{"title":"P","outline":[]},{"outline":[{"item":"b"},{"item":"r"}],"sysml":{"root":true}}]"#
    );
    // A member that goes on after a body is carried in pieces that stay adjacent and in order; a case body may end in a result expression.
    let case = "verification <'T'> { attribute n = 1; if n > 0 { } else { } attribute total = items->collect { in i; i.mass }->sum(); doc /* first */ doc /* second */ VerdictKind::pass }";
    assert_eq!(
        opaque(&view(case).unwrap()),
        [
            "if n > 0 { }",
            "else { }",
            "attribute total = items->collect { in i; i.mass }",
            "->sum();",
            "doc /* second */",
            "VerdictKind::pass"
        ]
    );
    assert_eq!(
        text(normal(case.as_bytes()).unwrap()),
        "verification <'T'> {\n    doc /* first */\n    attribute 'n' = 1;\n    if n > 0 { }\n    else { }\n    attribute total = items->collect { in i; i.mass }\n    ->sum();\n    doc /* second */\n    VerdictKind::pass\n}\n"
    );
    // A value this profile does not read as a literal keeps the attribute opaque: no number is respelled.
    let values = "part <'p'> { attribute a = .5; attribute b = 007; attribute c = 1 + 1; attribute d = +1; attribute e = \"s\"; attribute f = 1.0e-3; attribute g = - 2; attribute h : T; attribute <i> j = 1; private attribute k = 1; attribute e = 2; }";
    assert_eq!(
        read_documents(values),
        r#"[{"outline":[{"item":"p","outline":[{"opaque":"attribute a = .5;"},{"opaque":"attribute b = 007;"},{"opaque":"attribute c = 1 + 1;"},{"opaque":"attribute d = +1;"},{"opaque":"attribute h : T;"},{"opaque":"attribute <i> j = 1;"},{"opaque":"private attribute k = 1;"},{"opaque":"attribute e = 2;"}]}],"sysml":{"root":true}}]"#
    );
    assert!(read(values).contains(r#""attributes":{"e":"s","f":1.0e-3,"g":-2}"#));
    // Notes between members vanish; documentation is processed as KerML 8.2.3.3.2 says.
    let noted = "package P { // gone\n part x { port p; // stays\n port q; } //* gone */ requirement <'R'> { doc /*\n   * One\n   *   wrapped.\n   *\n   * Two.\n   */ } }";
    assert_eq!(opaque(&view(noted).unwrap()), ["port p;", "port q;"]);
    assert!(
        read(noted).contains(r#""text":[{"e":"p","c":["One wrapped."]},{"e":"p","c":["Two."]}]"#)
    );
    assert_eq!(
        read(r#"requirement <'R'> { doc /* */ }"#),
        r#"{"items":{"R":{"type":"requirement","text":[]}},"documents":[{"outline":[{"item":"R"}],"sysml":{"root":true}}]}"#
    );
    // A short name is unique in its namespace, not in a file: where it repeats, each of its items is keyed by its
    // qualified name and keeps the short name (the specification's Annex A model numbers requirements per specification).
    let numbered = "package S { requirement a { requirement <'1'> m; } requirement b { requirement <'1'> n; requirement <'2'> o; } part <'1'>; }";
    assert_eq!(
        view(numbered)
            .unwrap()
            .items
            .iter()
            .map(|item| item.id.value.as_str())
            .collect::<Vec<_>>(),
        ["S::a", "S::a::m", "S::b", "S::b::n", "2", "S::'1'"]
    );
    assert!(read(numbered).contains(r#""S::a::m":{"type":"requirement","title":"m","sysml":{"key":"qualified-name","short_name":"1"}}"#) && read(numbered).contains(r#""S::'1'":{"type":"part","sysml":{"key":"qualified-name","short_name":"1"}}"#));
    assert_eq!(
        text(normal(numbered.as_bytes()).unwrap()),
        "package 'S' {\n    requirement 'a' {\n        requirement <'1'> 'm';\n    }\n    requirement 'b' {\n        requirement <'1'> 'n';\n        requirement <'2'> 'o';\n    }\n    part <'1'>;\n}\n"
    );
    assert_eq!(
        text(from_json(read(numbered).as_bytes()).unwrap()),
        text(normal(numbered.as_bytes()).unwrap())
    );
    // One key for two items remains a refusal, and only then: one name twice in a namespace, a short name that is another
    // item's qualified name, or a repeated short name under an owner without a name.
    for (source, offset) in [
        ("package P { requirement <'R'>; part <'R'>; }", 31),
        ("package P { part x; } package P { part x; }", 34),
        ("package P { part x; } part <'P::x'>;", 22),
        ("package { part <'A'>; } package Q { part <'A'>; }", 10),
    ] {
        assert_eq!(
            code(view(source)),
            ("sysml_item_key", Disposition::InvalidInput, Some(offset)),
            "{source}"
        );
    }
    // What the member layer refuses, each at its offset.
    for (source, expected, offset) in [
        ("package P { requirement <'R1' { } }", "sysml_syntax", 24),
        ("package P { part x }", "sysml_syntax", 12),
        ("part x", "sysml_syntax", 0),
        ("x + 1", "sysml_syntax", 0),
        ("package P Q R;", "sysml_syntax", 10),
        ("part p { doc; }", "sysml_syntax", 9),
        ("part p /* c */ ;", "sysml_syntax", 7),
        ("requirement r { attribute a }", "sysml_syntax", 16),
        ("part x; y", "sysml_syntax", 8),
    ] {
        assert_eq!(
            code(view(source)),
            (expected, Disposition::InvalidInput, Some(offset)),
            "{source}"
        );
    }
}
fn read_documents(source: &str) -> String {
    let document: serde_json::Value = serde_json::from_str(&read(source)).unwrap();
    let json = read(source);
    let start = json.find(r#""documents":"#).unwrap() + 12;
    assert!(document["documents"].is_array());
    json[start..json.len() - 1].to_owned()
}

#[test]
fn limits_and_cancellation_stop_the_reader() {
    struct Cancelled;
    impl Cancellation for Cancelled {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    let source = fixture("sysml/trace.sysml");
    assert_eq!(
        code(Sysml::to_view(&source, &context(), &limits(), &Cancelled)).0,
        "cancelled"
    );
    let mut small = limits();
    small.memory_bytes = 8192;
    assert_eq!(
        code(Sysml::to_view(&source, &context(), &small, &NeverCancel)).0,
        "limit_exceeded"
    );
    let mut short = limits();
    short.output_bytes = 64;
    assert_eq!(
        code(Sysml::serialize(&source, &context(), &short, &NeverCancel)).0,
        "limit_exceeded"
    );
    let mut shallow = limits();
    shallow.depth = 2;
    assert_eq!(
        code(Sysml::to_view(
            b"package A { package B { part c { } } }",
            &context(),
            &shallow,
            &NeverCancel
        ))
        .0,
        "limit_exceeded"
    );
    // A long flat file stays within its bounds: 20,000 members, no recursion.
    let mut flat = std::string::String::from("package 'P' {\n");
    for index in 0..20_000 {
        flat.push_str(&format!("    requirement <'R{index}'>;\n"));
    }
    flat.push_str("}\n");
    assert_eq!(view(&flat).unwrap().items.len(), 20_000);
    assert_eq!(text(normal(flat.as_bytes()).unwrap()), flat);
}
