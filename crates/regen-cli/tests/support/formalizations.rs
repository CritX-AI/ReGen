// SPDX-License-Identifier: Apache-2.0
use super::{Directory, Output, Value, json, success};
use std::path::Path;

const LEAN: &str = "source:line\tkind\tdeclaration\tresult\taxioms\nModel/Bound.lean:12\ttheorem\tBounds.narrow\tchecked\tpropext\nModel/Bound.lean:21\t\texample\tchecked\t-\n";
const KANI: &str = "workspace\tjob\tharness\tproperty\tdomain\tunwind\tcovers_satisfied\tresult\nkani\tbudget\tkernel::proof::bounded\tNarrowing preserves bounds.\tu8\t5\t2\tproved\nwire-root\tbudget-root\tkernel::proof::bounded\tNarrowing preserves bounds.\tu8\t5\t2\tproved\n";
const AGREEMENT: &str =
    "kind\tcases\tdisagreements\tenumerated_domain\nbudget\t256\t0\tu8 values\n";

fn fixture() -> (Directory, Value) {
    let dir = Directory::new();
    dir.write("lean.tsv", LEAN.as_bytes());
    dir.write("kani.tsv", KANI.as_bytes());
    dir.write("agreement.tsv", AGREEMENT.as_bytes());
    dir.write("case.json",br#"{"format":"critx.assurance-case/2","nodes":[
        {"id":"G1"},{"id":"Sn1","evidence":{"path":"kernel.rs"}},{"id":"C1","cites":[{"path":"kernel.rs"}]}],
        "links":[{"kind":"supported_by","from":"G1","to":"Sn1"},{"kind":"in_context_of","from":"G1","to":"C1"}]}"#);
    dir.write("requirements.md","### FND-01 — Bounds\n\n| ID | Shall | Acceptance | Strength |\n| --- | --- | --- | --- |\n| FND-01 | Bound the value. | All values. | V4 |\n| FND-02 | Compare. | All pairs. | V3 |\n".as_bytes());
    dir.write(
        "kernel.rs",
        br##"//! Implements: FND-01
//! Lean: Model.Bound
//! Modelled: Unsigned values.
//! Not modelled: Timing.
mod proof {
// Narrowing cannot increase the ceiling.
/// Verifies: FND-01
#[kani::proof]
#[kani::unwind(5)]
fn bounded() {
    // kani::cover!(false);
    let _ = r#" } kani::cover!(false); "#;
    if true { kani::cover!(true); }
    kani::cover!(false);
}
}
/// The empty input stays empty.
#[kani::proof]
fn empty() {}
"##,
    );
    dir.write("tests.rs",b"/// Compare the finite tables.\n/// Verifies: FND-02\n#[test]\nfn compare() {}\n#[test]\nfn other() {}\n");
    dir.write(
        "Bound.lean",
        r#"/- Upper bounds.

Modelled: Unsigned values.
Not modelled: Timing.
-/
import Std
namespace Bounds
/-- The ceiling. -/
structure Bound where
  val : Nat
/-- Reducing a bound preserves admission. -/
theorem narrow (x y : Nat)
    (h : x ≤ y) (height : Nat) (ok : y ≤ height) :
    x ≤ y ∧ x ≠ y → x < y := by
  omega
/-- The two branches agree. -/
theorem same (x : Nat) :
    let b := { val := x : Bound }
    (match b.val with | 0 => 0 | n => n) = x := by
  cases x <;> rfl
example : 0 = 0 := rfl
end Bounds
"#
        .as_bytes(),
    );
    let spec = json!({
        "format":"regen.formalization-spec/1","id":"bounds","title":"Bounds",
        "lean_tsv":"lean.tsv","kani_tsv":"kani.tsv","agreement_tsv":"agreement.tsv",
        "requirements_md":"requirements.md","assurance_case_json":"case.json",
        "source_links":{"kernel.rs":"kernel.md"},
        "units":[
            {"id":"FM-01","title":"Upper bounds and narrow limits","layer":"Kernel","summary":"A bound limits admission.",
             "lean_modules":["Bound.lean"],"rust_sources":[{"path":"kernel.rs","kani_prefixes":["kernel::"]}],
             "invariants_math":[r"\forall x \in \mathbb{N}, x \le x"],"requirements":["FND-01"],
             "composes_with":[{"to":"FM-02","label":"unsigned ceiling","rationale":"Bounds the enumeration."}]},
            {"id":"FM-02","title":"Agreement","layer":"Tests","summary":"Both implementations use the same domain.",
             "agreement_kinds":["budget"],"rust_sources":[{"path":"tests.rs","agreement_tests":["*"]}]}
        ]
    });
    dir.write("spec.json", spec.to_string().as_bytes());
    (dir, spec)
}

