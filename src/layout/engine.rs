//! `MathNode` → `MathBox`. All sizes are [`Dim`](crate::Dim).

use core::cell::{Cell, RefCell};
use core::cmp::Ordering;

#[path = "engine_walk.rs"]
mod walk;

use crate::atoms::symbol_atom_kind;
use crate::color::Color;
use crate::dim::Dim;
use crate::error::Error;
use crate::font::MathFont;
use crate::layout::metrics::MathParams;
use crate::layout::numbering::NumberingState;
use crate::layout::space::{atom_space_mu, convert_bin, space_width};
use crate::layout::style::MathStyle;
use crate::layout::{BoxContent, GlyphFace, MathBox};
use crate::parser::DEFAULT_MAX_NESTING_DEPTH;
use crate::parser::{
    AccentKind, AdjustKind, AtomKind, CdArrowKind, ColSpec, DelimSize, Delimiter, EnvRow,
    FracStyle, IntegralKind, LimitsMode, MathNode, MatrixStyle, PhantomKind, SpaceKind, TextItem,
    TextRun, TextStyle,
};
use crate::style_map::styled_char;
use crate::symbols::lookup;

const DEFAULT_LAYOUT_EM_SIZE_PT: i64 = 10;
const TEX_DELIMITER_FACTOR_NUM: i64 = 901;
const TEX_DELIMITER_FACTOR_DEN: i64 = 500;
const TEX_DELIMITER_SHORTFALL_PT: i64 = 5;
const TEX_ARRAY_COLSEP_PT: i64 = 5;
const TEX_MIN_ALIGN_SEP_PT: i64 = 10;
const TEX_BASELINE_SKIP_PT: i64 = 12;
const TEX_JOT_PT: i64 = 3;
const TEX_LINE_SKIP_PT: i64 = 1;

/// Lay out `node` in `style` using STIX Two Math metrics.
///
/// Every dimension on the returned [`MathBox`] is a [`Dim`](crate::Dim). Missing
/// glyphs and unsupported constructs are errors — never a substitute glyph.
///
/// # Arguments
///
/// * `node` — parsed math tree.
/// * `font` — face providing MATH constants and glyph metrics.
/// * `style` — TeX math style (`Display`, `Text`, scripts).
///
/// # Returns
///
/// A box tree ready for SVG, PNG, or egui emission.
///
/// # Errors
///
/// * [`Error::Font`] — glyph missing from the face.
/// * [`Error::Unsupported`] — construct or MATH table the engine will not fake.
/// * [`Error::Malformed`] — invalid structure discovered during layout.
///
/// # Examples
///
/// ```
/// use latex_rust::{layout, parse, MathFont, MathStyle};
///
/// let ast = parse(r"\frac{1}{2}").unwrap();
/// let font = MathFont::stix_two_math().unwrap();
/// let boxed = layout(&ast, &font, MathStyle::Text).unwrap();
/// assert!(!boxed.width.is_zero());
/// ```
pub fn layout(node: &MathNode, font: &MathFont, style: MathStyle) -> Result<MathBox, Error> {
    let mut state = NumberingState::default();
    layout_impl(
        node,
        font,
        style,
        &mut state,
        DEFAULT_MAX_NESTING_DEPTH,
        &Dim::from_i64(DEFAULT_LAYOUT_EM_SIZE_PT),
    )
}

/// Lay out `node` using an explicit physical root em size in TeX points.
///
/// Returned dimensions remain normalized em units. The physical root em is
/// used only to normalize absolute TeX dimensions such as
/// `\delimitershortfall` and AMSMath spacing constants.
///
/// # Errors
///
/// Same as [`layout`], plus [`Error::InvalidOption`] when `em_size_pt` is not
/// positive.
pub fn layout_with_em_size_pt(
    node: &MathNode,
    font: &MathFont,
    style: MathStyle,
    em_size_pt: &Dim,
) -> Result<MathBox, Error> {
    let mut state = NumberingState::default();
    layout_impl(
        node,
        font,
        style,
        &mut state,
        DEFAULT_MAX_NESTING_DEPTH,
        em_size_pt,
    )
}

/// Lay out with a caller-owned equation counter and `\label` / `\ref` table.
///
/// # Arguments
///
/// * `node` — parsed math tree.
/// * `font` — face providing MATH constants and glyph metrics.
/// * `style` — TeX math style.
/// * `state` — counter and label map; survives across calls.
///
/// # Returns
///
/// A box tree. Numbers assigned for this tree are recorded in `state`.
///
/// # Errors
///
/// Same as [`layout`].
///
/// # Examples
///
/// ```
/// use latex_rust::{layout_with_numbering, parse, MathFont, MathStyle, NumberingState};
///
/// let ast = parse(r"\begin{equation}x\end{equation}").unwrap();
/// let font = MathFont::stix_two_math().unwrap();
/// let mut state = NumberingState::default();
/// let boxed = layout_with_numbering(&ast, &font, MathStyle::Display, &mut state).unwrap();
/// assert!(!boxed.width.is_zero());
/// ```
pub fn layout_with_numbering(
    node: &MathNode,
    font: &MathFont,
    style: MathStyle,
    state: &mut NumberingState,
) -> Result<MathBox, Error> {
    layout_impl(
        node,
        font,
        style,
        state,
        DEFAULT_MAX_NESTING_DEPTH,
        &Dim::from_i64(DEFAULT_LAYOUT_EM_SIZE_PT),
    )
}

/// Lay out with caller-owned numbering and an explicit physical root em size
/// in TeX points.
///
/// Returned dimensions remain normalized em units. `em_size_pt` is used only
/// to normalize absolute TeX dimensions.
///
/// # Errors
///
/// Same as [`layout_with_em_size_pt`].
pub fn layout_with_numbering_and_em_size_pt(
    node: &MathNode,
    font: &MathFont,
    style: MathStyle,
    state: &mut NumberingState,
    em_size_pt: &Dim,
) -> Result<MathBox, Error> {
    layout_impl(
        node,
        font,
        style,
        state,
        DEFAULT_MAX_NESTING_DEPTH,
        em_size_pt,
    )
}

/// Lay out with an explicit nesting limit instead of
/// [`DEFAULT_MAX_NESTING_DEPTH`](crate::DEFAULT_MAX_NESTING_DEPTH).
///
/// Use the same limit given to [`ParseOptions::with_max_depth`](crate::ParseOptions::with_max_depth),
/// so that every tree the parser accepts can also be laid out.
///
/// # Errors
///
/// Same as [`layout`]. A tree nesting deeper than `max_depth` returns
/// [`Error::Unsupported`].
///
/// # Examples
///
/// ```
/// use latex_rust::{layout_with_max_depth, parse, MathFont, MathStyle};
///
/// let ast = parse(r"\frac{1}{2}").unwrap();
/// let font = MathFont::stix_two_math().unwrap();
/// assert!(layout_with_max_depth(&ast, &font, MathStyle::Text, 64).is_ok());
/// assert!(layout_with_max_depth(&ast, &font, MathStyle::Text, 1).is_err());
/// ```
pub fn layout_with_max_depth(
    node: &MathNode,
    font: &MathFont,
    style: MathStyle,
    max_depth: usize,
) -> Result<MathBox, Error> {
    let mut state = NumberingState::default();
    layout_impl(
        node,
        font,
        style,
        &mut state,
        max_depth,
        &Dim::from_i64(DEFAULT_LAYOUT_EM_SIZE_PT),
    )
}

fn layout_impl(
    node: &MathNode,
    font: &MathFont,
    style: MathStyle,
    state: &mut NumberingState,
    max_depth: usize,
    em_size_pt: &Dim,
) -> Result<MathBox, Error> {
    if em_size_pt.is_nan() || !matches!(em_size_pt.cmp(&Dim::zero()), Some(Ordering::Greater)) {
        return Err(Error::InvalidOption {
            what: "em_size_pt must be positive".into(),
        });
    }

    let params = MathParams::from_font(font)?;
    let script_placement = ScriptPlacementParams::from_params(&params);
    let substack = SubstackParams::from_params(&params);
    let delimiter_shortfall = &Dim::from_i64(TEX_DELIMITER_SHORTFALL_PT) / em_size_pt;
    let start = state.collect(node);
    Engine {
        font,
        params,
        script_placement,
        substack,
        delimiter_shortfall,
        root_em_size_pt: em_size_pt.clone(),
        numbers: state,
        idx: Cell::new(start),
        kids: RefCell::new(Vec::new()),
        kid_i: Cell::new(0),
        arena: RefCell::new(Vec::new()),
        max_depth,
    }
    .layout(node, style)
}

struct Engine<'a> {
    font: &'a MathFont,
    params: MathParams,
    script_placement: ScriptPlacementParams,
    substack: SubstackParams,
    delimiter_shortfall: Dim,
    root_em_size_pt: Dim,
    numbers: &'a NumberingState,
    idx: Cell<usize>,
    /// Precomputed children for the node currently being assembled.
    kids: RefCell<Vec<Item>>,
    kid_i: Cell<usize>,
    /// Synthetic nodes built while planning (`\begin{equation}` rows, aligned
    /// prefixes). Each node is boxed so its address stays valid when the
    /// arena vec grows.
    arena: RefCell<Vec<ArenaNode>>,
    /// Deepest nesting accepted.
    max_depth: usize,
}

struct ArenaNode(Box<MathNode>);

struct ScriptPlacementParams {
    subscript_top_max: Dim,
    subscript_baseline_drop_min: Dim,
    superscript_bottom_min: Dim,
    superscript_bottom_max_with_subscript: Dim,
    superscript_baseline_drop_max: Dim,
}

impl ScriptPlacementParams {
    fn from_params(params: &MathParams) -> Self {
        Self {
            subscript_top_max: params.subscript_top_max.clone(),
            subscript_baseline_drop_min: params.subscript_baseline_drop_min.clone(),
            superscript_bottom_min: params.superscript_bottom_min.clone(),
            superscript_bottom_max_with_subscript: params
                .superscript_bottom_max_with_subscript
                .clone(),
            superscript_baseline_drop_max: params.superscript_baseline_drop_max.clone(),
        }
    }
}

struct SubstackParams {
    baseline_skip: Dim,
    line_skip: Dim,
}

impl SubstackParams {
    fn from_params(params: &MathParams) -> Self {
        let script_scale = params.scale(MathStyle::Script);
        Self {
            baseline_skip: &(&params.stack_top_shift_up + &params.stack_bottom_shift_down)
                * &script_scale,
            line_skip: &params.stack_gap_min * &script_scale,
        }
    }
}
struct Item {
    bx: MathBox,
    class: Option<AtomKind>,
}

