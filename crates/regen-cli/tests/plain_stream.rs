// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "csv")]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

type Test = Result<(), Box<dyn std::error::Error>>;

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_refusal(root: &Path, result: Output, exit: i32, diagnostic: &str) -> Test {
    assert_eq!(result.status.code(), Some(exit), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        report
            .get("installation")
            .and_then(serde_json::Value::as_str),
        Some("not_attempted")
    );
    assert_eq!(
        report.pointer("/provider_diagnostics/0/diagnostics/0/code"),
        Some(&serde_json::json!(diagnostic)),
        "{report}"
    );
    assert!(!root.join(".regen-stage-out.copies").exists());
    assert!(!root.join(".regen-recovery-out.json").exists());
    Ok(())
}

#[test]
fn a_late_stream_refusal_never_installs_a_prefix() -> Test {
    let root =
        Directory(std::env::temp_dir().join(format!("regen-late-row-{}", std::process::id())));
    fs::create_dir(&root.0)?;
    for (from, to, start, row, last, exit, diagnostic) in [
        (
            "tsv",
            "csv",
            "a\tb\n",
            "one,two\tthree\n",
            "one,two\n",
            2,
            "csv_width",
        ),
        (
            "csv",
            "jsonl",
            "a,b\n",
            "one,two\n",
            "\"unclosed",
            2,
            "csv_unterminated",
        ),
        (
            "csv",
            "jsonl",
            "a,b\n",
            "one,two\n",
            "one,two,three\n",
            2,
            "csv_width",
        ),
        (
            "jsonl",
            "csv",
            "",
            "{\"a\":\"one\"}\n",
            "{\"a\":",
            2,
            "json_syntax",
        ),
        (
            "jsonl",
            "csv",
            "",
            "{\"a\":\"one\"}\n",
            "{\"b\":\"two\"}\n",
            3,
            "csv_columns",
        ),
        (
            "jsonl",
            "csv",
            "",
            "{\"a\":\"one\"}\n",
            "{\"a\":\"one\",\"a\":\"two\"}\n",
            2,
            "duplicate_key",
        ),
    ] {
        let input = root.0.join("source");
        let run = || {
            Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(&root.0)
                .args([
                    "convert",
                    "--from",
                    from,
                    "--to",
                    to,
                    "--input",
                    "source",
                    "--output",
                    "out",
                    "--destination",
                    "product",
                    "--evidence",
                    "none",
                    "--json",
                ])
                .output()
        };
        let out = root.0.join("out");
        let product = out.join("product");
        let bad = format!("{start}{}{last}", row.repeat(32_768));
        fs::write(&input, &bad)?;
        assert_refusal(&root.0, run()?, exit, diagnostic)?;
        assert!(!out.exists());
        fs::write(&input, format!("{start}{row}"))?;
        let good = run()?;
        assert!(good.status.success(), "{good:?}");
        let old = fs::read(&product)?;
        fs::write(&input, bad)?;
        assert_refusal(&root.0, run()?, exit, diagnostic)?;
        assert_eq!(fs::read(&product)?, old);
        assert_eq!(fs::read_dir(&out)?.count(), 1);
        fs::remove_dir_all(out)?;
    }
    Ok(())
}

#[test]
fn a_retained_recovery_journal_keeps_operator_guidance() -> Test {
    let root =
        Directory(std::env::temp_dir().join(format!("regen-recovery-{}", std::process::id())));
    fs::create_dir(&root.0)?;
    fs::write(root.0.join("source"), b"name\nAda\n")?;
    fs::write(root.0.join(".regen-recovery-out.json"), b"{}")?;
    let result = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&root.0)
        .args([
            "convert",
            "--from",
            "csv",
            "--to",
            "jsonl",
            "--input",
            "source",
            "--output",
            "out",
            "--destination",
            "product",
            "--evidence",
            "none",
            "--json",
        ])
        .output()?;
    assert_eq!(result.status.code(), Some(8), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        report
            .pointer("/diagnostics/0/code")
            .and_then(serde_json::Value::as_str),
        Some("recovery_required"),
        "{report}"
    );
    assert_eq!(
        report
            .pointer("/next/action")
            .and_then(serde_json::Value::as_str),
        Some("needs_operator"),
        "{report}"
    );
    assert_eq!(
        report
            .pointer("/next/command")
            .and_then(serde_json::Value::as_str),
        Some(r#"regen recover --root "." --output "out" --action observe --json"#),
        "{report}"
    );
    Ok(())
}