fn run(dir: &Directory) -> Output {
    run_paths(dir, "spec.json", "out")
}

fn run_paths(dir: &Directory, spec: &str, output: &str) -> Output {
    dir.run(
        "formalizations",
        &[
            "--root", ".", "--spec", spec, "--output", output, "--format", "json",
        ],
    )
}

#[test]
fn formalizations_join_declarations_workspace_verdicts_and_trace_links()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, _) = fixture();
    let report = success(run(&dir));
    assert_eq!(
        report.pointer("/summary").ok_or("missing /summary")?,
        &json!({"units":2,"lean_theorems":2,"conformance_cases":256,"kani_harnesses":2,"kani_selections":2,"agreement_suites":2})
    );
    let outputs = dir.files("out");
    let file = |name: &str| outputs.get(name).ok_or("missing formalization output");
    let data: Value = serde_json::from_slice(file("formalizations-data.json")?)?;
    assert_eq!(
        data.pointer("/format").ok_or("missing /format")?,
        "regen.formalizations/1"
    );
    assert_eq!(
        data.pointer("/summary").ok_or("missing /summary")?,
        report.pointer("/summary").ok_or("missing /summary")?
    );
    let unit = data.pointer("/units/0").ok_or("missing /units/0")?;
    assert_eq!(
        unit.pointer("/gsn_nodes").ok_or("missing /gsn_nodes")?,
        &json!(["C1", "G1", "Sn1"])
    );
    assert_eq!(
        unit.pointer("/traced_requirements/FND-01/title")
            .ok_or("missing /traced_requirements/FND-01/title")?,
        "Bounds"
    );
    assert_eq!(
        unit.pointer("/traced_requirements/FND-01/strength")
            .ok_or("missing /traced_requirements/FND-01/strength")?,
        "V4"
    );
    let lean = unit.pointer("/lean/0").ok_or("missing /lean/0")?;
    assert_eq!(
        lean.pointer("/summary").ok_or("missing /summary")?,
        "Upper bounds."
    );
    assert_eq!(
        lean.pointer("/imports").ok_or("missing /imports")?,
        &json!(["Std"])
    );
    assert_eq!(
        lean.pointer("/namespaces").ok_or("missing /namespaces")?,
        &json!(["Bounds"])
    );
    assert_eq!(
        lean.pointer("/declarations/0/meaning")
            .ok_or("missing /declarations/0/meaning")?,
        "The ceiling."
    );
    assert_eq!(
        lean.pointer("/declarations/1/evidence/axioms")
            .ok_or("missing /declarations/1/evidence/axioms")?,
        "propext"
    );
    assert_eq!(
        lean.pointer("/declarations/1/proposition_math")
            .ok_or("missing /declarations/1/proposition_math")?,
        r"(x \le y) \implies (y \le \operatorname{height}) \implies x \le y \land x \neq y \implies x < y"
    );
    let complex = lean
        .pointer("/declarations/2/proposition_math")
        .ok_or("missing /declarations/2/proposition_math")?
        .as_str()
        .ok_or("missing math")?;
    assert!(!complex.contains('|') && complex.contains(r"\mid") && complex.contains(r"\{"));
    regen_render::mathml::render_inline(complex)?;
    let h = unit
        .pointer("/rust/0/harnesses/0")
        .ok_or("missing /rust/0/harnesses/0")?;
    assert_eq!(
        h.pointer("/doc").ok_or("missing /doc")?,
        "Narrowing cannot increase the ceiling."
    );
    assert_eq!(
        h.pointer("/cover_invocations")
            .ok_or("missing /cover_invocations")?,
        2
    );
    assert_eq!(
        h.pointer("/satisfied_covers")
            .ok_or("missing /satisfied_covers")?,
        4
    );
    assert_eq!(h.pointer("/unwind").ok_or("missing /unwind")?, 5);
    assert_eq!(
        h.pointer("/verifies").ok_or("missing /verifies")?,
        &json!(["FND-01"])
    );
    assert_eq!(
        data.pointer("/units/1/rust/0/tests/0/line")
            .ok_or("missing /units/1/rust/0/tests/0/line")?,
        4
    );
    assert_eq!(
        data.pointer("/units/1/traced_requirements/FND-02/shall")
            .ok_or("missing /units/1/traced_requirements/FND-02/shall")?,
        "Compare."
    );
    let book = file("composition.diagram.json")?;
    let parsed = regen_render::diagram::decode(
        book,
        &regen_core::contracts::Limits::bounded(),
        &regen_core::NeverCancel,
    )?;
    assert!(!parsed.is_interactive());
    assert_eq!(parsed.id, "bounds-composition");
    let md = std::str::from_utf8(file("formalizations.md")?)?;
    assert!(md.contains(std::str::from_utf8(book)?));
    assert!(md.contains("<details>\n<summary>Verified properties"));
    assert!(md.contains("kani, wire-root | 4 | proved") && md.contains("(kernel.md)"));
    assert!(
        md.contains("The empty input stays empty.") && md.contains("Compare the finite tables.")
    );
    assert_eq!(md.matches("Unsigned values.").count(), 1);
    assert!(md.contains(r"$$\forall x \in \mathbb{N}, x \le x$$"));
    let rerun = success(run(&dir));
    assert_eq!(report.pointer("/installation/outcome"), Some(&json!("new")));
    assert_eq!(
        rerun.pointer("/installation/outcome"),
        Some(&json!("unchanged"))
    );
    for field in ["format", "id", "summary", "output", "files"] {
        assert_eq!(rerun.get(field), report.get(field));
    }
    assert_eq!(dir.files("out"), outputs);
    Ok(())
}

