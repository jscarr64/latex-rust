//! Dirac notation: `\bra`, `\ket`, `\braket`, `\Bra`, `\Ket`, `\Braket`.
//! Lowercase forms size to content; capital forms are fixed `\Big` size,
//! as in the braket package. Desugared to delimiters, so the canonical
//! print is the `\left … \right` / `\Bigl … \Bigr` form.

use latex_rust::{latex_to_svg, layout, parse, Dim, MathFont, MathStyle, SvgOptions};
use std::cmp::Ordering;

fn check(input: &str) {
    let ast = parse(input).unwrap_or_else(|e| panic!("parse {input}: {e}"));
    let printed = ast.to_latex();
    let again = parse(&printed).unwrap_or_else(|e| panic!("reparse {input} -> {printed}: {e}"));
    assert_eq!(ast.gold(), again.gold(), "round trip {input} -> {printed}");
    assert_eq!(printed, again.to_latex(), "print stable {input}");
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let bx = layout(&ast, &font, MathStyle::Text).unwrap_or_else(|e| panic!("layout {input}: {e}"));
    assert!(!bx.width.is_zero(), "empty box {input}");
    let svg = latex_to_svg(input, &font, &SvgOptions::new())
        .unwrap_or_else(|e| panic!("svg {input}: {e}"));
    assert!(svg.contains("<path"), "no glyph path {input}");
}

fn dims(input: &str) -> (Dim, Dim, Dim) {
    let ast = parse(input).unwrap();
    let font = MathFont::stix_two_math().unwrap();
    let bx = layout(&ast, &font, MathStyle::Text).unwrap();
    (bx.width.clone(), bx.height.clone(), bx.depth.clone())
}

#[test]
fn braket_family_parses_layouts_round_trips() {
    for input in [
        r"\bra{\psi}",
        r"\ket{\psi}",
        r"\braket{\phi|\psi}",
        r"\braket{\phi|H|\psi}",
        r"\Bra{\psi}",
        r"\Ket{\psi}",
        r"\Braket{\phi|\psi}",
        r"\ket{0}",
        r"\bra{a+b}",
        r"\ket{\frac{1}{2}}",
        r"\Braket{\frac{1}{2}|\frac{1}{3}}",
        r"\bra{\psi}\ket{\psi}",
        r"\ket{\psi}^2",
        r"\ket{\psi}_{\alpha}",
        r"H\ket{\psi}=E\ket{\psi}",
        r"\ket{}",
    ] {
        check(input);
    }
}

#[test]
fn braket_desugars_to_delimiters() {
    assert_eq!(
        parse(r"\bra{x}").unwrap().gold(),
        r#"(delim langle (atom Ord "x") |)"#
    );
    assert_eq!(
        parse(r"\ket{x}").unwrap().gold(),
        r#"(delim | (atom Ord "x") rangle)"#
    );
    assert_eq!(
        parse(r"\bra{x}").unwrap().to_latex(),
        r"\left \langle x\right |"
    );
    assert_eq!(
        parse(r"\ket{x}").unwrap().to_latex(),
        r"\left |x\right \rangle "
    );
}

#[test]
fn lowercase_sizes_to_content_capital_is_big() {
    // A tall body grows the lowercase delimiters.
    let (_, h_small, d_small) = dims(r"\ket{x}");
    let (_, h_tall, d_tall) = dims(r"\ket{\frac{1}{2}}");
    let span_small = &h_small + &d_small;
    let span_tall = &h_tall + &d_tall;
    assert_eq!(
        span_tall.cmp(&span_small),
        Some(Ordering::Greater),
        "ket delimiters do not grow: {span_small} vs {span_tall}"
    );
    // The capital form is taller than the lowercase form on small content.
    let (_, h_big, d_big) = dims(r"\Ket{x}");
    let span_big = &h_big + &d_big;
    assert_eq!(
        span_big.cmp(&span_small),
        Some(Ordering::Greater),
        "Ket is not bigger than ket: {span_small} vs {span_big}"
    );
}

#[test]
fn braket_is_builtin_for_macro_rules() {
    // Already defined: \newcommand must refuse, \renewcommand may replace.
    assert!(parse(r"\newcommand{\ket}[1]{#1}\ket{x}").is_err());
    check(r"\renewcommand{\ket}[1]{#1}\ket{x}");
}

#[test]
fn physics_package_forms_stay_errors() {
    // \ketbra / \dyad are physics-package commands, not braket: honest Err.
    assert!(parse(r"\ketbra{a}{b}").is_err());
    assert!(parse(r"\dyad{a}").is_err());
}
