//! Tier-1 KaTeX/MathJax breadth: extensible arrows, accents, spacing,
//! fonts, atom wrappers, operators, colon relations, delimiter aliases.
//! Every input must parse, lay out, render, and round-trip to the same tree.

use latex_rust::{
    latex_to_svg, layout, layout_with_numbering, parse, MathFont, MathStyle, NumberingState,
    SvgOptions,
};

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

#[test]
fn accents() {
    for cmd in [
        "overgroup",
        "undergroup",
        "utilde",
        "Overrightarrow",
        "overparen",
        "underparen",
        "overbracket",
        "underbracket",
    ] {
        check(&format!(r"\{cmd}{{x}}"));
        check(&format!(r"\{cmd}{{a+b+c}}"));
    }
}

#[test]
fn accent_geometry() {
    let font = MathFont::stix_two_math().unwrap();
    let dims = |s: &str| {
        let bx = layout(&parse(s).unwrap(), &font, MathStyle::Text).unwrap();
        (bx.height.clone(), bx.depth.clone())
    };
    let (h, d) = dims("x");
    for cmd in ["undergroup", "utilde", "underparen", "underbracket"] {
        let (_, dd) = dims(&format!(r"\{cmd}{{x}}"));
        assert!(
            dd.cmp(&d).is_some_and(|o| o == std::cmp::Ordering::Greater),
            "{cmd} depth {dd} not below x depth {d}"
        );
    }
    for cmd in ["overgroup", "Overrightarrow", "overparen", "overbracket"] {
        let (hh, _) = dims(&format!(r"\{cmd}{{x}}"));
        assert!(
            hh.cmp(&h).is_some_and(|o| o == std::cmp::Ordering::Greater),
            "{cmd} height {hh} not above x height {h}"
        );
    }
}

