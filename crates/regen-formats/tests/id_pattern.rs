// SPDX-License-Identifier: Apache-2.0
//! The bounded matcher for a project's `id_regex`. Every expectation is what Python's `re.match(pattern, id)`
//! answers, worked out by hand from the `re` documentation: a match anchored at the start and open at the end.
#![cfg(feature = "rst")]
use regen_formats::id_pattern::{Admission, DEFAULT, MAX_PATTERN, MAX_SUBJECT, Pattern};

fn admits(pattern: &str, identifier: &str) -> Admission {
    Pattern::parse(pattern)
        .unwrap_or_else(|error| panic!("{pattern}: {}", error.message))
        .admits(identifier)
}

#[test]
fn patterns_of_the_subset_match_as_re_match_does() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        // The default of Sphinx-Needs rejects the identifiers of the example projects; their own pattern admits them.
        (
            DEFAULT,
            &["REQ_001", "ABCDE", "A1_B2xyz"],
            &[
                "LOCK-R01",
                "REQ1",
                "req_001",
                "",
                "test_lock_engages_within_200_ms",
            ],
        ),
        (
            "^[A-Za-z][A-Za-z0-9_-]*$",
            &[
                "LOCK-R01",
                "REQ-R01",
                "AUTO-SW-001",
                "RT-OS-004",
                "AMR-R09",
                "test_lock_engages_within_200_ms",
                "a",
            ],
            &["1A", "-A", "A B", "A.B", "", "Ä1"],
        ),
        // Open at the end: a prefix that matches is a match.
        ("REQ_", &["REQ_001", "REQ_"], &["XREQ_001", "REQ"]),
        ("REQ_$", &["REQ_"], &["REQ_001"]),
        (
            "[A-Z]{2,4}-[0-9]+",
            &["AB-1", "ABCD-12x"],
            &["A-1", "ABCDE-1", "AB-"],
        ),
        (
            "(SW|HW)-(REQ|TEST)-\\d{3}$",
            &["SW-REQ-001", "HW-TEST-999"],
            &["SW-REQ-01", "FW-REQ-001", "SW-REQ-0001"],
        ),
        ("a|b|", &["a", "b", "", "c"], &[]),
        ("(?:ab)+c", &["abc", "ababc"], &["c", "ab", "abab"]),
        (
            "(?P<area>[A-Z]+)_\\w+",
            &["SYS_a1", "SYS__"],
            &["SYS_", "sys_a"],
        ),
        ("a.c", &["abc", "a-c", "a\u{e9}c"], &["ac", "a\nc"]),
        ("[^-]+-x", &["ab-x", "\u{e9}-x"], &["-x", "ab"]),
        ("[]a]+$", &["]a]"], &["b"]),
        ("[a\\-z]+$", &["a-z"], &["b"]),
        ("[a-]+$", &["a-a"], &["b"]),
        ("\\.\\*\\+$", &[".*+"], &["abc"]),
        ("x{0}y", &["y"], &["xy"]),
        ("x{,2}y", &["y", "xy", "xxy"], &["xxxy"]),
        ("x{2,}y", &["xxy", "xxxxxy"], &["xy"]),
        ("a^b", &[], &["ab", "b"]),
        ("a$b", &[], &["ab", "a"]),
        ("\\S+\\s\\D\\W$", &["ab c-"], &["ab c1", "abc"]),
        ("", &["", "anything"], &[]),
    ];
    for (pattern, admitted, refused) in cases {
        for identifier in *admitted {
            assert_eq!(
                admits(pattern, identifier),
                Admission::Admitted,
                "{pattern:?} on {identifier:?}"
            );
        }
        for identifier in *refused {
            assert_eq!(
                admits(pattern, identifier),
                Admission::Refused,
                "{pattern:?} on {identifier:?}"
            );
        }
    }
}
#[test]
fn a_shorthand_class_is_decided_for_ascii_only() {
    // Python decides `\w`, `\d` and `\s` by Unicode properties: a non-ASCII character there is not guessed.
    assert_eq!(admits("^\\w+$", "gr\u{f6}\u{df}e"), Admission::Undecided);
    assert_eq!(admits("^[\\d_]+$", "1\u{661}"), Admission::Undecided);
    assert_eq!(admits("^[^\\s]+$", "a\u{a0}"), Admission::Undecided);
    // Where another branch matches for certain, the match is certain.
    assert_eq!(admits("\\w|.", "\u{f6}"), Admission::Admitted);
    // A class of ranges needs no property.
    assert_eq!(
        admits("^[a-z\u{df}-\u{ff}]+$", "gr\u{f6}\u{df}e"),
        Admission::Admitted
    );
}
#[test]
fn patterns_outside_the_subset_are_refused() {
    for pattern in [
        "a*?",
        "a+?",
        "a??",
        "a*+",
        "a**",
        "*a",
        "+",
        "?",
        "(?i)a",
        "(?=a)",
        "(?!a)",
        "(?<=a)b",
        "(?#c)",
        "(a)\\1",
        "\\bword",
        "\\Aa",
        "a\\Z",
        "\\n",
        "\\x41",
        "\\u0041",
        "\\N{DASH}",
        "a{",
        "a{x}",
        "{2}",
        "a{2,1}",
        "a{1001}",
        "[a",
        "[z-a]",
        "[a-\\d]",
        "[\\d-z]",
        "[[:alpha:]]",
        "(a",
        "a)",
        "(?P<1a>b)",
        "(?P=a)",
        "\\",
        "(?P<n>a)(?(n)b|c)",
    ] {
        let error = Pattern::parse(pattern)
            .err()
            .unwrap_or_else(|| panic!("{pattern:?} is read"));
        assert_eq!(
            (error.code, error.disposition),
            (
                "sphinx_needs_id_regex",
                regen_core::contracts::Disposition::InvalidInput
            ),
            "{pattern:?}"
        );
    }
}
#[test]
fn the_matcher_is_bounded() {
    // Length: 256 characters of pattern, 1024 of identifier.
    assert!(Pattern::parse(&"a".repeat(MAX_PATTERN)).is_ok());
    assert_eq!(
        Pattern::parse(&"a".repeat(MAX_PATTERN + 1))
            .unwrap_err()
            .code,
        "sphinx_needs_id_regex"
    );
    assert_eq!(admits("a*", &"a".repeat(MAX_SUBJECT)), Admission::Admitted);
    assert_eq!(
        admits("a*$", &"a".repeat(MAX_SUBJECT + 1)),
        Admission::Refused
    );
    // States: counted repetitions multiply, and a pattern that needs more than the bound is refused before it is built.
    assert_eq!(
        Pattern::parse("((a{50}){50}){50}").unwrap_err().code,
        "sphinx_needs_id_regex"
    );
    assert_eq!(
        Pattern::parse(&"(".repeat(40)).unwrap_err().code,
        "sphinx_needs_id_regex"
    );
    assert!(Pattern::parse("(a{20}){20}").is_ok());
    // Time: patterns on which a backtracking engine takes exponential steps answer at once.
    let started = std::time::Instant::now();
    assert_eq!(admits("(a*)*b", &"a".repeat(1000)), Admission::Refused);
    assert_eq!(
        admits("(a|aa)+$", &format!("{}b", "a".repeat(1000))),
        Admission::Refused
    );
    assert_eq!(admits("(x+x+)+y", &"x".repeat(1000)), Admission::Refused);
    assert_eq!(
        admits("(a?){40}a{40}", &"a".repeat(40)),
        Admission::Admitted
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}
