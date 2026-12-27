//! Heap stack for parser nesting.
//!
//! Each recursive descent step is a frame on `Vec`, so the native stack stays
//! one frame deep. Acceptance is `max_depth` and the tokens, on every thread
//! stack and in every build profile.
//!
//! `inline(never)` keeps those steps from being glued back into one native
//! frame. A debug build gives every local its own slot; one merged frame would
//! grow with the number of states and could overflow a 256 KiB thread.

use std::mem;

use crate::color::Color;
use crate::dim::Dim;
use crate::error::ParseError;
use crate::parser::ast::{
    operator_limits, AccentKind, AdjustKind, AtomKind, CdArrowKind, ColSpec, DelimSize, Delimiter,
    EnvRow, EqNumber, FracStyle, IntegralKind, LimitsMode, MathNode, MatrixStyle, PhantomKind,
    SpaceKind, TextStyle,
};
use crate::parser::token::Token;

use super::{
    apply_scripts, apply_text_style, atom_kind, collapse_text, delim_from_text, finish_env_row,
    is_empty_node, parse_cline_arg, parse_colspec, parse_tex_dim, peel_row_meta, wrap_row, Stop,
};

/// Run the parser from the current token position.
///
/// Nesting counts toward the configured maximum. The native stack does not.
pub(super) fn parse_top(parser: &mut super::Parser) -> Result<MathNode, ParseError> {
    let mut frames = Vec::new();
    push(&mut frames, parser, Kind::list(Stop::eof()), true)?;
    drive(parser, &mut frames)
}

/// Reads one `[…]` option body: a list that ends at a `]` outside nested
/// groups and nested options, as the option readers do.
pub(super) fn parse_option_body(parser: &mut super::Parser) -> Result<MathNode, ParseError> {
    let mut frames = Vec::new();
    push(&mut frames, parser, Kind::list(Stop::index()), true)?;
    drive(parser, &mut frames)
}

struct Frame {
    counts: bool,
    kind: Kind,
}

