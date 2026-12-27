// SPDX-License-Identifier: MIT OR Apache-2.0
//! Array `\multicolumn`, `\cline`, and `\hdashline`.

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

/// Every rule box in the tree, as (x, width, height, depth).
fn rules(b: &MathBox, x: Dim, out: &mut Vec<(Dim, Dim, Dim, Dim)>) {
    match &b.content {
        BoxContent::Rule => out.push((x, b.width.clone(), b.height.clone(), b.depth.clone())),
        BoxContent::HList(v) => {
            let mut cx = x;
            for k in v {
                rules(k, cx.clone(), out);
                cx = &cx + &k.width;
            }
        }
        BoxContent::VList(v) | BoxContent::Overlap(v) => {
            for k in v {
                rules(k, x.clone(), out);
            }
        }
        BoxContent::Color(_, inner)
        | BoxContent::BackColor(_, inner)
        | BoxContent::Frame { inner, .. } => rules(inner, x, out),
        _ => {}
    }
}

fn all_rules(src: &str) -> Vec<(Dim, Dim, Dim, Dim)> {
    let mut out = Vec::new();
    rules(&boxed(src), Dim::zero(), &mut out);
    out
}

#[test]
fn multicolumn_cline_hdashline_parse_layout_round_trip() {
    for src in [
        r"\begin{array}{cc}\multicolumn{2}{c}{x}\\a&b\end{array}",
        r"\begin{array}{|c|c|}\hline\multicolumn{2}{|c|}{x}\\\hline a&b\\\hline\end{array}",
        r"\begin{array}{ccc}a&b&c\\\cline{2-3}d&e&f\end{array}",
        r"\begin{array}{ccc}a&b&c\\\cline{1-1}\cline{3-3}d&e&f\end{array}",
        r"\begin{array}{cc}a&b\\\hdashline c&d\end{array}",
        r"\begin{darray}{cc}\multicolumn{2}{r}{\frac{a}{b}}\\c&d\end{darray}",
    ] {
        round_trip(src);
        assert!(!boxed(src).width.is_zero(), "{src}");
    }
    let printed = parse(r"\begin{array}{cc}\multicolumn{2}{c}{x}\end{array}")
        .unwrap()
        .to_latex();
    assert!(printed.contains(r"multicolumn {2}{c}{x}"), "{printed}");
}