fn refused(dir: &Directory, reason: &str) {
    let output = run(dir);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let message = String::from_utf8_lossy(&output.stdout);
    assert!(message.contains(reason), "{message}");
}

#[test]
fn formalizations_preserve_input_and_installation_exit_codes()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, spec) = fixture();
    let check = |code, disposition: &str| -> Result<(), Box<dyn std::error::Error>> {
        let output = run(&dir);
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(report.get("disposition"), Some(&json!(disposition)));
        assert_eq!(report.get("installation"), Some(&json!("not_attempted")));
        Ok(())
    };
    dir.write("spec.json", b"{}");
    check(2, "invalid_input")?;
    std::fs::File::create(dir.0.join("spec.json"))?.set_len((8 << 20) + 1)?;
    check(5, "limit_exceeded")?;
    std::fs::remove_file(dir.0.join("spec.json"))?;
    check(7, "provider_error")?;
    assert!(!dir.0.join("out").exists());

    dir.write("spec.json", spec.to_string().as_bytes());
    let installed = success(run(&dir));
    assert_eq!(
        installed.pointer("/installation/cleanup_pending"),
        Some(&json!(false))
    );
    let retained = dir.files("out");
    let journal = ".regen-recovery-out.json";
    dir.write(journal, b"existing recovery state");
    let output = run(&dir);
    assert_eq!(output.status.code(), Some(8), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report.pointer("/installation/outcome"), Some(&json!("old")));
    assert_eq!(
        report.get("installation_initial"),
        report.get("installation")
    );
    assert_eq!(
        report.pointer("/next/command"),
        Some(&json!(
            r#"regen recover --root "." --output "out" --action observe --json"#
        ))
    );
    let output = dir.run(
        "formalizations",
        &["--root", ".", "--spec", "spec.json", "--output", "out"],
    );
    assert_eq!(output.status.code(), Some(8));
    assert!(String::from_utf8_lossy(&output.stdout).contains("regen recover"));
    assert_eq!(dir.files("out"), retained);
    assert_eq!(
        std::fs::read(dir.0.join(journal))?,
        b"existing recovery state"
    );
    Ok(())
}