enum Kind {
    List(Box<ListState>),
    Group(GroupPhase),
    Arg(ArgPhase),
    Atom(AtomPhase),
    Nucleus(NuclPhase),
    Paren(Box<ParenState>),
    Scripts(Box<ScriptState>),
    Cmd(Box<Cmd>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupPhase {
    Open,
    /// A group that is itself a command argument: the argument frame
    /// already counts one level, so the group's list does not (spec 5, Q2).
    ArgOpen,
    Wait,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArgPhase {
    Dispatch,
    Wait,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AtomPhase {
    Start,
    GotNucleus,
    GotScripts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NuclPhase {
    Dispatch,
    Wait,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListPhase {
    Scan,
    WaitAtom,
    WaitRest,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParenPhase {
    Scan,
    WaitAtom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScriptPhase {
    Scan,
    WaitSub,
    WaitSup,
}

#[derive(Clone, PartialEq, Eq)]
enum PlainKind {
    Atop,
    Brace,
    Brack,
    Above(Dim),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seq {
    First,
    Second,
    Finish,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum One {
    Need,
    Got,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptSeq {
    Bracket,
    AfterBracket,
    Body,
    Finish,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Paint {
    Text,
    Box,
    Fbox,
}

/// Dirac notation (`\bra`, `\ket`, `\braket`, and the `\Big`-sized
/// capital forms), as in the braket package / KaTeX.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BraketKind {
    Bra,
    Ket,
    Braket,
    BigBra,
    BigKet,
    BigBraket,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubPhase {
    Open,
    Scan,
    WaitLine,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BeginPhase {
    Row,
    Cell,
}

struct ListState {
    stop: Stop,
    items: Vec<MathNode>,
    phase: ListPhase,
    color: Option<Color>,
}

struct ParenState {
    items: Vec<MathNode>,
    depth: i32,
    started: bool,
    phase: ParenPhase,
}

struct ScriptState {
    nucleus: Option<Box<MathNode>>,
    sub: Option<Box<MathNode>>,
    sup: Option<Box<MathNode>>,
    sup_from_prime: bool,
    phase: ScriptPhase,
}

struct SubstackState {
    lines: Vec<MathNode>,
    phase: SubPhase,
}

struct SidesetState {
    sup: Option<Box<MathNode>>,
    sub: Option<Box<MathNode>>,
    phase: SidesetPhase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidesetPhase {
    Open,
    Scan,
    WaitSup,
    WaitSub,
    Finish,
}

struct BeginState {
    name: String,
    style: MatrixStyle,
    colspec: Vec<ColSpec>,
    rows: Vec<EnvRow>,
    cells: Vec<MathNode>,
    number: EqNumber,
    labels: Vec<String>,
    phase: BeginPhase,
}

enum Cmd {
    Frac {
        style: FracStyle,
        num: Option<Box<MathNode>>,
        phase: Seq,
    },
    Binom {
        style: FracStyle,
        num: Option<Box<MathNode>>,
        phase: Seq,
    },
    PlainFrac {
        kind: PlainKind,
        num: Option<Box<MathNode>>,
        phase: Seq,
    },
    Genfrac {
        left: String,
        right: String,
        thickness: Option<Dim>,
        style: Option<u8>,
        num: Option<Box<MathNode>>,
        phase: Seq,
    },
    Accent {
        kind: AccentKind,
        phase: One,
    },
    CancelTo {
        value: Option<Box<MathNode>>,
        phase: Seq,
    },
    Not {
        phase: One,
    },
    Stack {
        over: bool,
        first: Option<Box<MathNode>>,
        phase: Seq,
    },
    Font {
        style: TextStyle,
        phase: One,
    },
    Phantom {
        kind: PhantomKind,
        phase: One,
    },
    Paint {
        which: Paint,
        a: Color,
        b: Color,
        phase: One,
    },
    Tag {
        star: bool,
        phase: One,
    },
    Sqrt {
        index: Option<Box<MathNode>>,
        phase: OptSeq,
    },
    Xarrow {
        arrow: String,
        under: Option<Box<MathNode>>,
        phase: OptSeq,
    },
    Delim {
        open: Delimiter,
        phase: One,
    },
    Tail {
        phase: One,
    },
    Adjust {
        kind: AdjustKind,
        phase: One,
    },
    Classed {
        kind: AtomKind,
        phase: One,
    },
    Prescript {
        sup: Option<Box<MathNode>>,
        sub: Option<Box<MathNode>>,
        phase: u8,
    },
    Size {
        name: &'static str,
        ratio: Dim,
        stop: Stop,
        phase: One,
    },
    Sideset(Box<SidesetState>),
    Substack(Box<SubstackState>),
    Begin(Box<BeginState>),
    Multicolumn {
        span: usize,
        spec: Vec<ColSpec>,
        phase: One,
    },
    Braket {
        kind: BraketKind,
        phase: One,
    },
}

enum Step {
    Call(Kind, bool),
    Again,
    Done(MathNode),
}

enum Classified {
    Node(MathNode),
    Cmd(Cmd),
}

enum OneOut {
    Step(Step),
    Node(MathNode),
}

enum Pair {
    Step(Step),
    Both(MathNode, MathNode),
}

impl Kind {
    fn list(stop: Stop) -> Self {
        Self::List(Box::new(ListState {
            stop,
            items: Vec::new(),
            phase: ListPhase::Scan,
            color: None,
        }))
    }

    fn group() -> Self {
        Self::Group(GroupPhase::Open)
    }

    fn arg_group() -> Self {
        Self::Group(GroupPhase::ArgOpen)
    }

    fn arg() -> Self {
        Self::Arg(ArgPhase::Dispatch)
    }

    fn atom() -> Self {
        Self::Atom(AtomPhase::Start)
    }

    fn nucleus() -> Self {
        Self::Nucleus(NuclPhase::Dispatch)
    }

    fn paren() -> Self {
        Self::Paren(Box::new(ParenState {
            items: Vec::new(),
            depth: 0,
            started: false,
            phase: ParenPhase::Scan,
        }))
    }

    fn scripts(nucleus: MathNode) -> Self {
        Self::Scripts(Box::new(ScriptState {
            nucleus: Some(Box::new(nucleus)),
            sub: None,
            sup: None,
            sup_from_prime: false,
            phase: ScriptPhase::Scan,
        }))
    }
}

fn internal(what: &str) -> ParseError {
    ParseError::Malformed(format!("internal: {what}"))
}

fn take_node(ready: &mut Option<MathNode>) -> Result<MathNode, ParseError> {
    ready.take().ok_or_else(|| internal("missing child value"))
}

fn push(
    frames: &mut Vec<Frame>,
    parser: &mut super::Parser,
    kind: Kind,
    counts: bool,
) -> Result<(), ParseError> {
    if counts && parser.depth >= parser.max_depth {
        return Err(ParseError::Malformed(format!(
            "input nests deeper than {} levels",
            parser.max_depth
        )));
    }
    if counts {
        parser.depth += 1;
    }
    frames.push(Frame { counts, kind });
    Ok(())
}

#[inline(never)]
fn drive(parser: &mut super::Parser, frames: &mut Vec<Frame>) -> Result<MathNode, ParseError> {
    let mut ready = None;
    loop {
        let Some(mut frame) = frames.pop() else {
            return Err(internal("empty parse stack"));
        };
        let action = step(parser, &mut frame.kind, &mut ready)?;
        match action {
            Step::Call(kind, counts) => {
                frames.push(frame);
                push(frames, parser, kind, counts)?;
                ready = None;
            }
            Step::Again => frames.push(frame),
            Step::Done(node) => {
                if frame.counts {
                    parser.depth -= 1;
                }
                if frames.is_empty() {
                    return Ok(node);
                }
                ready = Some(node);
            }
        }
    }
}

#[inline(never)]
fn step(
    parser: &mut super::Parser,
    kind: &mut Kind,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match kind {
        Kind::List(st) => step_list(parser, st, ready),
        Kind::Group(phase) => step_group(parser, phase, ready),
        Kind::Arg(phase) => step_arg(parser, phase, ready),
        Kind::Atom(phase) => step_atom(parser, phase, ready),
        Kind::Nucleus(phase) => step_nucleus(parser, phase, ready),
        Kind::Paren(st) => step_paren(parser, st, ready),
        Kind::Scripts(st) => step_scripts(parser, st, ready),
        Kind::Cmd(cmd) => step_cmd(parser, cmd, ready),
    }
}

#[inline(never)]
fn step_list(
    parser: &mut super::Parser,
    st: &mut ListState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match st.phase {
        ListPhase::WaitAtom => {
            st.items.push(take_node(ready)?);
            st.phase = ListPhase::Scan;
            return Ok(Step::Again);
        }
        ListPhase::WaitRest => {
            let rest = take_node(ready)?;
            let Some(c) = st.color.take() else {
                return Err(internal("color"));
            };
            st.items.push(MathNode::Color(c, Box::new(rest)));
            return Ok(Step::Done(wrap_row(mem::take(&mut st.items))));
        }
        ListPhase::Scan => {}
    }
    parser.skip_ws();
    let look = match parser.peek() {
        None => 0,
        Some(tok) if parser.is_stop(tok, st.stop) => 0,
        Some(Token::MathShift | Token::DisplayShift) => 1,
        Some(Token::Command(n)) if n == "color" => 2,
        Some(Token::Command(n)) if n == "definecolor" => 3,
        Some(_) => 4,
    };
    match look {
        0 => Ok(Step::Done(wrap_row(mem::take(&mut st.items)))),
        1 => Err(ParseError::Malformed("unexpected math shift".into())),
        2 => {
            parser.bump();
            let c = parser.parse_color_from_cmd()?;
            st.color = Some(c);
            st.phase = ListPhase::WaitRest;
            Ok(Step::Call(Kind::list(st.stop), true))
        }
        3 => {
            parser.bump();
            parser.parse_definecolor()?;
            Ok(Step::Again)
        }
        _ => {
            parser.stop = st.stop;
            st.phase = ListPhase::WaitAtom;
            Ok(Step::Call(Kind::atom(), false))
        }
    }
}

#[inline(never)]
fn step_group(
    parser: &mut super::Parser,
    phase: &mut GroupPhase,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        GroupPhase::Open | GroupPhase::ArgOpen => {
            let counts = *phase == GroupPhase::Open;
            match parser.bump() {
                Some(Token::BeginGroup) => {}
                _ => return Err(ParseError::Malformed("expected '{'".into())),
            }
            *phase = GroupPhase::Wait;
            Ok(Step::Call(Kind::list(Stop::group()), counts))
        }
        GroupPhase::Wait => match parser.bump() {
            Some(Token::EndGroup) => Ok(Step::Done(take_node(ready)?)),
            _ => Err(ParseError::Malformed("unmatched '{'".into())),
        },
    }
}

#[inline(never)]
fn step_arg(
    parser: &mut super::Parser,
    phase: &mut ArgPhase,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        ArgPhase::Dispatch => {
            parser.skip_ws();
            let look = match parser.peek() {
                Some(Token::BeginGroup) => 1,
                Some(Token::Char('(')) => 2,
                Some(_) => 3,
                None => 0,
            };
            *phase = ArgPhase::Wait;
            match look {
                1 => Ok(Step::Call(Kind::arg_group(), false)),
                2 => Ok(Step::Call(Kind::paren(), false)),
                3 => Ok(Step::Call(Kind::nucleus(), false)),
                _ => Err(ParseError::Malformed("missing argument".into())),
            }
        }
        ArgPhase::Wait => Ok(Step::Done(take_node(ready)?)),
    }
}

#[inline(never)]
fn step_atom(
    parser: &mut super::Parser,
    phase: &mut AtomPhase,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        AtomPhase::Start => {
            parser.skip_ws();
            if matches!(parser.peek(), Some(Token::Char('('))) && parser.script_follows_parens() {
                *phase = AtomPhase::GotNucleus;
                Ok(Step::Call(Kind::paren(), true))
            } else {
                *phase = AtomPhase::GotNucleus;
                Ok(Step::Call(Kind::nucleus(), false))
            }
        }
        AtomPhase::GotNucleus => {
            let mut nucleus = take_node(ready)?;
            let mut limits = None;
            loop {
                let look = match parser.peek_ws() {
                    Some(Token::Command(n)) if n == "limits" => Some(LimitsMode::Limits),
                    Some(Token::Command(n)) if n == "nolimits" => Some(LimitsMode::NoLimits),
                    Some(Token::Command(n)) if n == "displaylimits" => {
                        Some(LimitsMode::DisplayLimits)
                    }
                    _ => None,
                };
                match look {
                    Some(mode) => {
                        parser.bump();
                        limits = Some(mode);
                    }
                    None => break,
                }
            }
            if let Some(mode) = limits {
                nucleus = apply_limits_mode(nucleus, mode);
            }
            *phase = AtomPhase::GotScripts;
            Ok(Step::Call(Kind::scripts(nucleus), false))
        }
        AtomPhase::GotScripts => Ok(Step::Done(take_node(ready)?)),
    }
}

/// `\limits` / `\nolimits` on a text operator set its flag, as before.
/// `\displaylimits`, and any mode on a large operator or `\mathop` body,
/// wrap the nucleus in [`MathNode::OpLimits`] for the scripts that follow.
/// A mode after a plain atom is ignored, as it was before.
fn apply_limits_mode(mut nucleus: MathNode, mode: LimitsMode) -> MathNode {
    enum Shape {
        Operator,
        Wrap,
        Already,
        Ignore,
    }
    let shape = match &nucleus {
        MathNode::Operator(..) if mode != LimitsMode::DisplayLimits => Shape::Operator,
        MathNode::Operator(..)
        | MathNode::Sum(..)
        | MathNode::Product(..)
        | MathNode::Integral(..)
        | MathNode::Limit(_)
        | MathNode::Classed(AtomKind::Op, _) => Shape::Wrap,
        MathNode::OpLimits { .. } => Shape::Already,
        _ => Shape::Ignore,
    };
    match shape {
        Shape::Operator => {
            if let MathNode::Operator(_, slot) = &mut nucleus {
                *slot = mode == LimitsMode::Limits;
            }
            nucleus
        }
        Shape::Wrap => {
            if let MathNode::Operator(name, flag) = &mut nucleus {
                *flag = operator_limits(name).unwrap_or(true);
            }
            MathNode::OpLimits {
                mode,
                base: Box::new(nucleus),
                sub: None,
                sup: None,
            }
        }
        Shape::Already => {
            if let MathNode::OpLimits { mode: slot, .. } = &mut nucleus {
                *slot = mode;
            }
            nucleus
        }
        Shape::Ignore => nucleus,
    }
}

#[inline(never)]
fn step_nucleus(
    parser: &mut super::Parser,
    phase: &mut NuclPhase,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        NuclPhase::Wait => Ok(Step::Done(take_node(ready)?)),
        NuclPhase::Dispatch => {
            parser.skip_ws();
            match parser.peek().cloned() {
                None => Err(ParseError::Malformed("unexpected end of input".into())),
                Some(Token::Char('\'') | Token::Superscript | Token::Subscript) => {
                    Err(ParseError::Malformed("script has no base".into()))
                }
                Some(Token::BeginGroup) => {
                    *phase = NuclPhase::Wait;
                    Ok(Step::Call(Kind::group(), false))
                }
                Some(Token::Char(c)) => match nucleus_char(parser, c)? {
                    CharNucleus::Node(node) => Ok(Step::Done(node)),
                    CharNucleus::Sqrt => {
                        *phase = NuclPhase::Wait;
                        Ok(Step::Call(
                            Kind::Cmd(Box::new(Cmd::Sqrt {
                                index: None,
                                phase: OptSeq::Body,
                            })),
                            false,
                        ))
                    }
                },
                Some(Token::Command(name)) => {
                    parser.bump();
                    match classify(parser, &name)? {
                        Classified::Node(node) => Ok(Step::Done(node)),
                        Classified::Cmd(cmd) => {
                            *phase = NuclPhase::Wait;
                            Ok(Step::Call(Kind::Cmd(Box::new(cmd)), false))
                        }
                    }
                }
                Some(other) => Err(ParseError::Malformed(format!("unexpected token {other}"))),
            }
        }
    }
}

enum CharNucleus {
    Node(MathNode),
    Sqrt,
}

fn nucleus_char(parser: &mut super::Parser, c: char) -> Result<CharNucleus, ParseError> {
    if super::lexicon::is_superscript_char(c) {
        return Err(ParseError::Malformed("script has no base".into()));
    }
    if c == '\u{221A}' {
        parser.bump();
        return Ok(CharNucleus::Sqrt);
    }
    if c == '\u{2212}' {
        parser.bump();
        return Ok(CharNucleus::Node(MathNode::Atom('-', atom_kind('-'))));
    }
    if parser.bare_operators && c.is_ascii_alphabetic() {
        if let Some(node) = take_bare_word(parser) {
            return Ok(CharNucleus::Node(node));
        }
    }
    if let Some(name) = ascii_relation(parser, c) {
        return Ok(CharNucleus::Node(MathNode::Symbol(name.into())));
    }
    if parser.unicode_symbols {
        if let Some(name) = super::lexicon::unicode_symbol(c) {
            parser.bump();
            return Ok(CharNucleus::Node(MathNode::Symbol(name.into())));
        }
    }
    parser.bump();
    Ok(CharNucleus::Node(MathNode::Atom(c, atom_kind(c))))
}

fn take_bare_word(parser: &mut super::Parser) -> Option<MathNode> {
    if parser.pos < parser.plain_letters_until {
        return None;
    }
    let (end, word) = ascii_letter_run(parser);
    if let Some(node) = super::lexicon::bare_identifier(&word, parser.cases_depth > 0) {
        parser.pos = end;
        Some(node)
    } else {
        parser.plain_letters_until = end;
        None
    }
}

fn ascii_letter_run(parser: &super::Parser) -> (usize, String) {
    let mut end = parser.pos;
    let mut word = String::new();
    while let Some(Token::Char(c)) = parser.tokens.get(end) {
        if !c.is_ascii_alphabetic() {
            break;
        }
        word.push(*c);
        end += 1;
    }
    (end, word)
}

/// Adjacent `<=`, `>=`, and `!=` when `ascii_relations` is on. A space between
/// the two characters is not a match.
fn ascii_relation(parser: &mut super::Parser, c: char) -> Option<&'static str> {
    if !parser.ascii_relations {
        return None;
    }
    let name = match c {
        '<' => "leq",
        '>' => "geq",
        '!' => "neq",
        _ => return None,
    };
    match parser.tokens.get(parser.pos + 1) {
        Some(Token::Char('=')) => {
            parser.pos += 2;
            Some(name)
        }
        _ => None,
    }
}

fn peek_superscript_base(parser: &super::Parser) -> Option<char> {
    match parser.peek() {
        Some(Token::Char(c)) => super::lexicon::superscript_base(*c),
        _ => None,
    }
}

fn take_superscript_run(parser: &mut super::Parser) -> Result<MathNode, ParseError> {
    parser.skip_ws();
    let mut items = Vec::new();
    while let Some(base) = peek_superscript_base(parser) {
        parser.bump_raw();
        items.push(MathNode::Atom(base, atom_kind(base)));
    }
    if items.is_empty() {
        return Err(internal("superscript run"));
    }
    Ok(wrap_row(items))
}

#[inline(never)]
fn step_paren(
    parser: &mut super::Parser,
    st: &mut ParenState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    if st.phase == ParenPhase::WaitAtom {
        st.items.push(take_node(ready)?);
        st.phase = ParenPhase::Scan;
        return Ok(Step::Again);
    }
    if !st.started {
        match parser.bump() {
            Some(Token::Char('(')) => {}
            _ => return Err(ParseError::Malformed("expected '('".into())),
        }
        st.items.push(MathNode::Atom('(', AtomKind::Open));
        st.depth = 1;
        st.started = true;
    }
    parser.skip_ws();
    let look = match parser.peek() {
        None => 0,
        Some(Token::Char(')')) => 1,
        Some(Token::Char('(')) => 2,
        Some(_) => 3,
    };
    match look {
        0 => Err(ParseError::Malformed("unmatched '('".into())),
        1 => {
            parser.bump();
            st.items.push(MathNode::Atom(')', AtomKind::Close));
            st.depth -= 1;
            if st.depth == 0 {
                Ok(Step::Done(wrap_row(mem::take(&mut st.items))))
            } else {
                Ok(Step::Again)
            }
        }
        2 if parser.script_follows_parens() => {
            st.phase = ParenPhase::WaitAtom;
            Ok(Step::Call(Kind::atom(), false))
        }
        2 => {
            parser.bump();
            st.items.push(MathNode::Atom('(', AtomKind::Open));
            st.depth += 1;
            Ok(Step::Again)
        }
        _ => {
            st.phase = ParenPhase::WaitAtom;
            Ok(Step::Call(Kind::atom(), false))
        }
    }
}

#[inline(never)]
fn step_scripts(
    parser: &mut super::Parser,
    st: &mut ScriptState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match st.phase {
        ScriptPhase::WaitSub => {
            st.sub = Some(Box::new(take_node(ready)?));
            st.phase = ScriptPhase::Scan;
            return Ok(Step::Again);
        }
        ScriptPhase::WaitSup => {
            st.sup = Some(Box::new(take_node(ready)?));
            st.phase = ScriptPhase::Scan;
            return Ok(Step::Again);
        }
        ScriptPhase::Scan => {}
    }
    let sig = match parser.peek_ws() {
        Some(Token::Subscript) => 1,
        Some(Token::Superscript) => 2,
        Some(Token::Char('\'')) => 3,
        Some(Token::Char(c)) if super::lexicon::is_superscript_char(*c) => 4,
        _ => 0,
    };
    match sig {
        1 => {
            parser.bump();
            if st.sub.is_some() {
                return Err(ParseError::Malformed("double subscript".into()));
            }
            st.phase = ScriptPhase::WaitSub;
            Ok(Step::Call(Kind::arg(), true))
        }
        2 => {
            parser.bump();
            if st.sup_from_prime {
                let nucleus = unbox(st.nucleus.take(), "script nucleus")?;
                st.nucleus = Some(Box::new(apply_scripts(
                    nucleus,
                    st.sub.take().map(|n| *n),
                    st.sup.take().map(|n| *n),
                )));
                st.sup_from_prime = false;
                st.phase = ScriptPhase::WaitSup;
                Ok(Step::Call(Kind::arg(), true))
            } else if st.sup.is_some() {
                Err(ParseError::Malformed("double superscript".into()))
            } else {
                st.phase = ScriptPhase::WaitSup;
                Ok(Step::Call(Kind::arg(), true))
            }
        }
        3 => {
            parser.bump();
            let prime = if parser.prime_symbol {
                MathNode::Symbol("prime".into())
            } else {
                MathNode::Atom('′', AtomKind::Ord)
            };
            st.sup = Some(Box::new(match st.sup.take() {
                None => prime,
                Some(prev) => push_prime(*prev, prime, st.sup_from_prime),
            }));
            st.sup_from_prime = true;
            Ok(Step::Again)
        }
        4 => {
            let body = take_superscript_run(parser)?;
            if st.sup_from_prime {
                let nucleus = unbox(st.nucleus.take(), "script nucleus")?;
                st.nucleus = Some(Box::new(apply_scripts(
                    nucleus,
                    st.sub.take().map(|n| *n),
                    st.sup.take().map(|n| *n),
                )));
                st.sup = Some(Box::new(body));
                st.sup_from_prime = false;
                Ok(Step::Again)
            } else if st.sup.is_some() {
                Err(ParseError::Malformed("double superscript".into()))
            } else {
                st.sup = Some(Box::new(body));
                Ok(Step::Again)
            }
        }
        _ => {
            let nucleus = unbox(st.nucleus.take(), "script nucleus")?;
            Ok(Step::Done(apply_scripts(
                nucleus,
                st.sub.take().map(|n| *n),
                st.sup.take().map(|n| *n),
            )))
        }
    }
}

fn unbox(node: Option<Box<MathNode>>, what: &str) -> Result<MathNode, ParseError> {
    match node {
        Some(node) => Ok(*node),
        None => Err(internal(what)),
    }
}

/// Append one prime to a superscript. When the previous token was also a
/// prime, `prev` is the run so far, so the run stays one flat row and the
/// printer never nests deeper than the source. `MathNode` implements `Drop`,
/// so the row is extended in place rather than destructured.
fn push_prime(mut prev: MathNode, prime: MathNode, run: bool) -> MathNode {
    if run {
        if let MathNode::Row(items) = &mut prev {
            items.push(prime);
            return prev;
        }
    }
    MathNode::Row(vec![prev, prime])
}

fn pair(
    num: &mut Option<Box<MathNode>>,
    phase: &mut Seq,
    ready: &mut Option<MathNode>,
) -> Result<Pair, ParseError> {
    match *phase {
        Seq::First => {
            *phase = Seq::Second;
            Ok(Pair::Step(Step::Call(Kind::arg(), true)))
        }
        Seq::Second => {
            *num = Some(Box::new(take_node(ready)?));
            *phase = Seq::Finish;
            Ok(Pair::Step(Step::Call(Kind::arg(), true)))
        }
        Seq::Finish => {
            let second = take_node(ready)?;
            let first = unbox(num.take(), "pair")?;
            Ok(Pair::Both(first, second))
        }
    }
}

fn one_call(
    phase: &mut One,
    ready: &mut Option<MathNode>,
    counts: bool,
    kind: impl FnOnce() -> Kind,
) -> Result<OneOut, ParseError> {
    match *phase {
        One::Need => {
            *phase = One::Got;
            Ok(OneOut::Step(Step::Call(kind(), counts)))
        }
        One::Got => Ok(OneOut::Node(take_node(ready)?)),
    }
}

#[inline(never)]
fn step_cmd(
    parser: &mut super::Parser,
    cmd: &mut Cmd,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match cmd {
        Cmd::Frac { style, num, phase } => match pair(num, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(n, d) => {
                if is_empty_node(&n) && is_empty_node(&d) {
                    return Err(ParseError::Malformed("empty fraction".into()));
                }
                Ok(Step::Done(MathNode::Fraction(
                    style.clone(),
                    Box::new(n),
                    Box::new(d),
                )))
            }
        },
        Cmd::Binom { style, num, phase } => match pair(num, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(n, k) => {
                if is_empty_node(&n) && is_empty_node(&k) {
                    return Err(ParseError::Malformed("empty binomial".into()));
                }
                Ok(Step::Done(MathNode::Delimited(
                    Delimiter::Char('('),
                    Box::new(MathNode::Fraction(style.clone(), Box::new(n), Box::new(k))),
                    Delimiter::Char(')'),
                )))
            }
        },
        Cmd::PlainFrac { kind, num, phase } => match pair(num, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(n, d) => Ok(Step::Done(match kind {
                PlainKind::Above(dim) => MathNode::Above(dim.clone(), Box::new(n), Box::new(d)),
                PlainKind::Atop => MathNode::Fraction(FracStyle::Atop, Box::new(n), Box::new(d)),
                PlainKind::Brace => MathNode::Delimited(
                    Delimiter::Named("{".into()),
                    Box::new(MathNode::Fraction(
                        FracStyle::Atop,
                        Box::new(n),
                        Box::new(d),
                    )),
                    Delimiter::Named("}".into()),
                ),
                PlainKind::Brack => MathNode::Delimited(
                    Delimiter::Char('['),
                    Box::new(MathNode::Fraction(
                        FracStyle::Atop,
                        Box::new(n),
                        Box::new(d),
                    )),
                    Delimiter::Char(']'),
                ),
            })),
        },
        Cmd::Genfrac {
            left,
            right,
            thickness,
            style,
            num,
            phase,
        } => match pair(num, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(n, d) => {
                let frac = MathNode::Fraction(
                    FracStyle::Genfrac {
                        thickness: thickness.clone(),
                        style: *style,
                    },
                    Box::new(n),
                    Box::new(d),
                );
                if left.is_empty() && right.is_empty() {
                    return Ok(Step::Done(frac));
                }
                Ok(Step::Done(MathNode::Delimited(
                    delim_from_text(left)?,
                    Box::new(frac),
                    delim_from_text(right)?,
                )))
            }
        },
        Cmd::CancelTo { value, phase } => match pair(value, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(value, expr) => {
                if is_empty_node(&expr) {
                    return Err(ParseError::Malformed("empty accent base".into()));
                }
                Ok(Step::Done(MathNode::CancelTo(
                    Box::new(value),
                    Box::new(expr),
                )))
            }
        },
        Cmd::Stack { over, first, phase } => match pair(first, phase, ready)? {
            Pair::Step(step) => Ok(step),
            Pair::Both(extra, base) => {
                let (above, below) = if *over {
                    (Some(Box::new(extra)), None)
                } else {
                    (None, Some(Box::new(extra)))
                };
                Ok(Step::Done(MathNode::OverUnder(
                    Box::new(base),
                    above,
                    below,
                )))
            }
        },
        Cmd::Accent { kind, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => {
                if is_empty_node(&body) {
                    return Err(ParseError::Malformed("empty accent base".into()));
                }
                Ok(Step::Done(MathNode::Accent(Box::new(body), *kind)))
            }
        },
        Cmd::Not { phase } => match one_call(phase, ready, false, Kind::nucleus)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Accent(
                Box::new(body),
                AccentKind::Not,
            ))),
        },
        Cmd::Tail { phase } => match one_call(phase, ready, false, Kind::nucleus)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(body)),
        },
        Cmd::Font { style, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(inner) => Ok(Step::Done(collapse_text(apply_text_style(inner, *style)))),
        },
        Cmd::Phantom { kind, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Phantom(*kind, Box::new(body)))),
        },
        Cmd::Paint { which, a, b, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => {
                let body = Box::new(body);
                Ok(Step::Done(match *which {
                    Paint::Text => MathNode::TextColor(*a, body),
                    Paint::Box => MathNode::ColorBox(*a, body),
                    Paint::Fbox => MathNode::FColorBox(*a, *b, body),
                }))
            }
        },
        Cmd::Tag { star, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Tag {
                star: *star,
                body: Box::new(body),
            })),
        },
        Cmd::Sqrt { index, phase } => step_sqrt(parser, index, phase, ready),
        Cmd::Xarrow {
            arrow,
            under,
            phase,
        } => step_xarrow(parser, arrow, under, phase, ready),
        Cmd::Delim { open, phase } => step_delim(parser, open, phase, ready),
        Cmd::Adjust { kind, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Adjust(kind.clone(), Box::new(body)))),
        },
        Cmd::Size {
            name,
            ratio,
            stop,
            phase,
        } => match *phase {
            One::Need => {
                *phase = One::Got;
                Ok(Step::Call(Kind::list(*stop), true))
            }
            One::Got => Ok(Step::Done(MathNode::Adjust(
                AdjustKind::Scale {
                    name: (*name).to_string(),
                    ratio: ratio.clone(),
                },
                Box::new(take_node(ready)?),
            ))),
        },
        Cmd::Classed { kind, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Classed(*kind, Box::new(body)))),
        },
        Cmd::Prescript { sup, sub, phase } => step_prescript(sup, sub, phase, ready),
        Cmd::Sideset(st) => step_sideset(parser, st, ready),
        Cmd::Multicolumn { span, spec, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(MathNode::Multicolumn(
                *span,
                mem::take(spec),
                Box::new(body),
            ))),
        },
        Cmd::Braket { kind, phase } => match one_call(phase, ready, true, Kind::arg)? {
            OneOut::Step(step) => Ok(step),
            OneOut::Node(body) => Ok(Step::Done(braket_node(*kind, body))),
        },
        Cmd::Substack(st) => step_substack(parser, st, ready),
        Cmd::Begin(st) => step_begin(parser, st, ready),
    }
}