#[test]
fn layout_and_spacing() {
    for input in [
        r"\smash{x^2}",
        r"\smash[t]{x^2}",
        r"\smash[b]{x_2}",
        r"a\mathclap{xyz}b",
        r"a\clap{xyz}b",
        r"a\llap{xyz}b",
        r"a\rlap{xyz}b",
        r"\raisebox{0.5em}{x}",
        r"\raisebox{-2pt}[1em][0.2em]{x}",
        r"a\kern1em b",
        r"a\kern-2pt b",
        r"a\mkern-1.2mu b",
        r"a\mskip5mu b",
        r"a\mspace{5mu}b",
        r"a\thinspace b",
        r"a\medspace b",
        r"a\thickspace b",
        r"a\enspace b",
        r"a\nobreakspace b",
        r"x\vspace{1em}y",
        r"x\mathstrut y",
    ] {
        check(input);
    }
    // smash zeroes the declared extent; clap/llap/rlap zero the width
    let font = MathFont::stix_two_math().unwrap();
    let dims = |s: &str| layout(&parse(s).unwrap(), &font, MathStyle::Text).unwrap();
    assert!(dims(r"\smash{x^2}").height.is_zero());
    assert!(dims(r"\smash[t]{x^2}").height.is_zero());
    assert!(dims(r"\smash[b]{x_2}").depth.is_zero());
    assert!(dims(r"\mathclap{xyz}").width.is_zero());
    assert!(dims(r"\llap{xyz}").width.is_zero());
    assert!(dims(r"\rlap{xyz}").width.is_zero());
    // kern really moves the following atom
    assert!(width(r"a\kern1em b")
        .cmp(&width("ab"))
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
    assert!(width(r"a\kern-0.2em b")
        .cmp(&width("ab"))
        .is_some_and(|o| o == std::cmp::Ordering::Less));
    // raisebox lifts the height
    assert!(dims(r"\raisebox{0.5em}{x}")
        .height
        .cmp(&dims("x").height)
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
}

#[test]
fn atom_wrappers_and_scripts() {
    for input in [
        r"a\mathop{f}b",
        r"a\mathbin{\oplus}b",
        r"a\mathrel{R}b",
        r"a\mathord{+}b",
        r"\mathopen{(}x\mathclose{)}",
        r"a\mathpunct{,}b",
        r"a\mathinner{\frac{1}{2}}b",
        r"a\mathalpha{x}b",
        r"\operatorname*{argmax}_{x}",
        r"\operatorname{rank}_{x}",
        r"\sum\displaylimits_{i=1}^n",
        r"\sum\nolimits_{i=1}^n",
        r"\max\displaylimits_{x}",
        r"\sideset{^1_2}{\sum}_{a}^{b}",
        r"\sideset{_a^b}{\prod}",
        r"\prescript{14}{6}{\mathrm{C}}",
        r"\prescript{}{6}{\mathrm{C}}",
    ] {
        check(input);
    }
    // displaylimits: limits under in display, side scripts in text
    let font = MathFont::stix_two_math().unwrap();
    let ast = parse(r"\max\displaylimits_{x}").unwrap();
    let text = layout(&ast, &font, MathStyle::Text).unwrap();
    let display = layout(&ast, &font, MathStyle::Display).unwrap();
    assert!(
        display
            .depth
            .cmp(&text.depth)
            .is_some_and(|o| o == std::cmp::Ordering::Greater),
        "displaylimits depth {} vs text {}",
        display.depth,
        text.depth
    );
    // eqref needs a bound label, like ref
    assert!(parse(r"\eqref{eq:1}").is_ok());
    assert!(layout(&parse(r"\eqref{eq:1}").unwrap(), &font, MathStyle::Text).is_err());
    let ast = parse(r"\eqref{e}\begin{equation}\label{e}x\end{equation}").unwrap();
    let mut st = NumberingState::default();
    assert!(layout_with_numbering(&ast, &font, MathStyle::Text, &mut st).is_ok());
}

#[test]
fn plain_tex_fractions() {
    for input in [
        r"{a \atop b}",
        r"{n \brace k}",
        r"{n \brack k}",
        r"{a \above 1pt b}",
        r"{a \above 0.5em b}",
        r"x + {a \atop b} + y",
    ] {
        check(input);
    }
    // atop has no rule box; frac does
    let font = MathFont::stix_two_math().unwrap();
    let dims = |s: &str| layout(&parse(s).unwrap(), &font, MathStyle::Text).unwrap();
    fn has_rule(bx: &latex_rust::MathBox) -> bool {
        match &bx.content {
            latex_rust::BoxContent::Rule => bx.height.is_zero() == false,
            latex_rust::BoxContent::HList(v)
            | latex_rust::BoxContent::VList(v)
            | latex_rust::BoxContent::Overlap(v) => v.iter().any(has_rule),
            latex_rust::BoxContent::Color(_, inner)
            | latex_rust::BoxContent::BackColor(_, inner) => has_rule(inner),
            latex_rust::BoxContent::Frame { inner, .. } => has_rule(inner),
            _ => false,
        }
    }
    assert!(!has_rule(&dims(r"{a \atop b}")));
    assert!(has_rule(&dims(r"\frac{a}{b}")));
    // a thicker \above rule takes more room
    let thin = dims(r"{a \above 0.4pt b}");
    let thick = dims(r"{a \above 20pt b}");
    assert!((&thick.height + &thick.depth)
        .cmp(&(&thin.height + &thin.depth))
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
    // outside a group the infix forms are errors, not silent parses
    assert!(parse(r"a \atop").is_err());
    assert!(parse(r"a \above b").is_err());
}

#[test]
fn fonts_text_and_sizes() {
    for input in [
        r"\bm{x}",
        r"\bold{x}",
        r"\Bbb{R}",
        r"\mathbfit{Ab1}",
        r"\mathsfit{Ab1}",
        r"\mathbfsf{Ab1}",
        r"\mathbffrak{Ab}",
        r"\textnormal{hello world}",
        r"\textup{hello}",
        r"\textsl{hello}",
        r"\textsc{Hello}",
        r"\emph{hello}",
        r"\text{a \emph{b} c}",
        r"\text{a \textsc{b} c}",
        r"{\tiny x y}z",
        r"{\scriptsize x}",
        r"{\footnotesize x}",
        r"{\small x}",
        r"{\normalsize x}",
        r"{\large x}",
        r"{\Large x}",
        r"{\LARGE x}",
        r"{\huge x}",
        r"{\Huge x}",
        r"\ensuremath{x+y}",
        r"\textcircled{1}",
        r"\textcircled{a}",
    ] {
        check(input);
    }
    // size switches really scale, in order
    assert!(width(r"{\tiny x}")
        .cmp(&width("x"))
        .is_some_and(|o| o == std::cmp::Ordering::Less));
    assert!(width(r"{\Huge x}")
        .cmp(&width("x"))
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
    // declaration scope ends at the group
    let scoped = width(r"{\tiny x}x");
    assert!(scoped
        .cmp(&width(r"{\tiny x}"))
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
    assert!(scoped
        .cmp(&(width(r"{\tiny x}") + width("x") + width("x")))
        .is_some_and(|o| o == std::cmp::Ordering::Less));
}

#[test]
fn operators() {
    for input in [
        r"\argmax_{x} f(x)",
        r"\argmin_{x} f(x)",
        r"\injlim_{n} A_n",
        r"\projlim_{n} A_n",
        r"\varlimsup_{n} a_n",
        r"\varliminf_{n} a_n",
        r"\hom(A,B)",
        r"\coker f",
    ] {
        check(input);
    }
    // argmax takes limits under it in display style
    let font = MathFont::stix_two_math().unwrap();
    let ast = parse(r"\argmax_{x}").unwrap();
    let text = layout(&ast, &font, MathStyle::Text).unwrap();
    let display = layout(&ast, &font, MathStyle::Display).unwrap();
    assert!(display
        .depth
        .cmp(&text.depth)
        .is_some_and(|o| o == std::cmp::Ordering::Greater));
}

#[test]
fn colon_relations() {
    for input in [
        r"a \coloneq b",
        r"a \coloneqq b",
        r"a \eqcolon b",
        r"a \eqqcolon b",
        r"a \Coloneq b",
        r"a \Coloneqq b",
        r"a \Eqcolon b",
        r"a \dblcolon b",
        r"a \colonapprox b",
        r"a \Colonapprox b",
        r"a \colonsim b",
        r"a \Colonsim b",
        r"a \approxcolon b",
        r"a \Approxcolon b",
        r"a \simcolon b",
        r"a \Simcolon b",
        r"a \colondash b",
        r"a \Colondash b",
        r"a \dashcolon b",
        r"a \Dashcolon b",
    ] {
        check(input);
    }
}

#[test]
fn delimiter_aliases() {
    for input in [
        r"\lparen x \rparen",
        r"\lbrack x \rbrack",
        r"\lbrace x \rbrace",
        r"a \arrowvert b",
        r"a \Arrowvert b",
        r"a \bracevert b",
        r"\left\lparen \frac{1}{2} \right\rparen",
        r"\left\lbrace \frac{1}{2} \right\rbrace",
        r"\big\lparen x \big\rparen",
    ] {
        check(input);
    }
}
