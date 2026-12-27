//! True small caps: `\textsc` renders designed `smcp` glyphs from the
//! bundled STIX Two Text face, not scaled capitals from the Math face.

use latex_rust::{
    latex_to_svg, layout, parse, BoxContent, Dim, GlyphFace, MathBox, MathFont, MathStyle,
    SvgOptions, STIX_TWO_TEXT_NAME, STIX_TWO_TEXT_OTF, STIX_TWO_TEXT_SHA256,
};
use std::cmp::Ordering;

fn glyphs(bx: &MathBox, out: &mut Vec<(char, u16, GlyphFace)>) {
    match &bx.content {
        BoxContent::Glyph {
            ch, glyph_id, face, ..
        } => out.push((*ch, *glyph_id, *face)),
        BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
            for k in kids {
                glyphs(k, out);
            }
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => glyphs(inner, out),
        BoxContent::Frame { inner, .. } => glyphs(inner, out),
        _ => {}
    }
}

fn laid_out(input: &str) -> MathBox {
    let ast = parse(input).unwrap();
    let font = MathFont::stix_two_math().unwrap();
    layout(&ast, &font, MathStyle::Text).unwrap()
}

#[test]
fn text_face_is_bundled_and_locked() {
    assert_eq!(STIX_TWO_TEXT_NAME, "STIX Two Text");
    assert_eq!(
        MathFont::sha256_hex(STIX_TWO_TEXT_OTF),
        STIX_TWO_TEXT_SHA256
    );
    let text = MathFont::stix_two_text().unwrap();
    assert_eq!(text.units_per_em(), 1000);
    // True small caps for lowercase; capitals are not smcp-substituted
    // (they stay full capitals, as in LaTeX \textsc).
    for c in 'a'..='z' {
        assert!(text.small_cap_glyph_id(c).is_some(), "no smcp for {c}");
    }
    for c in 'A'..='Z' {
        assert!(text.small_cap_glyph_id(c).is_none(), "smcp for capital {c}");
    }
    // The Math face has no smcp feature: that is why Text is bundled.
    let math = MathFont::stix_two_math().unwrap();
    assert!(math.small_cap_glyph_id('a').is_none());
}

#[test]
fn textsc_uses_text_face_small_cap_glyphs() {
    let bx = laid_out(r"\textsc{Hello}");
    let mut gs = Vec::new();
    glyphs(&bx, &mut gs);
    assert_eq!(gs.len(), 5);
    let text = MathFont::stix_two_text().unwrap();
    for (ch, gid, face) in &gs {
        assert_eq!(*face, GlyphFace::Text, "{ch} not from text face");
        let expect = text
            .small_cap_glyph_id(*ch)
            .unwrap_or_else(|| text.glyph(*ch).unwrap().glyph_id);
        assert_eq!(*gid, expect, "{ch} glyph id");
    }
    // Width is the sum of text-face advances, exact Dim arithmetic.
    let mut width = Dim::zero();
    for (ch, gid, _) in &gs {
        width = &width + &text.glyph_id(*ch, *gid).unwrap().advance;
    }
    assert_eq!(bx.width, width);
}

#[test]
fn small_cap_height_is_designed_not_scaled_capital() {
    // a.smcp ink height 536fu, A 662fu, x 473fu in STIX Two Text:
    // small caps sit between x-height and cap height.
    let small = laid_out(r"\textsc{a}");
    let cap = laid_out(r"\textsc{A}");
    let lower = laid_out(r"\text{x}");
    assert_eq!(small.height.cmp(&cap.height), Some(Ordering::Less));
    assert_eq!(small.height.cmp(&lower.height), Some(Ordering::Greater));
    assert_eq!(small.height, Dim::ratio(536, 1000));
    assert_eq!(cap.height, Dim::ratio(662, 1000));
}

#[test]
fn non_textsc_glyphs_stay_on_math_face() {
    let bx = laid_out(r"x+\text{Hello}+\mathrm{d}x");
    let mut gs = Vec::new();
    glyphs(&bx, &mut gs);
    assert!(!gs.is_empty());
    assert!(
        gs.iter().all(|(_, _, face)| *face == GlyphFace::Math),
        "non-textsc glyph leaked to text face: {gs:?}"
    );
}

#[test]
fn textsc_renders_svg_and_png() {
    let font = MathFont::stix_two_math().unwrap();
    let svg = latex_to_svg(r"\textsc{Hello} x", &font, &SvgOptions::new()).unwrap();
    assert!(svg.contains("<path"), "no glyph path in svg");
    #[cfg(feature = "png")]
    {
        let png =
            latex_rust::latex_to_png(r"\textsc{Hello} x", &font, &latex_rust::PngOptions::new())
                .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
}

#[cfg(feature = "egui")]
#[test]
fn textsc_renders_egui_shapes() {
    let font = MathFont::stix_two_math().unwrap();
    let shapes = latex_rust::latex_to_shapes(
        r"\textsc{Hello} x",
        &font,
        &latex_rust::EguiOptions::new(),
        egui::Pos2::ZERO,
        1.0,
    )
    .unwrap();
    assert!(!shapes.0.is_empty());
}