impl Engine<'_> {
    fn layout(&self, node: &MathNode, style: MathStyle) -> Result<MathBox, Error> {
        Ok(self.item(node, style)?.bx)
    }

    /// Lay out `node`, refusing to descend past `max_depth`.
    ///
    /// The walk is an explicit heap stack. A tree `parse` accepts — including
    /// one built at a raised `max_depth` — does not grow the caller's stack
    /// with the tree.
    fn item(&self, node: &MathNode, style: MathStyle) -> Result<Item, Error> {
        self.drive(node, style)
    }

    fn item_inner(&self, node: &MathNode, style: MathStyle) -> Result<Item, Error> {
        match node {
            MathNode::Atom(c, k) => {
                let bx = self.glyph(math_italic(math_char(*c)), style)?;
                Ok(Item {
                    bx,
                    class: Some(*k),
                })
            }
            MathNode::Symbol(name) => {
                let ch = math_italic(symbol_char(name)?);
                let bx = self.glyph(ch, style)?;
                Ok(Item {
                    bx,
                    class: Some(symbol_class(name)),
                })
            }
            MathNode::Row(items) => self.row(items, style),
            MathNode::Fraction(kind, _, _) => self.fraction(kind, frac_math_style(kind, style)),
            MathNode::Above(dim, _, _) => self.fraction_thickness(style, Some(dim.clone())),
            MathNode::Radical(deg, rad) => self.radical(deg.as_deref(), rad, style),
            MathNode::Superscript(base, exp) => self.scripts(base, None, Some(exp), style),
            MathNode::Subscript(base, sub) => self.scripts(base, Some(sub), None, style),
            MathNode::SubSup(base, sub, exp) => self.scripts(base, Some(sub), Some(exp), style),
            MathNode::Delimited(open, body, close) => self.delimited(open, body, close, style),
            MathNode::SizedDelim(d, size, k) => {
                let needed = self.explicit_delim_span(*size, style);
                Ok(Item {
                    class: Some(*k),
                    bx: self.delim_box(d, &needed, style)?,
                })
            }
            MathNode::Space(kind) => Ok(Item {
                bx: MathBox::kern(self.space_dim(kind, style)),
                class: None,
            }),
            MathNode::Strut(h, d) => {
                let s = self.params.scale(style);
                Ok(Item {
                    bx: MathBox {
                        width: Dim::zero(),
                        height: h * &s,
                        depth: d * &s,
                        italic: Dim::zero(),
                        shift: Dim::zero(),
                        content: BoxContent::Empty,
                    },
                    class: Some(AtomKind::Ord),
                })
            }
            MathNode::Phantom(kind, inner) => {
                let mut bx = self.take_box()?;
                match kind {
                    PhantomKind::Full => bx.content = BoxContent::Empty,
                    PhantomKind::Vertical => {
                        bx.width = Dim::zero();
                        bx.content = BoxContent::Empty;
                    }
                    PhantomKind::Horizontal => {
                        bx.height = Dim::zero();
                        bx.depth = Dim::zero();
                        bx.content = BoxContent::Empty;
                    }
                }
                Ok(Item {
                    class: class_of(inner),
                    bx,
                })
            }
            MathNode::Text(run, ts) => self.text_items(run, *ts, style),
            MathNode::Operator(name, limits) => self.operator(name, *limits, style),
            MathNode::Sum(lo, hi) => self.large_op('∑', lo.as_deref(), hi.as_deref(), style, true),
            MathNode::Product(lo, hi) => {
                self.large_op('∏', lo.as_deref(), hi.as_deref(), style, true)
            }
            MathNode::Integral(k, lo, hi) => {
                self.integral_op(*k, lo.as_deref(), hi.as_deref(), style)
            }
            MathNode::Limit(sub) => {
                let op = self.text_run("lim", TextStyle::Rm, style)?;
                if let Some(s) = sub {
                    self.attach_limits(op.bx, None, Some(s), style, true)
                } else {
                    Ok(Item {
                        bx: op.bx,
                        class: Some(AtomKind::Op),
                    })
                }
            }
            MathNode::OverUnder(base, over, under) => {
                let mut b = self.take_box()?;
                let mut labels = Dim::zero();
                if let Some(_o) = over {
                    labels = labels.max(&self.take_box()?.width);
                }
                if let Some(_u) = under {
                    labels = labels.max(&self.take_box()?.width);
                }
                // Extensible arrows as amsmath's \ext@arrow sets them: the
                // arrow as wide as the widest label plus 5mu on the tail side
                // and 9mu on the head side at script size, each label padded
                // 3mu on the head side, and the whole a relation. The base
                // symbol names the arrow: (left head, right head, fill).
                let arrow = match base.as_ref() {
                    MathNode::Symbol(name) => match name.as_str() {
                        "longrightarrow" => Some((None, Some('→'), '−')),
                        "longleftarrow" => Some((Some('←'), None, '−')),
                        "longmapsto" => Some((Some('|'), Some('→'), '−')),
                        "Longleftarrow" => Some((Some('⇐'), None, '−')),
                        "Longrightarrow" => Some((None, Some('⇒'), '−')),
                        "longleftrightarrow" => Some((Some('←'), Some('→'), '−')),
                        "Longleftrightarrow" => Some((Some('⇐'), Some('⇒'), '−')),
                        "hookleftarrow" => Some((Some('↩'), None, '−')),
                        "hookrightarrow" => Some((None, Some('↪'), '−')),
                        "twoheadleftarrow" => Some((Some('↞'), None, '−')),
                        "twoheadrightarrow" => Some((None, Some('↠'), '−')),
                        "leftharpoonup" => Some((Some('↼'), None, '−')),
                        "leftharpoondown" => Some((Some('↽'), None, '−')),
                        "rightharpoonup" => Some((None, Some('⇀'), '−')),
                        "rightharpoondown" => Some((None, Some('⇁'), '−')),
                        "longequal" => Some((None, None, '=')),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((left, right, fill)) =
                    arrow.filter(|_| over.is_some() || under.is_some())
                {
                    let mu = self.params.mu(style.into_script());
                    let needed = &labels + &(mu.clone() * Dim::from_i64(14));
                    b = self.arrow_fill(left, right, fill, &needed, style)?;
                    let tail = mu * Dim::from_i64(3);
                    let padded = |present: bool| -> Result<Option<MathBox>, Error> {
                        if !present {
                            return Ok(None);
                        }
                        let label = self.take_box()?;
                        let pad = MathBox::kern(tail.clone());
                        Ok(Some(MathBox::hpack(match (left, right) {
                            (Some(_), None) => vec![pad, label],
                            (None, Some(_)) => vec![label, pad],
                            _ => vec![label],
                        })))
                    };
                    let over_b = padded(over.is_some())?;
                    let under_b = padded(under.is_some())?;
                    let mut item = self.limits_around(b, over_b, under_b, style);
                    item.class = Some(AtomKind::Rel);
                    return Ok(item);
                }
                let needed = b.width.max(&labels);
                b = self.stretch_h(b, &needed, style)?;
                let mut item =
                    self.attach_limits(b, over.as_deref(), under.as_deref(), style, true)?;
                // \overset and \underset take their base's class, as
                // amsmath's \binrel@ gives them; an over or under brace with
                // limits stays an operator
                if !matches!(
                    base.as_ref(),
                    MathNode::Accent(_, AccentKind::Overbrace | AccentKind::Underbrace)
                ) {
                    item.class = class_of(base);
                }
                Ok(item)
            }
            MathNode::Accent(base, kind) => self.accent(base, *kind, style),
            MathNode::CancelTo(value, expr) => self.cancelto(value, expr, style),
            MathNode::Matrix(ms, spec, rows) => self.matrix(*ms, spec, rows, style),
            MathNode::Substack(lines) => self.substack(lines, style),
            MathNode::Ref(key) => self.reference(key, style),
            MathNode::Tag { star, body } => self.tag_box(*star, body, style),
            MathNode::Label(_) | MathNode::NoNumber => Ok(Item {
                bx: MathBox::empty(),
                class: None,
            }),
            MathNode::Hline => Err(Error::Unsupported {
                what: "hline outside array".into(),
            }),
            MathNode::Cline(_, _) => Err(Error::Unsupported {
                what: "cline outside array".into(),
            }),
            MathNode::Hdashline => Err(Error::Unsupported {
                what: "hdashline outside array".into(),
            }),
            // The span is honoured by array_env, which reads it from the
            // row; anywhere else the body alone would be a fake render,
            // so matrix() rejects a stray multicolumn before layout.
            MathNode::Multicolumn(_, _, _) => Ok(Item {
                class: Some(AtomKind::Inner),
                bx: self.take_box()?,
            }),
            MathNode::CdArrow(_, _, _) => Err(Error::Unsupported {
                what: "CD arrow outside CD environment".into(),
            }),
            MathNode::Intertext(_n) => Ok(Item {
                class: Some(AtomKind::Ord),
                bx: self.take_box()?,
            }),
            MathNode::Color(c, body) | MathNode::TextColor(c, body) => {
                let inner = self.take_box()?;
                Ok(Item {
                    class: class_of(body),
                    bx: color_wrap(*c, inner),
                })
            }
            MathNode::ColorBox(c, _body) => {
                let inner = self.take_box()?;
                let pad = self.params.mu(style) * Dim::from_i64(3);
                Ok(Item {
                    class: Some(AtomKind::Inner),
                    bx: back_color_wrap(*c, pad_box(inner, &pad)),
                })
            }
            MathNode::FColorBox(border, fill, _body) => {
                let inner = self.take_box()?;
                let pad = self.params.mu(style) * Dim::from_i64(3);
                let thick = self.params.fraction_rule_thickness.clone() * self.params.scale(style);
                Ok(Item {
                    class: Some(AtomKind::Inner),
                    bx: back_color_wrap(
                        *fill,
                        frame_wrap(thick, Some(*border), pad_box(inner, &pad)),
                    ),
                })
            }
            MathNode::Classed(kind, _body) => {
                let inner = self.take_item()?;
                Ok(Item {
                    class: Some(*kind),
                    bx: inner.bx,
                })
            }
            MathNode::Adjust(kind, body) => {
                let inner = self.take_item()?;
                Ok(Item {
                    class: class_of(body).or(inner.class),
                    bx: self.adjust_box(kind, inner.bx, style),
                })
            }
            MathNode::EqRef(key) => {
                let inner = self.reference(key, style)?;
                let open = self.glyph('(', style)?;
                let close = self.glyph(')', style)?;
                Ok(Item {
                    class: Some(AtomKind::Ord),
                    bx: MathBox::hpack(vec![open, inner.bx, close]),
                })
            }
            MathNode::Prescript { sup, sub, body } | MathNode::Sideset { sup, sub, body } => {
                self.prescript(sup.as_deref(), sub.as_deref(), body, style)
            }
            MathNode::OpLimits {
                mode,
                base,
                sub,
                sup,
            } => self.op_limits(*mode, base, sub.as_deref(), sup.as_deref(), style),
        }
    }

    fn adjust_box(&self, kind: &AdjustKind, mut bx: MathBox, style: MathStyle) -> MathBox {
        match kind {
            AdjustKind::SmashBoth => {
                bx.height = Dim::zero();
                bx.depth = Dim::zero();
                bx
            }
            AdjustKind::SmashTop => {
                bx.height = Dim::zero();
                bx
            }
            AdjustKind::SmashBottom => {
                bx.depth = Dim::zero();
                bx
            }
            AdjustKind::Clap | AdjustKind::Llap | AdjustKind::Rlap => {
                let width = bx.width.clone();
                let height = bx.height.clone();
                let depth = bx.depth.clone();
                let x = match kind {
                    AdjustKind::Clap => -(&width / &Dim::from_i64(2)),
                    AdjustKind::Llap => -width,
                    _ => Dim::zero(),
                };
                MathBox {
                    width: Dim::zero(),
                    height,
                    depth,
                    italic: Dim::zero(),
                    shift: Dim::zero(),
                    content: BoxContent::Overlap(vec![shift_x(bx, x)]),
                }
            }
            AdjustKind::Raise {
                raise,
                height,
                depth,
            } => {
                let s = self.params.scale(style);
                let raise = raise * &s;
                let new_height = match height {
                    Some(h) => h * &s,
                    None => &bx.height + &raise,
                };
                let new_depth = match depth {
                    Some(d) => d * &s,
                    None => &bx.depth - &raise,
                };
                let width = bx.width.clone();
                MathBox {
                    width,
                    height: new_height,
                    depth: new_depth,
                    italic: Dim::zero(),
                    shift: Dim::zero(),
                    content: BoxContent::Overlap(vec![bx.with_shift(raise)]),
                }
            }
            AdjustKind::Scale { ratio, .. } => {
                scale_box(&mut bx, ratio);
                bx
            }
        }
    }

    fn prescript(
        &self,
        sup: Option<&MathNode>,
        sub: Option<&MathNode>,
        body: &MathNode,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let sup_b = match sup {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        let sub_b = match sub {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        let body_b = self.take_box()?;
        let s = self.params.scale(style);
        let pre = sup_b
            .as_ref()
            .map_or(Dim::zero(), |b| b.width.clone())
            .max(&sub_b.as_ref().map_or(Dim::zero(), |b| b.width.clone()));
        let sup_shift = if style.is_cramped() {
            &self.params.superscript_shift_up_cramped * &s
        } else {
            &self.params.superscript_shift_up * &s
        };
        let sub_shift = &self.params.subscript_shift_down * &s;
        let mut height = body_b.height.clone();
        let mut depth = body_b.depth.clone();
        let mut kids = Vec::new();
        if let Some(b) = sup_b {
            height = height.max(&(&b.height + &sup_shift));
            let x = &pre - &b.width;
            kids.push(shift_x(b, x).with_shift(sup_shift));
        }
        if let Some(b) = sub_b {
            depth = depth.max(&(&b.depth + &sub_shift));
            let x = &pre - &b.width;
            kids.push(shift_x(b, x).with_shift(-sub_shift));
        }
        let width = &pre + &body_b.width;
        kids.push(shift_x(body_b, pre));
        Ok(Item {
            class: class_of(body),
            bx: MathBox {
                width,
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(kids),
            },
        })
    }

    fn op_limits(
        &self,
        mode: LimitsMode,
        base: &MathNode,
        sub: Option<&MathNode>,
        sup: Option<&MathNode>,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let base_it = self.take_item()?;
        let as_limits = match mode {
            LimitsMode::Limits => true,
            LimitsMode::DisplayLimits => style.is_display(),
            LimitsMode::NoLimits => false,
        };
        if as_limits {
            let over_b = match sup {
                Some(_) => Some(self.take_box()?),
                None => None,
            };
            let under_b = match sub {
                Some(_) => Some(self.take_box()?),
                None => None,
            };
            let mut item = self.limits_around(base_it.bx, over_b, under_b, style);
            item.class = Some(AtomKind::Op);
            Ok(item)
        } else {
            let class = class_of(base).or(base_it.class);
            self.attach_scripts_to_box(base_it.bx, class, sub, sup, style, false)
        }
    }

    fn glyph(&self, ch: char, style: MathStyle) -> Result<MathBox, Error> {
        let base = self.font.glyph(ch)?;
        let glyph_id = self
            .font
            .script_alternate_glyph_id(base.glyph_id, style.script_level())
            .unwrap_or(base.glyph_id);

        let g = if glyph_id == base.glyph_id {
            base
        } else {
            self.font.glyph_id(ch, glyph_id)?
        };

        let s = self.params.scale(style);
        let italic = self.font.italic_correction(glyph_id);

        Ok(MathBox {
            width: &g.advance * &s,
            height: &g.height * &s,
            depth: &g.depth * &s,
            italic: &italic * &s,
            shift: Dim::zero(),
            content: BoxContent::glyph(ch, glyph_id, s),
        })
    }

    fn glyph_id(&self, ch: char, gid: u16, style: MathStyle) -> Result<MathBox, Error> {
        let glyph_id = self
            .font
            .script_alternate_glyph_id(gid, style.script_level())
            .unwrap_or(gid);
        let g = self.font.glyph_id(ch, glyph_id)?;
        let s = self.params.scale(style);
        let italic = self.font.italic_correction(glyph_id);

        Ok(MathBox {
            width: &g.advance * &s,
            height: &g.height * &s,
            depth: &g.depth * &s,
            italic: &italic * &s,
            shift: Dim::zero(),
            content: BoxContent::glyph(ch, glyph_id, s),
        })
    }

    /// One character of a `\\textsc` run, from the bundled STIX Two Text
    /// face: designed small-cap glyphs (`smcp`) where the face carries
    /// them, the full-size glyph otherwise (capitals stay capitals, as
    /// in LaTeX). A character the text face lacks is an honest
    /// `MissingGlyph` error, never a substituted glyph.
    fn small_cap_glyph(&self, ch: char, style: MathStyle) -> Result<MathBox, Error> {
        let text = crate::font::embedded_text_font().ok_or(Error::Unsupported {
            what: "embedded STIX Two Text face".into(),
        })?;
        let g = match text.small_cap_glyph_id(ch) {
            Some(gid) => text.glyph_id(ch, gid)?,
            None => text.glyph(ch)?,
        };
        let s = self.params.scale(style);
        Ok(MathBox {
            width: &g.advance * &s,
            height: &g.height * &s,
            depth: &g.depth * &s,
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::glyph_in_face(ch, g.glyph_id, GlyphFace::Text, s),
        })
    }

    fn space_dim(&self, kind: &SpaceKind, style: MathStyle) -> Dim {
        let mu = self.params.mu(style);
        match kind {
            SpaceKind::Thin => mu * Dim::from_i64(3),
            SpaceKind::Medium => mu * Dim::from_i64(4),
            SpaceKind::Thick => mu * Dim::from_i64(5),
            SpaceKind::NegThin => -(mu * Dim::from_i64(3)),
            SpaceKind::Quad => self.params.em(style),
            SpaceKind::Qquad => self.params.em(style) * Dim::from_i64(2),
            SpaceKind::ControlSpace => self.params.em(style) / Dim::from_i64(3),
            SpaceKind::Hspace(d) => d * &self.params.scale(style),
            SpaceKind::Enspace => self.params.em(style) / Dim::from_i64(2),
            SpaceKind::NoBreakSpace => self.params.em(style) / Dim::from_i64(3),
        }
    }

    fn text_run(&self, s: &str, ts: TextStyle, style: MathStyle) -> Result<Item, Error> {
        if ts == TextStyle::Pmb {
            return self.pmb(s, style);
        }
        let mut kids = Vec::new();
        for c in s.chars() {
            if c == ' ' {
                kids.push(MathBox::kern(self.params.mu(style) * Dim::from_i64(4)));
            } else if ts == TextStyle::Sc {
                kids.push(self.small_cap_glyph(c, style)?);
            } else {
                kids.push(self.glyph(styled_char(c, ts), style)?);
            }
        }
        Ok(Item {
            bx: MathBox::hpack(kids),
            class: Some(AtomKind::Ord),
        })
    }

    /// Lays out a text run. Inline math boxes come from the planned children,
    /// in document order (see `plan_text`).
    fn text_items(&self, run: &TextRun, ts: TextStyle, style: MathStyle) -> Result<Item, Error> {
        if ts == TextStyle::Pmb {
            return self.pmb(&run.to_plain_string(), style);
        }

        let mut kids = Vec::new();
        let mut stack = vec![(run.items().iter(), ts)];

        while let Some((mut iter, cur_style)) = stack.pop() {
            while let Some(item) = iter.next() {
                match item {
                    TextItem::Str(s) => {
                        for c in s.chars() {
                            if cur_style == TextStyle::Sc {
                                kids.push(self.small_cap_glyph(c, style)?);
                            } else {
                                kids.push(self.glyph(styled_char(c, cur_style), style)?);
                            }
                        }
                    }
                    TextItem::Space | TextItem::ControlSpace | TextItem::NoBreakSpace => {
                        kids.push(MathBox::kern(self.params.mu(style) * Dim::from_i64(4)));
                    }
                    TextItem::Symbol(s) => match *s {
                        "ldots" => {
                            kids.push(self.glyph(styled_char('\u{2026}', cur_style), style)?);
                        }
                        "quad" => {
                            kids.push(MathBox::kern(self.params.mu(style) * Dim::from_i64(18)));
                        }
                        "qquad" => {
                            kids.push(MathBox::kern(self.params.mu(style) * Dim::from_i64(36)));
                        }
                        _ => {
                            kids.push(MathBox::kern(self.params.mu(style) * Dim::from_i64(4)));
                        }
                    },
                    TextItem::Nested(st, r) => {
                        stack.push((iter, cur_style));
                        stack.push((r.items().iter(), *st));
                        break;
                    }
                    TextItem::Math(_) => {
                        kids.push(self.take_box()?);
                    }
                }
            }
        }

        Ok(Item {
            bx: MathBox::hpack(kids),
            class: Some(AtomKind::Ord),
        })
    }

    fn pmb(&self, s: &str, style: MathStyle) -> Result<Item, Error> {
        let base = self.text_run(s, TextStyle::Rm, style)?;
        let dx = self.params.em(style) / Dim::from_i64(25);
        let shifted = MathBox::hpack(vec![MathBox::kern(dx.clone()), base.bx.clone()]);
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: MathBox {
                width: &base.bx.width + &dx,
                height: base.bx.height.clone(),
                depth: base.bx.depth.clone(),
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(vec![base.bx, shifted]),
            },
        })
    }

    fn operator(&self, name: &str, limits: bool, style: MathStyle) -> Result<Item, Error> {
        if let Some(ch) = single_glyph(name) {
            if !ch.is_ascii_alphabetic() {
                return self.large_op(ch, None, None, style, limits);
            }
        }
        let shown = match name {
            "argmax" => "arg max",
            "argmin" => "arg min",
            "injlim" => "inj lim",
            "projlim" => "proj lim",
            other => other,
        };
        self.text_run(shown, TextStyle::Rm, style).map(|mut it| {
            it.class = Some(AtomKind::Op);
            it
        })
    }

    fn row(&self, items: &[MathNode], style: MathStyle) -> Result<Item, Error> {
        if items.is_empty() {
            return Ok(Item {
                bx: MathBox::empty(),
                class: Some(AtomKind::Ord),
            });
        }
        let mut laid = Vec::new();
        for _n in items {
            laid.push(self.take_item()?);
        }
        let n = laid.len();
        let mut classes: Vec<Option<AtomKind>> = Vec::with_capacity(n);
        for i in 0..n {
            let prev = if i == 0 { None } else { laid[i - 1].class };
            let next = if i + 1 < n { laid[i + 1].class } else { None };
            classes.push(laid[i].class.map(|c| convert_bin(prev, c, next)));
        }
        let mut out = Vec::new();
        for i in 0..n {
            if i > 0 {
                if let (Some(l), Some(r)) = (classes[i - 1], classes[i]) {
                    let mu = atom_space_mu(l, r, style);
                    let w = space_width(mu, &self.params, style);
                    if !w.is_zero() {
                        out.push(MathBox::kern(w));
                    }
                }
            }
            out.push(laid[i].bx.clone());

            if row_needs_math_italic_kern(&items[i]) && !laid[i].bx.italic.is_zero() {
                out.push(MathBox::kern(laid[i].bx.italic.clone()));
            }
        }
        let class = if n == 1 {
            classes[0]
        } else {
            Some(AtomKind::Ord)
        };
        Ok(Item {
            bx: MathBox::hpack(out),
            class,
        })
    }

    fn fraction(&self, kind: &FracStyle, style: MathStyle) -> Result<Item, Error> {
        self.fraction_thickness(style, frac_thickness(kind))
    }

    /// Generalized fraction between null delimiters with an explicit rule
    /// thickness (`\above`, or a `\genfrac` standing alone).
    fn fraction_thickness(&self, style: MathStyle, thickness: Option<Dim>) -> Result<Item, Error> {
        let stacked = self.stack_fraction(style, thickness)?;
        // TeX sets a fraction between two null delimiters,
        // \nulldelimiterspace (1.2pt) on each side
        let null = self.null_delimiter_space();
        let height = stacked.height.clone();
        let depth = stacked.depth.clone();
        let mut inner = MathBox::hpack(vec![
            MathBox::kern(null.clone()),
            stacked,
            MathBox::kern(null),
        ]);
        inner.height = height;
        inner.depth = depth;

        // latex's \frac expands to a braced group, so it spaces as an
        // ordinary atom, not an inner one with thin spaces around it
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: inner,
        })
    }

    /// \nulldelimiterspace, 1.2pt whatever the style
    fn null_delimiter_space(&self) -> Dim {
        Dim::ratio(6, 5) / &self.root_em_size_pt
    }

    /// numerator over denominator with the rule between them, without the
    /// delimiters on either side
    /// `thickness: None` is the default rule; `Some(0)` is no rule
    /// (`\binom`, `\genfrac{..}{..}{0pt}`); `Some(d)` is a rule `d` em
    /// thick, absolute at the root em, as TeX reads the dimen.
    fn stack_fraction(&self, style: MathStyle, thickness: Option<Dim>) -> Result<MathBox, Error> {
        let num_b = self.take_box()?;
        let den_b = self.take_box()?;
        let s = self.params.scale(style);
        let axis = &self.params.axis_height * &s;
        let thick = match thickness {
            None => &self.params.fraction_rule_thickness * &s,
            Some(d) => d,
        };
        // No rule still clears as if the default rule were there: TeX's
        // atop clearance is a multiple of the default thickness, so the
        // stack geometry does not collapse when the bar is omitted.
        let clear_thick = if thick.is_zero() {
            &self.params.fraction_rule_thickness * &s
        } else {
            thick.clone()
        };
        let half = &clear_thick / &Dim::from_i64(2);
        let (shift_up0, shift_dn0, gap_num, gap_den) = if style.is_display() {
            (
                &self.params.fraction_numerator_display_style_shift_up * &s,
                &self.params.fraction_denominator_display_style_shift_down * &s,
                &self.params.fraction_num_display_style_gap_min * &s,
                &self.params.fraction_denom_display_style_gap_min * &s,
            )
        } else {
            (
                &self.params.fraction_numerator_shift_up * &s,
                &self.params.fraction_denominator_shift_down * &s,
                &self.params.fraction_numerator_gap_min * &s,
                &self.params.fraction_denominator_gap_min * &s,
            )
        };
        let num_shift = shift_up0.max(&(&axis + &half + &gap_num + &num_b.depth));
        let den_shift = shift_dn0.max(&(&den_b.height + &gap_den + &half - &axis).clamp_nonneg());
        let content_width = num_b.width.max(&den_b.width);
        let num_c = center_in(num_b, &content_width);
        let den_c = center_in(den_b, &content_width);
        let num_h = num_c.height.clone();
        let den_d = den_c.depth.clone();
        let bar = MathBox::rule(content_width.clone(), thick.clone(), Dim::zero())
            .with_shift(&axis - &half);
        Ok(MathBox {
            width: content_width,
            height: &num_shift + &num_h,
            depth: &den_shift + &den_d,
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(if thick.is_zero() {
                vec![num_c.with_shift(num_shift), den_c.with_shift(-den_shift)]
            } else {
                vec![
                    num_c.with_shift(num_shift),
                    bar,
                    den_c.with_shift(-den_shift),
                ]
            }),
        })
    }

    fn radical(
        &self,
        deg: Option<&MathNode>,
        _rad: &MathNode,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let rad_b = self.take_box()?;
        let s = self.params.scale(style);
        let thick = &self.params.radical_rule_thickness * &s;
        let extra = &self.params.radical_extra_ascender * &s;
        let gap = if style.is_display() {
            &self.params.radical_display_style_vertical_gap * &s
        } else {
            &self.params.radical_vertical_gap * &s
        };
        // RadicalExtraAscender reserves whitespace above the
        // finished radical; it is not part of the minimum span passed to MathVariants.
        let needed = &rad_b.height + &rad_b.depth + &gap + &thick;
        let mut surd = self.sized_glyph('√', &needed, style)?;
        let surd_span = &surd.height + &surd.depth;
        let radicand_span = &rad_b.height + &rad_b.depth;

        // A ready-made radical variant can be taller
        // than the minimum request. Redistribute that discrete slack into
        // the vertical gap instead of lowering the entire surd to the
        // original rule position.
        let distributed_gap =
            (&(&(&surd_span - &thick) - &radicand_span) + &gap) / &Dim::from_i64(2);
        let gap = gap.max(&distributed_gap);
        let inner_ascent = &rad_b.height + &gap + &thick;
        let surd_descent = (&surd_span - &inner_ascent).clamp_nonneg();
        surd.shift = &inner_ascent - &surd.height;

        let bar = MathBox::rule(rad_b.width.clone(), thick.clone(), Dim::zero())
            .with_shift(&rad_b.height + &gap);
        let rad_col = MathBox {
            width: rad_b.width.clone(),
            height: &inner_ascent + &extra,
            depth: rad_b.depth.clone(),
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(vec![bar, rad_b.clone()]),
        };
        let mut kids = vec![surd, rad_col];
        let mut width = {
            let packed = MathBox::hpack(vec![kids[0].clone(), kids[1].clone()]);
            packed.width.clone()
        };
        let mut height = &inner_ascent + &extra;
        let mut depth = rad_b.depth.max(&surd_descent);
        if let Some(_d) = deg {
            let db = self.take_box()?;
            let before = &self.params.radical_kern_before_degree * &s;
            let after = &self.params.radical_kern_after_degree * &s;
            let pct = Dim::from_i64(i64::from(self.params.radical_degree_bottom_raise_percent))
                / Dim::from_i64(100);

            // radicalDegreeBottomRaisePercent is the height of the
            // degree's ink bottom above the bottom of the radical sign.
            let raise = &(&(&surd_span * &pct) - &surd_descent) + &db.depth;
            height = height.max(&(&db.height + &raise));
            depth = depth.max(&(&db.depth - &raise).clamp_nonneg());
            let deg_box = db.with_shift(raise);
            kids = vec![
                MathBox::kern(before),
                deg_box,
                MathBox::kern(after),
                kids[0].clone(),
                kids[1].clone(),
            ];
            width = {
                let packed = MathBox::hpack(kids.clone());
                packed.width.clone()
            };
        }
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: MathBox {
                width,
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::HList(kids),
            },
        })
    }

    fn scripts(
        &self,
        base: &MathNode,
        sub: Option<&MathNode>,
        sup: Option<&MathNode>,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let base_it = self.take_item()?;
        // `(x+1)^2` parses with the script on the whole row, but TeX hangs
        // it on the closing `)`, a single character, so such a row keeps the
        // character placement instead of rule 18a's baseline drops
        let ends_in_close = matches!(
            base,
            MathNode::Row(items) if matches!(items.last(), Some(MathNode::Atom(_, AtomKind::Close)))
        );
        self.attach_scripts_to_box(base_it.bx, base_it.class, sub, sup, style, ends_in_close)
    }

    fn attach_scripts_to_box(
        &self,
        base: MathBox,
        class: Option<AtomKind>,
        sub: Option<&MathNode>,
        sup: Option<&MathNode>,
        style: MathStyle,
        ends_in_close: bool,
    ) -> Result<Item, Error> {
        if sub.is_none() && sup.is_none() {
            return Ok(Item { bx: base, class });
        }
        let s = self.params.scale(style);
        let simple_character_nucleus = matches!(&base.content, BoxContent::Glyph { .. });
        let after = &self.params.space_after_script * &self.params.scale(style);
        let mut sup_shift = Dim::zero();
        let mut sub_shift = Dim::zero();
        let sup_laid = if let Some(_e) = sup {
            sup_shift = if style.is_cramped() {
                &self.params.superscript_shift_up_cramped * &s
            } else {
                &self.params.superscript_shift_up * &s
            };
            Some(self.take_box()?)
        } else {
            None
        };
        let sub_laid = if let Some(_u) = sub {
            sub_shift = &self.params.subscript_shift_down * &s;
            Some(self.take_box()?)
        } else {
            None
        };
        // rule 18a: a nucleus that is not a single character (a
        // \left..\right group, a fraction, a group) hangs its scripts from
        // its own top and bottom by the baseline drops, taken at the
        // script's size as xetex does. a glyph wrapped in a list is still a
        // single character. the limits of rules 18b and 18c below apply to
        // every nucleus
        if !simple_character_nucleus && single_glyph_id(&base).is_none() && !ends_in_close {
            let at = self.params.scale(style.into_script());
            sup_shift = sup_shift.max(
                &(&base.height - &(&self.script_placement.superscript_baseline_drop_max * &at)),
            );
            sub_shift = sub_shift
                .max(&(&base.depth + &(&self.script_placement.subscript_baseline_drop_min * &at)));
        }
        if let Some(sp) = &sup_laid {
            let min_bottom = &self.script_placement.superscript_bottom_min * &s;
            sup_shift = sup_shift.max(&(&sp.depth + &min_bottom));
        }
        if let Some(sb) = &sub_laid {
            let max_top = &self.script_placement.subscript_top_max * &s;
            sub_shift = sub_shift.max(&(&sb.height - &max_top).clamp_nonneg());
        }

        self.enforce_paired_script_constraints(
            sup_laid.as_ref(),
            sub_laid.as_ref(),
            &s,
            simple_character_nucleus,
            &mut sup_shift,
            &mut sub_shift,
        );

        let mut kids = vec![base.clone()];
        let mut width = base.width.clone();
        if sup_laid.is_some() && !base.italic.is_zero() {
            kids.push(MathBox::kern(base.italic.clone()));
            width = &width + &base.italic;
        }
        let mut slot_w = Dim::zero();
        let mut slot_h = Dim::zero();
        let mut slot_d = Dim::zero();
        let mut slot_kids = Vec::new();
        if let Some(sp) = sup_laid {
            slot_w = slot_w.max(&sp.width);
            slot_h = slot_h.max(&(&sp.height + &sup_shift));
            slot_d = slot_d.max(&(&sp.depth - &sup_shift).clamp_nonneg());
            slot_kids.push(sp.with_shift(sup_shift));
        }
        if let Some(sb) = sub_laid {
            slot_w = slot_w.max(&sb.width);
            slot_h = slot_h.max(&(&sb.height - &sub_shift).clamp_nonneg());
            slot_d = slot_d.max(&(&sb.depth + &sub_shift));
            slot_kids.push(sb.with_shift(-sub_shift));
        }
        kids.push(MathBox {
            width: slot_w.clone(),
            height: slot_h.clone(),
            depth: slot_d.clone(),
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(slot_kids),
        });
        if !after.is_zero() {
            kids.push(MathBox::kern(after.clone()));
        }
        width = &width + &slot_w + &after;
        Ok(Item {
            class,
            bx: MathBox {
                width,
                height: base.height.max(&slot_h),
                depth: base.depth.max(&slot_d),
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::HList(kids),
            },
        })
    }

    fn enforce_paired_script_constraints(
        &self,
        sup: Option<&MathBox>,
        sub: Option<&MathBox>,
        scale: &Dim,
        simple_character_nucleus: bool,
        sup_shift: &mut Dim,
        sub_shift: &mut Dim,
    ) {
        let (Some(sp), Some(sb)) = (sup, sub) else {
            return;
        };

        let gap = &*sup_shift + &*sub_shift - &sp.depth - &sb.height;
        let min_gap = &self.params.sub_superscript_gap_min * scale;

        if matches!(gap.cmp(&min_gap), Some(Ordering::Less)) {
            *sub_shift = &*sub_shift + (&min_gap - &gap);
        }

        if simple_character_nucleus {
            let current_bottom = &*sup_shift - &sp.depth;
            let target_bottom =
                &self.script_placement.superscript_bottom_max_with_subscript * scale;

            if matches!(current_bottom.cmp(&target_bottom), Some(Ordering::Less)) {
                let raise = &target_bottom - &current_bottom;
                let lowered_subscript = &*sub_shift - &raise;

                if !matches!(
                    lowered_subscript.cmp(&Dim::zero()),
                    Some(Ordering::Less) | None
                ) {
                    *sup_shift = &*sup_shift + &raise;
                    *sub_shift = lowered_subscript;
                }
            }
        }
    }
    fn delimited(
        &self,
        open: &Delimiter,
        body: &MathNode,
        close: &Delimiter,
        style: MathStyle,
    ) -> Result<Item, Error> {
        // a fraction straight inside is \binom or \genfrac: these delimiters
        // take the place of its null ones, and a side left empty is a null
        // delimiter, as in TeX's \genfrac{}{)}
        let own = match body {
            MathNode::Fraction(kind, _, _) => Some((kind, frac_math_style(kind, style))),
            _ => None,
        };
        let body_b = match own {
            Some((kind, frac_style)) => self.stack_fraction(frac_style, frac_thickness(kind))?,
            None => self.take_box()?,
        };
        // A generalized fraction's delimiters are sized by TeX's
        // \delim1 (display) / \delim2 (otherwise), sigma20/sigma21,
        // regardless of content; \left..\right sizes to content.
        let delim_style = own.map_or(style, |(_, frac_style)| frac_style);
        let s = self.params.scale(delim_style);
        let axis = &self.params.axis_height * &s;
        let needed = match own {
            Some((_, frac_style)) => {
                let sigma = if frac_style.is_display() {
                    Dim::ratio(239, 100)
                } else {
                    match frac_style.script_level() {
                        0 => Dim::ratio(101, 100),
                        1 => Dim::ratio(1157, 1000),
                        _ => Dim::ratio(142, 100),
                    }
                };
                &sigma * &s
            }
            None => self.delimiter_target(&body_b.height, &body_b.depth, &axis),
        };
        let side = |d: &Delimiter| -> Result<MathBox, Error> {
            if own.is_some() && matches!(d, Delimiter::Empty) {
                return Ok(MathBox::kern(self.null_delimiter_space()));
            }
            Ok(self.center_delimiter(self.delim_box(d, &needed, delim_style)?, &axis))
        };
        let left = side(open)?;
        let right = side(close)?;
        // \binom and \genfrac are braced groups in latex, so ordinary atoms
        let class = if own.is_some() {
            AtomKind::Ord
        } else {
            AtomKind::Inner
        };
        Ok(Item {
            class: Some(class),
            bx: shifted_hpack(vec![left, body_b, right]),
        })
    }

    fn delimiter_target(&self, height: &Dim, depth: &Dim, axis: &Dim) -> Dim {
        let above = (height - axis).clamp_nonneg();
        let below = depth + axis;
        let max_distance = above.max(&below);
        let factor_target =
            &max_distance * &Dim::ratio(TEX_DELIMITER_FACTOR_NUM, TEX_DELIMITER_FACTOR_DEN);
        let shortfall_target =
            (&(&max_distance * &Dim::from_i64(2)) - &self.delimiter_shortfall).clamp_nonneg();
        factor_target.max(&shortfall_target)
    }

    fn center_delimiter(&self, mut bx: MathBox, axis: &Dim) -> MathBox {
        if matches!(bx.content, BoxContent::Empty) {
            return bx;
        }
        let center = &(&bx.height - &bx.depth) / &Dim::from_i64(2);
        bx.shift = axis - &center;
        bx
    }

    fn explicit_delim_span(&self, size: DelimSize, style: MathStyle) -> Dim {
        let em = self.params.em(style);
        let n = match size {
            DelimSize::Big => 12,
            DelimSize::Big2 => 18,
            DelimSize::Bigg => 24,
            DelimSize::Bigg2 => 30,
        };
        em * Dim::from_i64(n) / Dim::from_i64(10)
    }

    fn delim_box(&self, d: &Delimiter, needed: &Dim, style: MathStyle) -> Result<MathBox, Error> {
        match d {
            Delimiter::Empty => Ok(MathBox::empty()),
            Delimiter::Char(c) => self.sized_glyph(*c, needed, style),
            Delimiter::Named(n) => {
                let ch = named_delim(n)?;
                self.sized_glyph(ch, needed, style)
            }
        }
    }

    fn sized_glyph(&self, ch: char, needed: &Dim, style: MathStyle) -> Result<MathBox, Error> {
        let base = self.font.glyph(ch)?;
        let mut best = self.glyph(ch, style)?;
        let mut best_span = &best.height + &best.depth;
        for gid in self.font.vertical_variants(base.glyph_id) {
            let cand = self.glyph_id(ch, gid, style)?;
            let span = &cand.height + &cand.depth;
            let meets = span.cmp(needed).is_some_and(|o| o != Ordering::Less);
            let best_short = best_span.cmp(needed).is_some_and(|o| o == Ordering::Less);
            let tighter = span.cmp(&best_span).is_some_and(|o| o == Ordering::Less);
            let taller = span.cmp(&best_span).is_some_and(|o| o == Ordering::Greater);
            if (meets && (best_short || tighter)) || (best_short && taller) {
                best_span = span;
                best = cand;
            }
        }
        Ok(best)
    }

    fn stretch_h(&self, base: MathBox, needed: &Dim, style: MathStyle) -> Result<MathBox, Error> {
        let BoxContent::Glyph { ch, glyph_id, .. } = base.content else {
            return Ok(base);
        };
        let mut best = base;
        let mut best_w = best.width.clone();
        for gid in self.font.horizontal_variants(glyph_id) {
            let cand = self.glyph_id(ch, gid, style)?;
            let wider_needed = best_w.cmp(needed).is_some_and(|o| o == Ordering::Less);
            let fits = cand.width.cmp(needed).is_some_and(|o| o != Ordering::Less);
            let tighter = cand.width.cmp(&best_w).is_some_and(|o| o == Ordering::Less);
            let longer = cand
                .width
                .cmp(&best_w)
                .is_some_and(|o| o == Ordering::Greater);
            if (fits && (wider_needed || tighter)) || (wider_needed && longer) {
                best_w = cand.width.clone();
                best = cand;
            }
        }
        if best_w.cmp(needed).is_some_and(|o| o != Ordering::Less) {
            return Ok(best);
        }
        if let Some(asm) = self.assemble_h(ch, glyph_id, needed, style) {
            if asm
                .width
                .cmp(&best_w)
                .is_some_and(|o| o == Ordering::Greater)
            {
                return Ok(asm);
            }
        }
        Ok(best)
    }

    fn assemble_h(&self, ch: char, gid: u16, needed: &Dim, style: MathStyle) -> Option<MathBox> {
        let parts = self.font.horizontal_assembly_parts(gid);
        if parts.is_empty() {
            return None;
        }
        let s = self.params.scale(style);
        let fu = |n: u16| Dim::from_font_units(i64::from(n), self.params.units_per_em) * &s;
        let sequence = |copies: u32| {
            let mut v = Vec::new();
            for &(id, start, end, adv, ext) in &parts {
                if ext {
                    for _ in 0..copies {
                        v.push((id, start, end, adv));
                    }
                } else {
                    v.push((id, start, end, adv));
                }
            }
            v
        };
        let width_of = |seq: &[(u16, u16, u16, u16)]| {
            if seq.is_empty() {
                return Dim::zero();
            }
            let mut w = fu(seq[0].3);
            for i in 1..seq.len() {
                let overlap = seq[i - 1].2.min(seq[i].1);
                w = &w + &fu(seq[i].3) - &fu(overlap);
            }
            w
        };
        let mut copies = 0u32;
        while copies < 64 {
            if width_of(&sequence(copies))
                .cmp(needed)
                .is_some_and(|o| o != Ordering::Less)
            {
                break;
            }
            copies += 1;
        }
        let seq = sequence(copies);
        if seq.is_empty() {
            return None;
        }
        let mut kids = Vec::new();
        for (i, &(id, start, _, _)) in seq.iter().enumerate() {
            if i > 0 {
                let overlap = seq[i - 1].2.min(start);
                kids.push(MathBox::kern(-(fu(overlap))));
            }
            kids.push(self.glyph_id(ch, id, style).ok()?);
        }
        Some(MathBox::hpack(kids))
    }

    fn large_op(
        &self,
        ch: char,
        lo: Option<&MathNode>,
        hi: Option<&MathNode>,
        style: MathStyle,
        limits_in_display: bool,
    ) -> Result<Item, Error> {
        let min_h = if style.is_display() {
            self.params.display_operator_min_height.clone() * self.params.scale(style)
        } else {
            Dim::zero()
        };
        let mut op = self.sized_glyph(ch, &min_h, style)?;
        let use_limits = limits_in_display && style.is_display();
        if !use_limits {
            return self.attach_limits(op, hi, lo, style, false);
        }

        // Displayed large operators with limits are
        // boxed on the OpenType MATH axis before their limits are positioned.
        let axis = &self.params.axis_height * &self.params.scale(style);
        let center = &(&op.height - &op.depth) / &Dim::from_i64(2);
        op.shift = &axis - &center;
        self.attach_large_op_limits(op, hi, lo, style)
    }

    fn integral_op(
        &self,
        kind: IntegralKind,
        lo: Option<&MathNode>,
        hi: Option<&MathNode>,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let ch = match kind {
            IntegralKind::Int => '∫',
            IntegralKind::Iint => '∬',
            IntegralKind::Iiint => '∭',
            IntegralKind::Oint => '∮',
            IntegralKind::Oiint => '∯',
        };
        let min_h = if style.is_display() {
            self.params.display_operator_min_height.clone() * self.params.scale(style)
        } else {
            Dim::zero()
        };
        let op = self.sized_glyph(ch, &min_h, style)?;

        if !style.is_display() || (lo.is_none() && hi.is_none()) {
            return self.attach_limits(op, hi, lo, style, false);
        }

        self.attach_integral_scripts(op, lo, hi, style)
    }

    fn attach_integral_scripts(
        &self,
        mut op: MathBox,
        sub: Option<&MathNode>,
        sup: Option<&MathNode>,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let scale = self.params.scale(style);

        let sup_laid = match sup {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        let sub_laid = match sub {
            Some(_) => Some(self.take_box()?),
            None => None,
        };

        // Display integrals are enlarged
        // no-limits operators. Center the nucleus on the MATH axis,
        // then use the OpenType baseline-drop constants for side scripts.
        // Italic correction offsets only the superscript branch and is
        // removed from the common operator width.
        let axis = &self.params.axis_height * &scale;
        let center = &(&op.height - &op.depth) / &Dim::from_i64(2);
        op.shift = &axis - &center;

        let base_height = (&op.height + &op.shift).clamp_nonneg();
        let base_depth = (&op.depth - &op.shift).clamp_nonneg();

        let mut sup_shift = sup_laid.as_ref().map_or_else(Dim::zero, |sup_box| {
            let standard = if style.is_cramped() {
                &self.params.superscript_shift_up_cramped * &scale
            } else {
                &self.params.superscript_shift_up * &scale
            };
            let from_base =
                &base_height - &(&self.script_placement.superscript_baseline_drop_max * &scale);
            let from_bottom =
                &sup_box.depth + &(&self.script_placement.superscript_bottom_min * &scale);

            standard.max(&from_base).max(&from_bottom)
        });

        let mut sub_shift = sub_laid.as_ref().map_or_else(Dim::zero, |sub_box| {
            let standard = &self.params.subscript_shift_down * &scale;
            let from_base =
                &base_depth + &(&self.script_placement.subscript_baseline_drop_min * &scale);
            let from_top = (&sub_box.height - &(&self.script_placement.subscript_top_max * &scale))
                .clamp_nonneg();

            standard.max(&from_base).max(&from_top)
        });

        self.enforce_paired_script_constraints(
            sup_laid.as_ref(),
            sub_laid.as_ref(),
            &scale,
            true,
            &mut sup_shift,
            &mut sub_shift,
        );

        let italic = op.italic.clone();
        let mut slot_width = Dim::zero();
        let mut slot_height = Dim::zero();
        let mut slot_depth = Dim::zero();
        let mut slot_children = Vec::new();

        if let Some(sup_box) = sup_laid {
            let mut branch = sup_box.with_shift(sup_shift);

            if !italic.is_zero() {
                let vertical_shift = branch.shift.clone();
                branch.shift = Dim::zero();
                branch = MathBox::hpack(vec![MathBox::kern(italic.clone()), branch]);
                branch.shift = vertical_shift;
            }

            slot_width = slot_width.max(&branch.width);
            slot_height = slot_height.max(&(&branch.height + &branch.shift).clamp_nonneg());
            slot_depth = slot_depth.max(&(&branch.depth - &branch.shift).clamp_nonneg());
            slot_children.push(branch);
        }

        if let Some(sub_box) = sub_laid {
            let branch = sub_box.with_shift(-sub_shift);

            slot_width = slot_width.max(&branch.width);
            slot_height = slot_height.max(&(&branch.height + &branch.shift).clamp_nonneg());
            slot_depth = slot_depth.max(&(&branch.depth - &branch.shift).clamp_nonneg());
            slot_children.push(branch);
        }

        let slot = MathBox {
            width: slot_width,
            height: slot_height,
            depth: slot_depth,
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(slot_children),
        };

        let after = &self.params.space_after_script * &scale;

        let mut children = vec![op];

        if !italic.is_zero() {
            children.push(MathBox::kern(-italic));
        }

        children.push(slot);

        if !after.is_zero() {
            children.push(MathBox::kern(after));
        }

        Ok(Item {
            class: Some(AtomKind::Op),
            bx: shifted_hpack(children),
        })
    }
    fn attach_large_op_limits(
        &self,
        op: MathBox,
        over: Option<&MathNode>,
        under: Option<&MathNode>,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let s = self.params.scale(style);
        let op_shift = op.shift.clone();
        let op_h = (&op.height + &op_shift).clamp_nonneg();
        let op_d = (&op.depth - &op_shift).clamp_nonneg();

        let over_b = match over {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        let under_b = match under {
            Some(_) => Some(self.take_box()?),
            None => None,
        };

        let mut width = op.width.clone();
        if let Some(ref o) = over_b {
            width = width.max(&o.width);
        }
        if let Some(ref u) = under_b {
            width = width.max(&u.width);
        }

        let mut height = op_h.clone();
        let mut depth = op_d.clone();

        let mut centered_op = center_in(op, &width);
        centered_op.shift = op_shift;
        let mut kids = vec![centered_op];

        if let Some(ob) = over_b {
            let gap = self.params.upper_limit_gap_min.clone() * &s;
            let rise = self.params.upper_limit_baseline_rise_min.clone() * &s;

            // Baseline-rise and edge-gap minima
            // are independent constraints. Limit depth participates only
            // in the edge-gap inequality.
            let offset = rise.max(&(&gap + &ob.depth));
            let sh = &op_h + &offset;

            height = height.max(&(&sh + &ob.height));
            kids.push(center_in(ob, &width).with_shift(sh));
        }

        if let Some(ub) = under_b {
            let gap = self.params.lower_limit_gap_min.clone() * &s;
            let drop = self.params.lower_limit_baseline_drop_min.clone() * &s;

            // The lower relation mirrors the upper relation: limit ascent
            // participates only in the edge-gap inequality.
            let offset = drop.max(&(&gap + &ub.height));
            let sh = &op_d + &offset;

            depth = depth.max(&(&sh + &ub.depth));
            kids.push(center_in(ub, &width).with_shift(-sh));
        }

        Ok(Item {
            class: Some(AtomKind::Op),
            bx: MathBox {
                width,
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(kids),
            },
        })
    }

    fn attach_limits(
        &self,
        op: MathBox,
        over: Option<&MathNode>,
        under: Option<&MathNode>,
        style: MathStyle,
        as_limits: bool,
    ) -> Result<Item, Error> {
        if !as_limits {
            return self.attach_scripts_to_box(op, Some(AtomKind::Op), under, over, style, false);
        }
        let over_b = match over {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        let under_b = match under {
            Some(_) => Some(self.take_box()?),
            None => None,
        };
        Ok(self.limits_around(op, over_b, under_b, style))
    }

    /// `op` with `over_b` and `under_b` set as limits, centred on the widest
    fn limits_around(
        &self,
        op: MathBox,
        over_b: Option<MathBox>,
        under_b: Option<MathBox>,
        style: MathStyle,
    ) -> Item {
        let s = self.params.scale(style);
        let op_h = op.height.clone();
        let op_d = op.depth.clone();
        let mut width = op.width.clone();
        if let Some(ref o) = over_b {
            width = width.max(&o.width);
        }
        if let Some(ref u) = under_b {
            width = width.max(&u.width);
        }
        let mut height = op_h.clone();
        let mut depth = op_d.clone();
        let mut kids = vec![center_in(op, &width)];
        // the baseline rise and drop are measured to the limit's baseline
        // and the gaps to its ink, as attach_large_op_limits does; adding
        // both stacked the limit about twice TeX's distance away
        if let Some(ob) = over_b {
            let gap = self.params.upper_limit_gap_min.clone() * &s;
            let rise = self.params.upper_limit_baseline_rise_min.clone() * &s;
            let sh = &op_h + &rise.max(&(&gap + &ob.depth));
            height = height.max(&(&sh + &ob.height));
            kids.push(center_in(ob, &width).with_shift(sh));
        }
        if let Some(ub) = under_b {
            let gap = self.params.lower_limit_gap_min.clone() * &s;
            let drop = self.params.lower_limit_baseline_drop_min.clone() * &s;
            let sh = &op_d + &drop.max(&(&gap + &ub.height));
            depth = depth.max(&(&sh + &ub.depth));
            kids.push(center_in(ub, &width).with_shift(-sh));
        }
        Item {
            class: Some(AtomKind::Op),
            bx: MathBox {
                width,
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(kids),
            },
        }
    }

    /// An extensible arrow `needed` wide as amsmath's \arrowfill@ draws
    /// it: minus signs (or `fill`) over the length, a head at either end
    /// where the arrow has one, tail and head each overlapping the fill by
    /// 7mu and the fill's pieces one another by 2mu a side; never shorter
    /// than the two end pieces with their overlap.
    fn arrow_fill(
        &self,
        left: Option<char>,
        right: Option<char>,
        fill: char,
        needed: &Dim,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let bar = self.glyph(fill, style)?;
        let left_b = match left {
            Some(ch) => self.glyph(ch, style)?,
            None => bar.clone(),
        };
        let right_b = match right {
            Some(ch) => self.glyph(ch, style)?,
            None => bar.clone(),
        };
        let mu = self.params.mu(style);
        let seven = mu.clone() * Dim::from_i64(7);
        let least = &(&left_b.width + &right_b.width) - &(seven * Dim::from_i64(2));
        let width = needed.max(&least);
        let height = left_b.height.max(&right_b.height).max(&bar.height);
        let depth = left_b.depth.max(&right_b.depth).max(&bar.depth);
        let at = |x: Dim, b: &MathBox| MathBox::hpack(vec![MathBox::kern(x), b.clone()]);
        let nine = mu.clone() * Dim::from_i64(9);
        let right_at = &width - &right_b.width;
        // The first and last fill piece: a fill piece is the bar with 2mu
        // taken off each side, the fill running from 7mu inside the left
        // piece to 7mu inside the right piece. A lone left head keeps the
        // original \xleftarrow placement, its last fill piece under the
        // tail bar at the right end.
        let first = if left.is_some() {
            &left_b.width - &nine
        } else {
            &bar.width - &nine
        };
        let last = if left.is_some() && right.is_none() {
            right_at.clone()
        } else {
            &(&right_at + &nine) - &bar.width
        };
        let mut kids = Vec::new();
        let step = &bar.width - &(mu * Dim::from_i64(4));
        // a fill shorter than its pieces' overlaps has none: the end
        // pieces lie over one another
        if first.cmp(&last).is_some_and(|o| o != Ordering::Greater)
            && step
                .cmp(&Dim::zero())
                .is_some_and(|o| o == Ordering::Greater)
        {
            let mut x = first;
            while x.cmp(&last).is_some_and(|o| o == Ordering::Less) {
                kids.push(at(x.clone(), &bar));
                x = &x + &step;
            }
            kids.push(at(last, &bar));
        }
        kids.push(at(Dim::zero(), &left_b));
        kids.push(at(right_at, &right_b));
        Ok(MathBox {
            width,
            height,
            depth,
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(kids),
        })
    }

    fn not_overlay(&self, base: &MathNode, b: MathBox, style: MathStyle) -> Result<Item, Error> {
        let slash = match self.glyph('\u{0338}', style) {
            Ok(bx) => bx,
            Err(_) => self.glyph('/', style)?,
        };
        let width = b.width.max(&slash.width);
        let two = Dim::from_i64(2);
        let b_axis = &(&b.height - &b.depth) / &two;
        let s_axis = &(&slash.height - &slash.depth) / &two;
        let raise = &b_axis - &s_axis;
        let height = b.height.max(&(&slash.height + &raise).max(&slash.height));
        let depth = b.depth.max(&(&slash.depth - &raise).clamp_nonneg());
        Ok(Item {
            class: class_of(base),
            bx: MathBox {
                width: width.clone(),
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(vec![
                    center_in(b, &width),
                    center_in(slash, &width).with_shift(raise),
                ]),
            },
        })
    }

    fn accent(&self, base: &MathNode, kind: AccentKind, style: MathStyle) -> Result<Item, Error> {
        let b = self.take_box()?;
        if kind == AccentKind::Not {
            return self.not_overlay(base, b, style);
        }
        if kind == AccentKind::Boxed {
            return Ok(Item {
                class: Some(AtomKind::Ord),
                bx: self.boxed_frame(b, style),
            });
        }
        if matches!(
            kind,
            AccentKind::Cancel | AccentKind::BCancel | AccentKind::XCancel
        ) {
            let mut kids = vec![b.clone()];
            kids.extend(self.cancel_lines(&b, kind, style));
            return Ok(Item {
                class: Some(AtomKind::Ord),
                bx: MathBox {
                    width: b.width.clone(),
                    height: b.height.clone(),
                    depth: b.depth.clone(),
                    italic: Dim::zero(),
                    shift: Dim::zero(),
                    content: BoxContent::Overlap(kids),
                },
            });
        }
        if matches!(kind, AccentKind::Overline | AccentKind::Underline) {
            return self.bar_rule(b, kind == AccentKind::Underline, style);
        }
        let mut acc = self.accent_glyph(kind, style)?;
        let stretchy = is_stretchy_accent(kind);
        let hat_tilde = is_hat_tilde_accent(kind);

        if matches!(kind, AccentKind::WideHat | AccentKind::WideTilde) {
            acc = self.wide_hat_tilde_glyph(acc, &b.width, kind, style)?;
        } else if stretchy {
            acc = self.stretch_h(acc, &b.width, style)?;
        }

        if is_under_accent(kind) {
            return Ok(Item {
                class: Some(AtomKind::Ord),
                bx: self.place_under(b, acc, style),
            });
        }

        let nucleus_width = hat_tilde_nucleus_width(&b, kind);

        let x_off = if hat_tilde {
            self.hat_tilde_accent_x_off(&b, &acc, style)
        } else if stretchy {
            let extra = &b.width - &acc.width;
            &extra / &Dim::from_i64(2)
        } else {
            self.accent_x_off(&b, &acc, kind)
        };

        // Hat/tilde compatibility keeps AccentBaseHeight even when
        // the recursively laid-out nucleus is cramped. The generic
        // path retains the 2.x flattened-height rule for other accents.
        let raise = if hat_tilde {
            self.hat_tilde_accent_raise(&b, style)
        } else {
            self.accent_raise(&b, kind, style)
        };

        let mut placed = overlay_accent(b, acc, x_off, raise);

        if let Some(width) = nucleus_width {
            placed.width = width;
        }

        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: placed,
        })
    }

    fn accent_glyph(&self, kind: AccentKind, style: MathStyle) -> Result<MathBox, Error> {
        for &ch in accent_candidates(kind) {
            if let Ok(bx) = self.glyph(ch, style) {
                return Ok(bx);
            }
        }
        Err(Error::Unsupported {
            what: format!("accent {}", kind.gold()),
        })
    }

    // STIX exposes wide hat/tilde variants from
    // the combining U+0302/U+0303 constructions, not from the spacing
    // glyph used for the fixed accent. Take the smallest variant at
    // least as wide as the nucleus so the accent can overhang. If none
    // covers, keep the widest. The spacing glyph is the fallback.
    fn wide_hat_tilde_glyph(
        &self,
        fixed: MathBox,
        target_width: &Dim,
        kind: AccentKind,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let seed_ch = match kind {
            AccentKind::WideHat => '\u{0302}',
            AccentKind::WideTilde => '\u{0303}',
            _ => return Ok(fixed),
        };

        let seed = self.font.glyph(seed_ch)?;

        let mut selected = fixed;
        let mut selected_width = selected.width.clone();
        let mut covered = selected_width
            .cmp(target_width)
            .is_some_and(|ordering| ordering != Ordering::Less);

        for glyph_id in self.font.horizontal_variants(seed.glyph_id) {
            if glyph_id == seed.glyph_id {
                continue;
            }

            let candidate = self.glyph_id(seed_ch, glyph_id, style)?;

            if candidate.width.is_zero() {
                continue;
            }

            let covers = candidate
                .width
                .cmp(target_width)
                .is_some_and(|ordering| ordering != Ordering::Less);
            let narrower = candidate
                .width
                .cmp(&selected_width)
                .is_some_and(|ordering| ordering == Ordering::Less);
            let wider = candidate
                .width
                .cmp(&selected_width)
                .is_some_and(|ordering| ordering == Ordering::Greater);

            if covers && (!covered || narrower) {
                selected_width = candidate.width.clone();
                selected = candidate;
                covered = true;
            } else if !covered && wider {
                selected_width = candidate.width.clone();
                selected = candidate;
            }
        }

        Ok(selected)
    }

    // MATH TopAccentAttachment is expressed in font em. Box
    // coordinates are already scaled to the current math style,
    // therefore the attachment coordinate must use the same scale.
    fn hat_tilde_accent_x_off(&self, base: &MathBox, acc: &MathBox, style: MathStyle) -> Dim {
        let scale = self.params.scale(style);

        let two = Dim::from_i64(2);

        let base_att = single_glyph_id(base)
            .and_then(|glyph_id| self.font.top_accent_attachment(glyph_id))
            .map_or_else(|| &base.width / &two, |value| value * &scale);

        let acc_att = single_glyph_id(acc)
            .and_then(|glyph_id| self.font.top_accent_attachment(glyph_id))
            .map_or_else(|| &acc.width / &two, |value| value * &scale);

        &base_att - &acc_att
    }

    // AccentBaseHeight is the largest base ink height that needs no
    // vertical raise. Hat/tilde keep this rule for nested cramped
    // nuclei instead of switching to FlattenedAccentBaseHeight.
    fn hat_tilde_accent_raise(&self, base: &MathBox, style: MathStyle) -> Dim {
        let base_height = &self.params.accent_base_height * &self.params.scale(style);

        (&base.height - &base_height).clamp_nonneg()
    }
    fn cancelto(
        &self,
        _value: &MathNode,
        _expr: &MathNode,
        style: MathStyle,
    ) -> Result<Item, Error> {
        let b = self.take_box()?;
        let val = self.take_box()?;
        let mut kids = vec![b.clone()];
        kids.extend(self.cancel_lines(&b, AccentKind::Cancel, style));
        let gap = self.params.space_after_script.clone() * self.params.scale(style);
        let val_x = &b.width + &gap;
        let val_shift = &b.height + &val.depth;
        let val_w = val.width.clone();
        let val_h = val.height.clone();
        kids.push(shift_x(val, val_x.clone()).with_shift(val_shift.clone()));
        let width = &val_x + &val_w;
        let height = b.height.max(&(&val_shift + &val_h));
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: MathBox {
                width,
                height,
                depth: b.depth.clone(),
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(kids),
            },
        })
    }

    /// framed as \fbox frames it: \fboxsep (3pt) inside a \fboxrule
    /// (0.4pt) rule, both absolute lengths
    fn boxed_frame(&self, inner: MathBox, _style: MathStyle) -> MathBox {
        let rule = Dim::ratio(2, 5) / &self.root_em_size_pt;
        let pad = &self.tex_points_in_root_em(3) + &rule;
        frame_wrap(rule, None, pad_box(inner, &pad))
    }

    fn bar_rule(&self, b: MathBox, under: bool, style: MathStyle) -> Result<Item, Error> {
        let s = self.params.scale(style);
        let gap = if under {
            self.params.underbar_vertical_gap.clone() * &s
        } else {
            self.params.overbar_vertical_gap.clone() * &s
        };
        let thick = if under {
            self.params.underbar_rule_thickness.clone() * &s
        } else {
            self.params.overbar_rule_thickness.clone() * &s
        };
        let extra = if under {
            self.params.underbar_extra_descender.clone() * &s
        } else {
            self.params.overbar_extra_ascender.clone() * &s
        };
        let mut height = b.height.clone();
        let mut depth = b.depth.clone();
        let bar = if under {
            depth = &depth + &gap + &thick + &extra;
            MathBox::rule(b.width.clone(), thick, Dim::zero()).with_shift(-(&b.depth + &gap))
        } else {
            height = &height + &gap + &thick + &extra;
            MathBox::rule(b.width.clone(), thick, Dim::zero()).with_shift(&b.height + &gap)
        };
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: MathBox {
                width: b.width.clone(),
                height,
                depth,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: BoxContent::Overlap(vec![b, bar]),
            },
        })
    }

    fn cancel_lines(&self, b: &MathBox, kind: AccentKind, style: MathStyle) -> Vec<MathBox> {
        let t = self.params.fraction_rule_thickness.clone() * self.params.scale(style);
        let w = b.width.clone();
        let h = b.height.clone();
        let d = b.depth.clone();
        let mk = |x1: Dim, y1: Dim, x2: Dim, y2: Dim| MathBox {
            width: w.clone(),
            height: h.clone(),
            depth: d.clone(),
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Line {
                x1,
                y1,
                x2,
                y2,
                thickness: t.clone(),
            },
        };
        match kind {
            AccentKind::Cancel => vec![mk(Dim::zero(), -d.clone(), w.clone(), h.clone())],
            AccentKind::BCancel => vec![mk(Dim::zero(), h.clone(), w.clone(), -d.clone())],
            AccentKind::XCancel => vec![
                mk(Dim::zero(), -d.clone(), w.clone(), h.clone()),
                mk(Dim::zero(), h.clone(), w.clone(), -d.clone()),
            ],
            _ => Vec::new(),
        }
    }

    fn accent_x_off(&self, base: &MathBox, acc: &MathBox, kind: AccentKind) -> Dim {
        let two = Dim::from_i64(2);
        // a base of more than one character has no attachment point of its
        // own, so TeX centres the accent on it rather than on the first glyph
        let base_att = single_glyph_id(base)
            .and_then(|id| self.font.top_accent_attachment(id))
            .unwrap_or_else(|| (&base.width + &base.italic) / &two);
        let acc_att = first_glyph_id(acc)
            .and_then(|id| self.font.top_accent_attachment(id))
            .unwrap_or_else(|| &acc.width / &two);
        match kind {
            // \vec sits on the attachment points like any \mathaccent
            AccentKind::Overrightarrow | AccentKind::Underrightarrow => {
                &base.width + &base.italic - &acc.width
            }
            AccentKind::Acute => &base_att - &acc_att + &(&acc.width / &Dim::from_i64(4)),
            AccentKind::Grave => &base_att - &acc_att - &(&acc.width / &Dim::from_i64(4)),
            _ => &base_att - &acc_att,
        }
    }

    /// Vertical shift of an over-accent glyph.
    ///
    /// Diacritic glyphs are drawn to sit on a base of `AccentBaseHeight`, so
    /// TeX's rule applies: lift only by how far the base rises above that
    /// height. Arrow and brace glyphs sit on the baseline and clear the base.
    /// The branch is chosen by kind, not glyph advance: STIX spacing
    /// diacritics (`ˆ`, `˙`, ...) have non-zero advance.
    fn accent_raise(&self, base: &MathBox, kind: AccentKind, style: MathStyle) -> Dim {
        let s = self.params.scale(style);
        let abh = if style.is_cramped() {
            &self.params.flattened_accent_base_height * &s
        } else {
            &self.params.accent_base_height * &s
        };
        if is_diacritic_accent(kind) {
            (&base.height - &abh).clamp_nonneg()
        } else {
            base.height.max(&abh)
        }
    }

    fn place_under(&self, base: MathBox, acc: MathBox, style: MathStyle) -> MathBox {
        let s = self.params.scale(style);
        let gap = self.params.underbar_vertical_gap.clone() * &s;
        let extra = self.params.underbar_extra_descender.clone() * &s;
        let raise = -(&base.depth + &gap + &acc.height);
        let width = base.width.max(&acc.width);
        let depth = &base.depth + &gap + &acc.height + &acc.depth + &extra;
        MathBox {
            width: width.clone(),
            height: base.height.clone(),
            depth,
            italic: Dim::zero(),
            shift: Dim::zero(),
            content: BoxContent::Overlap(vec![
                center_in(base, &width),
                center_in(acc, &width).with_shift(raise),
            ]),
        }
    }

    fn take_number(&self) -> Option<String> {
        let i = self.idx.get();
        self.idx.set(i + 1);
        self.numbers.assigned(i).map(str::to_string)
    }

    fn number_box(&self, s: &str, style: MathStyle) -> Result<MathBox, Error> {
        Ok(self.text_run(s, TextStyle::Rm, style)?.bx)
    }

    fn attach_number(&self, body: MathBox, num: Option<MathBox>, style: MathStyle) -> MathBox {
        let Some(num) = num else {
            return body;
        };
        let gap = self.params.em(style);
        MathBox::hpack(vec![body, MathBox::kern(gap), num])
    }

    fn reference(&self, key: &str, style: MathStyle) -> Result<Item, Error> {
        let s = self.numbers.lookup(key).ok_or_else(|| Error::Unsupported {
            what: format!("undefined label {key}"),
        })?;
        self.text_run(s, TextStyle::Rm, style)
    }

    fn tag_box(&self, star: bool, _body: &MathNode, style: MathStyle) -> Result<Item, Error> {
        let inner = self.take_box()?;
        let bx = if star {
            inner
        } else {
            let open = self.glyph('(', style)?;
            let close = self.glyph(')', style)?;
            MathBox::hpack(vec![open, inner, close])
        };
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx,
        })
    }

    fn substack(&self, lines: &[MathNode], style: MathStyle) -> Result<Item, Error> {
        if lines.is_empty() {
            return Ok(Item {
                class: Some(AtomKind::Ord),
                bx: MathBox::empty(),
            });
        }

        // AMSMath subarray rows are always Script style,
        // even when the surrounding expression is already Script.
        let mut laid = Vec::with_capacity(lines.len());

        for _line in lines {
            laid.push(self.take_box()?);
        }

        let width = laid
            .iter()
            .fold(Dim::zero(), |current, row| current.max(&row.width));

        let rows: Vec<_> = laid.into_iter().map(|row| center_in(row, &width)).collect();

        let gaps = self.substack_interrow_gaps(&rows);

        let stack = self.center_amsmath_stack(rows, &gaps, style);

        // Large-operator limit placement overwrites the outer
        // MathBox::shift. Keep substack vcentering on the child.
        Ok(Item {
            class: Some(AtomKind::Ord),
            bx: shifted_hpack(vec![stack]),
        })
    }

    fn substack_interrow_gaps(&self, rows: &[MathBox]) -> Vec<Dim> {
        rows.windows(2)
            .map(|pair| {
                let candidate = &(&self.substack.baseline_skip - &pair[0].depth) - &pair[1].height;

                if candidate
                    .cmp(&self.substack.line_skip)
                    .is_some_and(|ordering| ordering != Ordering::Less)
                {
                    candidate
                } else {
                    self.substack.line_skip.clone()
                }
            })
            .collect()
    }

    fn matrix(
        &self,
        style_m: MatrixStyle,
        spec: &[ColSpec],
        rows: &[EnvRow],
        style: MathStyle,
    ) -> Result<Item, Error> {
        if rows.is_empty() {
            return Ok(Item {
                bx: MathBox::empty(),
                class: Some(AtomKind::Inner),
            });
        }
        if !matches!(style_m, MatrixStyle::Array | MatrixStyle::Darray) {
            for row in rows {
                if let EnvRow::Cells { cells, .. } = row {
                    if cells.iter().any(contains_multicolumn) {
                        return Err(Error::Unsupported {
                            what: "multicolumn outside array".into(),
                        });
                    }
                }
            }
        }
        let body_style = if style_m.is_display_env() {
            MathStyle::Display
        } else {
            style
        };
        match style_m {
            // Starred forms share the numbered layout; the numbering pass
            // assigns them no auto number (a \tag still shows).
            MatrixStyle::Align
            | MatrixStyle::AlignStar
            | MatrixStyle::Alignat
            | MatrixStyle::AlignatStar => self.align_env(rows, body_style, AlignKind::Numbered),
            MatrixStyle::Eqnarray | MatrixStyle::EqnarrayStar => {
                self.align_env(rows, body_style, AlignKind::Eqnarray)
            }
            MatrixStyle::Aligned | MatrixStyle::Alignedat => self.amsmath_aligned(rows, body_style),
            MatrixStyle::Split => self.align_env(rows, body_style, AlignKind::Unnumbered),
            MatrixStyle::Gather | MatrixStyle::GatherStar => self.gather_env(rows, body_style),
            MatrixStyle::Gathered => self.gathered_env(rows, body_style),
            MatrixStyle::Multline | MatrixStyle::MultlineStar => {
                self.multline_env(rows, body_style)
            }
            MatrixStyle::Equation | MatrixStyle::EquationStar => {
                self.equation_env(rows, body_style)
            }
            MatrixStyle::Array | MatrixStyle::Darray => self.array_env(spec, rows, body_style),
            MatrixStyle::Cases | MatrixStyle::Rcases => self.cases_env(style_m, rows, body_style),
            // dcases cells are display style (walk plans them so); the
            // brace and axis follow display too.
            MatrixStyle::Dcases => self.cases_env(style_m, rows, MathStyle::Display),
            MatrixStyle::Cd => self.cd_env(rows, body_style),
            _ => self.centered_matrix(style_m, spec, rows, body_style),
        }
    }

    // AMSMath matrix/cases/aligned layouts have
    // environment-specific cell styles, physical spacing and vertical
    // centering rules that the generic grid does not.
    fn centered_matrix(
        &self,
        style_m: MatrixStyle,
        spec: &[ColSpec],
        rows: &[EnvRow],
        style: MathStyle,
    ) -> Result<Item, Error> {
        let data = data_cells(rows)?;

        let cells = self.layout_environment_rows(&data, MathStyle::Text)?;

        // smallmatrix / subarray rows are script style (walk plans them
        // so): a thin space between smallmatrix columns, and the row
        // strut / baseline scaled to script size. subarray is one
        // column aligned as its {c} / {l} argument says.
        let script = matches!(style_m, MatrixStyle::Smallmatrix | MatrixStyle::Subarray);
        let column_gap = if style_m == MatrixStyle::Smallmatrix {
            self.params.mu(MathStyle::Script) * Dim::from_i64(3)
        } else if style_m == MatrixStyle::Subarray {
            Dim::zero()
        } else {
            self.tex_points_in_root_em(TEX_ARRAY_COLSEP_PT * 2)
        };
        let align = if style_m == MatrixStyle::Subarray || style_m.is_matrix_star_family() {
            spec.first().copied().unwrap_or(ColSpec::Center)
        } else {
            ColSpec::Center
        };

        let mut baseline_skip = self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT);
        if script {
            baseline_skip = &baseline_skip * &self.params.scale(MathStyle::Script);
        }
        let line_skip = self.tex_points_in_root_em(TEX_LINE_SKIP_PT);

        let packed_rows = self.build_amsmath_rows(
            cells,
            &column_gap,
            &baseline_skip,
            |_| align,
            |column| column > 0,
        );

        let gaps = self.tex_interrow_gaps(&packed_rows, &baseline_skip, &line_skip, &Dim::zero());

        let stack = self.center_amsmath_stack(packed_rows, &gaps, style);

        let bx = self.wrap_amsmath_stack(stack, matrix_delims(style_m), style)?;

        Ok(Item {
            class: Some(AtomKind::Inner),
            bx,
        })
    }

    fn cases_env(
        &self,
        style_m: MatrixStyle,
        rows: &[EnvRow],
        style: MathStyle,
    ) -> Result<Item, Error> {
        let data = data_cells(rows)?;

        let cells = self.layout_environment_rows(&data, MathStyle::Text)?;

        let baseline_skip = self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT);
        let line_skip = self.tex_points_in_root_em(TEX_LINE_SKIP_PT);
        let array_stretch = Dim::ratio(6, 5);

        let packed_rows = self.build_amsmath_rows(
            cells,
            &Dim::one(),
            &(&baseline_skip * &array_stretch),
            |_| ColSpec::Left,
            |column| column > 0,
        );

        let gaps = self.tex_interrow_gaps(&packed_rows, &baseline_skip, &line_skip, &Dim::zero());

        let stack = self.center_amsmath_stack(packed_rows, &gaps, style);

        // rcases puts the brace on the right; cases / dcases on the left.
        let delims = if style_m == MatrixStyle::Rcases {
            (None, Some('}'))
        } else {
            (Some('{'), None)
        };
        let bx = self.wrap_amsmath_stack(stack, delims, style)?;

        Ok(Item {
            class: Some(AtomKind::Inner),
            bx,
        })
    }

    fn amsmath_aligned(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        if rows.iter().any(|row| !matches!(row, EnvRow::Cells { .. })) {
            return self.align_env(rows, style, AlignKind::Unnumbered);
        }

        let mut cells = Vec::with_capacity(rows.len());

        for row in rows {
            let EnvRow::Cells { cells: row, .. } = row else {
                unreachable!("non-cell aligned rows handled above");
            };

            let mut laid = Vec::with_capacity(row.len());

            for (column, _cell) in row.iter().enumerate() {
                let mut bx = self.take_box()?;

                if column % 2 == 1 {
                    let leading = self.aligned_leading_ord_space()?;

                    if !leading.is_zero() {
                        bx = MathBox::hpack(vec![MathBox::kern(leading), bx]);
                    }
                }

                laid.push(bx);
            }

            cells.push(laid);
        }

        let pair_gap = self.tex_points_in_root_em(TEX_MIN_ALIGN_SEP_PT);

        let packed_rows = self.build_amsmath_rows(
            cells,
            &pair_gap,
            &self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT),
            |column| {
                if column % 2 == 0 {
                    ColSpec::Right
                } else {
                    ColSpec::Left
                }
            },
            |column| column > 0 && column % 2 == 0,
        );

        let gaps = self.aligned_interrow_gaps(&packed_rows);

        let stack = self.center_amsmath_stack(packed_rows, &gaps, style);

        let bx = self.wrap_amsmath_stack(stack, (None, None), style)?;

        Ok(Item {
            class: Some(AtomKind::Inner),
            bx,
        })
    }

    fn tex_points_in_root_em(&self, points: i64) -> Dim {
        Dim::from_i64(points) / &self.root_em_size_pt
    }

    fn layout_environment_rows(
        &self,
        rows: &[Vec<MathNode>],
        _style: MathStyle,
    ) -> Result<Vec<Vec<MathBox>>, Error> {
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|_cell| self.take_box())
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect()
    }

    fn aligned_leading_ord_space(&self) -> Result<Dim, Error> {
        let bare = self.take_box()?;
        let with_ord = self.take_box()?;
        Ok((&with_ord.width - &bare.width).clamp_nonneg())
    }

    fn amsmath_strut(stretch: &Dim) -> MathBox {
        MathBox::rule(
            Dim::zero(),
            &Dim::ratio(7, 10) * stretch,
            &Dim::ratio(3, 10) * stretch,
        )
    }

    fn build_amsmath_rows(
        &self,
        rows: Vec<Vec<MathBox>>,
        gap: &Dim,
        strut_stretch: &Dim,
        align_for_column: impl Fn(usize) -> ColSpec,
        gap_before_column: impl Fn(usize) -> bool,
    ) -> Vec<MathBox> {
        let ncols = rows.iter().map(Vec::len).max().unwrap_or(0);

        let mut widths = vec![Dim::zero(); ncols];

        for row in &rows {
            for (column, cell) in row.iter().enumerate() {
                widths[column] = widths[column].max(&cell.width);
            }
        }

        rows.into_iter()
            .map(|mut row| {
                while row.len() < ncols {
                    row.push(MathBox::empty());
                }

                let mut parts = Vec::with_capacity(row.len().saturating_mul(2).saturating_add(1));

                parts.push(Self::amsmath_strut(strut_stretch));

                for (column, cell) in row.into_iter().enumerate() {
                    if gap_before_column(column) {
                        parts.push(MathBox::kern(gap.clone()));
                    }

                    parts.push(align_in(cell, &widths[column], align_for_column(column)));
                }

                MathBox::hpack(parts)
            })
            .collect()
    }

    fn aligned_interrow_gaps(&self, rows: &[MathBox]) -> Vec<Dim> {
        let jot = self.tex_points_in_root_em(TEX_JOT_PT);
        let baseline_skip = &self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT) + &jot;
        let line_skip = &self.tex_points_in_root_em(TEX_LINE_SKIP_PT) + &jot;

        self.tex_interrow_gaps(rows, &baseline_skip, &line_skip, &jot)
    }

    // TeX appends \baselineskip - prevdepth - height when that glue is
    // at least \lineskiplimit, and \lineskip otherwise.
    fn tex_interrow_gaps(
        &self,
        rows: &[MathBox],
        baseline_skip: &Dim,
        line_skip: &Dim,
        line_skip_limit: &Dim,
    ) -> Vec<Dim> {
        rows.windows(2)
            .map(|pair| {
                let candidate = &(baseline_skip - &pair[0].depth) - &pair[1].height;

                if matches!(candidate.cmp(line_skip_limit), Some(Ordering::Less)) {
                    line_skip.clone()
                } else {
                    candidate
                }
            })
            .collect()
    }

    fn center_amsmath_stack(&self, rows: Vec<MathBox>, gaps: &[Dim], style: MathStyle) -> MathBox {
        debug_assert_eq!(gaps.len(), rows.len().saturating_sub(1),);

        let mut children = Vec::with_capacity(rows.len().saturating_mul(2).saturating_sub(1));

        for (row_index, row) in rows.into_iter().enumerate() {
            if let Some(gap) = row_index.checked_sub(1).and_then(|index| gaps.get(index)) {
                if !gap.is_zero() {
                    children.push(sep_row(gap.clone()));
                }
            }

            children.push(row);
        }

        if children.is_empty() {
            return MathBox::empty();
        }

        let mut stack = MathBox::vpack(children);

        let span = &stack.height + &stack.depth;

        let axis = &self.params.axis_height * &self.params.scale(style);

        let desired_height = &(&span / &Dim::from_i64(2)) + &axis;

        stack.shift = &desired_height - &stack.height;

        stack
    }

    fn wrap_amsmath_stack(
        &self,
        stack: MathBox,
        delims: (Option<char>, Option<char>),
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let scale = self.params.scale(style);

        let axis = &self.params.axis_height * &scale;

        let effective_height = (&stack.height + &stack.shift).clamp_nonneg();

        let effective_depth = (&stack.depth - &stack.shift).clamp_nonneg();

        let needed = self.delimiter_target(&effective_height, &effective_depth, &axis);

        let mut children = Vec::with_capacity(3);

        if let Some(ch) = delims.0 {
            children.push(self.center_delimiter(self.sized_glyph(ch, &needed, style)?, &axis));
        }

        children.push(stack);

        if let Some(ch) = delims.1 {
            children.push(self.center_delimiter(self.sized_glyph(ch, &needed, style)?, &axis));
        }

        Ok(shifted_hpack(children))
    }

    fn align_env(&self, rows: &[EnvRow], style: MathStyle, kind: AlignKind) -> Result<Item, Error> {
        let mut math_rows: Vec<Vec<MathBox>> = Vec::new();
        let mut nums: Vec<Option<MathBox>> = Vec::new();
        let mut extras: Vec<RowKind> = Vec::new();
        let mut ncols = 0;
        for row in rows {
            match row {
                EnvRow::Hline | EnvRow::Cline(_, _) | EnvRow::Hdashline => {
                    extras.push(RowKind::Hline);
                }
                EnvRow::Intertext(_) => {
                    extras.push(RowKind::Intertext(Box::new(self.take_box()?)));
                }
                EnvRow::Cells { cells, .. } => {
                    let mut rboxes = Vec::new();
                    for _cell in cells {
                        rboxes.push(self.take_box()?);
                    }
                    ncols = ncols.max(rboxes.len());
                    math_rows.push(rboxes);
                    extras.push(RowKind::Cells);
                    if kind.numbered() {
                        nums.push(match self.take_number() {
                            Some(s) => Some(self.number_box(&s, MathStyle::Text)?),
                            None => None,
                        });
                    }
                }
            }
        }
        self.finish_align(math_rows, nums, extras, ncols, style, kind)
    }

    fn finish_align(
        &self,
        math_rows: Vec<Vec<MathBox>>,
        nums: Vec<Option<MathBox>>,
        extras: Vec<RowKind>,
        ncols: usize,
        style: MathStyle,
        kind: AlignKind,
    ) -> Result<Item, Error> {
        let mut col_w = vec![Dim::zero(); ncols];
        for row in &math_rows {
            for (j, cell) in row.iter().enumerate() {
                col_w[j] = col_w[j].max(&cell.width);
            }
        }
        let pair_sep = self.params.em(style);
        let row_sep = self.params.em(style) / Dim::from_i64(5);
        let mut packed = Vec::new();
        let mut mi = 0;
        for extra in extras {
            match extra {
                RowKind::Hline | RowKind::Rules(_) => {
                    return Err(Error::Unsupported {
                        what: "rule row in alignment environment".into(),
                    });
                }
                RowKind::Intertext(t) => {
                    if !packed.is_empty() {
                        packed.push(sep_row(row_sep.clone()));
                    }
                    packed.push(*t);
                }
                RowKind::Cells => {
                    if !packed.is_empty() {
                        packed.push(sep_row(row_sep.clone()));
                    }
                    let mut parts = Vec::new();
                    let row = pad_row(math_rows[mi].clone(), ncols);
                    for (j, cell) in row.into_iter().enumerate() {
                        if kind == AlignKind::Eqnarray {
                            // eqnarray is one rcl triple: right, centred
                            // relation, left, with the pair separation
                            // around the relation column.
                            if j > 0 {
                                parts.push(MathBox::kern(pair_sep.clone()));
                            }
                            let align = match j % 3 {
                                0 => ColSpec::Right,
                                1 => ColSpec::Center,
                                _ => ColSpec::Left,
                            };
                            parts.push(align_in(cell, &col_w[j], align));
                        } else {
                            if j > 0 && j % 2 == 0 {
                                parts.push(MathBox::kern(pair_sep.clone()));
                            }
                            let align = if j % 2 == 0 {
                                ColSpec::Right
                            } else {
                                ColSpec::Left
                            };
                            parts.push(align_in(cell, &col_w[j], align));
                        }
                    }
                    let mut body = MathBox::hpack(parts);
                    if kind.numbered() {
                        body = self.attach_number(body, nums[mi].clone(), style);
                    }
                    packed.push(body);
                    mi += 1;
                }
            }
        }
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: MathBox::vpack(packed),
        })
    }

    fn gathered_env(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        // TeX accepts `\hline` in gathered and draws the rule: the box
        // grows by exactly the rule thickness, split evenly between height
        // and depth by the axis centring. Alignment tabs stay an error:
        // TeX errors on them too ("Extra alignment tab").
        let mut cells: Vec<Vec<MathBox>> = Vec::with_capacity(rows.len());
        let mut is_rule_row: Vec<bool> = Vec::with_capacity(rows.len());
        for row in rows {
            match row {
                EnvRow::Cells { cells: source, .. } => {
                    if source.len() != 1 {
                        return Err(Error::Unsupported {
                            what: "alignment tabs in gathered".into(),
                        });
                    }
                    is_rule_row.push(false);
                    cells.push(vec![self.take_box()?]);
                }
                EnvRow::Hline => is_rule_row.push(true),
                _ => {
                    return Err(Error::Unsupported {
                        what: "non-math row in gathered".into(),
                    });
                }
            }
        }
        let math_rows = self.build_amsmath_rows(
            cells,
            &Dim::zero(),
            &self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT),
            |_| ColSpec::Center,
            |_| false,
        );
        let math_gaps = self.aligned_interrow_gaps(&math_rows);
        let thick = self.params.array_rule_thickness(style);
        let half_thick = &thick / &Dim::from_i64(2);
        let double_gap = &self.params.double_rule_sep(style) - &thick;
        let max_w = math_rows
            .iter()
            .fold(Dim::zero(), |w, row| w.max(&row.width));
        // Assemble the stack in source order. A rule adds only its own
        // thickness: no gap around it, except the double-rule gap between
        // two adjacent rules. The inter-row gap between two math rows is
        // preserved across an intervening rule, exactly as in arrays: the
        // rule sits in the boundary, it does not replace the row spacing.
        let mut all_rows: Vec<MathBox> = Vec::with_capacity(is_rule_row.len());
        let mut all_gaps: Vec<Dim> = Vec::with_capacity(is_rule_row.len().saturating_sub(1));
        let mut mi = 0;
        let mut pending: Option<Dim> = None;
        let mut prev_rule = false;
        for is_rule in &is_rule_row {
            if !all_rows.is_empty() {
                let gap = if *is_rule {
                    if prev_rule {
                        double_gap.clone()
                    } else {
                        pending.take().unwrap_or_else(Dim::zero)
                    }
                } else if prev_rule {
                    Dim::zero()
                } else {
                    pending.take().unwrap_or_else(Dim::zero)
                };
                all_gaps.push(gap);
            }
            if *is_rule {
                all_rows.push(MathBox::rule(
                    max_w.clone(),
                    half_thick.clone(),
                    half_thick.clone(),
                ));
                prev_rule = true;
            } else {
                all_rows.push(math_rows[mi].clone());
                pending = math_gaps.get(mi).cloned();
                mi += 1;
                prev_rule = false;
            }
        }
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: self.center_amsmath_stack(all_rows, &all_gaps, style),
        })
    }

    fn gather_env(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        let row_sep = self.params.em(style) / Dim::from_i64(5);
        let mut bodies = Vec::new();
        let mut kinds = Vec::new();
        for row in rows {
            match row {
                EnvRow::Hline | EnvRow::Cline(_, _) | EnvRow::Hdashline => {
                    return Err(Error::Unsupported {
                        what: "rule row in gather".into(),
                    });
                }
                EnvRow::Intertext(_) => {
                    kinds.push(RowKind::Intertext(Box::new(self.take_box()?)));
                }
                EnvRow::Cells { .. } => {
                    bodies.push(self.take_box()?);
                    kinds.push(RowKind::Cells);
                }
            }
        }
        let max_w = bodies.iter().fold(Dim::zero(), |w, b| w.max(&b.width));
        let mut packed = Vec::new();
        let mut bi = 0;
        for kind in kinds {
            if !packed.is_empty() {
                packed.push(sep_row(row_sep.clone()));
            }
            match kind {
                RowKind::Intertext(t) => packed.push(*t),
                RowKind::Cells => {
                    let body = align_in(bodies[bi].clone(), &max_w, ColSpec::Center);
                    let num = match self.take_number() {
                        Some(s) => Some(self.number_box(&s, MathStyle::Text)?),
                        None => None,
                    };
                    packed.push(self.attach_number(body, num, style));
                    bi += 1;
                }
                RowKind::Hline | RowKind::Rules(_) => {}
            }
        }
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: MathBox::vpack(packed),
        })
    }

    fn multline_env(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        let data = data_cells(rows)?;
        if data.is_empty() {
            let _ = self.take_number();
            return Ok(Item {
                bx: MathBox::empty(),
                class: Some(AtomKind::Inner),
            });
        }
        let mut bodies = Vec::new();
        for _row in &data {
            bodies.push(self.take_box()?);
        }
        let max_w = bodies.iter().fold(Dim::zero(), |w, b| w.max(&b.width));
        let n = bodies.len();
        let row_sep = self.params.em(style) / Dim::from_i64(5);
        let mut packed = Vec::new();
        for (i, b) in bodies.into_iter().enumerate() {
            if i > 0 {
                packed.push(sep_row(row_sep.clone()));
            }
            let align = if i == 0 {
                ColSpec::Left
            } else if i + 1 == n {
                ColSpec::Right
            } else {
                ColSpec::Center
            };
            packed.push(align_in(b, &max_w, align));
        }
        let mut inner = MathBox::vpack(packed);
        let num = match self.take_number() {
            Some(s) => Some(self.number_box(&s, MathStyle::Text)?),
            None => None,
        };
        inner = self.attach_number(inner, num, style);
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: inner,
        })
    }

    fn equation_env(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        let _data = data_cells(rows)?;
        let body = self.take_box()?;
        let num = match self.take_number() {
            Some(s) => Some(self.number_box(&s, MathStyle::Text)?),
            None => None,
        };
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: self.attach_number(body, num, style),
        })
    }

    /// amscd `CD`: a grid of objects and arrow cells. Horizontal arrows
    /// stretch to their column, vertical arrows to their row; labels
    /// sit above/below (horizontal) or left/right (vertical) in script
    /// style (the walk plans them so).
    fn cd_env(&self, rows: &[EnvRow], style: MathStyle) -> Result<Item, Error> {
        let data = data_cells(rows)?;
        enum Cell {
            Object(Box<MathBox>),
            Arrow(Box<(CdArrowKind, Option<MathBox>, Option<MathBox>)>),
        }
        let mut grid: Vec<Vec<Cell>> = Vec::with_capacity(data.len());
        for row in &data {
            let mut cells = Vec::with_capacity(row.len());
            for cell in row {
                if let MathNode::CdArrow(kind, first, second) = cell {
                    let first = if first.is_some() {
                        Some(self.take_box()?)
                    } else {
                        None
                    };
                    let second = if second.is_some() {
                        Some(self.take_box()?)
                    } else {
                        None
                    };
                    cells.push(Cell::Arrow(Box::new((*kind, first, second))));
                } else {
                    if contains_multicolumn(cell) {
                        return Err(Error::Unsupported {
                            what: "multicolumn in CD".into(),
                        });
                    }
                    cells.push(Cell::Object(Box::new(self.take_box()?)));
                }
            }
            grid.push(cells);
        }
        let ncols = grid.iter().map(Vec::len).max().unwrap_or(0);
        let em = self.params.em(style);
        let axis = &self.params.axis_height * &self.params.scale(style);
        let thin = self.params.mu(style) * Dim::from_i64(3);
        // Column widths: objects as they are; a horizontal arrow at
        // least 2em and at least its widest label; a vertical arrow
        // its glyph plus side labels.
        let mut col_w = vec![Dim::zero(); ncols];
        for row in &grid {
            for (j, cell) in row.iter().enumerate() {
                let w = match cell {
                    Cell::Object(bx) => bx.width.clone(),
                    Cell::Arrow(arrow) => {
                        let (kind, first, second) = &**arrow;
                        match kind {
                            CdArrowKind::Right | CdArrowKind::Left | CdArrowKind::Equal => {
                                let mut w = &em * &Dim::from_i64(2);
                                for label in [first, second].into_iter().flatten() {
                                    w = w.max(&label.width);
                                }
                                w
                            }
                            CdArrowKind::Down | CdArrowKind::Up => {
                                let mut w = self
                                    .glyph(
                                        if *kind == CdArrowKind::Down {
                                            '↓'
                                        } else {
                                            '↑'
                                        },
                                        style,
                                    )?
                                    .width
                                    .clone();
                                for label in [first, second].into_iter().flatten() {
                                    w = &w + &thin + &label.width;
                                }
                                w
                            }
                            CdArrowKind::Parallel => self.glyph('‖', style)?.width.clone(),
                            CdArrowKind::Empty => Dim::zero(),
                        }
                    }
                };
                col_w[j] = col_w[j].max(&w);
            }
        }
        // Row spans for vertical arrows: at least 1.8em, at least the
        // tallest object or side label in the row.
        let mut row_span = Vec::with_capacity(grid.len());
        for row in &grid {
            let mut span = &em * &Dim::ratio(9, 5);
            for cell in row {
                match cell {
                    Cell::Object(bx) => span = span.max(&(&bx.height + &bx.depth)),
                    Cell::Arrow(arrow) => {
                        let (_, first, second) = &**arrow;
                        for label in [first, second].into_iter().flatten() {
                            span = span.max(&(&label.height + &label.depth));
                        }
                    }
                }
            }
            row_span.push(span);
        }
        let mut packed_rows: Vec<Vec<MathBox>> = Vec::with_capacity(grid.len());
        for (i, row) in grid.into_iter().enumerate() {
            let mut cells = Vec::with_capacity(row.len());
            for (j, cell) in row.into_iter().enumerate() {
                let bx = match cell {
                    Cell::Object(bx) => *bx,
                    Cell::Arrow(arrow) => {
                        let (kind, first, second) = *arrow;
                        match kind {
                            CdArrowKind::Right | CdArrowKind::Left => {
                                let (left, right) = if kind == CdArrowKind::Right {
                                    (None, Some('→'))
                                } else {
                                    (Some('←'), None)
                                };
                                let arrow = self.arrow_fill(left, right, '−', &col_w[j], style)?;
                                self.limits_around(arrow, first, second, style).bx
                            }
                            CdArrowKind::Equal => {
                                // Two rules centred on the axis.
                                let thick = self.params.fraction_rule_thickness.clone()
                                    * self.params.scale(style);
                                let half = &thick / &Dim::from_i64(2);
                                let offset = &axis + &(&thick * &Dim::ratio(3, 2));
                                let bar = |shift: Dim| {
                                    MathBox::rule(col_w[j].clone(), half.clone(), half.clone())
                                        .with_shift(shift)
                                };
                                MathBox {
                                    width: col_w[j].clone(),
                                    height: &offset + &half,
                                    depth: (&thick * &Dim::ratio(3, 2) - &axis).clamp_nonneg(),
                                    italic: Dim::zero(),
                                    shift: Dim::zero(),
                                    content: BoxContent::Overlap(vec![
                                        bar(offset),
                                        bar(&axis - &(&thick * &Dim::ratio(3, 2))),
                                    ]),
                                }
                            }
                            CdArrowKind::Down | CdArrowKind::Up | CdArrowKind::Parallel => {
                                let ch = match kind {
                                    CdArrowKind::Down => '↓',
                                    CdArrowKind::Up => '↑',
                                    _ => '‖',
                                };
                                let arrow = self.sized_glyph(ch, &row_span[i], style)?;
                                let arrow = self.center_delimiter(arrow, &axis);
                                let mut parts = Vec::new();
                                if let Some(label) = first {
                                    let shift = &axis - &(&label.height / &Dim::from_i64(2));
                                    parts.push(label.with_shift(shift));
                                    parts.push(MathBox::kern(thin.clone()));
                                }
                                parts.push(arrow);
                                if let Some(label) = second {
                                    parts.push(MathBox::kern(thin.clone()));
                                    let shift = &axis - &(&label.height / &Dim::from_i64(2));
                                    parts.push(label.with_shift(shift));
                                }
                                shifted_hpack(parts)
                            }
                            CdArrowKind::Empty => MathBox::empty(),
                        }
                    }
                };
                cells.push(bx);
            }
            packed_rows.push(cells);
        }
        let column_gap = self.tex_points_in_root_em(TEX_ARRAY_COLSEP_PT * 2);
        let baseline_skip = self.tex_points_in_root_em(TEX_BASELINE_SKIP_PT);
        let packed = self.build_amsmath_rows(
            packed_rows,
            &column_gap,
            &baseline_skip,
            |_| ColSpec::Center,
            |column| column > 0,
        );
        let gaps = self.aligned_interrow_gaps(&packed);
        let stack = self.center_amsmath_stack(packed, &gaps, style);
        let bx = self.wrap_amsmath_stack(stack, (None, None), style)?;
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx,
        })
    }

    fn array_env(
        &self,
        spec: &[ColSpec],
        rows: &[EnvRow],
        style: MathStyle,
    ) -> Result<Item, Error> {
        // TeX `\arrayrulewidth` (0.4 pt at 10 pt): array rules are thinner
        // than the font's fraction rule (0.068 em in STIX Two Math).
        let thick = self.params.array_rule_thickness(style);
        let col_sep = self.params.mu(style) * Dim::from_i64(10);
        let row_sep = self.params.em(style) / Dim::from_i64(5);
        let double_rule_sep = self.params.double_rule_sep(style);
        // Between two adjacent rules TeX leaves `\doublerulesep` minus one
        // rule thickness of space.
        let double_gap = &double_rule_sep - &thick;
        // One entry per written cell: its span and, for \multicolumn, the
        // spec it carries. Ordinary cells span one column.
        #[derive(Clone)]
        struct CellInfo {
            span: usize,
            multi_spec: Option<Vec<ColSpec>>,
        }
        let mut kinds = Vec::new();
        let mut data: Vec<Vec<MathBox>> = Vec::new();
        let mut infos: Vec<Vec<CellInfo>> = Vec::new();
        let mut ncols_data = 0;
        let mut has_multicolumn = false;
        for row in rows {
            match row {
                EnvRow::Hline => kinds.push(RowKind::Hline),
                // Consecutive \cline / \hdashline share one boundary and
                // one rule thickness, as in TeX.
                EnvRow::Cline(a, b) => match kinds.last_mut() {
                    Some(RowKind::Rules(segs)) => segs.push(RuleSeg::Cline(*a, *b)),
                    _ => kinds.push(RowKind::Rules(vec![RuleSeg::Cline(*a, *b)])),
                },
                EnvRow::Hdashline => match kinds.last_mut() {
                    Some(RowKind::Rules(segs)) => segs.push(RuleSeg::Hdashline),
                    _ => kinds.push(RowKind::Rules(vec![RuleSeg::Hdashline])),
                },
                EnvRow::Intertext(_) => {
                    kinds.push(RowKind::Intertext(Box::new(self.take_box()?)));
                }
                EnvRow::Cells { cells, .. } => {
                    let mut rboxes = Vec::new();
                    let mut rinfos = Vec::new();
                    let mut row_cols = 0;
                    for cell in cells {
                        rboxes.push(self.take_box()?);
                        let info = match cell {
                            MathNode::Multicolumn(span, mspec, _) => {
                                has_multicolumn = true;
                                CellInfo {
                                    span: *span,
                                    multi_spec: Some(mspec.clone()),
                                }
                            }
                            _ => {
                                if contains_multicolumn(cell) {
                                    return Err(Error::Unsupported {
                                        what: "multicolumn not at the start of a cell".into(),
                                    });
                                }
                                CellInfo {
                                    span: 1,
                                    multi_spec: None,
                                }
                            }
                        };
                        row_cols += info.span;
                        rinfos.push(info);
                    }
                    ncols_data = ncols_data.max(row_cols);
                    data.push(rboxes);
                    infos.push(rinfos);
                    kinds.push(RowKind::Cells);
                }
            }
        }
        let mut spec: Vec<ColSpec> = if spec.is_empty() {
            vec![ColSpec::Center; ncols_data]
        } else {
            spec.to_vec()
        };
        let mut ndata = spec.iter().filter(|c| !c.is_rule()).count();
        while ndata < ncols_data {
            spec.push(ColSpec::Center);
            ndata += 1;
        }
        // Data column -> spec track index.
        let data_track: Vec<usize> = spec
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.is_rule())
            .map(|(j, _)| j)
            .collect();
        // Gap between adjacent spec tracks. A vertical rule adds no width:
        // a single rule between two columns splits the ordinary column gap
        // in half on each side, a `||` group adds `\doublerulesep` between
        // its rules, and a rule at an outer edge adds nothing (latex-rust
        // has no outer margins for it to sit in).
        let mut data_before = vec![false; spec.len()];
        let mut seen_before = false;
        for (j, sp) in spec.iter().enumerate() {
            data_before[j] = seen_before;
            if !sp.is_rule() {
                seen_before = true;
            }
        }
        let mut data_after = vec![false; spec.len()];
        let mut seen_after = false;
        for (j, sp) in spec.iter().enumerate().rev() {
            data_after[j] = seen_after;
            if !sp.is_rule() {
                seen_after = true;
            }
        }
        let half_col_sep = &col_sep / &Dim::from_i64(2);
        let gaps: Vec<Dim> = (0..spec.len().saturating_sub(1))
            .map(|j| match (spec[j].is_rule(), spec[j + 1].is_rule()) {
                (false, false) => col_sep.clone(),
                (true, true) => double_rule_sep.clone(),
                (false, true) => {
                    if data_after[j + 1] {
                        half_col_sep.clone()
                    } else {
                        Dim::zero()
                    }
                }
                (true, false) => {
                    if data_before[j] {
                        half_col_sep.clone()
                    } else {
                        Dim::zero()
                    }
                }
            })
            .collect();
        // Column widths: single-span cells first, then a multicolumn
        // wider than its columns (plus the gaps between them) spreads
        // the excess evenly over the columns it spans.
        let mut col_w: Vec<Dim> = vec![Dim::zero(); spec.len()];
        for (row, rinfos) in data.iter().zip(&infos) {
            let mut dj = 0;
            for (cell, info) in row.iter().zip(rinfos) {
                if info.span == 1 && dj < ndata {
                    let j = data_track[dj];
                    col_w[j] = col_w[j].max(&cell.width);
                }
                dj += info.span;
            }
        }
        let span_width = |col_w: &[Dim], dj: usize, span: usize| -> Dim {
            let first = data_track[dj];
            let last = data_track[dj + span - 1];
            let mut w = Dim::zero();
            for j in first..=last {
                if j > first {
                    w = &w + &gaps[j - 1];
                }
                w = &w + &col_w[j];
            }
            w
        };
        for (row, rinfos) in data.iter().zip(&infos) {
            let mut dj = 0;
            for (cell, info) in row.iter().zip(rinfos) {
                if info.span > 1 && dj + info.span <= ndata {
                    let have = span_width(&col_w, dj, info.span);
                    if cell.width.cmp(&have) == Some(std::cmp::Ordering::Greater) {
                        let excess = &(&cell.width - &have) / &Dim::from_i64(info.span as i64);
                        for k in 0..info.span {
                            let j = data_track[dj + k];
                            col_w[j] = &col_w[j] + &excess;
                        }
                    }
                }
                dj += info.span;
            }
        }
        let mut table_w = Dim::zero();
        for (j, _) in spec.iter().enumerate() {
            if j > 0 {
                table_w = &table_w + &gaps[j - 1];
            }
            table_w = &table_w + &col_w[j];
        }
        let mut track_x: Vec<Dim> = Vec::with_capacity(spec.len());
        {
            let mut x = Dim::zero();
            for (j, _) in spec.iter().enumerate() {
                if j > 0 {
                    x = &x + &gaps[j - 1];
                }
                track_x.push(x.clone());
                x = &x + &col_w[j];
            }
        }
        // A horizontal rule adds only its own thickness, split evenly
        // between height and depth: TeX grows a box with a rule at its
        // start by half the rule thickness in height and half in depth.
        // Between two adjacent rules TeX leaves the double-rule gap. No
        // other padding surrounds a rule: the inter-row gap belongs to the
        // boundary between two cell rows and is added exactly once per
        // boundary, whether or not rules intervene.
        let half_thick = &thick / &Dim::from_i64(2);
        let mut packed = Vec::new();
        // Which data row each packed child is (for segmented vertical
        // rules when a multicolumn is present); None for glue/rules.
        let mut packed_row: Vec<Option<usize>> = Vec::new();
        let mut di = 0;
        let mut prev_hline = false;
        let mut seen_row = false;
        for kind in kinds {
            match kind {
                RowKind::Hline => {
                    if prev_hline {
                        packed.push(sep_row(double_gap.clone()));
                        packed_row.push(None);
                    }
                    packed.push(MathBox::rule(
                        table_w.clone(),
                        half_thick.clone(),
                        half_thick.clone(),
                    ));
                    packed_row.push(None);
                    prev_hline = true;
                }
                RowKind::Rules(segs) => {
                    if prev_hline {
                        packed.push(sep_row(double_gap.clone()));
                        packed_row.push(None);
                    }
                    let mut layers = Vec::new();
                    for seg in &segs {
                        match seg {
                            RuleSeg::Cline(a, b) => {
                                if *b > ndata {
                                    return Err(Error::Unsupported {
                                        what: format!(
                                            "cline {a}-{b} past the last column ({ndata})"
                                        ),
                                    });
                                }
                                let first = data_track[a - 1];
                                let last = data_track[b - 1];
                                // The rule covers its columns and half
                                // the gap on each side, flush at the
                                // table edges.
                                let left_ext = if first == 0 {
                                    Dim::zero()
                                } else {
                                    &gaps[first - 1] / &Dim::from_i64(2)
                                };
                                let right_ext = if last + 1 >= spec.len() {
                                    Dim::zero()
                                } else {
                                    &gaps[last] / &Dim::from_i64(2)
                                };
                                let x = &track_x[first] - &left_ext;
                                let w = &(&track_x[last] + &col_w[last] + &right_ext) - &x;
                                layers.push(MathBox::hpack(vec![
                                    MathBox::kern(x),
                                    MathBox::rule(w, half_thick.clone(), half_thick.clone()),
                                ]));
                            }
                            RuleSeg::Hdashline => {
                                layers.push(self.dashed_rule(&table_w, &half_thick));
                            }
                        }
                    }
                    let row = if layers.len() == 1 {
                        let mut layer = layers.pop().unwrap_or_else(MathBox::empty);
                        layer.width = table_w.clone();
                        layer.height = half_thick.clone();
                        layer.depth = half_thick.clone();
                        layer
                    } else {
                        MathBox {
                            width: table_w.clone(),
                            height: half_thick.clone(),
                            depth: half_thick.clone(),
                            italic: Dim::zero(),
                            shift: Dim::zero(),
                            content: BoxContent::Overlap(layers),
                        }
                    };
                    packed.push(row);
                    packed_row.push(None);
                    prev_hline = true;
                }
                RowKind::Intertext(t) => {
                    if !packed.is_empty() {
                        packed.push(sep_row(row_sep.clone()));
                        packed_row.push(None);
                    }
                    packed.push(*t);
                    packed_row.push(None);
                    seen_row = true;
                    prev_hline = false;
                }
                RowKind::Cells => {
                    if seen_row {
                        packed.push(sep_row(row_sep.clone()));
                        packed_row.push(None);
                    }
                    let row = &data[di];
                    let rinfos = &infos[di];
                    let mut parts = Vec::new();
                    let mut dj = 0;
                    let mut ci = 0;
                    let mut j = 0;
                    while j < spec.len() {
                        if spec[j].is_rule() {
                            if j > 0 {
                                parts.push(MathBox::kern(gaps[j - 1].clone()));
                            }
                            // Zero-width track: the rule is an overlay.
                            parts.push(MathBox::kern(Dim::zero()));
                            j += 1;
                            continue;
                        }
                        if j > 0 {
                            parts.push(MathBox::kern(gaps[j - 1].clone()));
                        }
                        let info = rinfos.get(ci);
                        let span = info.map_or(1, |i| i.span).min(ndata - dj);
                        let cell = row.get(ci).cloned().unwrap_or_else(MathBox::empty);
                        let align = match info.and_then(|i| i.multi_spec.as_ref()) {
                            Some(mspec) => mspec
                                .iter()
                                .find(|c| !c.is_rule())
                                .copied()
                                .unwrap_or(ColSpec::Center),
                            None => spec[j],
                        };
                        let width = span_width(&col_w, dj, span);
                        parts.push(align_in(cell, &width, align));
                        dj += span;
                        ci += 1;
                        j = data_track[dj - 1] + 1;
                    }
                    packed.push(MathBox::hpack(parts));
                    packed_row.push(Some(di));
                    di += 1;
                    seen_row = true;
                    prev_hline = false;
                }
            }
        }
        // Vertical rule x positions from the preamble, with their track
        // index. A rule is drawn centred in the intercolumn gap it sits
        // in, so a run of rules is centred in its gap as a group; a run
        // at an outer edge is drawn flush inside the table, which has
        // no outer margin.
        let mut preamble_rules: Vec<(usize, Dim)> = Vec::new();
        {
            let mut j = 0;
            while j < spec.len() {
                if !spec[j].is_rule() {
                    j += 1;
                    continue;
                }
                let start = j;
                while j < spec.len() && spec[j].is_rule() {
                    j += 1;
                }
                let end = j - 1;
                let count = end - start + 1;
                let gap_before = if start > 0 {
                    gaps[start - 1].clone()
                } else {
                    Dim::zero()
                };
                let gap_after = if end + 1 < spec.len() {
                    gaps[end].clone()
                } else {
                    Dim::zero()
                };
                let span_start = &track_x[start] - &gap_before;
                let span_end = &track_x[end] + &gap_after;
                let group_width = &thick * &Dim::from_i64(count as i64)
                    + &double_rule_sep * &Dim::from_i64((count - 1) as i64);
                let group_left = if start == 0 {
                    span_start.clone()
                } else if end + 1 == spec.len() {
                    &span_end - &group_width
                } else {
                    let span = &span_end - &span_start;
                    let spare = &span - &group_width;
                    &span_start + &(&spare / &Dim::from_i64(2))
                };
                for i in 0..count {
                    let rule_x =
                        &group_left + &(&thick + &double_rule_sep) * &Dim::from_i64(i as i64);
                    preamble_rules.push((start + i, rule_x));
                }
            }
        }
        let mut table = MathBox::vpack(packed.clone());
        let mut overlays = Vec::new();
        if !has_multicolumn {
            // Draw each vertical rule once across the complete table,
            // including row glue and horizontal rules. Per-cell rules
            // leave broken borders.
            for (_, rule_x) in &preamble_rules {
                overlays.push(MathBox::hpack(vec![
                    MathBox::kern(rule_x.clone()),
                    MathBox::rule(thick.clone(), table.height.clone(), table.depth.clone()),
                ]));
            }
        } else {
            // A multicolumn interrupts preamble rules inside its span
            // and may add its own border rules, so vertical rules are
            // drawn per packed row segment.
            let mut y_below = Dim::zero();
            for (idx, child) in packed.iter().enumerate() {
                // Baseline drop of this child from the table baseline.
                let offset = if idx == 0 {
                    y_below = child.depth.clone();
                    Dim::zero()
                } else {
                    let offset = &y_below + &child.height;
                    y_below = &y_below + &(&child.height + &child.depth);
                    offset
                };
                let mut xs: Vec<Dim> = Vec::new();
                match packed_row[idx] {
                    None => {
                        xs.extend(preamble_rules.iter().map(|(_, x)| x.clone()));
                    }
                    Some(r) => {
                        // Spans in this row, as (first track, last track).
                        let mut spans: Vec<(usize, usize, &CellInfo)> = Vec::new();
                        let mut dj = 0;
                        for info in &infos[r] {
                            if info.multi_spec.is_some() && dj + info.span <= ndata {
                                spans.push((data_track[dj], data_track[dj + info.span - 1], info));
                            }
                            dj += info.span;
                        }
                        for (track, x) in &preamble_rules {
                            let internal = spans
                                .iter()
                                .any(|(first, last, _)| first < track && track < last);
                            if !internal {
                                xs.push(x.clone());
                            }
                        }
                        for (first, last, info) in &spans {
                            let mspec = info.multi_spec.as_ref().map_or(&[][..], |v| v);
                            let leading = mspec.iter().take_while(|c| c.is_rule()).count();
                            let trailing = mspec.iter().rev().take_while(|c| c.is_rule()).count();
                            if leading > 0 && !preamble_rules.iter().any(|(t, _)| *t + 1 == *first)
                            {
                                let base = if *first == 0 {
                                    Dim::zero()
                                } else {
                                    &(&track_x[*first] - &(&gaps[first - 1] / &Dim::from_i64(2)))
                                        - &(&thick / &Dim::from_i64(2))
                                };
                                for i in 0..leading {
                                    xs.push(
                                        &base
                                            + &(&thick + &double_rule_sep)
                                                * &Dim::from_i64(i as i64),
                                    );
                                }
                            }
                            if trailing > 0 && !preamble_rules.iter().any(|(t, _)| *t == *last + 1)
                            {
                                let right_edge = &track_x[*last] + &col_w[*last];
                                let base = if *last + 1 >= spec.len() {
                                    &table_w - &thick
                                } else {
                                    &(&right_edge + &(&gaps[*last] / &Dim::from_i64(2)))
                                        - &(&thick / &Dim::from_i64(2))
                                };
                                for i in 0..trailing {
                                    xs.push(
                                        &base
                                            - &(&thick + &double_rule_sep)
                                                * &Dim::from_i64(i as i64),
                                    );
                                }
                            }
                        }
                    }
                }
                for x in xs {
                    let seg = MathBox::hpack(vec![
                        MathBox::kern(x),
                        MathBox::rule(thick.clone(), child.height.clone(), child.depth.clone()),
                    ]);
                    overlays.push(seg.with_shift(-offset.clone()));
                }
            }
        }
        if !overlays.is_empty() {
            let mut children = vec![table.clone()];
            children.extend(overlays);
            table.content = BoxContent::Overlap(children);
        }
        Ok(Item {
            class: Some(AtomKind::Inner),
            bx: table,
        })
    }

    /// `\hdashline`: arydshln's default 4pt dash / 4pt gap across the
    /// table width, one rule thickness tall.
    fn dashed_rule(&self, width: &Dim, half_thick: &Dim) -> MathBox {
        let dash = self.tex_points_in_root_em(4);
        let mut parts = Vec::new();
        let mut x = Dim::zero();
        while x.cmp(width) == Some(std::cmp::Ordering::Less) {
            let remaining = width - &x;
            let seg = if remaining.cmp(&dash) == Some(std::cmp::Ordering::Less) {
                remaining
            } else {
                dash.clone()
            };
            parts.push(MathBox::rule(
                seg.clone(),
                half_thick.clone(),
                half_thick.clone(),
            ));
            x = &x + &seg;
            if x.cmp(width) == Some(std::cmp::Ordering::Less) {
                let gap = {
                    let remaining = width - &x;
                    if remaining.cmp(&dash) == Some(std::cmp::Ordering::Less) {
                        remaining
                    } else {
                        dash.clone()
                    }
                };
                parts.push(MathBox::kern(gap.clone()));
                x = &x + &gap;
            }
        }
        MathBox::hpack(parts)
    }
}