fn step_sqrt(
    parser: &mut super::Parser,
    index: &mut Option<Box<MathNode>>,
    phase: &mut OptSeq,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        OptSeq::Bracket => {
            *phase = OptSeq::AfterBracket;
            Ok(Step::Call(Kind::list(Stop::index()), true))
        }
        OptSeq::AfterBracket => {
            *index = Some(Box::new(take_node(ready)?));
            match parser.bump() {
                Some(Token::Char(']')) => {}
                _ => {
                    return Err(ParseError::Malformed(
                        "expected ']' after \\sqrt index".into(),
                    ))
                }
            }
            *phase = OptSeq::Finish;
            Ok(Step::Call(Kind::arg(), true))
        }
        OptSeq::Body => {
            *phase = OptSeq::Finish;
            Ok(Step::Call(Kind::arg(), true))
        }
        OptSeq::Finish => {
            let body = take_node(ready)?;
            Ok(Step::Done(MathNode::Radical(index.take(), Box::new(body))))
        }
    }
}

fn step_xarrow(
    parser: &mut super::Parser,
    arrow: &mut String,
    under: &mut Option<Box<MathNode>>,
    phase: &mut OptSeq,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        OptSeq::Bracket => {
            *phase = OptSeq::AfterBracket;
            Ok(Step::Call(Kind::list(Stop::index()), true))
        }
        OptSeq::AfterBracket => {
            *under = Some(Box::new(take_node(ready)?));
            match parser.bump() {
                Some(Token::Char(']')) => {}
                _ => {
                    return Err(ParseError::Malformed(
                        "expected ']' after x-arrow optional argument".into(),
                    ))
                }
            }
            *phase = OptSeq::Finish;
            Ok(Step::Call(Kind::arg(), true))
        }
        OptSeq::Body => {
            *phase = OptSeq::Finish;
            Ok(Step::Call(Kind::arg(), true))
        }
        OptSeq::Finish => {
            let over = take_node(ready)?;
            Ok(Step::Done(MathNode::OverUnder(
                Box::new(MathNode::Symbol(mem::take(arrow))),
                Some(Box::new(over)),
                under.take(),
            )))
        }
    }
}