#[test]
fn formalizations_resolve_nested_absolute_paths_beneath_the_root()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, _) = fixture();
    std::fs::create_dir(dir.0.join("sub"))?;
    std::fs::rename(dir.0.join("spec.json"), dir.0.join("sub/spec.json"))?;
    // Exercise a different spelling of the root even when the temp directory is canonical.
    #[cfg(unix)]
    let (_aliases, root) = {
        let aliases = Directory::new();
        let alias = aliases.0.join("alias");
        std::os::unix::fs::symlink(&dir.0, &alias)?;
        (aliases, alias)
    };
    #[cfg(not(unix))]
    let root = &dir.0;
    let sub = root.join("sub");
    let source = sub.join("spec.json");
    let source = source.to_str().ok_or("spec path")?;
    let output = sub.join("generated");
    let output = output.to_str().ok_or("output path")?;
    let report = success(run_paths(&dir, source, output));
    assert_eq!(report.pointer("/installation/outcome"), Some(&json!("new")));
    assert!(dir.files("sub/generated").contains_key("formalizations.md"));
    let overlap = run_paths(&dir, source, sub.to_str().ok_or("source directory")?);
    assert_eq!(overlap.status.code(), Some(2), "{overlap:?}");
    let error: Value = serde_json::from_slice(&overlap.stdout)?;
    assert_eq!(
        error.pointer("/diagnostics/0/code"),
        Some(&json!("input_output_overlap"))
    );
    Ok(())
}

#[test]
fn formalizations_refuse_absolute_parent_steps_and_links() -> Result<(), Box<dyn std::error::Error>>
{
    let (dir, _) = fixture();
    let check =
        |source: &Path, output: &Path, code: &str| -> Result<(), Box<dyn std::error::Error>> {
            let refused = run_paths(
                &dir,
                source.to_str().ok_or("spec path")?,
                output.to_str().ok_or("output path")?,
            );
            assert_eq!(refused.status.code(), Some(2), "{refused:?}");
            let error: Value = serde_json::from_slice(&refused.stdout)?;
            assert_eq!(error.pointer("/diagnostics/0/code"), Some(&json!(code)));
            Ok(())
        };
    let spec = dir.0.join("spec.json");
    let out = dir.0.join("out");
    let sub = dir.0.join("sub");
    std::fs::create_dir(&sub)?;
    check(&sub.join("../spec.json"), &out, "formalizations")?;
    check(&spec, &sub.join("../out"), "formalizations")?;
    #[cfg(unix)]
    {
        let alias = dir.0.join("alias.json");
        std::os::unix::fs::symlink("spec.json", &alias)?;
        check(&alias, &out, "symlink")?;
        let external = Directory::new();
        let link = dir.0.join("link");
        std::os::unix::fs::symlink(&external.0, &link)?;
        check(&spec, &link.join("out"), "symlink")?;
        assert!(!external.0.join("out").exists());
    }
    assert!(!out.exists());
    Ok(())
}

#[test]
fn formalizations_install_outside_a_read_only_source_tree() -> Result<(), Box<dyn std::error::Error>>
{
    let (dir, _) = fixture();
    let output = Directory::new();
    let run_to = |path: &str| run_paths(&dir, "spec.json", path);
    let before = dir.files(".");
    let path = output.0.join("generated");
    success(run_to(path.to_str().ok_or("output path")?));
    assert_eq!(output.files("generated").len(), 3);
    let overlap = dir.0.join("kernel.rs");
    assert_eq!(
        run_to(overlap.to_str().ok_or("source path")?).status.code(),
        Some(2)
    );
    output.write(".regen-recovery-generated.json", b"existing recovery state");
    let failed = run_to(path.to_str().ok_or("output path")?);
    assert_eq!(failed.status.code(), Some(8));
    let report: Value = serde_json::from_slice(&failed.stdout)?;
    assert_eq!(
        report.pointer("/next/command"),
        Some(&json!(format!(
            r#"regen recover --root {:?} --output "generated" --action observe --json"#,
            output.0
        )))
    );
    assert_eq!(dir.files("."), before);
    Ok(())
}