fn shifted_hpack(children: Vec<MathBox>) -> MathBox {
    let mut width = Dim::zero();
    let mut height = Dim::zero();
    let mut depth = Dim::zero();
    for child in &children {
        width = &width + &child.width;
        height = height.max(&(&child.height + &child.shift).clamp_nonneg());
        depth = depth.max(&(&child.depth - &child.shift).clamp_nonneg());
    }
    MathBox {
        width,
        height,
        depth,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::HList(children),
    }
}

/// Which alignment layout `finish_align` packs: rl pairs with or
/// without per-row numbers, or eqnarray's rcl triple (numbered).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AlignKind {
    Numbered,
    Unnumbered,
    Eqnarray,
}

impl AlignKind {
    fn numbered(self) -> bool {
        self != Self::Unnumbered
    }
}

enum RowKind {
    Cells,
    Hline,
    /// One boundary of `\cline` / `\hdashline` segments (array only).
    Rules(Vec<RuleSeg>),
    Intertext(Box<MathBox>),
}

enum RuleSeg {
    Cline(usize, usize),
    Hdashline,
}

/// True when `node` holds a `\multicolumn` anywhere inside it. Only a
/// multicolumn that is the whole array cell is honoured; a nested one
/// is an error rather than a silently unspanned render.
fn contains_multicolumn(node: &MathNode) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        match n {
            MathNode::Multicolumn(_, _, _) => return true,
            MathNode::Row(v) | MathNode::Substack(v) => stack.extend(v.iter()),
            MathNode::Fraction(_, a, b)
            | MathNode::Superscript(a, b)
            | MathNode::Subscript(a, b)
            | MathNode::CancelTo(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            MathNode::SubSup(a, b, c) => {
                stack.push(a);
                stack.push(b);
                stack.push(c);
            }
            MathNode::Radical(deg, body) => {
                stack.push(body);
                if let Some(deg) = deg {
                    stack.push(deg);
                }
            }
            MathNode::Delimited(_, body, _)
            | MathNode::Accent(body, _)
            | MathNode::Color(_, body)
            | MathNode::TextColor(_, body)
            | MathNode::ColorBox(_, body)
            | MathNode::FColorBox(_, _, body)
            | MathNode::Phantom(_, body)
            | MathNode::Intertext(body)
            | MathNode::Classed(_, body)
            | MathNode::Adjust(_, body)
            | MathNode::Tag { body, .. } => stack.push(body),
            MathNode::Above(_, a, b) => {
                stack.push(a);
                stack.push(b);
            }
            MathNode::Prescript { sup, sub, body } | MathNode::Sideset { sup, sub, body } => {
                stack.push(body);
                if let Some(x) = sup {
                    stack.push(x);
                }
                if let Some(x) = sub {
                    stack.push(x);
                }
            }
            MathNode::OpLimits { base, sub, sup, .. } => {
                stack.push(base);
                if let Some(x) = sub {
                    stack.push(x);
                }
                if let Some(x) = sup {
                    stack.push(x);
                }
            }
            MathNode::Matrix(_, _, rows) => {
                for row in rows {
                    match row {
                        EnvRow::Cells { cells, .. } => stack.extend(cells.iter()),
                        EnvRow::Intertext(body) => stack.push(body),
                        EnvRow::Hline | EnvRow::Cline(_, _) | EnvRow::Hdashline => {}
                    }
                }
            }
            MathNode::Sum(lo, hi)
            | MathNode::Product(lo, hi)
            | MathNode::Integral(_, lo, hi)
            | MathNode::CdArrow(_, lo, hi) => {
                if let Some(hi) = hi {
                    stack.push(hi);
                }
                if let Some(lo) = lo {
                    stack.push(lo);
                }
            }
            MathNode::Limit(lo) => {
                if let Some(lo) = lo {
                    stack.push(lo);
                }
            }
            MathNode::OverUnder(base, over, under) => {
                stack.push(base);
                if let Some(over) = over {
                    stack.push(over);
                }
                if let Some(under) = under {
                    stack.push(under);
                }
            }
            MathNode::Atom(_, _)
            | MathNode::SizedDelim(_, _, _)
            | MathNode::Text(_, _)
            | MathNode::Space(_)
            | MathNode::Operator(_, _)
            | MathNode::Symbol(_)
            | MathNode::Strut(_, _)
            | MathNode::Ref(_)
            | MathNode::EqRef(_)
            | MathNode::Label(_)
            | MathNode::NoNumber
            | MathNode::Hline
            | MathNode::Cline(_, _)
            | MathNode::Hdashline => {}
        }
    }
    false
}

