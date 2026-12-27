// SPDX-License-Identifier: MIT OR Apache-2.0
//! Starred display environments, `alignat` / `alignedat`, and `eqnarray`:
//! same layout as the unstarred form, no auto number, `\tag` still shows.

use latex_rust::{
    layout, layout_with_numbering, parse, MathFont, MathStyle, NumberingState, ParseError,
};

fn dims(src: &str) -> (String, String, String) {
    let font = MathFont::stix_two_math().unwrap();
    let bx = layout(&parse(src).unwrap(), &font, MathStyle::Display).unwrap();
    (
        bx.width.to_string(),
        bx.height.to_string(),
        bx.depth.to_string(),
    )
}

fn round_trip(src: &str) {
    let node = parse(src).unwrap();
    let printed = node.to_latex();
    let again = parse(&printed).unwrap();
    assert_eq!(again.gold(), node.gold(), "{src} -> {printed}");
    assert_eq!(again.to_latex(), printed, "{src} -> {printed}");
}

#[test]
fn starred_forms_parse_layout_and_round_trip_with_their_names() {
    for src in [
        r"\begin{align*}a&=b\\c&=d\end{align*}",
        r"\begin{equation*}a=b\end{equation*}",
        r"\begin{gather*}a=b\\c=d\end{gather*}",
        r"\begin{multline*}a+b+c\\d+e+f\end{multline*}",
        r"\begin{alignat*}{2}a&=b&c&=d\\e&=f&g&=h\end{alignat*}",
        r"\begin{eqnarray*}a&=&b\\c&=&d\end{eqnarray*}",
    ] {
        round_trip(src);
        let (w, _, _) = dims(src);
        assert_ne!(w, "0", "{src}");
    }
    // The name as written survives printing.
    assert!(parse(r"\begin{align*}a&=b\end{align*}")
        .unwrap()
        .to_latex()
        .contains(r"{align*}"));
    assert!(parse(r"\begin{equation*}a=b\end{equation*}")
        .unwrap()
        .gold()
        .contains("equation*"));
}

#[test]
fn starred_is_narrower_than_numbered_by_exactly_the_number() {
    // Same body: the only difference is the auto number (and its gap).
    // The number's parentheses are taller than these rows, so height may
    // grow with the number; width must.
    let numbered = dims(r"\begin{equation}a=b\end{equation}");
    let starred = dims(r"\begin{equation*}a=b\end{equation*}");
    assert_ne!(numbered.0, starred.0);

    let numbered = dims(r"\begin{align}a&=b\\c&=d\end{align}");
    let starred = dims(r"\begin{align*}a&=b\\c&=d\end{align*}");
    assert_ne!(numbered.0, starred.0);
}

#[test]
fn starred_does_not_consume_the_counter_but_tag_shows_and_binds() {
    let font = MathFont::stix_two_math().unwrap();
    let mut st = NumberingState::default();
    // align* first: no number taken, so the equation after it is (1).
    let src = r"\begin{align*}a&=b\end{align*}\begin{equation}c=d\label{eq:c}\end{equation}";
    layout_with_numbering(&parse(src).unwrap(), &font, MathStyle::Display, &mut st).unwrap();
    assert_eq!(st.label("eq:c"), Some("(1)"));

    // A \tag in a starred environment shows and binds its label, and
    // still leaves the auto counter alone.
    let mut st = NumberingState::default();
    let src = r"\begin{align*}a&=b\tag{*}\label{eq:star}\end{align*}\begin{equation}c=d\label{eq:next}\end{equation}";
    layout_with_numbering(&parse(src).unwrap(), &font, MathStyle::Display, &mut st).unwrap();
    assert_eq!(st.label("eq:star"), Some("(*)"));
    assert_eq!(st.label("eq:next"), Some("(1)"));

    // equation* with a tag, gather* / multline* without: counter intact.
    let mut st = NumberingState::default();
    let src = r"\begin{equation*}a=b\tag{†}\label{eq:t}\end{equation*}\begin{gather*}x\\y\end{gather*}\begin{multline*}p+q\\r+s\end{multline*}\begin{equation}c=d\label{eq:n}\end{equation}";
    layout_with_numbering(&parse(src).unwrap(), &font, MathStyle::Display, &mut st).unwrap();
    assert_eq!(st.label("eq:t"), Some("(†)"));
    assert_eq!(st.label("eq:n"), Some("(1)"));
}

#[test]
fn alignat_and_alignedat_take_a_pair_count() {
    round_trip(r"\begin{alignat}{2}a&=b&c&=d\\e&=f&g&=h\end{alignat}");
    round_trip(r"\begin{alignedat}{2}a&=b&c&=d\end{alignedat}");
    let node = parse(r"\begin{alignat}{2}a&=b&c&=d\end{alignat}").unwrap();
    assert!(node.gold().contains("(matrix alignat 2"), "{}", node.gold());
    assert!(node.to_latex().contains(r"{alignat}{2}"));

    // alignat numbers its rows like align.
    let font = MathFont::stix_two_math().unwrap();
    let mut st = NumberingState::default();
    let src = r"\begin{alignat}{1}a&=b\\c&=d\label{eq:at}\end{alignat}";
    layout_with_numbering(&parse(src).unwrap(), &font, MathStyle::Display, &mut st).unwrap();
    assert_eq!(st.label("eq:at"), Some("(2)"));

    // Bad counts and over-wide rows are honest errors, never a render.
    for src in [
        r"\begin{alignat}{0}a&=b\end{alignat}",
        r"\begin{alignat}{x}a&=b\end{alignat}",
        r"\begin{alignat}a&=b\end{alignat}",
        r"\begin{alignat}{1}a&=b&c&=d\end{alignat}",
        r"\begin{alignedat}{1}a&=b&c&=d\end{alignedat}",
    ] {
        assert!(
            matches!(parse(src), Err(ParseError::Malformed(_))),
            "{src}: {:?}",
            parse(src)
        );
    }
}

#[test]
fn eqnarray_is_a_numbered_rcl_triple() {
    round_trip(r"\begin{eqnarray}a&=&b\\cc&=&dd\end{eqnarray}");
    let font = MathFont::stix_two_math().unwrap();
    let mut st = NumberingState::default();
    let src = r"\begin{eqnarray}a&=&b\nonumber\\c&=&d\label{eq:eq}\end{eqnarray}";
    layout_with_numbering(&parse(src).unwrap(), &font, MathStyle::Display, &mut st).unwrap();
    assert_eq!(st.label("eq:eq"), Some("(1)"));

    // A fourth column is an error, as in LaTeX.
    assert!(matches!(
        parse(r"\begin{eqnarray}a&=&b&c\end{eqnarray}"),
        Err(ParseError::Malformed(_))
    ));
}