#[test]
fn formalizations_partition_shared_proofs_and_check_the_union()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write(
        "shared.rs",
        br"
mod left {
    #[kani::proof] fn check() {}
}
mod right {
    #[kani::proof] fn check() {}
}
#[kani::proof] fn bounded() {}
#[kani::proof] fn empty() {}
#[kani::proof] fn scale_integer() {}
#[kani::proof] fn check() {}
",
    );
    dir.write(
        "kani.tsv",
        b"harness\tresult\nshared::left::check\tproved\n",
    );
    let mut spec = json!({
        "format":"regen.formalization-spec/1","id":"shared","title":"Shared proofs",
        "require_complete_coverage":true,"kani_tsv":"kani.tsv",
        "units":[
            {"id":"FM-01","title":"Left","layer":"Kernel","summary":"Left checks.",
             "rust_sources":[{"path":"shared.rs","kani_harnesses":["shared::left::check","bounded"]}]},
            {"id":"FM-02","title":"Right","layer":"Kernel","summary":"Right checks.",
             "rust_sources":[{"path":"shared.rs","kani_prefixes":["right::","scale_"],"kani_harnesses":["::empty","shared::check"]}]}
        ]
    });
    let write = |spec: &Value| dir.write("spec.json", spec.to_string().as_bytes());
    write(&spec);
    let report = success(run(&dir));
    assert_eq!(report.pointer("/summary/kani_harnesses"), Some(&json!(6)));
    let retained = dir.files("out");
    let data: Value =
        serde_json::from_slice(retained.get("formalizations-data.json").ok_or("no data")?)?;
    assert_eq!(
        data.pointer("/units/0/rust/0/harnesses/0/selections/0/result"),
        Some(&json!("proved"))
    );
    for (i, expected) in [
        (0, vec![("check", 3), ("bounded", 8)]),
        (
            1,
            vec![
                ("check", 6),
                ("empty", 9),
                ("scale_integer", 10),
                ("check", 11),
            ],
        ),
    ] {
        let proofs = data
            .pointer(&format!("/units/{i}/rust/0/harnesses"))
            .and_then(Value::as_array)
            .ok_or("no harnesses")?;
        let found: Vec<_> = proofs
            .iter()
            .filter_map(|h| Some((h.get("name")?.as_str()?, h.get("line")?.as_u64()?)))
            .collect();
        assert_eq!(found, expected);
    }

    *spec
        .pointer_mut("/units/1/rust_sources/0/kani_harnesses")
        .ok_or("selector")? = json!(["shared::check"]);
    write(&spec);
    refused(&dir, "unclaimed #[kani::proof] function empty");
    assert_eq!(dir.files("out"), retained);
    *spec
        .get_mut("require_complete_coverage")
        .ok_or("coverage")? = json!(false);
    write(&spec);
    assert_eq!(
        success(run(&dir)).pointer("/summary/kani_harnesses"),
        Some(&json!(5))
    );
    *spec
        .pointer_mut("/units/1/rust_sources/0/kani_harnesses")
        .ok_or("selector")? = json!(["emty"]);
    write(&spec);
    refused(&dir, "no Kani harness or job matches emty");
    Ok(())
}