fn data_cells(rows: &[EnvRow]) -> Result<Vec<Vec<MathNode>>, Error> {
    let mut out = Vec::new();
    for r in rows {
        match r {
            EnvRow::Cells { cells, .. } => out.push(cells.clone()),
            EnvRow::Hline | EnvRow::Cline(_, _) | EnvRow::Hdashline => {
                return Err(Error::Unsupported {
                    what: "rule row in this environment".into(),
                });
            }
            EnvRow::Intertext(_) => {
                return Err(Error::Unsupported {
                    what: "intertext in this environment".into(),
                });
            }
        }
    }
    Ok(out)
}

fn sep_row(depth: Dim) -> MathBox {
    MathBox {
        width: Dim::zero(),
        height: Dim::zero(),
        depth,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::Empty,
    }
}

fn pad_row(mut row: Vec<MathBox>, ncols: usize) -> Vec<MathBox> {
    while row.len() < ncols {
        row.push(MathBox::empty());
    }
    row
}

fn align_in(inner: MathBox, width: &Dim, align: ColSpec) -> MathBox {
    if matches!(align, ColSpec::VRule) || inner.width.eq_dim(width) {
        return inner;
    }
    let extra = width - &inner.width;
    match align {
        ColSpec::Center => center_in(inner, width),
        ColSpec::Left => {
            let h = inner.height.clone();
            let d = inner.depth.clone();
            let mut packed = MathBox::hpack(vec![inner, MathBox::kern(extra)]);
            MathBox {
                width: packed.width.clone(),
                height: h,
                depth: d,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: std::mem::replace(&mut packed.content, BoxContent::Empty),
            }
        }
        ColSpec::Right => {
            let h = inner.height.clone();
            let d = inner.depth.clone();
            let mut packed = MathBox::hpack(vec![MathBox::kern(extra), inner]);
            MathBox {
                width: packed.width.clone(),
                height: h,
                depth: d,
                italic: Dim::zero(),
                shift: Dim::zero(),
                content: std::mem::replace(&mut packed.content, BoxContent::Empty),
            }
        }
        ColSpec::VRule => inner,
    }
}

