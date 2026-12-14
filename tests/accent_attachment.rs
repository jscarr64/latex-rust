// SPDX-License-Identifier: MIT OR Apache-2.0

use latex_rust::{layout, parse, BoxContent, Dim, MathBox, MathFont, MathStyle};

/// left edge of the first glyph `want` in the tree, from the box's origin
fn glyph_x(bx: &MathBox, x: &Dim, want: char) -> Option<(Dim, u16, Dim)> {
    match &bx.content {
        BoxContent::Glyph { ch, glyph_id, .. } if *ch == want => {
            Some((x.clone(), *glyph_id, bx.width.clone()))
        }
        BoxContent::HList(children) => {
            let mut at = x.clone();
            for child in children {
                if let Some(found) = glyph_x(child, &at, want) {
                    return Some(found);
                }
                at = &at + &child.width;
            }
            None
        }
        BoxContent::VList(children) | BoxContent::Overlap(children) => {
            children.iter().find_map(|child| glyph_x(child, x, want))
        }
        BoxContent::Color(_, inner)
        | BoxContent::BackColor(_, inner)
        | BoxContent::Frame { inner, .. } => glyph_x(inner, x, want),
        _ => None,
    }
}

fn accent_centre(font: &MathFont, tree: &MathBox) -> Dim {
    let (x, gid, width) = glyph_x(tree, &Dim::zero(), '\u{20D7}').expect("combining arrow");
    let attachment = font
        .top_accent_attachment(gid)
        .unwrap_or_else(|| &width / &Dim::from_i64(2));
    &x + &attachment
}

#[test]
fn vec_is_the_combining_arrow_on_the_letter_attachment_point() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let tree = layout(&parse(r"\vec{v}").expect("vec"), &font, MathStyle::Text).expect("layout");
    let (_, gid, _) = glyph_x(&tree, &Dim::zero(), '\u{1D463}').expect("math italic v");
    let base_attachment = font.top_accent_attachment(gid).expect("v attachment");
    assert!(accent_centre(&font, &tree).eq_dim(&base_attachment));
}

#[test]
fn accent_over_several_characters_is_centred() {
    let font = MathFont::stix_two_math().expect("STIX Two Math");
    let base = layout(&parse("AB").expect("base"), &font, MathStyle::Text).expect("layout");
    let tree = layout(&parse(r"\vec{AB}").expect("vec"), &font, MathStyle::Text).expect("layout");
    let centre = &(&base.width + &base.italic) / &Dim::from_i64(2);
    assert!(accent_centre(&font, &tree).eq_dim(&centre));
}