#[test]
fn formalizations_count_tsv_claims_in_shared_file_coverage()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write("kani.tsv", b"harness\tresult\nshared::b\tproved\n");
    let local = json!({"path":"shared.rs","include_in_file_kani":true,"kani_harnesses":["a"]});
    let recorded =
        json!({"path":"shared.rs","include_in_file_kani":false,"kani_harnesses":["shared::b"]});
    let write = |first: &Value, second: &Value| {
        let spec = json!({
            "format":"regen.formalization-spec/1","id":"shared","title":"Shared proofs",
            "require_complete_coverage":true,"kani_tsv":"kani.tsv",
            "units":[
                {"id":"FM-01","title":"First","layer":"Kernel","summary":"First checks.",
                 "rust_sources":[first]},
                {"id":"FM-02","title":"Second","layer":"Kernel","summary":"Second checks.",
                 "rust_sources":[second]}
            ]
        });
        dir.write("spec.json", spec.to_string().as_bytes());
    };
    let proofs = "#[kani::proof] fn a() {}\n#[kani::proof] fn b() {}\n";
    for (first, second, tsv_unit) in [(&local, &recorded, 1), (&recorded, &local, 0)] {
        dir.write("shared.rs", proofs.as_bytes());
        write(first, second);
        let report = success(run(&dir));
        assert_eq!(report.pointer("/summary/kani_harnesses"), Some(&json!(2)));
        let retained = dir.files("out");
        let data: Value =
            serde_json::from_slice(retained.get("formalizations-data.json").ok_or("no data")?)?;
        let proof = data
            .pointer(&format!("/units/{tsv_unit}/rust/0/harnesses/0"))
            .ok_or("missing selected proof")?;
        assert_eq!(proof.get("line"), Some(&json!(2)));
        assert_eq!(
            proof.pointer("/selections/0/result"),
            Some(&json!("proved"))
        );

        dir.write(
            "shared.rs",
            format!("{proofs}#[kani::proof] fn c() {{}}\n").as_bytes(),
        );
        refused(&dir, "unclaimed #[kani::proof] function c");
        assert_eq!(dir.files("out"), retained);
    }

    write(
        &recorded,
        &json!({"path":"shared.rs","include_in_file_kani":false}),
    );
    assert_eq!(
        success(run(&dir)).pointer("/summary/kani_harnesses"),
        Some(&json!(1))
    );
    Ok(())
}

#[test]
fn formalizations_keep_external_rows_separate_from_local_proofs()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write(
        "shared.rs",
        b"#[kani::proof] fn unreported() {}\n#[kani::proof] fn covered() {}\n",
    );
    dir.write("kani.tsv", b"harness\tresult\nexternal::check\tproved\n");
    let write = |recorded: &[&str], local: &[&str]| {
        let spec = json!({
            "format":"regen.formalization-spec/1","id":"shared","title":"Shared proofs",
            "require_complete_coverage":true,"kani_tsv":"kani.tsv",
            "units":[
                {"id":"FM-01","title":"External","layer":"Kernel","summary":"Recorded checks.",
                 "rust_sources":[{"path":"shared.rs","include_in_file_kani":false,"kani_harnesses":recorded}]},
                {"id":"FM-02","title":"Local","layer":"Kernel","summary":"Local checks.",
                 "rust_sources":[{"path":"shared.rs","include_in_file_kani":true,"kani_harnesses":local}]}
            ]
        });
        dir.write("spec.json", spec.to_string().as_bytes());
    };
    write(&["external::check"], &["covered", "unreported"]);
    success(run(&dir));
    let retained = dir.files("out");
    let data: Value =
        serde_json::from_slice(retained.get("formalizations-data.json").ok_or("no data")?)?;
    let row = data
        .pointer("/units/0/rust/0/harnesses/0")
        .ok_or("missing external harness")?;
    assert_eq!(row.get("name"), Some(&json!("external::check")));
    assert_eq!(row.get("line"), Some(&Value::Null));

    write(&["external::check"], &["covered"]);
    refused(&dir, "unclaimed #[kani::proof] function unreported");
    write(
        &["external::check", "unreported"],
        &["covered", "unreported"],
    );
    refused(&dir, "no Kani harness or job matches unreported");
    assert_eq!(dir.files("out"), retained);
    Ok(())
}

#[test]
fn formalizations_refuse_ambiguous_crate_and_inline_module_paths() -> std::io::Result<()> {
    let dir = Directory::new();
    dir.write("Cargo.toml", b"[package]\nname = \"my-crate\"\n");
    std::fs::create_dir(dir.0.join("src"))?;
    dir.write(
        "src/lib.rs",
        b"#[kani::proof] fn check() {}\nmod my_crate { #[kani::proof] fn check() {} }\n",
    );
    dir.write("kani.tsv", b"harness\tresult\nmy_crate::check\tproved\n");
    let spec = json!({
        "format":"regen.formalization-spec/1","id":"checks","title":"Checks",
        "require_complete_coverage":false,"kani_tsv":"kani.tsv",
        "units":[
            {"id":"FM-01","title":"Checks","layer":"Kernel","summary":"Recorded checks.",
             "rust_sources":[{"path":"src/lib.rs","kani_harnesses":["my_crate::check"]}]}
        ]
    });
    dir.write("spec.json", spec.to_string().as_bytes());
    refused(&dir, "disambiguate Kani harness my_crate::check");
    Ok(())
}