/// Multiply every dimension in a box tree by `ratio`, glyph scales
/// included, so a size switch draws smaller rather than only claiming to.
fn scale_box(root: &mut MathBox, ratio: &Dim) {
    let mut stack = vec![root];
    while let Some(bx) = stack.pop() {
        bx.width = &bx.width * ratio;
        bx.height = &bx.height * ratio;
        bx.depth = &bx.depth * ratio;
        bx.italic = &bx.italic * ratio;
        bx.shift = &bx.shift * ratio;
        match &mut bx.content {
            BoxContent::Empty | BoxContent::Rule => {}
            BoxContent::Glyph { scale, .. } => *scale = &*scale * ratio,
            BoxContent::Kern(w) => *w = &*w * ratio,
            BoxContent::HList(v) | BoxContent::VList(v) | BoxContent::Overlap(v) => {
                stack.extend(v.iter_mut());
            }
            BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => {
                stack.push(inner);
            }
            BoxContent::Line {
                x1,
                y1,
                x2,
                y2,
                thickness,
            } => {
                *x1 = &*x1 * ratio;
                *y1 = &*y1 * ratio;
                *x2 = &*x2 * ratio;
                *y2 = &*y2 * ratio;
                *thickness = &*thickness * ratio;
            }
            BoxContent::Frame {
                thickness, inner, ..
            } => {
                *thickness = &*thickness * ratio;
                stack.push(inner);
            }
        }
    }
}

