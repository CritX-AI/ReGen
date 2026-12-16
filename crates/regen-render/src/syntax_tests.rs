// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::path::{Path, PathBuf};

/// The class of every source byte, read back from the emitted markup. Panics on
/// anything outside the contract: other elements, nesting, empty or unknown runs.
fn classes(html: &str) -> (String, Vec<Option<Class>>) {
    const ENTITIES: [(&str, char); 6] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&#39;", '\''),
        ("&#xfffd;", '\0'),
    ];
    let (mut text, mut per_byte, mut open, mut rest) = (String::new(), Vec::new(), None, html);
    let mut push = |text: &mut String, piece: &str, class: Option<Class>| {
        text.push_str(piece);
        per_byte.extend(std::iter::repeat_n(class, piece.len()));
    };
    while let Some(index) = rest.find(['<', '&']) {
        push(&mut text, &rest[..index], open);
        rest = &rest[index..];
        if let Some(tail) = rest.strip_prefix("</span>") {
            assert!(open.take().is_some(), "close without an open run");
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("<span class=\"") {
            assert!(open.is_none(), "nested run");
            let (name, tail) = tail.split_once("\">").expect("complete start tag");
            open = Some(
                *Class::ALL
                    .iter()
                    .find(|class| class.name() == name)
                    .unwrap_or_else(|| panic!("class outside the closed set: {name}")),
            );
            assert!(!tail.starts_with("</span>"), "empty run");
            rest = tail;
        } else {
            let (entity, character) = ENTITIES
                .into_iter()
                .find(|(entity, _)| rest.starts_with(entity))
                .unwrap_or_else(|| {
                    panic!(
                        "markup outside the contract: {}",
                        &rest[..rest.len().min(24)]
                    )
                });
            push(&mut text, character.encode_utf8(&mut [0; 4]), open);
            rest = &rest[entity.len()..];
        }
    }
    assert!(open.is_none(), "unclosed run");
    push(&mut text, rest, None);
    (text, per_byte)
}
/// Highlights and requires the emitted text to be the source, byte for byte.
fn exact(language: Language, source: &str) -> Option<Vec<Option<Class>>> {
    let html = highlight(language, source)?;
    let (text, per_byte) = classes(&html);
    assert!(
        text == source,
        "{language:?} changed {} source bytes into {}: {:?}",
        source.len(),
        text.len(),
        &source[..char_end(source, source.len().min(96).saturating_sub(1))]
    );
    Some(per_byte)
}
/// The class of the `occurrence`-th `needle`, which one run must cover.
fn nth(language: Language, source: &str, needle: &str, occurrence: usize) -> Option<Class> {
    let per_byte = exact(language, source).expect("within bounds");
    let start = source
        .match_indices(needle)
        .nth(occurrence)
        .unwrap_or_else(|| panic!("no {needle:?} #{occurrence}"))
        .0;
    let class = per_byte[start];
    assert!(
        per_byte[start..start + needle.len()]
            .iter()
            .all(|other| *other == class),
        "{needle:?} #{occurrence} spans classes in {source:?}"
    );
    class
}
fn class(language: Language, source: &str, needle: &str) -> Option<Class> {
    nth(language, source, needle, 0)
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn files(root: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            files(&entry, found);
        } else {
            found.push(entry);
        }
    }
}
fn by_extension(file: &Path) -> Option<Language> {
    Some(match file.extension()?.to_str()? {
        "json" => Language::Json,
        "toml" => Language::Toml,
        "yaml" | "yml" => Language::Yaml,
        "sh" => Language::Shell,
        "ps1" | "psm1" | "psd1" => Language::PowerShell,
        "rs" => Language::Rust,
        "html" => Language::Html,
        "tera" => Language::Tera,
        "py" => Language::Python,
        "js" | "mjs" => Language::JavaScript,
        "ts" => Language::TypeScript,
        "md" => Language::Markdown,
        "sql" => Language::Sql,
        "diff" | "patch" => Language::Diff,
        "ini" | "env" => Language::Ini,
        _ => return None,
    })
}

