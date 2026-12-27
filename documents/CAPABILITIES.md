# latex-rust — Capabilities

**Current release:** 3.1.0 (2026-12-24)
**This document:** describes 3.1.0 plus the unreleased coverage work on
branch `vera/coverage` (2026-12-27), which ships as **4.0.0** (major
bump ruled 2026-12-27; version not yet bumped in `Cargo.toml`). Entries
marked *(unreleased)* are in that branch, not in the published crate. Nothing here is aspirational: a
capability is listed only if it is in the code and covered by a gold or a
test.
**License:** MIT OR Apache-2.0

> Pure Rust LaTeX math renderer. No JavaScript. No webview. No runtime
> dependencies beyond the Rust standard library (optional `png` / `egui`
> features add `tiny-skia` / `egui`).

---

## 1. What it is

latex-rust parses LaTeX math into a typed AST (`MathNode`, non-exhaustive),
lays it out with a TeX-faithful box model whose dimensions are exact
rationals (`Dim` — no hardware `f32`/`f64` in the layout path), and renders
to SVG, PNG (feature `png`), or egui shapes (feature `egui`).

Unsupported input returns a typed `Err` — never a fake render. That is the
contract: a wrong render is worse than an honest error.

## 2. Coverage, honestly stated

Basis (2026-12-27): `data/symbols.tsv` holds 515 symbol rows *(unreleased;
476 in 3.1.0)*, and the parser recognizes roughly 700 command names in
total. Coverage was diffed against the KaTeX support table and the MathJax
4.1 command list; the Tier 1 gaps from that diff are what the unreleased
branch closes. This is **not** full KaTeX/MathJax parity: package universes
(physics, siunitx, bussproofs, empheq, …) are not implemented, and §6 lists
what is deliberately out of scope.

### Structures

- Fractions `\frac \dfrac \tfrac \cfrac`, infix `\over`; plain-TeX
  `\atop`, `\brace`, `\brack`, `\above<dim>` *(unreleased)*
- `\binom \dbinom \tbinom \choose`, `\genfrac` with all six arguments —
  delimiters sized by TeX's `\delim1`/`\delim2` (σ20/σ21), thickness and
  style honored, empty delimiter sides parse *(unreleased; in 3.1.0 binom
  delimiters were content-sized and genfrac thickness/style were dropped)*
- Radicals `\sqrt`, `\sqrt[n]`; scripts, primes, `\limits`/`\nolimits`/
  `\displaylimits` *(displaylimits unreleased)*
- Delimiters `\left…\right` (extensible variants and assemblies),
  `\big…\Bigg` family, delimiter aliases `\lparen \rparen \lbrack \rbrack
  \lbrace \rbrace \arrowvert \Arrowvert \bracevert` *(unreleased)*
- Dirac notation `\bra \ket \braket` (delimiters size to content) and
  `\Bra \Ket \Braket` (fixed `\Big` size, braket-package semantics)
  *(unreleased)*. A `|` inside `\braket{…|…}` is an ordinary atom and
  does not stretch. Physics-package forms (`\ketbra`, `\dyad`, …) stay
  honest `Err`
- `\boxed` / `\fbox` (3pt `\fboxsep`, 0.4pt `\fboxrule`, trailing italic
  correction counted — `\boxed{x}` matches xelatex/STIX exactly),
  `\colorbox`, `\fcolorbox`, `\cancel` family, `\phantom` family,
  `\smash[t/b]`, `\mathclap \clap \llap \rlap`, `\raisebox` *(unreleased)*

### Symbols and operators

- Greek (with variants), Hebrew, AMS operators/relations/arrows/misc,
  blackboard bold, calligraphic, fraktur, script alphabets
- Extensible arrows: `\xrightarrow \xleftarrow` plus *(unreleased)*
  `\xmapsto \xRightarrow \xLeftarrow \xleftrightarrow \xLeftrightarrow`,
  hook/twohead/harpoon forms, `\xlongequal`, all with optional `[under]`
  labels
- Named operators (`\sin … \Pr \arg`), `\operatorname` and
  `\operatorname*`/`\operatornamewithlimits` *(starred unreleased)*,
  *(unreleased)* `\argmax \argmin \injlim \projlim \varlimsup \varliminf
  \hom \coker`