fn step_delim(
    parser: &mut super::Parser,
    open: &mut Delimiter,
    phase: &mut One,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match one_call(phase, ready, true, || Kind::list(Stop::delim()))? {
        OneOut::Step(step) => Ok(step),
        OneOut::Node(body) => {
            match parser.bump() {
                Some(Token::Command(n)) if n == "right" => {}
                _ => return Err(ParseError::UnmatchedDelimiter),
            }
            let close = parser.parse_delimiter()?;
            let open = mem::replace(open, Delimiter::Empty);
            // a fraction straight inside Delimited is one with delimiters of
            // its own (\binom, \genfrac). \left and \right put theirs around
            // a fraction that keeps its null delimiters, so a lone one stays
            // in a row
            let body = if matches!(body, MathNode::Fraction(..)) {
                MathNode::Row(vec![body])
            } else {
                body
            };
            Ok(Step::Done(MathNode::Delimited(open, Box::new(body), close)))
        }
    }
}

fn step_prescript(
    sup: &mut Option<Box<MathNode>>,
    sub: &mut Option<Box<MathNode>>,
    phase: &mut u8,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match *phase {
        0 => {
            *phase = 1;
            Ok(Step::Call(Kind::arg(), true))
        }
        1 => {
            let node = take_node(ready)?;
            *sup = if is_empty_node(&node) {
                None
            } else {
                Some(Box::new(node))
            };
            *phase = 2;
            Ok(Step::Call(Kind::arg(), true))
        }
        2 => {
            let node = take_node(ready)?;
            *sub = if is_empty_node(&node) {
                None
            } else {
                Some(Box::new(node))
            };
            *phase = 3;
            Ok(Step::Call(Kind::arg(), true))
        }
        _ => Ok(Step::Done(MathNode::Prescript {
            sup: sup.take(),
            sub: sub.take(),
            body: Box::new(take_node(ready)?),
        })),
    }
}

#[inline(never)]
fn step_sideset(
    parser: &mut super::Parser,
    st: &mut SidesetState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match st.phase {
        SidesetPhase::Open => {
            parser.skip_ws();
            match parser.bump_raw() {
                Some(Token::BeginGroup) => {}
                _ => return Err(ParseError::Malformed("expected '{' after \\sideset".into())),
            }
            st.phase = SidesetPhase::Scan;
            Ok(Step::Again)
        }
        SidesetPhase::Scan => {
            parser.skip_ws();
            match parser.peek().cloned() {
                Some(Token::Superscript) => {
                    parser.bump_raw();
                    if st.sup.is_some() {
                        return Err(ParseError::Malformed("double superscript".into()));
                    }
                    st.phase = SidesetPhase::WaitSup;
                    Ok(Step::Call(Kind::arg(), true))
                }
                Some(Token::Subscript) => {
                    parser.bump_raw();
                    if st.sub.is_some() {
                        return Err(ParseError::Malformed("double subscript".into()));
                    }
                    st.phase = SidesetPhase::WaitSub;
                    Ok(Step::Call(Kind::arg(), true))
                }
                Some(Token::EndGroup) => {
                    parser.bump_raw();
                    st.phase = SidesetPhase::Finish;
                    Ok(Step::Call(Kind::arg(), true))
                }
                _ => Err(ParseError::Malformed(
                    "\\sideset argument holds only ^ and _ scripts".into(),
                )),
            }
        }
        SidesetPhase::WaitSup => {
            let node = take_node(ready)?;
            st.sup = if is_empty_node(&node) {
                None
            } else {
                Some(Box::new(node))
            };
            st.phase = SidesetPhase::Scan;
            Ok(Step::Again)
        }
        SidesetPhase::WaitSub => {
            let node = take_node(ready)?;
            st.sub = if is_empty_node(&node) {
                None
            } else {
                Some(Box::new(node))
            };
            st.phase = SidesetPhase::Scan;
            Ok(Step::Again)
        }
        SidesetPhase::Finish => Ok(Step::Done(MathNode::Sideset {
            sup: st.sup.take(),
            sub: st.sub.take(),
            body: Box::new(take_node(ready)?),
        })),
    }
}

#[inline(never)]
fn step_substack(
    parser: &mut super::Parser,
    st: &mut SubstackState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    match st.phase {
        SubPhase::Open => {
            match parser.bump() {
                Some(Token::BeginGroup) => {}
                _ => {
                    return Err(ParseError::Malformed(
                        "expected '{' after \\substack".into(),
                    ))
                }
            }
            st.phase = SubPhase::Scan;
            Ok(Step::Again)
        }
        SubPhase::Scan => {
            parser.skip_ws();
            if matches!(parser.peek(), Some(Token::EndGroup)) {
                parser.bump();
                return finish_substack(st);
            }
            st.phase = SubPhase::WaitLine;
            Ok(Step::Call(Kind::list(Stop::substack_line()), true))
        }
        SubPhase::WaitLine => {
            st.lines.push(take_node(ready)?);
            parser.skip_ws();
            let look = match parser.peek() {
                Some(Token::Command(n)) if n == "\\" || n == "cr" => 1,
                Some(Token::EndGroup) => 2,
                None => 0,
                Some(_) => 3,
            };
            match look {
                1 => {
                    parser.bump();
                    st.phase = SubPhase::Scan;
                    Ok(Step::Again)
                }
                2 => {
                    parser.bump();
                    finish_substack(st)
                }
                0 => Err(ParseError::Malformed("unmatched '{' in \\substack".into())),
                _ => {
                    let Some(tok) = parser.peek().cloned() else {
                        return Err(internal("substack token"));
                    };
                    Err(ParseError::Malformed(format!(
                        "unexpected token {tok} in \\substack"
                    )))
                }
            }
        }
    }
}

fn finish_substack(st: &mut SubstackState) -> Result<Step, ParseError> {
    if st.lines.is_empty() {
        return Err(ParseError::Malformed("empty \\substack".into()));
    }
    Ok(Step::Done(MathNode::Substack(mem::take(&mut st.lines))))
}

#[inline(never)]
fn step_begin(
    parser: &mut super::Parser,
    st: &mut BeginState,
    ready: &mut Option<MathNode>,
) -> Result<Step, ParseError> {
    if st.phase == BeginPhase::Cell {
        let cell = take_node(ready)?;
        let cell = peel_row_meta(cell, &mut st.number, &mut st.labels);
        st.cells.push(cell);
        parser.skip_ws();
        let look = match parser.peek() {
            Some(Token::AlignmentTab) => 1,
            Some(Token::Char('@')) if st.style == MatrixStyle::Cd => 5,
            Some(Token::Command(n)) if n == "\\" || n == "cr" => 2,
            Some(Token::Command(n)) if n == "end" => 3,
            None => 0,
            Some(_) => 4,
        };
        return match look {
            1 => {
                parser.bump();
                parser.skip_ws();
                if st.style == MatrixStyle::Cd && matches!(parser.peek(), Some(Token::Char('@'))) {
                    return cd_arrow_cell(parser, st);
                }
                Ok(Step::Call(Kind::list(cell_stop(st.style)), true))
            }
            5 => cd_arrow_cell(parser, st),
            2 => {
                parser.bump();
                push_row(st);
                parser.skip_ws();
                if matches!(parser.peek(), Some(Token::Command(n)) if n == "end") {
                    finish_begin(parser, st)
                } else {
                    st.phase = BeginPhase::Row;
                    Ok(Step::Again)
                }
            }
            3 => {
                push_row(st);
                finish_begin(parser, st)
            }
            0 => Err(ParseError::Malformed(
                "unmatched \\begin (missing \\end)".into(),
            )),
            _ => {
                // In CD an object cell follows an arrow cell with no
                // separator: `A @>f>> B` is three cells.
                if st.style == MatrixStyle::Cd
                    && matches!(st.cells.last(), Some(MathNode::CdArrow(..)))
                {
                    return Ok(Step::Call(Kind::list(cell_stop(st.style)), true));
                }
                let Some(tok) = parser.peek().cloned() else {
                    return Err(internal("environment token"));
                };
                Err(ParseError::Malformed(format!(
                    "unexpected token {tok} in environment body"
                )))
            }
        };
    }
    parser.skip_ws();
    if st.style == MatrixStyle::Cd && matches!(parser.peek(), Some(Token::Char('@'))) {
        st.phase = BeginPhase::Cell;
        return cd_arrow_cell(parser, st);
    }
    let look = match parser.peek() {
        Some(Token::Command(n)) if n == "end" => 1,
        Some(Token::Command(n)) if n == "hline" => 2,
        Some(Token::Command(n)) if n == "intertext" => 3,
        Some(Token::Command(n)) if n == "cline" => 4,
        Some(Token::Command(n)) if n == "hdashline" => 5,
        _ => 0,
    };
    match look {
        1 => finish_begin(parser, st),
        2 => {
            parser.bump();
            st.rows.push(EnvRow::Hline);
            Ok(Step::Again)
        }
        4 => {
            parser.bump();
            let arg = parser.collect_group_text()?;
            let (a, b) = parse_cline_arg(&arg)?;
            st.rows.push(EnvRow::Cline(a, b));
            Ok(Step::Again)
        }
        5 => {
            parser.bump();
            st.rows.push(EnvRow::Hdashline);
            Ok(Step::Again)
        }
        3 => {
            parser.bump();
            let run = parser.text_run()?;
            st.rows.push(EnvRow::Intertext(Box::new(MathNode::Text(
                run,
                TextStyle::Text,
            ))));
            Ok(Step::Again)
        }
        _ => {
            st.phase = BeginPhase::Cell;
            Ok(Step::Call(Kind::list(cell_stop(st.style)), true))
        }
    }
}