#[test]
fn formalizations_disambiguate_root_and_inline_proofs() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write("Cargo.toml", b"[package]\nname = 'my-crate'\n");
    for (path, inner, outer_name, inner_name) in [
        ("src/lib.rs", "left", "my_crate::check", "left::check"),
        ("src/foo.rs", "foo", "foo::check", "foo::foo::check"),
        (
            "crates/my-crate/src/mod.rs",
            "left",
            "my_crate::check",
            "left::check",
        ),
    ] {
        std::fs::create_dir_all(dir.0.join(path).parent().ok_or("source directory")?)?;
        dir.write(
            path,
            format!(
                "#[kani::proof] fn check() {{}}\nmod {inner} {{ #[kani::proof] fn check() {{}} }}\n"
            )
            .as_bytes(),
        );
        dir.write(
            "kani.tsv",
            format!("job\tharness\nouter\t{outer_name}\ninner\tmy_crate::{inner_name}\n")
                .as_bytes(),
        );
        let mut spec = json!({
            "format":"regen.formalization-spec/1","id":"checks","title":"Checks","kani_tsv":"kani.tsv",
            "units":[
                {"id":"FM-01","title":"Outer","layer":"Kernel","summary":"File scope.",
                 "rust_sources":[{"path":path,"kani_harnesses":[outer_name]}]},
                {"id":"FM-02","title":"Inner","layer":"Kernel","summary":"Module scope.",
                 "rust_sources":[{"path":path,"kani_harnesses":[inner_name,"inner"]}]}
            ]
        });
        dir.write("spec.json", spec.to_string().as_bytes());
        success(run(&dir));
        let retained = dir.files("out");
        let data: Value =
            serde_json::from_slice(retained.get("formalizations-data.json").ok_or("no data")?)?;
        for (i, line, job) in [(0, 1, "outer"), (1, 2, "inner")] {
            let proofs = data
                .pointer(&format!("/units/{i}/rust/0/harnesses"))
                .and_then(Value::as_array)
                .ok_or("no harnesses")?;
            assert_eq!(proofs.len(), 1);
            let proof = proofs.first().ok_or("missing proof")?;
            assert_eq!(proof.get("line"), Some(&json!(line)));
            assert_eq!(proof.pointer("/selections/0/job"), Some(&json!(job)));
        }

        for (invalid, reason) in [
            (
                "missing_mod::check",
                "no Kani harness or job matches missing_mod::check",
            ),
            ("check", "disambiguate Kani harness check"),
        ] {
            *spec
                .pointer_mut("/units/1/rust_sources/0/kani_harnesses")
                .ok_or("selector")? = json!(["inner", invalid]);
            dir.write("spec.json", spec.to_string().as_bytes());
            refused(&dir, reason);
            assert_eq!(dir.files("out"), retained);
        }
    }
    Ok(())
}

#[test]
fn formalizations_match_explicit_jobs_and_unreported_local_proofs()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, mut spec) = fixture();
    *spec
        .pointer_mut("/units/0/rust_sources/0")
        .ok_or("source")? = json!({
        "path":"kernel.rs", "kani_harnesses":["budget","budget-root","proof::bounded","empty"]
    });
    dir.write("spec.json", spec.to_string().as_bytes());
    let report = success(run(&dir));
    assert_eq!(report.pointer("/summary/kani_harnesses"), Some(&json!(2)));
    assert_eq!(report.pointer("/summary/kani_selections"), Some(&json!(2)));
    dir.write("kani.tsv", KANI.replace("proof::", "typo::").as_bytes());
    refused(&dir, "no Kani declaration matches kernel::typo::bounded");
    Ok(())
}

