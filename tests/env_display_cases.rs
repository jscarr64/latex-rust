// SPDX-License-Identifier: MIT OR Apache-2.0
//! `dcases` / `rcases` / `darray` / `smallmatrix` / `subarray`.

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

fn glyphs(b: &MathBox, x: Dim, out: &mut Vec<(char, Dim)>) {
    match &b.content {
        BoxContent::Glyph { ch, .. } => out.push((*ch, x)),
        BoxContent::HList(v) => {
            let mut cx = x;
            for k in v {
                glyphs(k, cx.clone(), out);
                cx = &cx + &k.width;
            }
        }
        BoxContent::VList(v) | BoxContent::Overlap(v) => {
            for k in v {
                glyphs(k, x.clone(), out);
            }
        }
        BoxContent::Color(_, inner)
        | BoxContent::BackColor(_, inner)
        | BoxContent::Frame { inner, .. } => glyphs(inner, x, out),
        _ => {}
    }
}

fn glyph_xs(src: &str, ch: char) -> Vec<Dim> {
    let mut out = Vec::new();
    glyphs(&boxed(src), Dim::zero(), &mut out);
    out.into_iter()
        .filter(|(c, _)| *c == ch)
        .map(|(_, x)| x)
        .collect()
}

#[test]
fn dcases_rcases_darray_parse_layout_round_trip() {
    for src in [
        r"\begin{dcases}\frac{a}{b}&x>0\\0&otherwise\end{dcases}",
        r"\begin{rcases}a&x>0\\b&otherwise\end{rcases}",
        r"\begin{darray}{cc}\frac{a}{b}&c\\d&e\end{darray}",
        r"\begin{smallmatrix}a&b\\c&d\end{smallmatrix}",
        r"\begin{subarray}{c}a\\bb\end{subarray}",
        r"\begin{subarray}{l}a\\bb\end{subarray}",
    ] {
        round_trip(src);
        assert!(!boxed(src).width.is_zero(), "{src}");
    }
    assert!(parse(r"\begin{subarray}{l}a\end{subarray}")
        .unwrap()
        .to_latex()
        .contains("{subarray}{l}"));
    assert!(parse(r"\begin{darray}{cc}a&b\end{darray}")
        .unwrap()
        .to_latex()
        .contains("{darray}{cc}"));
}

#[test]
fn dcases_cells_are_display_style_and_rcases_brace_is_on_the_right() {
    // A display-style fraction is taller than a text-style one.
    let cases = boxed(r"\begin{cases}\frac{a}{b}&x\\0&y\end{cases}");
    let dcases = boxed(r"\begin{dcases}\frac{a}{b}&x\\0&y\end{dcases}");
    let total = |b: &MathBox| &b.height + &b.depth;
    assert_eq!(
        total(&dcases).cmp(&total(&cases)),
        Some(Ordering::Greater),
        "dcases {} vs cases {}",
        total(&dcases),
        total(&cases)
    );

    // rcases: same width as cases, brace glyph on the right, none left.
    let cases = boxed(r"\begin{cases}a&x\\b&y\end{cases}");
    let rcases = boxed(r"\begin{rcases}a&x\\b&y\end{rcases}");
    assert_eq!(rcases.width, cases.width);
    assert_eq!(
        glyph_xs(r"\begin{rcases}a&x\\b&y\end{rcases}", '{').len(),
        0
    );
    let brace = glyph_xs(r"\begin{rcases}a&x\\b&y\end{rcases}", '}');
    assert_eq!(brace.len(), 1);
    assert_eq!(brace[0].cmp(&Dim::zero()), Some(Ordering::Greater));
    assert_eq!(glyph_xs(r"\begin{cases}a&x\\b&y\end{cases}", '{').len(), 1);
}

#[test]
fn darray_cells_are_display_style() {
    // In a text-style surrounding, array cells are text style and
    // darray cells stay display style.
    let font = MathFont::stix_two_math().unwrap();
    let text_boxed = |src: &str| layout(&parse(src).unwrap(), &font, MathStyle::Text).unwrap();
    let array = text_boxed(r"\begin{array}{c}\frac{a}{b}\end{array}");
    let darray = text_boxed(r"\begin{darray}{c}\frac{a}{b}\end{darray}");
    let total = |b: &MathBox| &b.height + &b.depth;
    assert_eq!(total(&darray).cmp(&total(&array)), Some(Ordering::Greater));
}

#[test]
fn smallmatrix_and_subarray_are_script_style() {
    let matrix = boxed(r"\begin{matrix}a&b\\c&d\end{matrix}");
    let small = boxed(r"\begin{smallmatrix}a&b\\c&d\end{smallmatrix}");
    assert_eq!(small.width.cmp(&matrix.width), Some(Ordering::Less));
    let total = |b: &MathBox| &b.height + &b.depth;
    assert_eq!(total(&small).cmp(&total(&matrix)), Some(Ordering::Less));

    // subarray{l} puts the short row flush left; {c} centres it.
    let left = glyph_xs(r"\begin{subarray}{l}a\\bb\end{subarray}", '\u{1d44e}');
    let center = glyph_xs(r"\begin{subarray}{c}a\\bb\end{subarray}", '\u{1d44e}');
    assert_eq!(left.len(), 1);
    assert_eq!(center.len(), 1);
    assert!(left[0].is_zero(), "left x={}", left[0]);
    assert_eq!(center[0].cmp(&Dim::zero()), Some(Ordering::Greater));
    assert_eq!(
        boxed(r"\begin{subarray}{l}a\\bb\end{subarray}").width,
        boxed(r"\begin{subarray}{c}a\\bb\end{subarray}").width
    );
}

#[test]
fn subarray_rejects_bad_alignment_and_extra_columns() {
    for src in [
        r"\begin{subarray}{r}a\end{subarray}",
        r"\begin{subarray}a\end{subarray}",
        r"\begin{subarray}{c}a&b\end{subarray}",
        r"\begin{darray}a\end{darray}",
    ] {
        assert!(
            matches!(parse(src), Err(ParseError::Malformed(_))),
            "{src}: {:?}",
            parse(src)
        );
    }
}
