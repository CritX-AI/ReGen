// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn native_math_elements_and_script_order() -> Result<()> {
    assert_eq!(
        render_inline(r"\forall x \in \mathbb{N}, x^2_i \le \frac{1}{2.5}")?,
        "<math><mo>∀</mo><mi>x</mi><mo>∈</mo><mi>ℕ</mi><mo>,</mo><msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup><mo>≤</mo><mfrac><mn>1</mn><mn>2.5</mn></mfrac></math>"
    );
    assert_eq!(render_inline("x_i^2")?, render_inline("x^2_i")?);
    assert_eq!(
        render_inline("∀ x ∈ ℕ")?,
        render_inline(r"\forall x \in \mathbb{N}")?
    );
    assert_eq!(
        render_display(r"\sum_{i=1}^n \sqrt{x_i}")?,
        r#"<span class="guide-math-block"><math display="block"><munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><msqrt><msub><mi>x</mi><mi>i</mi></msub></msqrt></math></span>"#
    );
    assert!(render_inline(r"\sum_i^n")?.contains("<msubsup>"));
    assert_eq!(
        render_inline(r#"\text{a <b> & "c"} \&"#)?,
        "<math><mtext>a &lt;b&gt; &amp; &quot;c&quot;</mtext><mo>&amp;</mo></math>"
    );
    Ok(())
}

#[test]
fn fences_accents_names_and_tables() -> Result<()> {
    let body = render_display(
        r"\left.\begin{cases}\hat{\alpha} & x<2 \\ \mathbf{B} & x ≥ 2\end{cases}\right\rvert",
    )?;
    assert!(body.contains(r#"<mo>{</mo><mtable><mtr><mtd><mover accent="true"><mi>α</mi>"#));
    assert!(body.contains(r#"</mtr><mtr><mtd><mi mathvariant="bold">B</mi>"#));
    assert!(body.contains("</mtable></mrow><mo>|</mo>"));
    assert_eq!(
        render_inline(r"\begin{aligned}a &= b \\ c &= d\end{aligned}")?
            .matches("<mtd>")
            .count(),
        4
    );
    assert_eq!(
        render_inline(r"\operatorname{admit}")?,
        render_inline("admit")?
    );
    assert!(
        render_inline(r"\overset{\Omega}{\underset{\varphi}{x}}")?
            .contains("<mover><munder><mi>x</mi><mi>φ</mi></munder><mi>Ω</mi></mover>")
    );
    Ok(())
}

#[test]
fn malformed_expressions_report_byte_positions() {
    for (source, at) in [
        ("", 0),
        ("   ", 3),
        (r"ℕ \oops", 4),
        ("{x", 2),
        ("x}", 1),
        (r"\frac{x}", 8),
        ("x_", 2),
        ("^2", 0),
        ("x^1^2", 3),
        ("a\\", 1),
        ("x\0", 1),
        (r"\left(x", 7),
        (r"x\right)", 1),
        (r"\text{\oops}", 6),
        (r"\begin{cases}a\end{aligned}", 19),
    ] {
        assert_eq!(
            render_inline(source).err().map(|e| e.offset),
            Some(at),
            "{source:?}"
        );
    }
}

#[test]
fn byte_token_and_depth_limits_are_inclusive() -> Result<()> {
    render_inline(&"a".repeat(8192))?;
    assert!(render_inline(&"a".repeat(8193)).is_err());
    render_inline(&"+".repeat(1024))?;
    assert!(render_inline(&"+".repeat(1025)).is_err());
    let nested = |n| format!("{}x{}", "{".repeat(n), "}".repeat(n));
    render_inline(&nested(32))?;
    assert!(render_inline(&nested(33)).is_err());
    Ok(())
}