fn cell_stop(style: MatrixStyle) -> Stop {
    if style == MatrixStyle::Cd {
        Stop::cd_cell()
    } else {
        Stop::cell()
    }
}

fn push_row(st: &mut BeginState) {
    let cells = mem::take(&mut st.cells);
    let number = mem::replace(&mut st.number, EqNumber::Default);
    let labels = mem::take(&mut st.labels);
    st.rows.push(finish_env_row(cells, number, labels));
}

fn finish_begin(parser: &mut super::Parser, st: &mut BeginState) -> Result<Step, ParseError> {
    parser.expect_end(&st.name)?;
    // Declared column budgets are checked against the rows as written:
    // amsmath errors when a row has more alignment columns than declared.
    let max_cells = match st.style {
        MatrixStyle::Alignat | MatrixStyle::AlignatStar | MatrixStyle::Alignedat => {
            Some(st.colspec.len().saturating_mul(2))
        }
        MatrixStyle::Eqnarray | MatrixStyle::EqnarrayStar => Some(3),
        MatrixStyle::Subarray => Some(1),
        _ => None,
    };
    if let Some(max) = max_cells {
        for row in &st.rows {
            if let EnvRow::Cells { cells, .. } = row {
                if cells.len() > max {
                    return Err(ParseError::Malformed(format!(
                        "too many columns in {} ({} > {max})",
                        st.name,
                        cells.len()
                    )));
                }
            }
        }
    }
    if matches!(
        st.style,
        MatrixStyle::Cases | MatrixStyle::Dcases | MatrixStyle::Rcases
    ) {
        parser.cases_depth = parser.cases_depth.saturating_sub(1);
    }
    Ok(Step::Done(MathNode::Matrix(
        st.style,
        mem::take(&mut st.colspec),
        mem::take(&mut st.rows),
    )))
}

