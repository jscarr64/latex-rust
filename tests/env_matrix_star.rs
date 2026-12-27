// SPDX-License-Identifier: MIT OR Apache-2.0
//! mathtools `matrix*` family with optional `[r]` / `[l]` / `[c]`.

use std::cmp::Ordering;

use latex_rust::{layout, parse, BoxContent, Dim, MathBox, MathFont, MathStyle, ParseError};

fn boxed(src: &str) -> MathBox {
    let font = MathFont::stix_two_math().unwrap();
    layout(&parse(src).unwrap(), &font, MathStyle::Display).unwrap()
}

fn round_trip(src: &str) {
    let node = parse(src).unwrap();
    let printed = node.to_latex();
    let again = parse(&printed).unwrap();
    assert_eq!(again.gold(), node.gold(), "{src} -> {printed}");
    assert_eq!(again.to_latex(), printed, "{src} -> {printed}");
}

fn glyph_xs(b: &MathBox, x: Dim, ch: char, out: &mut Vec<Dim>) {
    match &b.content {
        BoxContent::Glyph { ch: c, .. } if *c == ch => out.push(x),
        BoxContent::HList(v) => {
            let mut cx = x;
            for k in v {
                glyph_xs(k, cx.clone(), ch, out);
                cx = &cx + &k.width;
            }
        }
        BoxContent::VList(v) | BoxContent::Overlap(v) => {
            for k in v {
                glyph_xs(k, x.clone(), ch, out);
            }
        }
        BoxContent::Color(_, inner)
        | BoxContent::BackColor(_, inner)
        | BoxContent::Frame { inner, .. } => glyph_xs(inner, x, ch, out),
        _ => {}
    }
}

fn xs(src: &str, ch: char) -> Vec<Dim> {
    let mut out = Vec::new();
    glyph_xs(&boxed(src), Dim::zero(), ch, &mut out);
    out
}

#[test]
fn matrix_star_family_parses_layouts_and_round_trips() {
    for name in [
        "matrix*", "pmatrix*", "bmatrix*", "Bmatrix*", "vmatrix*", "Vmatrix*",
    ] {
        for arg in ["", "[r]", "[l]", "[c]"] {
            let src = format!(r"\begin{{{name}}}{arg}a&b\\c&d\end{{{name}}}");
            round_trip(&src);
            assert!(!boxed(&src).width.is_zero(), "{src}");
        }
    }
    // The alignment argument as written survives printing; no argument
    // prints none (it is not silently rewritten to [c]).
    let printed = parse(r"\begin{pmatrix*}[r]a&b\end{pmatrix*}")
        .unwrap()
        .to_latex();
    assert!(printed.contains("{pmatrix*}[r]"), "{printed}");
    let printed = parse(r"\begin{pmatrix*}a&b\end{pmatrix*}")
        .unwrap()
        .to_latex();
    assert!(printed.contains("{pmatrix*}"), "{printed}");
    assert!(!printed.contains("[c]"), "{printed}");
}

#[test]
fn matrix_star_alignment_moves_short_entries() {
    // Column 1 holds 1 over 222: [l] flush left, [c] centred, [r] flush
    // right, and the default is centred like plain pmatrix.
    let one = '\u{31}';
    let l = xs(r"\begin{pmatrix*}[l]1&x\\222&y\end{pmatrix*}", one);
    let c = xs(r"\begin{pmatrix*}[c]1&x\\222&y\end{pmatrix*}", one);
    let r = xs(r"\begin{pmatrix*}[r]1&x\\222&y\end{pmatrix*}", one);
    let d = xs(r"\begin{pmatrix*}1&x\\222&y\end{pmatrix*}", one);
    let plain = xs(r"\begin{pmatrix}1&x\\222&y\end{pmatrix}", one);
    assert_eq!(l.len(), 1);
    assert_eq!(
        l[0].cmp(&c[0]),
        Some(Ordering::Less),
        "l {} c {}",
        l[0],
        c[0]
    );
    assert_eq!(
        c[0].cmp(&r[0]),
        Some(Ordering::Less),
        "c {} r {}",
        c[0],
        r[0]
    );
    assert_eq!(d, c);
    assert_eq!(plain, c);
    // Width is alignment-independent.
    assert_eq!(
        boxed(r"\begin{pmatrix*}[l]1&x\\222&y\end{pmatrix*}").width,
        boxed(r"\begin{pmatrix*}[r]1&x\\222&y\end{pmatrix*}").width
    );
}

#[test]
fn matrix_star_rejects_a_bad_alignment() {
    for src in [
        r"\begin{pmatrix*}[x]a\end{pmatrix*}",
        r"\begin{pmatrix*}[rr]a\end{pmatrix*}",
        r"\begin{pmatrix*}[]a\end{pmatrix*}",
    ] {
        assert!(
            matches!(parse(src), Err(ParseError::Malformed(_))),
            "{src}: {:?}",
            parse(src)
        );
    }
}
