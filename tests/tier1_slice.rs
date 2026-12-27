//! Tier-1 KaTeX/MathJax breadth: extensible arrows, accents, spacing,
//! fonts, atom wrappers, operators, colon relations, delimiter aliases.
//! Every input must parse, lay out, render, and round-trip to the same tree.

use latex_rust::{latex_to_svg, layout, parse, MathFont, MathStyle, SvgOptions};

fn check(input: &str) {
    let ast = parse(input).unwrap_or_else(|e| panic!("parse {input}: {e}"));
    let printed = ast.to_latex();
    let again = parse(&printed).unwrap_or_else(|e| panic!("reparse {input} -> {printed}: {e}"));
    assert_eq!(ast.gold(), again.gold(), "round trip {input} -> {printed}");
    assert_eq!(printed, again.to_latex(), "print stable {input}");
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let bx = layout(&ast, &font, MathStyle::Text).unwrap_or_else(|e| panic!("layout {input}: {e}"));
    assert!(
        !bx.width.is_zero() || !bx.height.is_zero(),
        "empty box {input}"
    );
    let svg = latex_to_svg(input, &font, &SvgOptions::new())
        .unwrap_or_else(|e| panic!("svg {input}: {e}"));
    assert!(svg.contains("<path"), "no glyph path {input}");
}

fn width(input: &str) -> latex_rust::Dim {
    let ast = parse(input).unwrap();
    let font = MathFont::stix_two_math().unwrap();
    layout(&ast, &font, MathStyle::Text).unwrap().width.clone()
}

#[test]
fn extensible_arrows() {
    for cmd in [
        "xmapsto",
        "xLeftarrow",
        "xRightarrow",
        "xleftrightarrow",
        "xLeftrightarrow",
        "xhookleftarrow",
        "xhookrightarrow",
        "xtwoheadleftarrow",
        "xtwoheadrightarrow",
        "xleftharpoonup",
        "xleftharpoondown",
        "xrightharpoonup",
        "xrightharpoondown",
        "xlongequal",
    ] {
        check(&format!(r"a\{cmd}{{f}}b"));
        check(&format!(r"a\{cmd}[g]{{f}}b"));
        // the arrow stretches to a long label
        let short = width(&format!(r"\{cmd}{{f}}"));
        let long = width(&format!(r"\{cmd}{{f+g+h+i+j}}"));
        assert!(
            long.cmp(&short)
                .is_some_and(|o| o == std::cmp::Ordering::Greater),
            "{cmd} does not stretch: {short} vs {long}"
        );
    }
}