#[test]
fn every_example_file_in_a_supported_language_round_trips() {
    let mut found = Vec::new();
    files(&repository().join("examples"), &mut found);
    let (mut exact_files, mut plain, mut bytes, mut per_language) =
        (0, 0, 0, std::collections::BTreeMap::new());
    for file in &found {
        let Some(language) = by_extension(file) else {
            continue;
        };
        let Ok(source) = std::fs::read_to_string(file) else {
            continue;
        };
        match exact(language, &source) {
            Some(_) => {
                exact_files += 1;
                bytes += source.len();
                *per_language.entry(language.name()).or_insert(0) += 1;
            }
            // Only the declared bounds leave a file plain.
            None => {
                assert!(
                    source.len() > MAX_SPANS,
                    "{} left plain within bounds",
                    file.display()
                );
                plain += 1;
            }
        }
    }
    eprintln!(
        "examples: {exact_files} files and {bytes} bytes exact, {plain} plain above bounds, {per_language:?}"
    );
    assert!(
        exact_files >= 100 && per_language.len() >= 5,
        "the example corpus was not found"
    );
}
#[test]
fn guide_fences_and_crate_sources_round_trip() {
    let root = repository();
    let (mut fences, mut sources) = (0, 0);
    let mut documents = vec![root.join("README.md")];
    files(&root.join("docs"), &mut documents);
    for document in documents
        .iter()
        .filter(|file| file.extension().is_some_and(|extension| extension == "md"))
    {
        let text = std::fs::read_to_string(document).unwrap();
        let (mut language, mut body) = (None, String::new());
        for line in text.split_inclusive('\n') {
            match (line.trim_start().strip_prefix("```"), language) {
                (Some(info), None) => {
                    language = Some(Language::from_info(info.trim()));
                    body.clear();
                }
                (Some(_), Some(selected)) => {
                    if let Some(selected) = selected {
                        exact(selected, &body);
                        fences += 1;
                    }
                    language = None;
                }
                (None, Some(_)) => body.push_str(line),
                (None, None) => (),
            }
        }
    }
    let mut crates = Vec::new();
    files(&root.join("crates/regen-render/src"), &mut crates);
    files(&root.join("crates/regen-cli/src"), &mut crates);
    for file in crates
        .iter()
        .filter(|file| by_extension(file) == Some(Language::Rust))
    {
        let source = std::fs::read_to_string(file).unwrap();
        // Every source also survives every other tokenizer unchanged.
        for language in Language::ALL {
            exact(language, &source);
        }
        sources += 1;
    }
    eprintln!("guide fences exact: {fences}; Rust sources exact under all tokenizers: {sources}");
    assert!(
        fences >= 20 && sources >= 20,
        "the guide or crate corpus was not found"
    );
}