#[inline(never)]
fn classify(parser: &mut super::Parser, name: &str) -> Result<Classified, ParseError> {
    match name {
        "frac" | "dfrac" | "tfrac" | "cfrac" => {
            let style = match name {
                "dfrac" => FracStyle::Dfrac,
                "tfrac" => FracStyle::Tfrac,
                "cfrac" => FracStyle::Cfrac,
                _ => FracStyle::Frac,
            };
            Ok(Classified::Cmd(Cmd::Frac {
                style,
                num: None,
                phase: Seq::First,
            }))
        }
        "\\" | "cr" => Err(ParseError::RowBreakOutside),
        "binom" | "dbinom" | "tbinom" => Ok(Classified::Cmd(Cmd::Binom {
            style: match name {
                "dbinom" => FracStyle::Dbinom,
                "tbinom" => FracStyle::Tbinom,
                _ => FracStyle::Binom,
            },
            num: None,
            phase: Seq::First,
        })),
        "genfrac" => {
            let left = parser.collect_group_text()?;
            let right = parser.collect_group_text()?;
            delim_from_text(&left)?;
            delim_from_text(&right)?;
            let thickness_text = parser.collect_group_text()?;
            let thickness = if thickness_text.trim().is_empty() {
                None
            } else {
                let d = parse_tex_dim(&thickness_text)?;
                if d.cmp(&Dim::zero()) == Some(core::cmp::Ordering::Less) {
                    return Err(ParseError::Malformed(
                        "genfrac thickness must not be negative".into(),
                    ));
                }
                Some(d)
            };
            let style_text = parser.collect_group_text()?;
            let style = match style_text.trim() {
                "" => None,
                "0" => Some(0),
                "1" => Some(1),
                "2" => Some(2),
                "3" => Some(3),
                other => {
                    return Err(ParseError::Malformed(format!(
                        "genfrac style must be 0, 1, 2, 3 or empty, found `{other}`"
                    )))
                }
            };
            Ok(Classified::Cmd(Cmd::Genfrac {
                left,
                right,
                thickness,
                style,
                num: None,
                phase: Seq::First,
            }))
        }
        "sqrt" => {
            let phase = if matches!(parser.peek_ws(), Some(Token::Char('['))) {
                parser.bump();
                OptSeq::Bracket
            } else {
                OptSeq::Body
            };
            Ok(Classified::Cmd(Cmd::Sqrt { index: None, phase }))
        }
        "left" => {
            let open = parser.parse_delimiter()?;
            Ok(Classified::Cmd(Cmd::Delim {
                open,
                phase: One::Need,
            }))
        }
        "right" => Err(ParseError::UnmatchedDelimiter),
        "begin" => start_begin(parser),
        "end" => Err(ParseError::Malformed("unexpected \\end".into())),
        "over" => Err(ParseError::Malformed("\\over outside a group".into())),
        "choose" => Err(ParseError::Malformed("\\choose outside a group".into())),
        "atop" => Ok(Classified::Cmd(Cmd::PlainFrac {
            kind: PlainKind::Atop,
            num: None,
            phase: Seq::First,
        })),
        "brace" => Ok(Classified::Cmd(Cmd::PlainFrac {
            kind: PlainKind::Brace,
            num: None,
            phase: Seq::First,
        })),
        "brack" => Ok(Classified::Cmd(Cmd::PlainFrac {
            kind: PlainKind::Brack,
            num: None,
            phase: Seq::First,
        })),
        "above" => {
            let dim = parse_tex_dim(&parser.collect_group_text()?)?;
            Ok(Classified::Cmd(Cmd::PlainFrac {
                kind: PlainKind::Above(dim),
                num: None,
                phase: Seq::First,
            }))
        }
        "hat" => accent(AccentKind::Hat),
        "check" => accent(AccentKind::Check),
        "breve" => accent(AccentKind::Breve),
        "acute" => accent(AccentKind::Acute),
        "grave" => accent(AccentKind::Grave),
        "tilde" => accent(AccentKind::Tilde),
        "bar" => accent(AccentKind::Bar),
        "vec" => accent(AccentKind::Vec),
        "dot" => accent(AccentKind::Dot),
        "ddot" => accent(AccentKind::Ddot),
        "dddot" => accent(AccentKind::Dddot),
        "ddddot" => accent(AccentKind::Ddddot),
        "widehat" => accent(AccentKind::WideHat),
        "widetilde" => accent(AccentKind::WideTilde),
        "overline" => accent(AccentKind::Overline),
        "underline" => accent(AccentKind::Underline),
        "overbrace" => accent(AccentKind::Overbrace),
        "underbrace" => accent(AccentKind::Underbrace),
        "overleftarrow" => accent(AccentKind::Overleftarrow),
        "overrightarrow" => accent(AccentKind::Overrightarrow),
        "overleftrightarrow" => accent(AccentKind::Overleftrightarrow),
        "underleftarrow" => accent(AccentKind::Underleftarrow),
        "underrightarrow" => accent(AccentKind::Underrightarrow),
        "underleftrightarrow" => accent(AccentKind::Underleftrightarrow),
        "cancel" => accent(AccentKind::Cancel),
        "bcancel" => accent(AccentKind::BCancel),
        "xcancel" => accent(AccentKind::XCancel),
        "boxed" | "fbox" => accent(AccentKind::Boxed),
        "mathring" => accent(AccentKind::Ring),
        "overgroup" => accent(AccentKind::Overgroup),
        "undergroup" => accent(AccentKind::Undergroup),
        "utilde" => accent(AccentKind::Utilde),
        "Overrightarrow" => accent(AccentKind::OverRightArrow),
        "overparen" => accent(AccentKind::Overparen),
        "underparen" => accent(AccentKind::Underparen),
        "overbracket" => accent(AccentKind::Overbracket),
        "underbracket" => accent(AccentKind::Underbracket),
        "textcircled" => accent(AccentKind::Circled),
        "cancelto" => Ok(Classified::Cmd(Cmd::CancelTo {
            value: None,
            phase: Seq::First,
        })),
        "not" => Ok(Classified::Cmd(Cmd::Not { phase: One::Need })),
        "overset" | "stackrel" => Ok(Classified::Cmd(Cmd::Stack {
            over: true,
            first: None,
            phase: Seq::First,
        })),
        "underset" => Ok(Classified::Cmd(Cmd::Stack {
            over: false,
            first: None,
            phase: Seq::First,
        })),
        "mathrm" | "textrm" => font(TextStyle::Rm),
        "mathbf" | "textbf" => font(TextStyle::Bf),
        "mathit" | "textit" => font(TextStyle::It),
        "mathsf" | "textsf" => font(TextStyle::Sf),
        "mathtt" | "texttt" => font(TextStyle::Tt),
        "mathbb" => font(TextStyle::Bb),
        "mathcal" => font(TextStyle::Cal),
        "mathfrak" => font(TextStyle::Frak),
        "mathscr" => font(TextStyle::Scr),
        "boldsymbol" | "bm" => font(TextStyle::Boldsymbol),
        "pmb" => font(TextStyle::Pmb),
        "bold" => font(TextStyle::Bf),
        "Bbb" => font(TextStyle::Bb),
        "mathbfit" => font(TextStyle::BfIt),
        "mathsfit" => font(TextStyle::SfIt),
        "mathbfsf" => font(TextStyle::BfSf),
        "mathbffrak" => font(TextStyle::BfFrak),
        "textnormal" | "textup" => Ok(Classified::Node(parser.parse_text(TextStyle::Rm)?)),
        "textsl" => Ok(Classified::Node(parser.parse_text(TextStyle::Sl)?)),
        "textsc" => Ok(Classified::Node(parser.parse_text(TextStyle::Sc)?)),
        "emph" => Ok(Classified::Node(parser.parse_text(TextStyle::It)?)),
        "ensuremath" => Ok(Classified::Cmd(Cmd::Tail { phase: One::Need })),
        "tiny" | "scriptsize" | "footnotesize" | "small" | "normalsize" | "large" | "Large"
        | "LARGE" | "huge" | "Huge" => {
            let (name, ratio): (&'static str, Dim) = match name {
                "tiny" => ("tiny", Dim::ratio(1, 2)),
                "scriptsize" => ("scriptsize", Dim::ratio(7, 10)),
                "footnotesize" => ("footnotesize", Dim::ratio(4, 5)),
                "small" => ("small", Dim::ratio(9, 10)),
                "normalsize" => ("normalsize", Dim::one()),
                "large" => ("large", Dim::ratio(6, 5)),
                "Large" => ("Large", Dim::ratio(36, 25)),
                "LARGE" => ("LARGE", Dim::ratio(216, 125)),
                "huge" => ("huge", Dim::ratio(1037, 500)),
                _ => ("Huge", Dim::ratio(311, 125)),
            };
            Ok(Classified::Cmd(Cmd::Size {
                name,
                ratio,
                stop: parser.stop,
                phase: One::Need,
            }))
        }
        "xrightarrow" => start_xarrow(parser, "longrightarrow"),
        "xleftarrow" => start_xarrow(parser, "longleftarrow"),
        "xmapsto" => start_xarrow(parser, "longmapsto"),
        "xLeftarrow" => start_xarrow(parser, "Longleftarrow"),
        "xRightarrow" => start_xarrow(parser, "Longrightarrow"),
        "xleftrightarrow" => start_xarrow(parser, "longleftrightarrow"),
        "xLeftrightarrow" => start_xarrow(parser, "Longleftrightarrow"),
        "xhookleftarrow" => start_xarrow(parser, "hookleftarrow"),
        "xhookrightarrow" => start_xarrow(parser, "hookrightarrow"),
        "xtwoheadleftarrow" => start_xarrow(parser, "twoheadleftarrow"),
        "xtwoheadrightarrow" => start_xarrow(parser, "twoheadrightarrow"),
        "xleftharpoonup" => start_xarrow(parser, "leftharpoonup"),
        "xleftharpoondown" => start_xarrow(parser, "leftharpoondown"),
        "xrightharpoonup" => start_xarrow(parser, "rightharpoonup"),
        "xrightharpoondown" => start_xarrow(parser, "rightharpoondown"),
        "xlongequal" => start_xarrow(parser, "longequal"),
        "colonapprox" | "Colonapprox" | "colonsim" | "Colonsim" | "approxcolon" | "Approxcolon"
        | "simcolon" | "Simcolon" | "colondash" | "Colondash" | "dashcolon" | "Dashcolon"
        | "Eqcolon" | "Eqqcolon" => {
            // mathtools colon relations with no single Unicode glyph:
            // the two parts kerned together as one relation.
            #[derive(Clone, Copy)]
            enum Part {
                Colon,
                DblColon,
                Approx,
                Sim,
                Dash,
                Eq,
            }
            use Part::*;
            let (a, b) = match name {
                "colonapprox" => (Colon, Approx),
                "Colonapprox" => (DblColon, Approx),
                "colonsim" => (Colon, Sim),
                "Colonsim" => (DblColon, Sim),
                "approxcolon" => (Approx, Colon),
                "Approxcolon" => (Approx, DblColon),
                "simcolon" => (Sim, Colon),
                "Simcolon" => (Sim, DblColon),
                "colondash" => (Colon, Dash),
                "Colondash" => (DblColon, Dash),
                "dashcolon" => (Dash, Colon),
                "Dashcolon" => (Dash, DblColon),
                _ => (Eq, DblColon),
            };
            let part = |p: Part| match p {
                Colon => MathNode::Symbol("colon".into()),
                DblColon => MathNode::Symbol("dblcolon".into()),
                Approx => MathNode::Symbol("approx".into()),
                Sim => MathNode::Symbol("sim".into()),
                Dash => MathNode::Atom('-', AtomKind::Bin),
                Eq => MathNode::Atom('=', AtomKind::Rel),
            };
            Ok(Classified::Node(MathNode::Classed(
                AtomKind::Rel,
                Box::new(MathNode::Row(vec![
                    part(a),
                    MathNode::Space(SpaceKind::Hspace(Dim::ratio(-1, 10))),
                    part(b),
                ])),
            )))
        }
        "bra" | "ket" | "braket" | "Bra" | "Ket" | "Braket" => {
            let kind = match name {
                "bra" => BraketKind::Bra,
                "ket" => BraketKind::Ket,
                "braket" => BraketKind::Braket,
                "Bra" => BraketKind::BigBra,
                "Ket" => BraketKind::BigKet,
                _ => BraketKind::BigBraket,
            };
            Ok(Classified::Cmd(Cmd::Braket {
                kind,
                phase: One::Need,
            }))
        }
        "text" | "mbox" => Ok(Classified::Node(parser.parse_text(TextStyle::Text)?)),
        "operatorname" | "operatornamewithlimits" => {
            let star = name == "operatornamewithlimits"
                || matches!(parser.peek_ws(), Some(Token::Char('*')));
            if star && name == "operatorname" {
                parser.bump();
            }
            let op = parser.collect_group_text()?;
            Ok(Classified::Node(MathNode::Operator(op, star)))
        }
        "," => Ok(Classified::Node(MathNode::Space(SpaceKind::Thin))),
        ":" | ">" => Ok(Classified::Node(MathNode::Space(SpaceKind::Medium))),
        ";" => Ok(Classified::Node(MathNode::Space(SpaceKind::Thick))),
        "!" => Ok(Classified::Node(MathNode::Space(SpaceKind::NegThin))),
        "quad" => Ok(Classified::Node(MathNode::Space(SpaceKind::Quad))),
        "qquad" => Ok(Classified::Node(MathNode::Space(SpaceKind::Qquad))),
        " " => Ok(Classified::Node(MathNode::Space(SpaceKind::ControlSpace))),
        "hspace" => {
            let spec = parser.collect_group_text()?;
            let d = parse_tex_dim(&spec)?;
            Ok(Classified::Node(MathNode::Space(SpaceKind::Hspace(d))))
        }
        "thinspace" => Ok(Classified::Node(MathNode::Space(SpaceKind::Thin))),
        "medspace" => Ok(Classified::Node(MathNode::Space(SpaceKind::Medium))),
        "thickspace" => Ok(Classified::Node(MathNode::Space(SpaceKind::Thick))),
        "enspace" => Ok(Classified::Node(MathNode::Space(SpaceKind::Enspace))),
        "nobreakspace" => Ok(Classified::Node(MathNode::Space(SpaceKind::NoBreakSpace))),
        "kern" => {
            let d = parser.collect_kern_dim(false)?;
            Ok(Classified::Node(MathNode::Space(SpaceKind::Hspace(d))))
        }
        "mkern" | "mskip" => {
            let d = parser.collect_kern_dim(true)?;
            Ok(Classified::Node(MathNode::Space(SpaceKind::Hspace(d))))
        }
        "mspace" => {
            let spec = parser.collect_group_text()?;
            let d = parse_tex_dim(&spec)?;
            Ok(Classified::Node(MathNode::Space(SpaceKind::Hspace(d))))
        }
        "vspace" => {
            if matches!(parser.peek_ws(), Some(Token::Char('*'))) {
                parser.bump();
            }
            let spec = parser.collect_group_text()?;
            let d = parse_tex_dim(&spec)?;
            let (h, depth) = if d.cmp(&Dim::zero()) == Some(std::cmp::Ordering::Less) {
                (Dim::zero(), -d)
            } else {
                (d, Dim::zero())
            };
            Ok(Classified::Node(MathNode::Strut(h, depth)))
        }
        "mathstrut" => Ok(Classified::Node(MathNode::Phantom(
            PhantomKind::Vertical,
            Box::new(MathNode::Atom('(', AtomKind::Open)),
        ))),
        "smash" => {
            let kind = if matches!(parser.peek_ws(), Some(Token::Char('['))) {
                parser.bump();
                let spec = parser.collect_until_char(']')?;
                match parser.bump() {
                    Some(Token::Char(']')) => {}
                    _ => {
                        return Err(ParseError::Malformed(
                            "expected ']' after \\smash option".into(),
                        ))
                    }
                }
                match spec.trim() {
                    "t" => AdjustKind::SmashTop,
                    "b" => AdjustKind::SmashBottom,
                    "" => AdjustKind::SmashBoth,
                    other => return Err(ParseError::Unsupported(format!("\\smash[{other}]"))),
                }
            } else {
                AdjustKind::SmashBoth
            };
            Ok(Classified::Cmd(Cmd::Adjust {
                kind,
                phase: One::Need,
            }))
        }
        "mathclap" | "clap" => adjust(AdjustKind::Clap),
        "llap" => adjust(AdjustKind::Llap),
        "rlap" => adjust(AdjustKind::Rlap),
        "raisebox" => {
            let raise = parse_tex_dim(&parser.collect_group_text()?)?;
            let mut height = None;
            let mut depth = None;
            for slot in [&mut height, &mut depth] {
                if matches!(parser.peek_ws(), Some(Token::Char('['))) {
                    parser.bump();
                    let spec = parser.collect_until_char(']')?;
                    match parser.bump() {
                        Some(Token::Char(']')) => {}
                        _ => {
                            return Err(ParseError::Malformed(
                                "expected ']' after \\raisebox option".into(),
                            ))
                        }
                    }
                    if !spec.trim().is_empty() {
                        *slot = Some(parse_tex_dim(&spec)?);
                    }
                }
            }
            Ok(Classified::Cmd(Cmd::Adjust {
                kind: AdjustKind::Raise {
                    raise,
                    height,
                    depth,
                },
                phase: One::Need,
            }))
        }
        "mathop" => classed(AtomKind::Op),
        "mathbin" => classed(AtomKind::Bin),
        "mathrel" => classed(AtomKind::Rel),
        "mathord" | "mathalpha" => classed(AtomKind::Ord),
        "mathopen" => classed(AtomKind::Open),
        "mathclose" => classed(AtomKind::Close),
        "mathpunct" => classed(AtomKind::Punct),
        "mathinner" => classed(AtomKind::Inner),
        "prescript" => Ok(Classified::Cmd(Cmd::Prescript {
            sup: None,
            sub: None,
            phase: 0,
        })),
        "sideset" => Ok(Classified::Cmd(Cmd::Sideset(Box::new(SidesetState {
            sup: None,
            sub: None,
            phase: SidesetPhase::Open,
        })))),
        "phantom" => phantom(PhantomKind::Full),
        "vphantom" => phantom(PhantomKind::Vertical),
        "hphantom" => phantom(PhantomKind::Horizontal),
        "strut" => Ok(Classified::Node(MathNode::Strut(
            Dim::ratio(7, 10),
            Dim::ratio(3, 10),
        ))),
        "rule" => {
            let _w = parse_tex_dim(&parser.collect_group_text()?)?;
            let h = parse_tex_dim(&parser.collect_group_text()?)?;
            Ok(Classified::Node(MathNode::Strut(h, Dim::zero())))
        }
        "textcolor" => {
            let c = parser.parse_color_from_cmd()?;
            Ok(Classified::Cmd(Cmd::Paint {
                which: Paint::Text,
                a: c,
                b: c,
                phase: One::Need,
            }))
        }
        "colorbox" => {
            let c = parser.parse_color_from_cmd()?;
            Ok(Classified::Cmd(Cmd::Paint {
                which: Paint::Box,
                a: c,
                b: c,
                phase: One::Need,
            }))
        }
        "fcolorbox" => {
            let border = parser.parse_color_from_cmd()?;
            let fill = parser.parse_color_from_cmd()?;
            Ok(Classified::Cmd(Cmd::Paint {
                which: Paint::Fbox,
                a: border,
                b: fill,
                phase: One::Need,
            }))
        }
        "sum" => Ok(Classified::Node(MathNode::Sum(None, None))),
        "prod" => Ok(Classified::Node(MathNode::Product(None, None))),
        "int" => Ok(Classified::Node(MathNode::Integral(
            IntegralKind::Int,
            None,
            None,
        ))),
        "iint" => Ok(Classified::Node(MathNode::Integral(
            IntegralKind::Iint,
            None,
            None,
        ))),
        "iiint" => Ok(Classified::Node(MathNode::Integral(
            IntegralKind::Iiint,
            None,
            None,
        ))),
        "oint" => Ok(Classified::Node(MathNode::Integral(
            IntegralKind::Oint,
            None,
            None,
        ))),
        "oiint" => Ok(Classified::Node(MathNode::Integral(
            IntegralKind::Oiint,
            None,
            None,
        ))),
        "lim" => Ok(Classified::Node(MathNode::Limit(None))),
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh"
        | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "limsup" | "liminf" | "sup"
        | "inf" | "max" | "min" | "det" | "dim" | "ker" | "deg" | "gcd" | "lcm" | "Pr" | "arg"
        | "hom" | "coker" => Ok(Classified::Node(MathNode::Operator(
            name.to_string(),
            false,
        ))),
        "argmax" | "argmin" | "injlim" | "projlim" => {
            Ok(Classified::Node(MathNode::Operator(name.to_string(), true)))
        }
        "varlimsup" | "varliminf" => {
            let kind = if name == "varlimsup" {
                AccentKind::Overline
            } else {
                AccentKind::Underline
            };
            Ok(Classified::Node(MathNode::OpLimits {
                mode: LimitsMode::DisplayLimits,
                base: Box::new(MathNode::Classed(
                    AtomKind::Op,
                    Box::new(MathNode::Accent(
                        Box::new(MathNode::Operator("lim".into(), false)),
                        kind,
                    )),
                )),
                sub: None,
                sup: None,
            }))
        }
        "coprod" | "bigcup" | "bigcap" | "bigsqcup" | "bigvee" | "bigwedge" | "bigoplus"
        | "bigotimes" | "biguplus" => {
            Ok(Classified::Node(MathNode::Operator(name.to_string(), true)))
        }
        "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr"
        | "Biggl" | "Biggr" | "bigm" | "Bigm" | "biggm" | "Biggm" => {
            Ok(Classified::Node(parser.parse_sized_delim(name)?))
        }
        "tag" => {
            let star = matches!(parser.peek_ws(), Some(Token::Char('*')));
            if star {
                parser.bump();
            }
            Ok(Classified::Cmd(Cmd::Tag {
                star,
                phase: One::Need,
            }))
        }
        "label" => {
            let key = parser.collect_group_text()?;
            Ok(Classified::Node(MathNode::Label(key)))
        }
        "ref" => {
            let key = parser.collect_group_text()?;
            Ok(Classified::Node(MathNode::Ref(key)))
        }
        "eqref" => {
            let key = parser.collect_group_text()?;
            Ok(Classified::Node(MathNode::EqRef(key)))
        }
        "nonumber" | "notag" => Ok(Classified::Node(MathNode::NoNumber)),
        "hline" => Ok(Classified::Node(MathNode::Hline)),
        "cline" => {
            let arg = parser.collect_group_text()?;
            let (a, b) = parse_cline_arg(&arg)?;
            Ok(Classified::Node(MathNode::Cline(a, b)))
        }
        "hdashline" => Ok(Classified::Node(MathNode::Hdashline)),
        "multicolumn" => {
            let span_arg = parser.collect_group_text()?;
            let span: usize = span_arg.trim().parse().map_err(|_| {
                ParseError::Malformed(format!("multicolumn span `{span_arg}` is not a number"))
            })?;
            if span == 0 {
                return Err(ParseError::Malformed(
                    "multicolumn span must be at least 1".into(),
                ));
            }
            let spec_arg = parser.collect_group_text()?;
            let spec = parse_colspec(&spec_arg)?;
            // Exactly one alignment column in the spec (rules aside).
            if spec.iter().filter(|c| !c.is_rule()).count() != 1 {
                return Err(ParseError::Malformed(format!(
                    "multicolumn spec `{spec_arg}` must hold one of l, c, r"
                )));
            }
            Ok(Classified::Cmd(Cmd::Multicolumn {
                span,
                spec,
                phase: One::Need,
            }))
        }
        "intertext" => {
            let run = parser.text_run()?;
            Ok(Classified::Node(MathNode::Intertext(Box::new(
                MathNode::Text(run, TextStyle::Text),
            ))))
        }
        "substack" => Ok(Classified::Cmd(Cmd::Substack(Box::new(SubstackState {
            lines: Vec::new(),
            phase: SubPhase::Open,
        })))),
        "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "limits"
        | "nolimits" | "displaylimits" => Ok(Classified::Cmd(Cmd::Tail { phase: One::Need })),
        "{" | "}" => {
            let (ch, kind) = if name == "{" {
                ('{', AtomKind::Open)
            } else {
                ('}', AtomKind::Close)
            };
            Ok(Classified::Node(MathNode::Atom(ch, kind)))
        }
        "|" => Ok(Classified::Node(MathNode::Symbol("Vert".into()))),
        "backslash" => Ok(Classified::Node(MathNode::Symbol("backslash".into()))),
        _ => {
            if name.starts_with("math")
                && name.len() > 4
                && name.chars().all(|c| c.is_ascii_alphabetic())
            {
                return Err(ParseError::Unsupported(format!("font style {name}")));
            }
            if name.starts_with("wide") {
                return Err(ParseError::Unsupported(format!("accent {name}")));
            }
            Ok(Classified::Node(parser.parse_symbol_or_unknown(name)?))
        }
    }
}