fn color_wrap(c: Color, inner: MathBox) -> MathBox {
    MathBox {
        width: inner.width.clone(),
        height: inner.height.clone(),
        depth: inner.depth.clone(),
        italic: inner.italic.clone(),
        shift: inner.shift.clone(),
        content: BoxContent::Color(c, Box::new(inner)),
    }
}

fn back_color_wrap(c: Color, inner: MathBox) -> MathBox {
    MathBox {
        width: inner.width.clone(),
        height: inner.height.clone(),
        depth: inner.depth.clone(),
        italic: inner.italic.clone(),
        shift: inner.shift.clone(),
        content: BoxContent::BackColor(c, Box::new(inner)),
    }
}

fn frame_wrap(thickness: Dim, stroke: Option<Color>, inner: MathBox) -> MathBox {
    MathBox {
        width: inner.width.clone(),
        height: inner.height.clone(),
        depth: inner.depth.clone(),
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::Frame {
            thickness,
            stroke,
            inner: Box::new(inner),
        },
    }
}

fn pad_box(inner: MathBox, pad: &Dim) -> MathBox {
    // The framed math list's trailing italic correction counts in the
    // frame width, as in TeX's \fbox{$x$} (xelatex/STIX: \boxed{x} is
    // 1.2490em wide; without the correction it measured 1.239em).
    let w = &(&inner.width + &inner.italic) + pad + pad;
    let h = &inner.height + pad;
    let d = &inner.depth + pad;
    MathBox {
        width: w,
        height: h,
        depth: d,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::HList(vec![
            MathBox::kern(pad.clone()),
            inner,
            MathBox::kern(pad.clone()),
        ]),
    }
}

