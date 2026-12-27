// SPDX-License-Identifier: MIT OR Apache-2.0

use latex_rust::{
    latex_to_svg, layout, layout_with_em_size_pt, layout_with_max_depth, parse, render_svg, Dim,
    MathFont, MathStyle, SvgOptions,
};

#[test]
fn fraction_width_is_derived_from_its_content() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let style = MathStyle::Text;

    let numerator_ast = parse("1").expect("numerator");
    let denominator_ast = parse("2").expect("denominator");
    let numerator = layout(&numerator_ast, &font, style.numerator()).expect("numerator layout");
    let denominator =
        layout(&denominator_ast, &font, style.denominator()).expect("denominator layout");
    // the content between two null delimiters, \nulldelimiterspace (1.2pt)
    // each, as TeX sets a fraction; at 10pt that is 0.12 em a side
    let null = Dim::ratio(12, 100);
    let expected_width = &(&numerator.width.max(&denominator.width) + &null) + &null;

    let ast = parse(r"\frac{1}{2}").expect("fraction");
    let fraction = layout(&ast, &font, style).expect("fraction layout");

    assert!(
        fraction.width.eq_dim(&expected_width),
        "fraction width was {}, expected {}",
        fraction.width.to_dec_string(),
        expected_width.to_dec_string()
    );

    let ten_pt =
        layout_with_em_size_pt(&ast, &font, style, &Dim::from_i64(10)).expect("10 pt fraction");

    let twenty_pt =
        layout_with_em_size_pt(&ast, &font, style, &Dim::from_i64(20)).expect("20 pt fraction");

    // the null delimiters are absolute: half the ems at twice the size
    assert!(ten_pt.width.eq_dim(&(&twenty_pt.width + &null)));
    assert!(ten_pt.height.eq_dim(&twenty_pt.height));
    assert!(ten_pt.depth.eq_dim(&twenty_pt.depth));
}

#[test]
fn svg_frontend_uses_the_renderer_em_size_for_delimiters() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let source = r"\left(\rule{0pt}{1.96em}\right)";
    let ast = parse(source).expect("delimited rule");

    let ten_pt = layout_with_em_size_pt(&ast, &font, MathStyle::Display, &Dim::from_i64(10))
        .expect("10 pt layout");

    let twenty_pt = layout_with_em_size_pt(&ast, &font, MathStyle::Display, &Dim::from_i64(20))
        .expect("20 pt layout");

    let mut options = SvgOptions::new();
    options.font_size_pt = Dim::from_i64(20);
    options.display = true;

    let expected = render_svg(&twenty_pt, &font, &options).expect("20 pt render");
    let ten_pt_render =
        render_svg(&ten_pt, &font, &options).expect("10 pt layout rendered at 20 pt");

    assert_ne!(
        expected, ten_pt_render,
        "fixture must distinguish the two physical em sizes"
    );

    let actual = latex_to_svg(source, &font, &options).expect("SVG frontend");

    assert_eq!(actual, expected);
}

#[test]
fn explicit_em_size_validation_and_max_depth_keep_compatible_defaults() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let ast = parse(r"\frac{1}{2}").expect("fraction");

    let default = layout(&ast, &font, MathStyle::Text).expect("default layout");
    let bounded = layout_with_max_depth(&ast, &font, MathStyle::Text, 64).expect("bounded layout");

    assert!(default.width.eq_dim(&bounded.width));
    assert!(default.height.eq_dim(&bounded.height));
    assert!(default.depth.eq_dim(&bounded.depth));

    assert!(layout_with_em_size_pt(&ast, &font, MathStyle::Text, &Dim::zero(),).is_err());

    assert!(layout_with_em_size_pt(&ast, &font, MathStyle::Text, &Dim::ratio(1, 0),).is_err());
}

// \binom and \genfrac set their delimiters in place of the fraction's null
// ones, sized by TeX's \delim1/\delim2; \left and \right put theirs
// around a fraction that keeps its null delimiters, sized to content.
// Widths are xelatex with STIX Two Math.
#[test]
fn binom_has_no_null_delimiters_inside_its_parentheses() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let width = |s: &str, style: MathStyle| {
        let ast = parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        layout(&ast, &font, style)
            .unwrap_or_else(|e| panic!("{s}: {e}"))
            .width
            .clone()
    };
    let tex = |s: &str, style: MathStyle, expect: &str| {
        let w = width(s, style);
        assert_eq!(w.to_dec_string(), expect, "{s} in {style:?}");
    };
    tex(r"\binom{n}{k}", MathStyle::Text, "1.2198");
    tex(r"\binom{n}{k}", MathStyle::Display, "1.603");
    tex(r"{n \choose k}", MathStyle::Text, "1.2198");
    tex(r"\tbinom{n}{k}", MathStyle::Display, "1.2198");
    tex(r"\dbinom{n}{k}", MathStyle::Text, "1.603");
    tex(r"\genfrac{(}{)}{0pt}{}{n}{k}", MathStyle::Text, "1.2198");
    tex(r"\genfrac{[}{]}{0pt}{}{n}{k}", MathStyle::Text, "1.1978");
    tex(r"\genfrac{}{)}{0pt}{}{n}{k}", MathStyle::Text, "0.9588");
    tex(r"\left(\frac{n}{k}\right)", MathStyle::Text, "1.5518");
    // a styled binom keeps its own delimiters, no null spaces inside
    let styled_binom = width(r"\mathbf{\binom{n}{k}}", MathStyle::Text);
    // bold numerator is wider; delimiters are the \delim2 pair either way
    assert_eq!(styled_binom.to_dec_string(), "1.2576");
}

#[test]
fn fractions_with_and_without_their_own_delimiters_round_trip() {
    for s in [
        r"\left(\frac{n}{k}\right)",
        r"\left[\frac{n}{k}\right]",
        r"\left.\frac{n}{k}\right)",
        r"\binom{n}{k}",
        r"\dbinom{n}{k}",
        r"\tbinom{n}{k}",
        r"\genfrac{[}{]}{0pt}{}{n}{k}",
        r"\genfrac{(}{)}{1pt}{0}{n}{k}",
        r"\genfrac{}{)}{}{}{n}{k}",
        r"\genfrac{\langle}{\rangle}{}{}{n}{k}",
        r"\genfrac{\{}{|}{}{}{n}{k}",
        r"\mathbf{\left(\frac{n}{k}\right)}",
    ] {
        let tree = parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        let printed = tree.to_latex();
        let again = parse(&printed).unwrap_or_else(|e| panic!("{s} printed {printed:?}: {e}"));
        assert_eq!(again, tree, "{s} printed {printed:?}");
    }
    assert_ne!(
        parse(r"\left(\frac{n}{k}\right)").expect("left"),
        parse(r"\binom{n}{k}").expect("binom")
    );
}