#[test]
fn formalizations_refuse_unclaimed_rows_before_installing() {
    let (dir, _) = fixture();
    success(run(&dir));
    let retained = dir.files("out");
    for (name, original, extra, reason) in [
        (
            "lean.tsv",
            LEAN,
            "Other.lean:4\ttheorem\tmissing\tchecked\tNone\n",
            "unclaimed Lean theorem missing",
        ),
        (
            "kani.tsv",
            KANI,
            "kani\tother\tother::check\tProperty\tu8\t3\t0\tproved\n",
            "unclaimed Kani harness other::check",
        ),
        (
            "agreement.tsv",
            AGREEMENT,
            "new\t1\t0\tbool\n",
            "unclaimed agreement kind new",
        ),
        (
            "agreement.tsv",
            AGREEMENT,
            "bad\t1\t1\tbool\n",
            "resolve 1 disagreements",
        ),
    ] {
        dir.write(name, format!("{original}{extra}").as_bytes());
        refused(&dir, reason);
        assert_eq!(dir.files("out"), retained);
        dir.write(name, original.as_bytes());
    }
}

#[test]
fn formalizations_refuse_malformed_inputs() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, spec) = fixture();
    for (key, value, reason) in [
        (
            "invariants_math",
            json!([r"\unknown{a}"]),
            "unsupported math token",
        ),
        (
            "requirements",
            json!(["FND-99"]),
            "declare requirement FND-99",
        ),
        (
            "composes_with",
            json!([{"to":"FM-03","label":"limit","rationale":"Shared bound."}]),
            "declare the target FM-03",
        ),
        ("lean_modules", json!(["../Bound.lean"]), "root-relative"),
        ("extra", json!(42), "unknown field"),
        ("id", json!("FM-02"), "ascending order"),
    ] {
        let mut bad = spec.clone();
        bad.pointer_mut("/units/0")
            .and_then(Value::as_object_mut)
            .ok_or("missing unit")?
            .insert(key.into(), value);
        dir.write("spec.json", bad.to_string().as_bytes());
        refused(&dir, reason);
    }
    dir.write("spec.json", br#"{"source_links":{"x":"a","x":"b"}}"#);
    refused(&dir, "duplicate");
    assert!(!dir.0.join("out").exists());
    Ok(())
}

#[cfg(feature = "documentation")]
#[test]
fn formalizations_fragment_renders_in_a_guide() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, _) = fixture();
    let spec = dir.0.join("spec.json");
    let result = dir.run(
        "formalizations",
        &[
            "--root",
            ".",
            "--spec",
            spec.to_str().ok_or("spec path")?,
            "--output",
            "out",
        ],
    );
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).starts_with("Wrote out/formalizations.md"));
    dir.write("regen.project.json",br#"{"format":"regen.project/2","kind":"guide","config":"pages.json","resources":{},"input":null,"template":"agents.txt","output":"guide"}"#);
    dir.write("pages.json",br#"{"format":"regen.guide-selection/1","pages":[
        {"source":"index.md","title":"Bounds","slug":"","id":"bounds"},
        {"source":"kernel.md","title":"Kernel","slug":"kernel","id":"kernel"}],
        "supplementary_roots":[],"excluded_components":[],"includes":{"properties":{"source":"out/formalizations.md"}}}"#);
    dir.write(
        "index.md",
        b"# Bounds\n\n~~~regen-include\nproperties\n~~~\n",
    );
    dir.write("kernel.md", b"# Kernel\n\nUse $x_i$.\n");
    dir.write("agents.txt", b"Bounds on x_i\n");
    let result = dir.run("run", &["--root", "."]);
    assert!(result.status.success(), "{result:?}");
    let html = std::fs::read_to_string(dir.0.join("guide/index.html"))?;
    assert!(html.contains("rgd-static") && html.contains("guide-math-block"));
    assert!(
        html.contains("guide-disclosure")
            && html.contains("<mo>⇒</mo>")
            && html.contains("<mo>∣</mo>")
    );
    assert_eq!(
        std::fs::read_to_string(dir.0.join("guide/agents/all.txt"))?.trim(),
        "Bounds on x_i"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn formalizations_refuse_symlink_sources() -> std::io::Result<()> {
    let (dir, _) = fixture();
    std::fs::rename(dir.0.join("kernel.rs"), dir.0.join("source.rs"))?;
    std::os::unix::fs::symlink("source.rs", dir.0.join("kernel.rs"))?;
    refused(&dir, "kernel.rs");
    assert!(!dir.0.join("out").exists());
    Ok(())
}