fn adversarial() -> Vec<String> {
    let mut inputs: Vec<String> = [
        "", " ", "\n", "\r\n", "\t\t", "\"", "'", "`", "\\", "$", "<", "{", "{{", "{%", "{#", "<!--", "<a href=\"", "$(", "${", "<<EOF\nbody",
        "\"unterminated", "'unterminated", "\"\"\"unterminated\n\nrest", "'''unterminated", "r#\"unterminated", "/* unterminated /* nested",
        "\"a 'b \"c\" d' e\"", "'a \"b 'c' d\" e'", "\"\\", "\"\\u12", "'\\", "\\\n", "\\\r\n", "a\\",
        "key = \"v\"\r\n[t]\r\n\"q\" = 'l'\r\n", "{\"a\":\r\n [1,\r\n true]}\r\n", "$ echo \"a\r\nb\"\r\nout\r\n", "k: |\r\n  a\r\n  b\r\nn: 1\r\n",
        "ключ: \"значение\" # 注释 🌍\n- 'é''è' : ~\n", "{\"ключ\": \"🌍\\u00e9\", \"k\": [1.5e3, -0, tru, nul]}", "echo 'é' \"$ПЕРЕМЕННАЯ\" <ШАБЛОН> --флаг=值 ~/путь.txt # коммент",
        "fn главная<'a>(x: &'a str) -> char { 'é' } // 注释\nlet s = r#\"🌍\"#; let b = b'\\n'; let c = '\\u{1F30D}';", "<a title=\"é&amp;{{ переменная | фильтр }}\">🌍 &#x1F30D; &bogus</a>{% включить \"x\" %}",
        "a = 1 # c\n[[t.\"q\".x]]\nk.l = { m = [1, 2], n = 'x' }\nd = 1979-05-27T07:32:00Z\ns = \"\"\"a\\\n  b\"\"\"\"\"\nbad = @\n",
        "---\n%YAML 1.2\n- &a k: !!str v\n  ? q\n  : [a, {b: c, \"d\": *a}, 'e'] # c\n- >-\n   folded\n\n   text\n...\n\"multi\n  line\" \n",
        "cat <<-'EOF' | tee out.txt\n\tbody $x\n\tEOF\nif [ -f x ]; then for i in a b; do echo $i; done; fi\nFOO=1 BAR+=2 sudo -u me env A=b cmd `date` $(id -u) 2>&1 >>log &>all\n",
        "$ regen build \\\n    --json\n{\"ok\": true}\n  $ echo 'open\nstill' done\nout\n$\n$ cat <<EOF\n$ not a prompt\nEOF\nlast",
        "#![allow(x)]\n#[derive(Debug, r\"]\")]\npub(crate) struct Foo<T: 'static>(u8, T);\nimpl Foo<u8> { fn new() -> Self { Self(0x1F_u8, 1.5e-3 as u8) } }\nmacro_rules! m { ($x:expr) => { $x..=1 } }\n#[unclosed",
        "<!doctype html><html lang=en><script>if (a < b && c) { x = \"</b>\" }</script><style>a > b {}</style><p class='x' hidden>{% raw %}{{ no }}{% endraw %}{# note #}</p><br/>",
        "{% for item in items | filter(attribute=\"id\", value=3) %}{{ loop.index0 + 1 }} {{ item.title | default(value='x') ~ \"y\" }}{% if item is not defined and not b %}{% endif %}{%- endfor -%}{{ macros::link(to=a) }}",
        "\u{0}\u{1}\u{7f}\u{feff}\u{2028}a\u{0}", "&amp; &lt; &#39; &quot; &#xfffd; <span class=\"tk-str\">x</span>",
    ].iter().map(|input| (*input).to_owned()).collect();
    // Very long lines, deep nesting and long runs of one delimiter.
    inputs.push("x".repeat(100_000));
    inputs.push("\"é\\n\" ".repeat(12_000));
    inputs.push(format!("{}1{}", "[".repeat(5_000), "]".repeat(5_000)));
    inputs.push(format!("{}x{}", "$(".repeat(3_000), ")".repeat(3_000)));
    inputs.push("{{ a }}".repeat(2_000) + &"<a b=\"c\">".repeat(1_000));
    inputs.push("\"".repeat(9_999));
    inputs.push("'\\''".repeat(2_500));
    inputs.push("#[".repeat(4_000));
    inputs.push("r#\"".repeat(4_000));
    inputs.push("<!--".repeat(4_000));
    inputs.push("\"\"\"\n".repeat(4_001));
    inputs.push("- |\n".repeat(4_000));
    // Deterministic fragments in arbitrary order: no input is malformed enough to lose a byte.
    const FRAGMENTS: [&str; 40] = [
        "\"", "'", "`", "\\", "\n", "\r\n", " ", "\t", "{", "}", "[", "]", "(", ")", "<", ">", "=",
        ":", ",", ";", "|", "&", "$", "#", "-", "--", "!", "%", "{{", "%}", "\"\"\"", "//", "/*",
        "*/", "é", "🌍", "key", "true", "12", "\u{0}",
    ];
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    for _ in 0..600 {
        let mut input = String::new();
        for _ in 0..(8 + state % 120) {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            input.push_str(FRAGMENTS[(state >> 33) as usize % FRAGMENTS.len()]);
        }
        inputs.push(input);
    }
    inputs
}
#[test]
fn adversarial_inputs_keep_every_byte_under_every_tokenizer() {
    let inputs = adversarial();
    let mut highlighted = 0;
    for input in &inputs {
        for language in Language::ALL {
            match exact(language, input) {
                Some(_) => highlighted += 1,
                None => assert!(
                    input.len() > MAX_SPANS,
                    "{language:?} left {:?} plain within bounds",
                    &input[..char_end(input, 40.min(input.len().saturating_sub(1)))]
                ),
            }
            assert_eq!(highlight(language, input), highlight(language, input));
        }
    }
    assert!(
        highlighted > 4_500,
        "{highlighted} of {} runs highlighted",
        inputs.len() * Language::ALL.len()
    );
}
#[test]
fn bounds_leave_the_source_plain_and_escaping_is_single() {
    let fits = " ".repeat(MAX_SOURCE_BYTES);
    assert_eq!(
        highlight(Language::Json, &fits).as_deref(),
        Some(fits.as_str())
    );
    assert_eq!(
        highlight(Language::Json, &" ".repeat(MAX_SOURCE_BYTES + 1)),
        None
    );
    // Each element opens one run: within the size bound, above the run bound.
    let many = format!("[{}1]", "1,".repeat(MAX_SPANS));
    assert!(many.len() < MAX_SOURCE_BYTES && highlight(Language::Json, &many).is_none());
    assert!(
        highlight(
            Language::Json,
            &format!("[{}1]", "1,".repeat(MAX_SPANS - 1))
        )
        .is_some()
    );
    assert_eq!(
        escape("<a href=\"x\">'&amp;'\0"),
        "&lt;a href=&quot;x&quot;&gt;&#39;&amp;amp;&#39;&#xfffd;"
    );
    assert_eq!(
        highlight(Language::Shell, "echo '<b>&amp;'").unwrap(),
        "<span class=\"tk-fn\">echo</span> <span class=\"tk-str\">&#39;&lt;b&gt;&amp;amp;&#39;</span>"
    );
    // Adjacent runs of one class share a span, across the whitespace between them.
    assert_eq!(
        highlight(Language::Json, "[1, 2,\n 3]").unwrap(),
        "[<span class=\"tk-num\">1</span>, <span class=\"tk-num\">2</span>,\n <span class=\"tk-num\">3</span>]"
    );
    assert_eq!(
        highlight(Language::Shell, "ls -l -a\t--all x").unwrap(),
        "<span class=\"tk-fn\">ls</span> <span class=\"tk-flag\">-l -a\t--all</span> x"
    );
    assert_eq!(
        highlight(Language::Console, "a\nb\n\nc\n").unwrap(),
        "<span class=\"tk-out\">a\nb\n\nc</span>\n"
    );
}
#[test]
fn languages_are_selected_by_exact_fence_word_or_media_type() {
    for (info, language) in [
        ("json", Some(Language::Json)),
        ("toml", Some(Language::Toml)),
        ("yaml", Some(Language::Yaml)),
        ("yml", Some(Language::Yaml)),
        ("sh", Some(Language::Shell)),
        ("bash", Some(Language::Shell)),
        ("shell", Some(Language::Shell)),
        ("powershell", Some(Language::PowerShell)),
        ("pwsh title=example", Some(Language::PowerShell)),
        ("ps1,ignore", Some(Language::PowerShell)),
        ("ps", None),
        ("console", Some(Language::Console)),
        ("rust", Some(Language::Rust)),
        ("rust,ignore", Some(Language::Rust)),
        ("html", Some(Language::Html)),
        ("tera title=x", Some(Language::Tera)),
        ("text", None),
        ("", None),
        ("JSON", None),
        ("python", Some(Language::Python)),
        ("js", Some(Language::JavaScript)),
        ("cobol", None),
        ("regen-diagram", None),
    ] {
        assert_eq!(Language::from_info(info), language, "{info}");
    }
    for (media, language) in [
        ("application/json", Some(Language::Json)),
        ("application/toml", Some(Language::Toml)),
        ("text/html", Some(Language::Html)),
        ("text/html; charset=utf-8", Some(Language::Html)),
        ("text/x-tera", Some(Language::Tera)),
        ("text/x-powershell", Some(Language::PowerShell)),
        (
            "Application/X-PowerShell; charset=utf-8",
            Some(Language::PowerShell),
        ),
        ("application/yaml", Some(Language::Yaml)),
        ("text/plain", None),
        ("text/markdown", Some(Language::Markdown)),
        ("text/x-cobol", None),
        ("", None),
    ] {
        assert_eq!(Language::from_media_type(media), language, "{media}");
    }
    assert_eq!(Language::PowerShell.name(), "powershell");
    let names: std::collections::BTreeSet<_> =
        Class::ALL.iter().map(|class| class.name()).collect();
    assert!(names.len() == 20 && names.iter().all(|name| name.starts_with("tk-")));
}

