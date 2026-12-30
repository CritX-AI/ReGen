// SPDX-License-Identifier: Apache-2.0
//! Only these symbols may cross from math input into presentation elements.
use super::escape;

pub(super) fn large(name: &str) -> Option<&'static str> {
    Some(match name {
        r"\sum" => "∑",
        r"\prod" => "∏",
        r"\bigcup" => "⋃",
        r"\bigcap" => "⋂",
        r"\bigsqcup" => "⨆",
        r"\bigwedge" => "⋀",
        r"\bigvee" => "⋁",
        r"\min" => "min",
        r"\max" => "max",
        r"\inf" => "inf",
        r"\sup" => "sup",
        r"\gcd" => "gcd",
        _ => return None,
    })
}

pub(super) fn delimiter(name: &str) -> Option<&str> {
    Some(match name {
        "(" | ")" | "[" | "]" | "|" | "⟨" | "⟩" => name,
        r"\{" => "{",
        r"\}" => "}",
        r"\langle" => "⟨",
        r"\rangle" => "⟩",
        r"\lfloor" => "⌊",
        r"\rfloor" => "⌋",
        r"\lceil" => "⌈",
        r"\rceil" => "⌉",
        r"\lvert" | r"\rvert" => "|",
        r"\lVert" | r"\rVert" | r"\|" => "‖",
        _ => return None,
    })
}

fn spacing(name: &str) -> Option<&'static str> {
    Some(match name {
        r"\," => "0.167em",
        r"\;" => "0.278em",
        r"\:" => "0.222em",
        r"\!" => "-0.167em",
        r"\ " => "0.333em",
        r"\quad" => "1em",
        r"\qquad" => "2em",
        _ => return None,
    })
}

fn greek(name: &str) -> Option<char> {
    let name = name.strip_prefix('\\')?;
    let lower = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega";
    let upper = "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho Sigma Tau Upsilon Phi Chi Psi Omega";
    match name {
        "varepsilon" => Some('ε'),
        "varphi" => Some('φ'),
        "vartheta" => Some('ϑ'),
        _ => lower
            .split_ascii_whitespace()
            .zip("αβγδϵζηθικλμνξοπρστυϕχψω".chars())
            .chain(
                upper
                    .split_ascii_whitespace()
                    .zip("ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ".chars()),
            )
            .find_map(|(key, c)| (key == name).then_some(c)),
    }
}

fn operator(name: &str) -> Option<&str> {
    Some(match name {
        r"\forall" => "∀",
        r"\exists" => "∃",
        r"\nexists" => "∄",
        r"\land" | r"\wedge" => "∧",
        r"\lor" | r"\vee" => "∨",
        r"\neg" | r"\lnot" => "¬",
        r"\top" => "⊤",
        r"\bot" => "⊥",
        r"\implies" | r"\Rightarrow" => "⇒",
        r"\impliedby" | r"\Leftarrow" => "⇐",
        r"\iff" | r"\Leftrightarrow" => "⇔",
        r"\to" | r"\rightarrow" => "→",
        r"\leftarrow" => "←",
        r"\leftrightarrow" => "↔",
        r"\mapsto" => "↦",
        r"\hookrightarrow" => "↪",
        r"\in" => "∈",
        r"\notin" => "∉",
        r"\ni" => "∋",
        r"\subset" => "⊂",
        r"\subseteq" => "⊆",
        r"\supset" => "⊃",
        r"\supseteq" => "⊇",
        r"\cup" => "∪",
        r"\cap" => "∩",
        r"\sqcup" => "⊔",
        r"\sqcap" => "⊓",
        r"\sqsubseteq" => "⊑",
        r"\sqsupseteq" => "⊒",
        r"\setminus" => "∖",
        r"\emptyset" | r"\varnothing" => "∅",
        r"\le" | r"\leq" => "≤",
        r"\ge" | r"\geq" => "≥",
        r"\neq" | r"\ne" => "≠",
        r"\equiv" => "≡",
        r"\approx" => "≈",
        r"\sim" => "∼",
        r"\simeq" => "≃",
        r"\cong" => "≅",
        r"\prec" => "≺",
        r"\preceq" => "⪯",
        r"\succ" => "≻",
        r"\succeq" => "⪰",
        r"\ll" => "≪",
        r"\gg" => "≫",
        r"\cdot" => "⋅",
        r"\times" => "×",
        r"\div" => "÷",
        r"\pm" => "±",
        r"\mp" => "∓",
        r"\oplus" => "⊕",
        r"\ominus" => "⊖",
        r"\otimes" => "⊗",
        r"\mid" => "∣",
        r"\nmid" => "∤",
        r"\parallel" => "∥",
        r"\perp" => "⊥",
        r"\vdash" => "⊢",
        r"\models" => "⊨",
        r"\dots" | r"\ldots" => "…",
        r"\cdots" => "⋯",
        r"\colon" => ":",
        r"\_" => "_",
        r"\%" => "%",
        r"\&" => "&",
        r"\#" => "#",
        "-" => "−",
        _ if name.chars().count() == 1
            && "+*/=<>,;:!'∀∃∧∨¬⊤⊥≤≥≠≡∈∉⊆⊂∪∩⊔⊓→←↔⇒⇔↦×·".contains(name) =>
        {
            name
        }
        _ => return None,
    })
}

pub(super) fn render(value: &str) -> Option<String> {
    if value.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(format!("<mn>{value}</mn>"));
    }
    if value.starts_with(|c: char| c.is_ascii_alphabetic()) && value.len() > 1 {
        return Some(format!(r#"<mi mathvariant="normal">{value}</mi>"#));
    }
    if value.len() == 1 && value.starts_with(|c: char| c.is_ascii_alphabetic())
        || matches!(value, "ℕ" | "ℤ" | "𝔹" | "ℚ" | "ℝ")
    {
        return Some(format!("<mi>{value}</mi>"));
    }
    if let Some(c) = greek(value) {
        return Some(format!("<mi>{c}</mi>"));
    }
    if let Some(width) = spacing(value) {
        return Some(format!(r#"<mspace width="{width}"/>"#));
    }
    let symbol = large(value)
        .or_else(|| delimiter(value))
        .or_else(|| operator(value))?;
    Some(format!("<mo>{}</mo>", escape(symbol)))
}
