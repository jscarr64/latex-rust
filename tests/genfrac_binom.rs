// SPDX-License-Identifier: MIT OR Apache-2.0
//! `\genfrac` thickness/style arguments and `\binom` family: parsed,
//! validated, printed back, and laid out with/without the rule.

use latex_rust::{layout, parse, MathFont, MathStyle};

#[test]
fn genfrac_bracket_delimiters_parse() {
    // `{[}`/`{]}` must not unwrap inside \genfrac's delimiter arguments
    let tree = parse(r"\genfrac{[}{]}{0pt}{}{n}{k}").expect("genfrac brackets");
    let printed = tree.to_latex();
    assert_eq!(parse(&printed).expect("reparse"), tree);
    assert!(printed.contains(r"\genfrac {[}{]}{0pt}"), "{printed}");
}

#[test]
fn genfrac_thickness_and_style_round_trip() {
    for s in [
        r"\genfrac{(}{)}{0pt}{}{n}{k}",
        r"\genfrac{(}{)}{1pt}{}{n}{k}",
        r"\genfrac{(}{)}{0.5pt}{0}{n}{k}",
        r"\genfrac{(}{)}{}{1}{n}{k}",
        r"\genfrac{(}{)}{}{2}{n}{k}",
        r"\genfrac{(}{)}{}{3}{n}{k}",
        r"\genfrac{}{}{0pt}{}{n}{k}",
        r"\dbinom{n}{k}",
        r"\tbinom{n}{k}",
    ] {
        let tree = parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        let printed = tree.to_latex();
        let again = parse(&printed).unwrap_or_else(|e| panic!("{s} printed {printed:?}: {e}"));
        assert_eq!(again, tree, "{s} printed {printed:?}");
    }
}

#[test]
fn genfrac_bad_thickness_and_style_are_errors() {
    for s in [
        r"\genfrac{(}{)}{-1pt}{}{n}{k}",
        r"\genfrac{(}{)}{thick}{}{n}{k}",
        r"\genfrac{(}{)}{}{4}{n}{k}",
        r"\genfrac{(}{)}{}{x}{n}{k}",
    ] {
        assert!(parse(s).is_err(), "{s} must be a typed error");
    }
}

#[test]
fn binom_has_no_rule_and_genfrac_thickness_draws_one() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let svg = |s: &str| {
        let ast = parse(s).expect("parse");
        let bx = layout(&ast, &font, MathStyle::Text).expect("layout");
        latex_rust::render_svg(&bx, &font, &latex_rust::SvgOptions::new()).expect("svg")
    };
    // a rule renders as a filled rect; glyphs render as paths
    assert!(!svg(r"\binom{n}{k}").contains("<rect"), "binom drew a rule");
    assert!(svg(r"\frac{n}{k}").contains("<rect"), "frac lost its rule");
    assert!(
        svg(r"\genfrac{(}{)}{1pt}{}{n}{k}").contains("<rect"),
        "genfrac 1pt lost its rule"
    );
    assert!(
        !svg(r"\genfrac{(}{)}{0pt}{}{n}{k}").contains("<rect"),
        "genfrac 0pt drew a rule"
    );
}