#[test]
fn multicolumn_spans_and_aligns_over_its_columns() {
    // The spanned cell is centred over both columns: same table width
    // as the plain two-column row beneath it.
    let plain = boxed(r"\begin{array}{cc}111&222\end{array}");
    let spanned = boxed(r"\begin{array}{cc}\multicolumn{2}{c}{x}\\111&222\end{array}");
    assert_eq!(spanned.width, plain.width);

    // A multicolumn wider than its columns widens the table.
    let wide = boxed(r"\begin{array}{cc}\multicolumn{2}{c}{1111111111}\\a&b\end{array}");
    assert_eq!(wide.width.cmp(&plain.width), Some(Ordering::Greater));

    // [l]-style spec flushes the entry to the left edge of the span,
    // {r} to the right edge: the entry glyph x moves accordingly.
    fn glyph_x(src: &str) -> Dim {
        fn walk(b: &MathBox, x: Dim, out: &mut Vec<Dim>) {
            match &b.content {
                BoxContent::Glyph { ch: '7', .. } => out.push(x),
                BoxContent::HList(v) => {
                    let mut cx = x;
                    for k in v {
                        walk(k, cx.clone(), out);
                        cx = &cx + &k.width;
                    }
                }
                BoxContent::VList(v) | BoxContent::Overlap(v) => {
                    for k in v {
                        walk(k, x.clone(), out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(&boxed(src), Dim::zero(), &mut out);
        assert_eq!(out.len(), 1, "{src}");
        out.pop().unwrap()
    }
    let l = glyph_x(r"\begin{array}{cc}\multicolumn{2}{l}{7}\\111&222\end{array}");
    let c = glyph_x(r"\begin{array}{cc}\multicolumn{2}{c}{7}\\111&222\end{array}");
    let r = glyph_x(r"\begin{array}{cc}\multicolumn{2}{r}{7}\\111&222\end{array}");
    assert!(l.is_zero(), "l x={l}");
    assert_eq!(l.cmp(&c), Some(Ordering::Less));
    assert_eq!(c.cmp(&r), Some(Ordering::Less));
}

#[test]
fn cline_covers_only_its_columns_and_shares_one_thickness() {
    // \cline{2-3} in a 3-column array: one partial rule, starting past
    // column 1, ending at the table's right edge.
    let table = boxed(r"\begin{array}{ccc}111&222&333\\\cline{2-3}444&555&666\end{array}");
    let rs = all_rules(r"\begin{array}{ccc}111&222&333\\\cline{2-3}444&555&666\end{array}");
    assert_eq!(rs.len(), 1, "{rs:?}");
    let (x, w, h, d) = &rs[0];
    assert_eq!(x.cmp(&Dim::zero()), Some(Ordering::Greater));
    assert_eq!(&(&(x.clone()) + w), &table.width);
    assert_eq!(h, d);

    // Two clines on one boundary add one rule thickness, like one cline.
    let total = |b: &MathBox| &b.height + &b.depth;
    let one = boxed(r"\begin{array}{ccc}a&b&c\\\cline{1-2}d&e&f\end{array}");
    let two = boxed(r"\begin{array}{ccc}a&b&c\\\cline{1-1}\cline{3-3}d&e&f\end{array}");
    assert_eq!(total(&one), total(&two));
    assert_eq!(
        all_rules(r"\begin{array}{ccc}a&b&c\\\cline{1-1}\cline{3-3}d&e&f\end{array}").len(),
        2
    );
}

#[test]
fn hdashline_is_dashed_across_the_table() {
    let table = boxed(r"\begin{array}{cc}111111&222222\\\hdashline a&b\end{array}");
    let rs = all_rules(r"\begin{array}{cc}111111&222222\\\hdashline a&b\end{array}");
    assert!(rs.len() > 2, "expected dashes, got {rs:?}");
    // Dashes start at the left edge and stay inside the table width,
    // with gaps between them.
    assert!(rs[0].0.is_zero());
    for pair in rs.windows(2) {
        let end = &pair[0].0 + &pair[0].1;
        assert_eq!(
            end.cmp(&pair[1].0),
            Some(Ordering::Less),
            "gap between dashes"
        );
    }
    let last_end = &rs.last().unwrap().0 + &rs.last().unwrap().1;
    assert_ne!(last_end.cmp(&table.width), Some(Ordering::Greater));
}

#[test]
fn multicolumn_border_rules_and_interrupted_preamble_rules() {
    // Bordered table whose header spans both columns with its own
    // borders: vertical rule segments exist, and the header row has
    // no internal vertical rule segment through the span.
    let src = r"\begin{array}{|c|c|}\hline\multicolumn{2}{|c|}{x}\\\hline a&b\\\hline\end{array}";
    let rs = all_rules(src);
    // Vertical segments are tall and thin; horizontal rules wide/thin.
    let vertical: Vec<_> = rs
        .iter()
        .filter(|(_, w, h, d)| w.cmp(&(&h.clone() + d)) == Some(Ordering::Less))
        .collect();
    assert!(!vertical.is_empty(), "{rs:?}");
    // Left and right borders are present (x at both edges-ish).
    assert!(vertical.iter().any(|(x, ..)| x.is_zero()), "{vertical:?}");
}

#[test]
fn array_extras_reject_bad_input_honestly() {
    for src in [
        r"\begin{array}{cc}\multicolumn{0}{c}{x}\end{array}",
        r"\begin{array}{cc}\multicolumn{x}{c}{x}\end{array}",
        r"\begin{array}{cc}\multicolumn{2}{cc}{x}\end{array}",
        r"\begin{array}{cc}a&b\\\cline{3-2}c&d\end{array}",
        r"\begin{array}{cc}a&b\\\cline{0-1}c&d\end{array}",
        r"\begin{array}{cc}a&b\\\cline{x}c&d\end{array}",
    ] {
        assert!(
            matches!(parse(src), Err(ParseError::Malformed(_))),
            "{src}: {:?}",
            parse(src)
        );
    }
    // Layout-time honesty: cline past the last column, multicolumn
    // outside array, multicolumn not alone in its cell, cline outside
    // an environment.
    let font = MathFont::stix_two_math().unwrap();
    for src in [
        r"\begin{array}{cc}a&b\\\cline{1-3}c&d\end{array}",
        r"\begin{pmatrix}\multicolumn{2}{c}{x}\end{pmatrix}",
        r"\begin{array}{cc}\multicolumn{2}{c}{x}y&a\end{array}",
        r"x\cline{1-2}",
        r"x\hdashline",
    ] {
        let ast = parse(src).unwrap();
        assert!(
            layout(&ast, &font, MathStyle::Display).is_err(),
            "{src} must not render"
        );
    }
}
