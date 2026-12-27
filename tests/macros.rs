//! User macro definitions: \newcommand / \def / \let / \DeclareMathOperator.

use latex_rust::{parse, ParseError};

fn gold(input: &str) -> String {
    parse(input).expect("parses").gold()
}

#[test]
fn newcommand_no_args() {
    assert_eq!(
        gold(r"\newcommand{\R}{\mathbb{R}}\R^n"),
        gold(r"\mathbb{R}^n")
    );
}

#[test]
fn newcommand_args_and_optional_default() {
    assert_eq!(
        gold(r"\newcommand{\norm}[1]{\left\lVert #1 \right\rVert}\norm{x}"),
        gold(r"\left\lVert x \right\rVert")
    );
    let def = r"\newcommand{\pow}[2][2]{#1^{#2}}";
    assert_eq!(gold(&format!("{def}\\pow{{x}}")), gold("2^{x}"));
    assert_eq!(gold(&format!("{def}\\pow[3]{{x}}")), gold("3^{x}"));
}

#[test]
fn def_and_gdef_and_let() {
    assert_eq!(
        gold(r"\def\half#1{\frac{#1}{2}}\half{x}"),
        gold(r"\frac{x}{2}")
    );
    assert_eq!(gold(r"{\gdef\q{y}}\q"), gold("{}y"));
    assert_eq!(gold(r"\let\a\alpha \a"), gold(r"\alpha"));
    assert_eq!(
        gold(r"\newcommand{\b}{\beta}\let\c\b\renewcommand{\b}{\gamma}\c"),
        gold(r"\beta"),
        "let snapshots the old meaning"
    );
}

#[test]
fn group_local_definition_does_not_escape() {
    assert!(matches!(
        parse(r"{\newcommand{\z}{x}}\z"),
        Err(ParseError::Unknown(_))
    ));
}

#[test]
fn definitions_do_not_leak_across_parses() {
    assert!(parse(r"\newcommand{\R}{\mathbb{R}}\R").is_ok());
    assert!(matches!(parse(r"\R"), Err(ParseError::Unknown(_))));
}

#[test]
fn redefinition_rules() {
    assert!(parse(r"\newcommand{\alpha}{x}").is_err());
    assert!(parse(r"\renewcommand{\nosuchmacro}{x}").is_err());
    assert_eq!(
        gold(r"\providecommand{\alpha}{x}\alpha"),
        gold(r"\alpha"),
        "providecommand keeps the existing meaning"
    );
    assert_eq!(gold(r"\providecommand{\w}{w}\w"), gold("w"));
}

#[test]
fn declare_math_operator_and_starred() {
    assert_eq!(
        gold(r"\DeclareMathOperator{\rank}{rank}\rank A"),
        gold(r"\operatorname{rank} A")
    );
    assert_eq!(
        gold(r"\DeclareMathOperator*{\argmax}{arg\,max}\argmax_x f"),
        gold(r"\operatorname*{arg\,max}_x f")
    );
}

#[test]
fn recursive_macro_is_typed_error_not_hang() {
    assert!(matches!(
        parse(r"\def\a{\a}\a"),
        Err(ParseError::Malformed(_))
    ));
    assert!(matches!(
        parse(r"\def\a{\b}\def\b{\a}\a"),
        Err(ParseError::Malformed(_))
    ));
}

#[test]
fn delimited_def_params_are_honest_err() {
    assert!(matches!(
        parse(r"\def\pair#1,#2{(#1,#2)}\pair a,b"),
        Err(ParseError::Unsupported(_))
    ));
    assert!(matches!(
        parse(r"\edef\a{x}\a"),
        Err(ParseError::Unsupported(_))
    ));
}

#[test]
fn macros_do_not_expand_inside_text() {
    // \R is not expanded inside \text, so the text lexer rejects it
    // exactly as it would without the definition.
    assert!(parse(r"\newcommand{\R}{\mathbb{R}}\text{\R}").is_err());
    assert!(parse(r"\text{\R}").is_err());
}

#[test]
fn nested_and_chained_macros() {
    assert_eq!(
        gold(r"\newcommand{\vect}[1]{\mathbf{#1}}\newcommand{\vv}{\vect{v}}\vv"),
        gold(r"\mathbf{v}")
    );
}

#[test]
fn unknown_command_still_err() {
    assert!(matches!(
        parse(r"\nosuchmacro x"),
        Err(ParseError::Unknown(_))
    ));
}