/// Desugar Dirac notation to delimiters. The lowercase forms size to
/// their content (`\left\langle … \right|`); the capital forms are the
/// braket package's fixed `\Bigl … \Bigr`. A lone fraction body is
/// wrapped in a one-item row so it keeps `\left..\right` sizing instead
/// of `\binom` delimiter rules. A `|` inside `\braket{…|…}` is an
/// ordinary atom and does not stretch.
fn braket_node(kind: BraketKind, body: MathNode) -> MathNode {
    let langle = || Delimiter::Named("langle".into());
    let rangle = || Delimiter::Named("rangle".into());
    let bar = || Delimiter::Char('|');
    let big = matches!(
        kind,
        BraketKind::BigBra | BraketKind::BigKet | BraketKind::BigBraket
    );
    let body = if !big && matches!(body, MathNode::Fraction(..)) {
        MathNode::Row(vec![body])
    } else {
        body
    };
    match kind {
        BraketKind::Bra => MathNode::Delimited(langle(), Box::new(body), bar()),
        BraketKind::Ket => MathNode::Delimited(bar(), Box::new(body), rangle()),
        BraketKind::Braket => MathNode::Delimited(langle(), Box::new(body), rangle()),
        BraketKind::BigBra | BraketKind::BigKet | BraketKind::BigBraket => {
            let (open, close) = match kind {
                BraketKind::BigBra => (langle(), bar()),
                BraketKind::BigKet => (bar(), rangle()),
                _ => (langle(), rangle()),
            };
            MathNode::Classed(
                AtomKind::Inner,
                Box::new(MathNode::Row(vec![
                    MathNode::SizedDelim(open, DelimSize::Big2, AtomKind::Open),
                    body,
                    MathNode::SizedDelim(close, DelimSize::Big2, AtomKind::Close),
                ])),
            )
        }
    }
}

fn accent(kind: AccentKind) -> Result<Classified, ParseError> {
    Ok(Classified::Cmd(Cmd::Accent {
        kind,
        phase: One::Need,
    }))
}

fn font(style: TextStyle) -> Result<Classified, ParseError> {
    Ok(Classified::Cmd(Cmd::Font {
        style,
        phase: One::Need,
    }))
}

fn adjust(kind: AdjustKind) -> Result<Classified, ParseError> {
    Ok(Classified::Cmd(Cmd::Adjust {
        kind,
        phase: One::Need,
    }))
}

fn classed(kind: AtomKind) -> Result<Classified, ParseError> {
    Ok(Classified::Cmd(Cmd::Classed {
        kind,
        phase: One::Need,
    }))
}

fn phantom(kind: PhantomKind) -> Result<Classified, ParseError> {
    Ok(Classified::Cmd(Cmd::Phantom {
        kind,
        phase: One::Need,
    }))
}

fn start_xarrow(parser: &mut super::Parser, arrow: &str) -> Result<Classified, ParseError> {
    let phase = if matches!(parser.peek_ws(), Some(Token::Char('['))) {
        parser.bump();
        OptSeq::Bracket
    } else {
        OptSeq::Body
    };
    Ok(Classified::Cmd(Cmd::Xarrow {
        arrow: arrow.to_string(),
        under: None,
        phase,
    }))
}

/// Parse one amscd arrow cell at the current `@` and hand it to the
/// environment state machine as a finished cell.
fn cd_arrow_cell(parser: &mut super::Parser, st: &mut BeginState) -> Result<Step, ParseError> {
    let node = parse_cd_arrow(parser)?;
    st.phase = BeginPhase::Cell;
    step_begin(parser, st, &mut Some(node))
}

fn parse_cd_arrow(parser: &mut super::Parser) -> Result<MathNode, ParseError> {
    parser.bump(); // '@'
    let dir = match parser.peek() {
        Some(Token::Char(c)) => *c,
        _ => return Err(ParseError::Malformed("CD arrow after @".into())),
    };
    let kind = match dir {
        '>' => CdArrowKind::Right,
        '<' => CdArrowKind::Left,
        'V' => CdArrowKind::Down,
        'A' => CdArrowKind::Up,
        '=' => {
            parser.bump();
            return Ok(MathNode::CdArrow(CdArrowKind::Equal, None, None));
        }
        '|' => {
            parser.bump();
            return Ok(MathNode::CdArrow(CdArrowKind::Parallel, None, None));
        }
        '.' => {
            parser.bump();
            return Ok(MathNode::CdArrow(CdArrowKind::Empty, None, None));
        }
        other => {
            return Err(ParseError::Malformed(format!(
                "CD arrow @{other} is not @>>>, @<<<, @VVV, @AAA, @=, @|, or @."
            )));
        }
    };
    parser.bump(); // direction char
    let first = parse_cd_label(parser, dir)?;
    expect_cd_dir(parser, dir)?;
    let second = parse_cd_label(parser, dir)?;
    expect_cd_dir(parser, dir)?;
    Ok(MathNode::CdArrow(
        kind,
        first.map(Box::new),
        second.map(Box::new),
    ))
}

fn expect_cd_dir(parser: &mut super::Parser, dir: char) -> Result<(), ParseError> {
    match parser.bump() {
        Some(Token::Char(c)) if c == dir => Ok(()),
        _ => Err(ParseError::Malformed(format!(
            "CD arrow is missing its closing {dir}"
        ))),
    }
}