#[test]
fn json_strings_are_keys_before_a_colon_and_values_elsewhere() {
    let source = "{\"name\": \"name\", \"list\": [\"name\", 1.5e3, -2, true, null, {\"name\": \"a\\n\\q\"}], \"bad\": tru, \"open}";
    let of = |needle, occurrence| nth(Language::Json, source, needle, occurrence);
    assert_eq!(
        [
            of("\"name\"", 0),
            of("\"name\"", 1),
            of("\"name\"", 2),
            of("\"name\"", 3)
        ],
        [
            Some(Class::Key),
            Some(Class::Str),
            Some(Class::Str),
            Some(Class::Key)
        ]
    );
    assert_eq!(
        [of("1.5e3", 0), of("-2", 0), of("true", 0), of("null", 0)],
        [
            Some(Class::Num),
            Some(Class::Num),
            Some(Class::Lit),
            Some(Class::Lit)
        ]
    );
    assert_eq!(
        [of("\\n", 0), of("\\q", 0), of("tru", 1), of("\"open}", 0)],
        [
            Some(Class::Esc),
            Some(Class::Err),
            Some(Class::Err),
            Some(Class::Err)
        ]
    );
    assert_eq!([of("{", 0), of(":", 0), of(" ", 0)], [None, None, None]);
    assert_eq!(class(Language::Json, "[tru]", "tru"), Some(Class::Err));
}
#[test]
fn toml_words_are_keys_left_of_equals_and_sections_in_headers() {
    let source = "name = \"name\" # name\n[name.\"q\"]\nname.sub = { name = 1, on = true }\n[[name]]\nwhen = 1979-05-27T07:32:00Z\nhex = 0xFF\nbad = name\n";
    let of = |needle, occurrence| nth(Language::Toml, source, needle, occurrence);
    assert_eq!(
        [of("name", 0), of("\"name\"", 0), of("# name", 0)],
        [Some(Class::Key), Some(Class::Str), Some(Class::Comment)]
    );
    assert_eq!(
        [
            of("name", 3),
            of("\"q\"", 0),
            of("name", 4),
            of("sub", 0),
            of("name", 5),
            of("name", 6)
        ],
        [
            Some(Class::Section),
            Some(Class::Section),
            Some(Class::Key),
            Some(Class::Key),
            Some(Class::Key),
            Some(Class::Section)
        ]
    );
    assert_eq!(
        [
            of("=", 0),
            of("[", 0),
            of("true", 0),
            of("1979-05-27T07:32:00Z", 0),
            of("0xFF", 0),
            of("name", 7)
        ],
        [
            Some(Class::Op),
            None,
            Some(Class::Lit),
            Some(Class::Num),
            Some(Class::Num),
            Some(Class::Err)
        ]
    );
}
#[test]
fn yaml_scalars_are_keys_before_a_colon_and_typed_as_values() {
    let source = "---\ntrue: true # note\nname: plain text\n\"q\": 'it''s'\nlist:\n  - 12\n  - &anchor name: ~\n  - *anchor\nflow: {name: [1, name], \"k\": !!str x}\nblock: |\n  name: not a key\n   # not a comment\nafter: 1\n...\n";
    let of = |needle, occurrence| nth(Language::Yaml, source, needle, occurrence);
    assert_eq!(
        [of("---", 0), of("...", 0)],
        [Some(Class::Section), Some(Class::Section)]
    );
    assert_eq!(
        [of("true", 0), of("true", 1), of("# note", 0)],
        [Some(Class::Key), Some(Class::Lit), Some(Class::Comment)]
    );
    assert_eq!(
        [
            of("name", 0),
            of("plain text", 0),
            of("\"q\"", 0),
            of("''", 0),
            of("12", 0),
            of("~", 0)
        ],
        [
            Some(Class::Key),
            Some(Class::Str),
            Some(Class::Key),
            Some(Class::Esc),
            Some(Class::Num),
            Some(Class::Lit)
        ]
    );
    assert_eq!(
        [
            of("&anchor", 0),
            of("*anchor", 0),
            of("!!str", 0),
            of("name", 1)
        ],
        [
            Some(Class::Var),
            Some(Class::Var),
            Some(Class::Type),
            Some(Class::Key)
        ]
    );
    // Inside a flow mapping the same word is a key before its colon and a value after.
    assert_eq!(
        [of("name", 2), of("name", 3), of("\"k\"", 0), of("|", 0)],
        [
            Some(Class::Key),
            Some(Class::Str),
            Some(Class::Key),
            Some(Class::Op)
        ]
    );
    assert_eq!(
        [
            of("name: not a key", 0),
            of("# not a comment", 0),
            of("after", 0)
        ],
        [Some(Class::Str), Some(Class::Str), Some(Class::Key)]
    );
}
#[test]
fn shell_words_take_their_class_from_their_position_in_a_command() {
    let source = "CARGO_BUILD_JOBS=12 cargo test --locked -p regen-cli --output=/tmp/out | tee <LOG> && echo echo \"$HOME/x $(date +%s)\" > out.txt # echo\nfor f in *.json; do regen inspect \"$f\"; done\ncat <<EOF\necho $HOME\nEOF\necho 'it''s' ${X:-1} 42 https://example.invalid/a\n";
    let of = |needle, occurrence| nth(Language::Shell, source, needle, occurrence);
    assert_eq!(
        [
            of("CARGO_BUILD_JOBS", 0),
            of("12", 0),
            of("cargo", 0),
            of("test", 0)
        ],
        [Some(Class::Var), Some(Class::Num), Some(Class::Fn), None]
    );
    assert_eq!(
        [
            of("--locked", 0),
            of("-p", 0),
            of("--output", 0),
            of("/tmp/out", 0)
        ],
        [
            Some(Class::Flag),
            Some(Class::Flag),
            Some(Class::Flag),
            Some(Class::Path)
        ]
    );
    assert_eq!(
        [of("|", 0), of("tee", 0), of("<LOG>", 0), of("&&", 0)],
        [
            Some(Class::Op),
            Some(Class::Fn),
            Some(Class::Var),
            Some(Class::Op)
        ]
    );
    // The same word names the command first and is an argument after it.
    assert_eq!(
        [of("echo", 0), of("echo", 1), of("# echo", 0)],
        [Some(Class::Fn), None, Some(Class::Comment)]
    );
    assert_eq!(
        [
            of("$HOME", 0),
            of("/x ", 0),
            of("$(", 0),
            of("date", 0),
            of("out.txt", 0)
        ],
        [
            Some(Class::Var),
            Some(Class::Str),
            None,
            Some(Class::Fn),
            Some(Class::Path)
        ]
    );
    assert_eq!(
        [
            of("for", 0),
            of("in", 0),
            of("do", 0),
            of("regen", 1),
            of("inspect", 0),
            of("done", 0)
        ],
        [
            Some(Class::Kw),
            Some(Class::Kw),
            Some(Class::Kw),
            Some(Class::Fn),
            None,
            Some(Class::Kw)
        ]
    );
    // A here-document body is text until its delimiter, whatever it contains.
    assert_eq!(
        [
            of("cat", 0),
            of("<<EOF", 0),
            of("echo $HOME", 0),
            of("EOF", 1)
        ],
        [
            Some(Class::Fn),
            Some(Class::Op),
            Some(Class::Str),
            Some(Class::Op)
        ]
    );
    assert_eq!(
        [
            of("${X:-1}", 0),
            of("42", 0),
            of("https://example.invalid/a", 0)
        ],
        [Some(Class::Var), Some(Class::Num), Some(Class::Path)]
    );
}
#[test]
fn powershell_windows_examples_distinguish_commands_arguments_and_members() {
    let source = r#"cargo build --locked --release -p regen-cli
$env:Path = "$PWD\target\release;$env:Path"
[IO.File]::WriteAllText((Join-Path $PWD 'input.json'), '{"name": "Delta"}' + "`n")
regen convert --from json --to toml --input input.json --output out
Get-Content out/result.toml
Get-FileHash -Algorithm SHA256 -Path out/result.toml, again/result.toml | ForEach-Object { $_.Hash.ToLowerInvariant() }
"#;
    let of = |needle| class(Language::PowerShell, source, needle);
    for (needle, expected) in [
        ("cargo", Class::Fn),
        ("--locked", Class::Flag),
        ("-p", Class::Flag),
        ("$env:Path", Class::Var),
        ("=", Class::Op),
        ("$PWD", Class::Var),
        (r"\target\release;", Class::Str),
        ("[IO.File]", Class::Type),
        ("::", Class::Op),
        ("WriteAllText", Class::Fn),
        ("Join-Path", Class::Fn),
        ("'input.json'", Class::Str),
        (r#"'{"name": "Delta"}'"#, Class::Str),
        ("+", Class::Op),
        ("`n", Class::Esc),
        ("--input", Class::Flag),
        ("Get-Content", Class::Fn),
        ("out/result.toml", Class::Path),
        ("Get-FileHash", Class::Fn),
        ("-Algorithm", Class::Flag),
        ("again/result.toml", Class::Path),
        ("|", Class::Op),
        ("ForEach-Object", Class::Fn),
        ("$_", Class::Var),
        ("ToLowerInvariant", Class::Fn),
    ] {
        assert_eq!(of(needle), Some(expected), "{needle}");
    }
    let second = |needle| nth(Language::PowerShell, source, needle, 1);
    assert_eq!(second("$env:Path"), Some(Class::Var));
    assert_eq!(second("-Path"), Some(Class::Flag));
    assert_eq!(second("regen"), Some(Class::Fn));
    assert_eq!(of("regen-cli"), None);
    assert_eq!(of("convert"), None);
    assert_eq!(of("SHA256"), None);
}
#[test]
fn powershell_argument_values_are_not_commands_or_hashtable_assignments() {
    let source = r"docker run -e FOO=bar
regen convert --from=json --input=input.json
switch -File .\script.ps1 {}
switch -Wildcard foo* {}
$data = @{ Name = Get-Date; Nested = @{ Value = Get-Item }; Next = Get-Location }
";
    let of = |needle| class(Language::PowerShell, source, needle);
    for value in ["bar", "json", "foo"] {
        assert_eq!(of(value), None, "{value}");
    }
    for path in ["input.json", r".\script.ps1"] {
        assert_eq!(of(path), Some(Class::Path), "{path}");
    }
    for key in ["Name", "Nested", "Value", "Next"] {
        assert_eq!(of(key), Some(Class::Key), "{key}");
    }
    for command in ["Get-Date", "Get-Item", "Get-Location"] {
        assert_eq!(of(command), Some(Class::Fn), "{command}");
    }
}

#[test]
fn powershell_continuations_quotes_and_comments_preserve_context() {
    let source = concat!(
        "Get-ChildItem `\r\n  -Path C:\\Temp\\a.txt | Where-Object { ",
        "$_.Length -GT 0 -and $true } # <&>\r\n",
        "iF (${script:item} -ne $null) { Write-Output 'it''s `$x # <&>' }\n",
        "<# $ignored\nGet-Date #> $x = \"`\"$(Get-Date) $env:USER `#\"\n",
        "@'\n'raw' $x\n'@\n@\"\n\"value\" $x\n\"@\n",
    );
    let of = |needle| class(Language::PowerShell, source, needle);
    for (needle, expected) in [
        ("`\r\n", Class::Esc),
        ("-Path", Class::Flag),
        (r"C:\Temp\a.txt", Class::Path),
        ("Where-Object", Class::Fn),
        ("-GT", Class::Op),
        ("0", Class::Num),
        ("-and", Class::Op),
        ("$true", Class::Lit),
        ("# <&>", Class::Comment),
        ("iF", Class::Kw),
        ("${script:item}", Class::Var),
        ("-ne", Class::Op),
        ("$null", Class::Lit),
        ("''", Class::Esc),
        ("s `$x # <&>", Class::Str),
        ("<# $ignored\nGet-Date #>", Class::Comment),
        ("`\"", Class::Esc),
        ("$env:USER", Class::Var),
        ("`#", Class::Esc),
        ("'raw' $x", Class::Str),
        ("\"value\" ", Class::Str),
    ] {
        assert_eq!(of(needle), Some(expected), "{needle}");
    }
    let occurrence = |needle, n| nth(Language::PowerShell, source, needle, n);
    assert_eq!(occurrence("Get-Date", 1), Some(Class::Fn));
    assert_eq!(occurrence("$x", 3), Some(Class::Var));
}
#[test]
fn powershell_stops_at_the_shared_run_budget() {
    let mut source = "$x;".repeat(MAX_SPANS);
    assert!(exact(Language::PowerShell, &source).is_some());
    source.push_str("$x");
    assert!(highlight(Language::PowerShell, &source).is_none());
}

#[test]
fn console_lines_are_commands_after_a_prompt_and_output_otherwise() {
    let source = "$ regen build \\\n    --json\n{\"ok\": true}\nregen build\n$ echo 'open\nregen' regen\nregen\n";
    let of = |needle, occurrence| nth(Language::Console, source, needle, occurrence);
    assert_eq!(
        [of("$", 0), of("regen", 0), of("--json", 0), of("\\\n", 0)],
        [
            Some(Class::Prompt),
            Some(Class::Fn),
            Some(Class::Flag),
            Some(Class::Esc)
        ]
    );
    assert_eq!(
        [of("{\"ok\": true}", 0), of("regen build", 1)],
        [Some(Class::Out), Some(Class::Out)]
    );
    // An open quote continues the command; the line after it is output again.
    assert_eq!(
        [
            of("$", 1),
            of("echo", 0),
            of("regen", 2),
            of("regen", 3),
            of("regen", 4)
        ],
        [
            Some(Class::Prompt),
            Some(Class::Fn),
            Some(Class::Str),
            None,
            Some(Class::Out)
        ]
    );
}
#[test]
fn rust_names_take_their_class_from_keywords_and_what_follows() {
    let source = "pub fn run<'a>(run: &'a str) -> Result<Vec<u8>, Error> {\n    let run = run(0x1F, 1.5e-3, b'\\n', 'x', \"a\\tb\\q\");\n    println!(\"{run}\"); // run\n    struct run; type size = usize;\n    #[derive(Debug)] enum Kind { A }\n    r#\"raw \"run\"\"#; r#type; 1..=2; a != b\n}\n";
    let of = |needle, occurrence| nth(Language::Rust, source, needle, occurrence);
    assert_eq!(
        [
            of("pub", 0),
            of("fn", 0),
            of("run", 0),
            of("'a", 0),
            of("run", 1),
            of("str", 0)
        ],
        [
            Some(Class::Kw),
            Some(Class::Kw),
            Some(Class::Fn),
            Some(Class::Var),
            None,
            Some(Class::Type)
        ]
    );
    assert_eq!(
        [
            of("->", 0),
            of("Result", 0),
            of("Vec", 0),
            of("u8", 0),
            of("Error", 0),
            of("{", 0)
        ],
        [
            Some(Class::Op),
            Some(Class::Type),
            Some(Class::Type),
            Some(Class::Type),
            Some(Class::Type),
            None
        ]
    );
    // Declared by `let` a name is plain, called it is a function, after `struct` a type.
    assert_eq!(
        [of("run", 2), of("run", 3), of("run", 6)],
        [None, Some(Class::Fn), Some(Class::Type)]
    );
    assert_eq!(
        [
            of("0x1F", 0),
            of("1.5e-3", 0),
            of("\\n", 0),
            of("'x'", 0),
            of("\\t", 0),
            of("\\q", 0)
        ],
        [
            Some(Class::Num),
            Some(Class::Num),
            Some(Class::Esc),
            Some(Class::Str),
            Some(Class::Esc),
            Some(Class::Err)
        ]
    );
    assert_eq!(
        [
            of("println!", 0),
            of("\"{run}\"", 0),
            of("// run", 0),
            of("size", 0),
            of("usize", 0)
        ],
        [
            Some(Class::Fn),
            Some(Class::Str),
            Some(Class::Comment),
            Some(Class::Type),
            Some(Class::Type)
        ]
    );
    assert_eq!(
        [
            of("#[derive(Debug)]", 0),
            of("Kind", 0),
            of("r#\"raw \"run\"\"#", 0),
            of("r#type", 0),
            of("..=", 0),
            of("!=", 0)
        ],
        [
            Some(Class::Attr),
            Some(Class::Type),
            Some(Class::Str),
            None,
            Some(Class::Op),
            Some(Class::Op)
        ]
    );
}
#[test]
fn html_and_tera_names_take_their_class_from_markup_and_statement_position() {
    let source = "<!doctype html><a href=\"{{ base | safe }}/x\" class=btn hidden>{% if page.title is defined %}{{ title(title=page.title) }}{% endif %} &amp; a < b <!-- title --></a>\n{% include \"title.html\" %}{{ \"title.html\" }}{# title #}<script>if (a < b) { title }</script>{% raw %}{{ title }}{% endraw %}";
    let of = |needle, occurrence| nth(Language::Html, source, needle, occurrence);
    assert_eq!(
        [
            of("<!doctype html>", 0),
            of("a", 0),
            of("href", 0),
            of("=", 0),
            of("{{", 0),
            of("base", 0),
            of("|", 0),
            of("safe", 0)
        ],
        [
            Some(Class::Tag),
            Some(Class::Tag),
            Some(Class::Attr),
            Some(Class::Op),
            None,
            Some(Class::Var),
            Some(Class::Op),
            Some(Class::Fn)
        ]
    );
    assert_eq!(
        [of("/x\"", 0), of("class", 0), of("btn", 0), of("hidden", 0)],
        [
            Some(Class::Str),
            Some(Class::Attr),
            Some(Class::Str),
            Some(Class::Attr)
        ]
    );
    assert_eq!(
        [
            of("if", 0),
            of("page", 0),
            of("is", 0),
            of("defined", 0),
            of("endif", 0)
        ],
        [
            Some(Class::Kw),
            Some(Class::Var),
            Some(Class::Kw),
            Some(Class::Fn),
            Some(Class::Kw)
        ]
    );
    // One word: a function before `(`, an argument name before `=`, a variable after it.
    assert_eq!(
        [of("title", 1), of("title", 2), of("title", 3)],
        [Some(Class::Fn), Some(Class::Key), Some(Class::Var)]
    );
    assert_eq!(
        [
            of("&amp;", 0),
            of(" a < b ", 0),
            of("<!-- title -->", 0),
            of("{# title #}", 0)
        ],
        [
            Some(Class::Esc),
            None,
            Some(Class::Comment),
            Some(Class::Comment)
        ]
    );
    // A string names a template after `include` and is a value elsewhere.
    assert_eq!(
        [
            of("include", 0),
            of("\"title.html\"", 0),
            of("\"title.html\"", 1)
        ],
        [Some(Class::Kw), Some(Class::Var), Some(Class::Str)]
    );
    assert_eq!(
        [
            of("if (a < b) { title }", 0),
            of("{{ title }}", 0),
            of("endraw", 0)
        ],
        [None, None, Some(Class::Kw)]
    );
    assert_eq!(
        class(Language::Tera, "{{ page.title }}", "title"),
        Some(Class::Var)
    );
}

#[test]
fn script_languages_class_words_by_table_and_position() {
    let python = "@dataclass\nclass Node(Base):\n    def run(self, n: int = 0x1F) -> None:\n        return f\"{n}\\n\" + r'\\d' + '''doc''' # c\n";
    let of = |needle, occurrence| nth(Language::Python, python, needle, occurrence);
    assert_eq!(of("@dataclass", 0), Some(Class::Attr));
    assert_eq!(of("class", 1), Some(Class::Kw));
    assert_eq!(of("Node", 0), Some(Class::Type));
    assert_eq!(of("run", 0), Some(Class::Fn));
    assert_eq!(of("int", 0), Some(Class::Type));
    assert_eq!(of("0x1F", 0), Some(Class::Num));
    assert_eq!(of("None", 0), Some(Class::Lit));
    assert_eq!(of("\\n", 0), Some(Class::Esc));
    assert_eq!(of("r'\\d'", 0), Some(Class::Str));
    assert_eq!(of("'''doc'''", 0), Some(Class::Str));
    assert_eq!(of("# c", 0), Some(Class::Comment));
    let script = "import { a } from './a.js';\nexport async function load(url) { const s = `x ${url}\ny`; return a.then(null) /* c */ ?? 1.5e3; } // end\n";
    let of = |needle, occurrence| nth(Language::JavaScript, script, needle, occurrence);
    assert_eq!(of("import", 0), Some(Class::Kw));
    assert_eq!(of("'./a.js'", 0), Some(Class::Str));
    assert_eq!(of("load", 0), Some(Class::Fn));
    assert_eq!(of("`x ${url}\ny`", 0), Some(Class::Str));
    assert_eq!(of("then", 0), Some(Class::Fn));
    assert_eq!(of("null", 0), Some(Class::Lit));
    assert_eq!(of("/* c */", 0), Some(Class::Comment));
    assert_eq!(of("??", 0), Some(Class::Op));
    assert_eq!(of("1.5e3", 0), Some(Class::Num));
    assert_eq!(
        class(
            Language::TypeScript,
            "interface Page { title: string }",
            "Page"
        ),
        Some(Class::Type)
    );
    assert_eq!(
        class(
            Language::TypeScript,
            "interface Page { title: string }",
            "string"
        ),
        Some(Class::Type)
    );
    assert_eq!(
        class(Language::JavaScript, "interface Page", "interface"),
        None
    );
    let sql = "SELECT id, 'it''s' FROM pages WHERE n >= 2 -- c\ncreate table runs (id integer primary key);\n";
    let of = |needle, occurrence| nth(Language::Sql, sql, needle, occurrence);
    assert_eq!(of("SELECT", 0), Some(Class::Kw));
    assert_eq!(of("'it''s'", 0), Some(Class::Str));
    assert_eq!(of("-- c", 0), Some(Class::Comment));
    assert_eq!(of("runs", 0), Some(Class::Type));
    assert_eq!(of("integer", 0), Some(Class::Type));
    assert_eq!(of(">=", 0), Some(Class::Op));
    assert_eq!(
        class(Language::Python, "x = 'open\ny'", "'open"),
        Some(Class::Err)
    );
}
#[test]
fn line_languages_class_diffs_markdown_and_settings() {
    let patch = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n same\n";
    let of = |needle| class(Language::Diff, patch, needle);
    assert_eq!(of("diff --git a/x b/x"), Some(Class::Comment));
    assert_eq!(of("--- a/x"), Some(Class::Path));
    assert_eq!(of("@@ -1 +1 @@"), Some(Class::Section));
    assert_eq!(of("-old"), Some(Class::Out));
    assert_eq!(of("+new"), Some(Class::Str));
    assert_eq!(of(" same"), None);
    let text = "# Title\n\n- item with `code` and [a link](page.md)\n> quote\n```rust\nfn main() {}\n```\n1. step\n";
    let of = |needle| class(Language::Markdown, text, needle);
    assert_eq!(of("# Title"), Some(Class::Section));
    assert_eq!(of("`code`"), Some(Class::Str));
    assert_eq!(of("page.md"), Some(Class::Path));
    assert_eq!(of("```"), Some(Class::Tag));
    assert_eq!(of("rust"), Some(Class::Attr));
    assert_eq!(of("fn main() {}"), Some(Class::Out));
    assert_eq!(of("1."), Some(Class::Op));
    let settings = "; c\n[server]\nport = 8080\nexport TOKEN=\"a\\tb\"\nDEBUG=true\nname: regen\n";
    let of = |needle| class(Language::Ini, settings, needle);
    assert_eq!(of("; c"), Some(Class::Comment));
    assert_eq!(of("[server]"), Some(Class::Section));
    assert_eq!(of("port"), Some(Class::Key));
    assert_eq!(of("8080"), Some(Class::Num));
    assert_eq!(of("export"), Some(Class::Kw));
    assert_eq!(of("TOKEN"), Some(Class::Key));
    assert_eq!(of("true"), Some(Class::Lit));
    assert_eq!(of("regen"), Some(Class::Str));
    for (info, language) in [
        ("python", Language::Python),
        ("py", Language::Python),
        ("js", Language::JavaScript),
        ("ts", Language::TypeScript),
        ("diff", Language::Diff),
        ("md", Language::Markdown),
        ("sql", Language::Sql),
        ("env", Language::Ini),
        ("ini", Language::Ini),
    ] {
        assert_eq!(Language::from_info(info), Some(language), "{info}");
    }
    assert!(
        Language::ALL
            .iter()
            .all(|language| Language::from_info(language.name()) == Some(*language))
    );
}