- Mathtools colon relations (`\coloneqq`, `\eqqcolon`, `\dblcolon`, the
  approx/sim/dash composites, …) *(unreleased)*
- Atom-class wrappers `\mathop \mathbin \mathrel \mathord \mathopen
  \mathclose \mathpunct \mathinner \mathalpha` *(unreleased)*;
  `\prescript`, `\sideset` *(unreleased)*

### Accents

- `\hat \check \breve \acute \grave \tilde \bar \vec \dot \ddot \dddot
  \ddddot \mathring`, `\widehat \widetilde`, `\overline \underline`,
  `\overbrace \underbrace`, extensible over/under arrows,
  `\overset \underset \stackrel`
- *(unreleased)* `\overgroup \undergroup \overparen \underparen
  \overbracket \underbracket \utilde \Overrightarrow`

### Text and fonts

- `\text{}` with its own lexer (nested math, escapes; unknown commands in
  text are typed errors), `\mathrm \mathbf \mathit \mathsf \mathtt
  \mathbb \mathcal \mathfrak \mathscr`, `\boldsymbol`, `\pmb`
- *(unreleased)* `\bm \bold \Bbb \mathbfit \mathsfit \mathbfsf
  \mathbffrak`, `\textnormal \textup \textsl \textsc \emph`,
  `\ensuremath`, `\textcircled`, and the ten size switches
  (`\tiny` … `\Huge`) as group-scoped declarations
- `\textsc` renders true small caps *(unreleased)*: designed `smcp`
  glyphs from the bundled STIX Two Text Regular face (SIL OFL 1.1,
  286 KB), capitals staying full capitals as in LaTeX. Glyph boxes carry
  a `GlyphFace` tag so every renderer draws them from the text face;
  all other glyphs stay on the math face. A character the text face
  lacks is `Err(MissingGlyph)`, never a substituted glyph.
- Known approximations, documented rather than silent: `\textsl` uses
  the italic face (no Unicode slanted math alphabet, and STIX Two Text
  has no oblique face); `\overgroup` and `\overparen` share the ⏜
  glyph (likewise `\undergroup`/`\underparen`).

### Spacing

- TeX Appendix G inter-atom spacing; `\, \: \; \! \quad \qquad`,
  `\hspace`, `\phantom` family
- *(unreleased)* `\thinspace \medspace \thickspace \enspace
  \nobreakspace`, `\kern \mkern \mskip \mspace`, `\vspace`, `\mathstrut`

### Environments

- `matrix` family, `cases`, `array` (column specs, `\|`, `\hline`),
  `aligned`, `split`, `gather`, `align`, `equation`, `multline`,
  `substack`, `\intertext`, `\tag`/`\tag*`, `\label`/`\ref`, `\nonumber`
- *(unreleased)* starred `align* equation* gather* multline* alignat*
  eqnarray*` (unnumbered; explicit `\tag` still shows), `alignat`/
  `alignedat{n}`, `eqnarray`, `dcases`, `rcases`, `darray`, `smallmatrix`,
  `subarray`, `matrix*` family with `[r]/[l]/[c]`, array `\multicolumn`,
  `\cline`, `\hdashline`, amscd `CD` diagrams, `\eqref`
- Not yet: optional position argument `aligned[t]` / `alignedat[t]{n}`
  (honest `Err`, pre-existing)

### Macros *(unreleased)*

- `\newcommand`, `\renewcommand`, `\providecommand`, `\def`, `\gdef`,
  `\global`/`\long` prefixes, `\let`, `\DeclareMathOperator` and its
  starred form. Arguments `#1`–`#9`, one optional argument with default.
- Definitions are scoped to one `parse()` call and to their brace group
  (`\gdef` excepted); they never leak across parses. Expansion is bounded
  (10,000 expansions / 2 MB) — a recursive macro is a typed error.
- Honest `Err`: delimited `\def` parameters, `\edef`/`\xdef`,
  `\expandafter`. Macros do not expand inside `\text{}` and friends.

### Color