/// One CD label: empty (the direction char follows at once), a single
/// token, or a braced group.
fn parse_cd_label(parser: &mut super::Parser, dir: char) -> Result<Option<MathNode>, ParseError> {
    parser.skip_ws();
    match parser.peek().cloned() {
        Some(Token::Char(c)) if c == dir => Ok(None),
        Some(Token::BeginGroup) => {
            let text = collect_cd_group_text(parser)?;
            if text.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(cd_label_from_text(parser, &text)?))
            }
        }
        Some(Token::Char(c)) => {
            parser.bump();
            Ok(Some(MathNode::Atom(c, atom_kind(c))))
        }
        Some(Token::Command(name)) => {
            parser.bump();
            Ok(Some(parser.parse_symbol_or_unknown(&name)?))
        }
        _ => Err(ParseError::Malformed("CD arrow label".into())),
    }
}

/// Braced CD label text, keeping `^` / `_` (which the generic group
/// text reader rejects) for the label parser.
fn collect_cd_group_text(parser: &mut super::Parser) -> Result<String, ParseError> {
    parser.skip_ws();
    match parser.bump_raw() {
        Some(Token::BeginGroup) => {}
        _ => return Err(ParseError::Malformed("expected '{'".into())),
    }
    let mut text = String::new();
    let mut depth = 1;
    while depth > 0 {
        match parser.bump_raw() {
            None => return Err(ParseError::Malformed("unmatched '{'".into())),
            Some(Token::BeginGroup) => {
                depth += 1;
                text.push('{');
            }
            Some(Token::EndGroup) => {
                depth -= 1;
                if depth > 0 {
                    text.push('}');
                }
            }
            Some(Token::Char(c)) => text.push(c),
            Some(Token::Space) => text.push(' '),
            Some(Token::Superscript) => text.push('^'),
            Some(Token::Subscript) => text.push('_'),
            Some(Token::AlignmentTab) => text.push('&'),
            Some(Token::Command(name)) => {
                if name.len() == 1 {
                    text.push(name.chars().next().unwrap_or(' '));
                } else {
                    text.push('\\');
                    text.push_str(&name);
                }
            }
            Some(other) => {
                return Err(ParseError::Malformed(format!(
                    "unexpected token {other} in CD label"
                )));
            }
        }
    }
    Ok(text)
}

/// A braced CD label's contents: letters, digits, symbols, scripts,
/// groups, and fractions. Anything richer is an honest error rather
/// than a guessed tree.
fn cd_label_from_text(parser: &super::Parser, text: &str) -> Result<MathNode, ParseError> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let node = cd_label_seq(parser, &chars, &mut i, false)?;
    if i < chars.len() {
        return Err(ParseError::Malformed(format!(
            "CD label `{text}` has trailing material"
        )));
    }
    Ok(node)
}

fn cd_label_seq(
    parser: &super::Parser,
    chars: &[char],
    i: &mut usize,
    in_group: bool,
) -> Result<MathNode, ParseError> {
    let mut items: Vec<MathNode> = Vec::new();
    while *i < chars.len() {
        let c = chars[*i];
        match c {
            '}' if in_group => break,
            ' ' | '\t' => *i += 1,
            '{' => {
                *i += 1;
                items.push(cd_label_seq(parser, chars, i, true)?);
                if *i >= chars.len() || chars[*i] != '}' {
                    return Err(ParseError::Malformed("unmatched '{' in CD label".into()));
                }
                *i += 1;
            }
            '^' | '_' => {
                *i += 1;
                let base = items
                    .pop()
                    .ok_or_else(|| ParseError::Malformed("CD label script with no base".into()))?;
                let script = cd_label_arg(parser, chars, i)?;
                items.push(if c == '^' {
                    MathNode::Superscript(Box::new(base), Box::new(script))
                } else {
                    MathNode::Subscript(Box::new(base), Box::new(script))
                });
            }
            '\\' => {
                *i += 1;
                let start = *i;
                while *i < chars.len() && chars[*i].is_ascii_alphabetic() {
                    *i += 1;
                }
                if start == *i {
                    return Err(ParseError::Malformed("CD label control sequence".into()));
                }
                let name: String = chars[start..*i].iter().collect();
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let style = match name.as_str() {
                            "dfrac" => FracStyle::Dfrac,
                            "tfrac" => FracStyle::Tfrac,
                            _ => FracStyle::Frac,
                        };
                        let num = cd_label_arg(parser, chars, i)?;
                        let den = cd_label_arg(parser, chars, i)?;
                        items.push(MathNode::Fraction(style, Box::new(num), Box::new(den)));
                    }
                    _ => items.push(parser.parse_symbol_or_unknown(&name)?),
                }
            }
            _ => {
                *i += 1;
                items.push(MathNode::Atom(c, atom_kind(c)));
            }
        }
    }
    Ok(match items.len() {
        0 => MathNode::Row(Vec::new()),
        1 => items.pop().unwrap_or(MathNode::Row(Vec::new())),
        _ => MathNode::Row(items),
    })
}

fn cd_label_arg(
    parser: &super::Parser,
    chars: &[char],
    i: &mut usize,
) -> Result<MathNode, ParseError> {
    while *i < chars.len() && chars[*i] == ' ' {
        *i += 1;
    }
    if *i >= chars.len() {
        return Err(ParseError::Malformed("CD label argument missing".into()));
    }
    if chars[*i] == '{' {
        *i += 1;
        let node = cd_label_seq(parser, chars, i, true)?;
        if *i >= chars.len() || chars[*i] != '}' {
            return Err(ParseError::Malformed("unmatched '{' in CD label".into()));
        }
        *i += 1;
        Ok(node)
    } else {
        // One token: reuse the sequence reader on a single character
        // (or one control sequence) by bounding the slice.
        let start = *i;
        if chars[*i] == '\\' {
            *i += 1;
            while *i < chars.len() && chars[*i].is_ascii_alphabetic() {
                *i += 1;
            }
        } else {
            *i += 1;
        }
        let text: String = chars[start..*i].iter().collect();
        cd_label_from_text(parser, &text)
    }
}

fn start_begin(parser: &mut super::Parser) -> Result<Classified, ParseError> {
    let name = parser.collect_group_text()?;
    let style = match name.as_str() {
        "matrix" => MatrixStyle::Matrix,
        "pmatrix" => MatrixStyle::Pmatrix,
        "bmatrix" => MatrixStyle::Bmatrix,
        "vmatrix" => MatrixStyle::Vmatrix,
        "Vmatrix" => MatrixStyle::VVmatrix,
        "Bmatrix" => MatrixStyle::BBmatrix,
        "cases" => MatrixStyle::Cases,
        "array" => MatrixStyle::Array,
        "aligned" => MatrixStyle::Aligned,
        "align" => MatrixStyle::Align,
        "gather" => MatrixStyle::Gather,
        "gathered" => MatrixStyle::Gathered,
        "multline" => MatrixStyle::Multline,
        "equation" => MatrixStyle::Equation,
        "split" => MatrixStyle::Split,
        "align*" => MatrixStyle::AlignStar,
        "equation*" => MatrixStyle::EquationStar,
        "gather*" => MatrixStyle::GatherStar,
        "multline*" => MatrixStyle::MultlineStar,
        "alignat" => MatrixStyle::Alignat,
        "alignat*" => MatrixStyle::AlignatStar,
        "alignedat" => MatrixStyle::Alignedat,
        "eqnarray" => MatrixStyle::Eqnarray,
        "eqnarray*" => MatrixStyle::EqnarrayStar,
        "dcases" => MatrixStyle::Dcases,
        "rcases" => MatrixStyle::Rcases,
        "darray" => MatrixStyle::Darray,
        "smallmatrix" => MatrixStyle::Smallmatrix,
        "subarray" => MatrixStyle::Subarray,
        "matrix*" => MatrixStyle::MatrixStar,
        "pmatrix*" => MatrixStyle::PmatrixStar,
        "bmatrix*" => MatrixStyle::BmatrixStar,
        "Bmatrix*" => MatrixStyle::BBmatrixStar,
        "vmatrix*" => MatrixStyle::VmatrixStar,
        "Vmatrix*" => MatrixStyle::VVmatrixStar,
        "CD" => MatrixStyle::Cd,
        other => {
            return Err(ParseError::Unsupported(format!("environment {other}")));
        }
    };
    let colspec = match style {
        MatrixStyle::Array | MatrixStyle::Darray => {
            let preamble = parser.collect_group_text()?;
            parse_colspec(&preamble)?
        }
        // `{n}` declares n alignment pairs; the count rides in the
        // colspec length (see MatrixStyle::Alignat).
        MatrixStyle::Alignat | MatrixStyle::AlignatStar | MatrixStyle::Alignedat => {
            let arg = parser.collect_group_text()?;
            let pairs: usize = arg.trim().parse().map_err(|_| {
                ParseError::Malformed(format!("{name} pair count `{arg}` is not a number"))
            })?;
            if pairs == 0 {
                return Err(ParseError::Malformed(format!(
                    "{name} pair count must be at least 1"
                )));
            }
            vec![ColSpec::Center; pairs]
        }
        // amsmath subarray takes exactly {c} or {l}.
        MatrixStyle::Subarray => {
            let arg = parser.collect_group_text()?;
            match arg.trim() {
                "c" => vec![ColSpec::Center],
                "l" => vec![ColSpec::Left],
                other => {
                    return Err(ParseError::Malformed(format!(
                        "subarray alignment `{other}` is not c or l"
                    )));
                }
            }
        }
        // mathtools matrix* family: optional [r] / [l] / [c].
        MatrixStyle::MatrixStar
        | MatrixStyle::PmatrixStar
        | MatrixStyle::BmatrixStar
        | MatrixStyle::BBmatrixStar
        | MatrixStyle::VmatrixStar
        | MatrixStyle::VVmatrixStar => {
            if matches!(parser.peek_ws(), Some(Token::Char('['))) {
                parser.bump();
                let arg = parser.collect_until_char(']')?;
                match parser.bump() {
                    Some(Token::Char(']')) => {}
                    _ => {
                        return Err(ParseError::Malformed(format!(
                            "expected ']' after {name} alignment"
                        )));
                    }
                }
                match arg.trim() {
                    "r" => vec![ColSpec::Right],
                    "l" => vec![ColSpec::Left],
                    "c" => vec![ColSpec::Center],
                    other => {
                        return Err(ParseError::Malformed(format!(
                            "{name} alignment `[{other}]` is not [r], [l], or [c]"
                        )));
                    }
                }
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    if matches!(
        style,
        MatrixStyle::Cases | MatrixStyle::Dcases | MatrixStyle::Rcases
    ) {
        parser.cases_depth = parser.cases_depth.saturating_add(1);
    }
    Ok(Classified::Cmd(Cmd::Begin(Box::new(BeginState {
        name,
        style,
        colspec,
        rows: Vec::new(),
        cells: Vec::new(),
        number: EqNumber::Default,
        labels: Vec::new(),
        phase: BeginPhase::Row,
    }))))
}