fn center_in(inner: MathBox, width: &Dim) -> MathBox {
    if inner.width.eq_dim(width) {
        return inner;
    }
    let extra = width - &inner.width;
    let half = &extra / &Dim::from_i64(2);
    let h = inner.height.clone();
    let d = inner.depth.clone();
    let mut packed = MathBox::hpack(vec![
        MathBox::kern(half.clone()),
        inner,
        MathBox::kern(&extra - &half),
    ]);
    MathBox {
        width: packed.width.clone(),
        height: h,
        depth: d,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: std::mem::replace(&mut packed.content, BoxContent::Empty),
    }
}

fn shift_x(inner: MathBox, x: Dim) -> MathBox {
    if x.is_zero() {
        return inner;
    }
    let h = inner.height.clone();
    let d = inner.depth.clone();
    let mut packed = MathBox::hpack(vec![MathBox::kern(x), inner]);
    MathBox {
        width: packed.width.clone(),
        height: h,
        depth: d,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: std::mem::replace(&mut packed.content, BoxContent::Empty),
    }
}

fn overlay_accent(base: MathBox, acc: MathBox, x_off: Dim, raise: Dim) -> MathBox {
    let origin = (-x_off.clone()).clamp_nonneg();
    let base_x = origin.clone();
    let acc_x = &origin + &x_off;
    let width = (&base_x + &base.width).max(&(&acc_x + &acc.width));
    let acc_top = &acc.height + &raise;
    let acc_bot = &raise - &acc.depth;
    let height = base.height.max(&acc_top);
    let depth = base.depth.max(&(-acc_bot).clamp_nonneg());
    MathBox {
        width,
        height,
        depth,
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::Overlap(vec![
            shift_x(base, base_x),
            shift_x(acc, acc_x).with_shift(raise),
        ]),
    }
}