- `\color`, `\textcolor`, `\colorbox`, `\fcolorbox`, `\definecolor`;
  named colors (LaTeX 8 + 68 dvipsnames), `rgb`, `RGB`, `HTML`, `cmyk`,
  `gray` models. Channel math in `Dim`. Unknown name/model is
  `Err(Unsupported)`, never a default color.

## 3. Dimension verification — what is TeX-checked and what is not

- 621 gold records in `golds/`, of which 118 are `dims` records locking
  width/height/depth. The layout golds were checked against xelatex +
  unicode-math + STIX Two Math where the gold file says so (fraction/binom
  geometry, limits placement, `\xrightarrow` width, `\boxed{x}`, spacing
  table entries).
- Symbol golds verify parse success and atom class for the catalog; they
  do **not** verify per-symbol TeX dimensions. Glyph dimensions come from
  STIX Two Math metrics, the same source TeX would use with that font, but
  no per-symbol dimension audit has been run.
- New-environment dimensions (alignat pair spacing, eqnarray spacing, CD
  arrow minimums, multicolumn excess distribution, cline extent) reuse
  existing layout rules and are **not** yet TeX-verified. They are
  reasonable, tested for internal consistency, and labeled as such here
  rather than claimed exact.
- Known residual: plain `x^2` width is 0.01em short of xelatex/STIX
  (script placement); `\boxed{x}^2` inherits that 0.01em.

## 4. Round-trip

`MathNode::to_latex` prints a canonical form that re-parses to the same
tree (property-tested). Alias spelling is **not** preserved — accepted
behavior, ruled 2026-12-27: aliases normalize to the canonical name
(`\bm` → `\boldsymbol`, `\thinspace` → `\,`, `\mathalpha` →
`\mathord`, `\bra{x}` → `\left \langle x\right |`, composite colon
relations print expanded). The tree is stable and printing is
idempotent; only the source spelling changes, as after TeX expansion.

## 5. API notes for 4.0.0

- The next release is **4.0.0** (major, ruled 2026-12-27). Breaking:
  `FracStyle` is no longer `Copy` *(unreleased)* because `\genfrac`
  carries a `Dim` thickness, and `AccentKind`, `TextStyle`, `SpaceKind`,
  `MatrixStyle`, and `EnvRow` gained variants *(unreleased)*, which
  breaks downstream exhaustive matches at compile time.
- Those five enums are now `#[non_exhaustive]` *(unreleased)*, joining
  `MathNode`, `FracStyle`, and `ParseError`, so future variant additions
  are additive and this break does not repeat.
- Additive *(unreleased)*: `GlyphFace` (which embedded face a glyph box
  belongs to), `BoxContent::glyph_in_face`, the `face` field on the
  non-exhaustive `BoxContent::Glyph` variant, `MathFont::stix_two_text`,
  `MathFont::small_cap_glyph_id`, and the `STIX_TWO_TEXT_*` constants.

## 6. Out of scope — always `Err`, never a fake render

- Text-mode documents (`\section`, `\begin{document}`, …)
- TikZ / PGF graphics
- Chemistry (`\ce{}`) — separate crate if ever
- PDF output — separate crate if ever
- HTML constructs (`\href`, `\url`, `\includegraphics`)
- BibTeX, font substitution/fallback synthesis, right-to-left math
- Package universes not yet ruled in: physics (beyond the braket family
  above), siunitx, bussproofs, empheq, bboldx — maintainer decisions,
  not silently half-built

## 7. Renderers and dependencies

| Renderer | Feature | Notes |
|---|---|---|
| SVG | default | Self-contained, glyph `<path>`s, no font embedding |
| PNG | `png` | `tiny-skia` rasterization, DPI-aware |
| egui | `egui` | TrueType outlines tessellated to `egui::Mesh` |

Default build has no dependencies beyond std. Embedded fonts: STIX Two
Math (OFL), plus STIX Two Text Regular (OFL) for small caps
*(unreleased)*. MSRV: Rust 1.99.

## 8. Gold standard

Gold is the contract: code must pass gold, gold is never changed to pass
code — except when a gold is shown wrong against TeX, in which case the
gold file records the TeX measurement that replaces it (see
`golds/accents.toml` `\boxed{x}` and the binom golds). No capability is
listed here without a passing gold or test.
