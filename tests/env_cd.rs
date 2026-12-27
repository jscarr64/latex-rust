// SPDX-License-Identifier: MIT OR Apache-2.0
//! amscd `CD` commutative diagrams.

use std::cmp::Ordering;

use latex_rust::{
    layout, parse, BoxContent, CdArrowKind, MathBox, MathFont, MathNode, MathStyle, ParseError,
};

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

fn glyph_chars(b: &MathBox, out: &mut Vec<char>) {
    match &b.content {
        BoxContent::Glyph { ch, .. } => out.push(*ch),
        BoxContent::HList(v) | BoxContent::VList(v) | BoxContent::Overlap(v) => {
            for k in v {
                glyph_chars(k, out);
            }
        }
        BoxContent::Color(_, inner)
        | BoxContent::BackColor(_, inner)
        | BoxContent::Frame { inner, .. } => glyph_chars(inner, out),
        _ => {}
    }
}

#[test]
fn cd_square_parses_layouts_and_round_trips() {
    let src = r"\begin{CD}A @>f>> B\\@VVV @VVV\\C @>>> D\end{CD}";
    round_trip(src);
    let bx = boxed(src);
    assert!(!bx.width.is_zero());
    let mut chars = Vec::new();
    glyph_chars(&bx, &mut chars);
    assert!(chars.contains(&'→'), "{chars:?}");
    assert!(chars.contains(&'↓'), "{chars:?}");
    assert!(parse(src).unwrap().gold().contains("(cdarrow right"));
    assert!(parse(src).unwrap().to_latex().contains("@>f>>"));
    let font = MathFont::stix_two_math().unwrap();
    let svg = latex_rust::latex_to_svg(src, &font, &latex_rust::SvgOptions::new()).unwrap();
    assert!(svg.contains("<path"), "{svg}");
}

#[test]
fn cd_all_arrow_forms_and_labels() {
    for src in [
        r"\begin{CD}A @<<< B\end{CD}",
        r"\begin{CD}A @<f<< B\end{CD}",
        r"\begin{CD}A @>f>g> B\end{CD}",
        r"\begin{CD}A @>{f+g}>> B\end{CD}",
        r"\begin{CD}A @>{\alpha}>> B\end{CD}",
        r"\begin{CD}A @>{x_1}>> B\end{CD}",
        r"\begin{CD}A\\@AAA\\B\end{CD}",
        r"\begin{CD}A\\@VfVV\\B\end{CD}",
        r"\begin{CD}A\\@V{f}V{g}V\\B\end{CD}",
        r"\begin{CD}A @= B\\@| @.\\C @>>> D\end{CD}",
    ] {
        round_trip(src);
        assert!(!boxed(src).width.is_zero(), "{src}");
    }
}

#[test]
fn cd_labels_widen_the_arrow_column() {
    let bare = boxed(r"\begin{CD}A @>>> B\end{CD}");
    let labelled = boxed(r"\begin{CD}A @>{longlabel}>> B\end{CD}");
    assert_eq!(labelled.width.cmp(&bare.width), Some(Ordering::Greater));
    // A label above the arrow makes the diagram taller than bare.
    let total = |b: &MathBox| &b.height + &b.depth;
    assert_eq!(total(&labelled).cmp(&total(&bare)), Some(Ordering::Greater));
}

#[test]
fn cd_rejects_bad_arrows_honestly() {
    for src in [
        r"\begin{CD}A @x B\end{CD}",
        r"\begin{CD}A @>f> B\end{CD}",
        r"\begin{CD}A @\end{CD}",
    ] {
        assert!(
            matches!(parse(src), Err(ParseError::Malformed(_))),
            "{src}: {:?}",
            parse(src)
        );
    }
    // An arrow cell outside CD never renders as a bare label.
    let font = MathFont::stix_two_math().unwrap();
    let stray = MathNode::CdArrow(CdArrowKind::Right, None, None);
    assert!(layout(&stray, &font, MathStyle::Display).is_err());
}