fn single_glyph_id(b: &MathBox) -> Option<u16> {
    let mut stack = vec![b];
    let mut found = None;
    while let Some(b) = stack.pop() {
        match &b.content {
            BoxContent::Glyph { glyph_id, .. } => {
                if found.replace(*glyph_id).is_some() {
                    return None;
                }
            }
            BoxContent::HList(children) | BoxContent::VList(children) => {
                for child in children.iter().rev() {
                    if matches!(&child.content, BoxContent::Empty | BoxContent::Kern(_)) {
                        continue;
                    }
                    stack.push(child);
                }
            }
            // a framed or colour-boxed glyph is a padded box, not a character:
            // \boxed{x}^2 places its script on the box, as TeX does
            BoxContent::Color(_, inner) => stack.push(inner),
            _ => return None,
        }
    }
    found
}

fn first_glyph_id(b: &MathBox) -> Option<u16> {
    let mut stack = vec![b];
    while let Some(b) = stack.pop() {
        match &b.content {
            BoxContent::Glyph { glyph_id, .. } => return Some(*glyph_id),
            BoxContent::HList(v) | BoxContent::VList(v) | BoxContent::Overlap(v) => {
                for child in v.iter().rev() {
                    stack.push(child);
                }
            }
            BoxContent::Color(_, inner)
            | BoxContent::BackColor(_, inner)
            | BoxContent::Frame { inner, .. } => stack.push(inner),
            _ => {}
        }
    }
    None
}

fn is_tex_accent(kind: AccentKind) -> bool {
    matches!(
        kind,
        AccentKind::Hat
            | AccentKind::Check
            | AccentKind::Breve
            | AccentKind::Acute
            | AccentKind::Grave
            | AccentKind::Tilde
            | AccentKind::Bar
            | AccentKind::Vec
            | AccentKind::Dot
            | AccentKind::Ddot
            | AccentKind::Dddot
            | AccentKind::Ddddot
            | AccentKind::Ring
            | AccentKind::WideHat
            | AccentKind::WideTilde
            | AccentKind::Overleftarrow
            | AccentKind::Overrightarrow
            | AccentKind::Overleftrightarrow
            | AccentKind::Underleftarrow
            | AccentKind::Underrightarrow
            | AccentKind::Underleftrightarrow
            | AccentKind::Overbrace
            | AccentKind::Underbrace
            | AccentKind::Overgroup
            | AccentKind::Undergroup
            | AccentKind::Utilde
            | AccentKind::OverRightArrow
            | AccentKind::Overparen
            | AccentKind::Underparen
            | AccentKind::Overbracket
            | AccentKind::Underbracket
            | AccentKind::Circled
    )
}

fn is_hat_tilde_accent(kind: AccentKind) -> bool {
    matches!(
        kind,
        AccentKind::Hat | AccentKind::WideHat | AccentKind::Tilde | AccentKind::WideTilde
    )
}

// TeX gives hat/tilde accent noads the horizontal width of their
// nucleus and lets the accent overhang. A direct math-character
// nucleus includes its MATH italic correction.
fn hat_tilde_nucleus_width(base: &MathBox, kind: AccentKind) -> Option<Dim> {
    if !matches!(
        kind,
        AccentKind::Hat | AccentKind::WideHat | AccentKind::Tilde | AccentKind::WideTilde
    ) {
        return None;
    }

    Some(match &base.content {
        BoxContent::Glyph { .. } => &base.width + &base.italic,

        _ => base.width.clone(),
    })
}

fn is_stretchy_accent(kind: AccentKind) -> bool {
    matches!(
        kind,
        AccentKind::WideHat
            | AccentKind::WideTilde
            | AccentKind::Overleftarrow
            | AccentKind::Overrightarrow
            | AccentKind::Overleftrightarrow
            | AccentKind::Underleftarrow
            | AccentKind::Underrightarrow
            | AccentKind::Underleftrightarrow
            | AccentKind::Overbrace
            | AccentKind::Underbrace
            | AccentKind::Overgroup
            | AccentKind::Undergroup
            | AccentKind::OverRightArrow
            | AccentKind::Overparen
            | AccentKind::Underparen
            | AccentKind::Overbracket
            | AccentKind::Underbracket
    )
}

fn is_diacritic_accent(kind: AccentKind) -> bool {
    matches!(
        kind,
        AccentKind::Hat
            | AccentKind::WideHat
            | AccentKind::Check
            | AccentKind::Breve
            | AccentKind::Acute
            | AccentKind::Grave
            | AccentKind::Tilde
            | AccentKind::WideTilde
            | AccentKind::Bar
            | AccentKind::Dot
            | AccentKind::Ddot
            | AccentKind::Dddot
            | AccentKind::Ddddot
            | AccentKind::Ring
            // \vec is drawn with the combining arrow, a diacritic
            | AccentKind::Vec
            | AccentKind::Utilde
            | AccentKind::OverRightArrow
    )
}

fn is_under_accent(kind: AccentKind) -> bool {
    matches!(
        kind,
        AccentKind::Underleftarrow
            | AccentKind::Underrightarrow
            | AccentKind::Underleftrightarrow
            | AccentKind::Underbrace
            | AccentKind::Undergroup
            | AccentKind::Utilde
            | AccentKind::Underparen
            | AccentKind::Underbracket
    )
}

fn accent_candidates(kind: AccentKind) -> &'static [char] {
    match kind {
        AccentKind::Hat | AccentKind::WideHat => &['ˆ', '\u{0302}'],
        AccentKind::Check => &['ˇ', '\u{030C}'],
        AccentKind::Breve => &['˘', '\u{0306}'],
        AccentKind::Acute => &['´', '\u{0301}'],
        AccentKind::Grave => &['`', '\u{0300}'],
        AccentKind::Tilde | AccentKind::WideTilde => &['˜', '\u{0303}'],
        AccentKind::Bar => &['¯', '\u{0304}'],
        // the combining arrow first: TeX's \vec is a small accent, not a
        // full-size arrow
        AccentKind::Vec => &['\u{20D7}', '→'],
        AccentKind::Dot => &['˙', '\u{0307}'],
        AccentKind::Ddot => &['¨', '\u{0308}'],
        AccentKind::Dddot => &['\u{20DB}'],
        AccentKind::Ddddot => &['\u{20DC}'],
        AccentKind::Ring => &['˚', '\u{030A}'],
        AccentKind::Overleftarrow | AccentKind::Underleftarrow => &['←', '\u{27F5}'],
        AccentKind::Overrightarrow | AccentKind::Underrightarrow => &['→', '\u{27F6}'],
        AccentKind::Overleftrightarrow | AccentKind::Underleftrightarrow => &['↔', '\u{27F7}'],
        AccentKind::Overbrace => &['⏞'],
        AccentKind::Underbrace => &['⏟'],
        AccentKind::Overgroup | AccentKind::Overparen => &['⏜'],
        AccentKind::Undergroup | AccentKind::Underparen => &['⏝'],
        AccentKind::Utilde => &['\u{0330}'],
        AccentKind::OverRightArrow => &['\u{20D7}'],
        AccentKind::Overbracket => &['⎴'],
        AccentKind::Underbracket => &['⎵'],
        AccentKind::Circled => &['\u{20DD}'],
        AccentKind::Not
        | AccentKind::Overline
        | AccentKind::Underline
        | AccentKind::Cancel
        | AccentKind::BCancel
        | AccentKind::XCancel
        | AccentKind::Boxed => &[],
    }
}

fn frac_math_style(kind: &FracStyle, ambient: MathStyle) -> MathStyle {
    match kind {
        FracStyle::Frac | FracStyle::Binom | FracStyle::Atop => ambient,
        FracStyle::Dfrac | FracStyle::Cfrac | FracStyle::Dbinom => MathStyle::Display,
        FracStyle::Tfrac | FracStyle::Tbinom => MathStyle::Text,
        FracStyle::Genfrac { style, .. } => match style {
            None => ambient,
            Some(0) => MathStyle::Display,
            Some(1) => MathStyle::Text,
            Some(2) => MathStyle::Script,
            Some(_) => MathStyle::ScriptScript,
        },
    }
}

/// Rule thickness a fraction kind carries: `None` default, `Some(0)` none.
fn frac_thickness(kind: &FracStyle) -> Option<Dim> {
    match kind {
        FracStyle::Binom | FracStyle::Dbinom | FracStyle::Tbinom | FracStyle::Atop => {
            Some(Dim::zero())
        }
        FracStyle::Genfrac { thickness, .. } => thickness.clone(),
        _ => None,
    }
}

fn class_of(n: &MathNode) -> Option<AtomKind> {
    let mut n = n;
    loop {
        match n {
            MathNode::Atom(_, k) => return Some(*k),
            MathNode::Symbol(s) => return Some(symbol_class(s)),
            MathNode::Operator(_, _)
            | MathNode::Sum(_, _)
            | MathNode::Product(_, _)
            | MathNode::Integral(_, _, _)
            | MathNode::Limit(_) => return Some(AtomKind::Op),
            // a fraction is ordinary, as latex's braced \frac is, and so is
            // one with delimiters of its own, as \binom and \genfrac are
            MathNode::Fraction(_, _, _) | MathNode::Above(_, _, _) => return Some(AtomKind::Ord),
            MathNode::Delimited(_, body, _) if matches!(**body, MathNode::Fraction(..)) => {
                return Some(AtomKind::Ord)
            }
            MathNode::Radical(_, _)
            | MathNode::Matrix(_, _, _)
            | MathNode::Substack(_)
            | MathNode::Delimited(_, _, _) => return Some(AtomKind::Inner),
            MathNode::SizedDelim(_, _, k) => return Some(*k),
            MathNode::Superscript(b, _)
            | MathNode::Subscript(b, _)
            | MathNode::SubSup(b, _, _)
            | MathNode::Accent(b, _)
            | MathNode::OverUnder(b, _, _)
            | MathNode::CancelTo(_, b)
            | MathNode::Tag { body: b, .. }
            | MathNode::Intertext(b)
            | MathNode::Color(_, b)
            | MathNode::TextColor(_, b)
            | MathNode::ColorBox(_, b)
            | MathNode::FColorBox(_, _, b)
            | MathNode::Adjust(_, b)
            | MathNode::Prescript { body: b, .. }
            | MathNode::Sideset { body: b, .. }
            | MathNode::Phantom(_, b) => n = b,
            MathNode::Classed(kind, _) => return Some(*kind),
            MathNode::OpLimits { .. } => return Some(AtomKind::Op),
            MathNode::Text(_, _) | MathNode::Ref(_) | MathNode::EqRef(_) => {
                return Some(AtomKind::Ord)
            }
            MathNode::Row(v) if v.len() == 1 => n = &v[0],
            MathNode::Row(_) => return Some(AtomKind::Ord),
            MathNode::Space(_)
            | MathNode::Strut(_, _)
            | MathNode::Label(_)
            | MathNode::NoNumber
            | MathNode::Hline
            | MathNode::Cline(_, _)
            | MathNode::Hdashline => return None,
            MathNode::Multicolumn(_, _, _) | MathNode::CdArrow(_, _, _) => {
                return Some(AtomKind::Inner)
            }
        }
    }
}

fn single_glyph(name: &str) -> Option<char> {
    let e = lookup(name)?;
    let mut chars = e.glyph.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// TeX's math-mode glyph for a bare source character.
///
/// `-` in math mode is `\mathchar"2200`, the minus sign, not the text hyphen.
/// The atom keeps its class, so binary-operator spacing is unchanged; `-`
/// inside `\text{...}` arrives as [`MathNode::Text`] and is not mapped.
fn math_char(c: char) -> char {
    match c {
        '-' => '\u{2212}',
        other => other,
    }
}

/// TeX's default math-italic face for a variable letter.
///
/// Latin letters and lowercase Greek (with its variant forms) are drawn from
/// the Mathematical Italic block, as plain TeX's `\fam1` does. Uppercase
/// Greek, digits and everything else stay upright. Explicit font commands
/// (`\mathrm`, `\text`, ...) arrive as [`MathNode::Text`] and bypass this.
fn is_default_math_variable(c: char) -> bool {
    let lower_greek = ('\u{03B1}'..='\u{03C9}').contains(&c);

    c.is_ascii_alphabetic() || lower_greek || matches!(c, 'ϵ' | 'ϑ' | 'ϰ' | 'ϕ' | 'ϱ' | 'ϖ')
}

fn math_italic(c: char) -> char {
    if is_default_math_variable(c) {
        styled_char(c, TextStyle::It)
    } else {
        c
    }
}

// TeX appends a math-character italic correction when a bare variable
// participates directly in a row. Script attachment already owns the
// correction needed by scripted nuclei, so row packing must not add it
// again for Superscript/Subscript/SubSup nodes.
fn row_needs_math_italic_kern(node: &MathNode) -> bool {
    match node {
        MathNode::Atom(ch, class) => *class == AtomKind::Ord && is_default_math_variable(*ch),

        MathNode::Symbol(name) => {
            symbol_class(name) == AtomKind::Ord
                && symbol_char(name).ok().is_some_and(is_default_math_variable)
        }

        _ => false,
    }
}

fn symbol_char(name: &str) -> Result<char, Error> {
    single_glyph(name).ok_or_else(|| Error::Unsupported {
        what: format!("symbol \\{name}"),
    })
}

fn symbol_class(name: &str) -> AtomKind {
    symbol_atom_kind(name)
}

fn named_delim(n: &str) -> Result<char, Error> {
    let c = match n {
        "{" | "lbrace" => '{',
        "}" | "rbrace" => '}',
        "lparen" => '(',
        "rparen" => ')',
        "lbrack" => '[',
        "rbrack" => ']',
        "arrowvert" => '|',
        "Arrowvert" => '‖',
        "bracevert" => '⎪',
        "|" | "Vert" | "lVert" | "rVert" => '‖',
        "vert" | "lvert" | "rvert" => '|',
        "langle" => '⟨',
        "rangle" => '⟩',
        "lfloor" => '⌊',
        "rfloor" => '⌋',
        "lceil" => '⌈',
        "rceil" => '⌉',
        "backslash" => '\\',
        "uparrow" => '↑',
        "downarrow" => '↓',
        "Uparrow" => '⇑',
        "Downarrow" => '⇓',
        "updownarrow" => '↕',
        "Updownarrow" => '⇕',
        other => {
            return Err(Error::Unsupported {
                what: format!("delimiter {other}"),
            });
        }
    };
    Ok(c)
}

fn matrix_delims(s: MatrixStyle) -> (Option<char>, Option<char>) {
    match s {
        MatrixStyle::Pmatrix | MatrixStyle::PmatrixStar => (Some('('), Some(')')),
        MatrixStyle::Bmatrix | MatrixStyle::BmatrixStar => (Some('['), Some(']')),
        MatrixStyle::Vmatrix | MatrixStyle::VmatrixStar => (Some('|'), Some('|')),
        MatrixStyle::VVmatrix | MatrixStyle::VVmatrixStar => (Some('‖'), Some('‖')),
        MatrixStyle::BBmatrix | MatrixStyle::BBmatrixStar => (Some('{'), Some('}')),
        MatrixStyle::Cases => (Some('{'), None),
        _ => (None, None),
    }
}
