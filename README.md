# LaTeX-Rust

Part of the Accumath project family — developed in conjunction with [Accumath](https://www.accumath.net), the pure-Rust, correct-by-construction math engine. This crate is open source; Accumath itself is a separate product. Learn more at [www.accumath.net](https://www.accumath.net).

> **4.1.0 is the current release** (2027-01-01). No breaking changes.
> It fixes the `\textsc`/`\textsl` round trip for non-letter bodies
> (`\textsc{2}`) caught by fuzz-nightly.
>
> **4.0.0 was a breaking release.** `AccentKind`, `TextStyle`, `SpaceKind`,
> `MatrixStyle`, and `EnvRow` gained variants and are now
> `#[non_exhaustive]` — exhaustive matches on them need a wildcard arm —
> and `FracStyle` is no longer `Copy` (`\genfrac` carries a `Dim`
> thickness), so code relying on implicit copies needs `.clone()`. It also
> adds user macros, starred and additional environments, extensible
> arrows/accents/layout commands, braket notation, true small caps via the
> bundled STIX Two Text face, and exact binom/genfrac delimiter sizing.
> 4.0.0 was published to crates.io on 2026-12-27; 4.0.3 (2026-12-29) fixes the plain-TeX infix fraction (`\atop`/`\brace`/`\brack`/`\above`) round trip caught by fuzz-nightly; 4.0.2 fixes quadratic macro expansion — parse time is linear in input size again.
>
> **3.0.0 was also a breaking release.** MSRV is Rust 1.99, `ttf-parser` is gone
> (RUSTSEC-2026-0192), `MathNode` and `ParseError` are `non_exhaustive`,
> `Fraction` carries a `FracStyle`, prime runs are flat, and optional `egui`
> is 0.36.2. Text mode has its own lexer (`MathNode::Text` holds a
> `TextRun`; see [documents/TEXT_MODE_SPEC.md](documents/TEXT_MODE_SPEC.md)):
> `\text{\{\ )}` and `\text{$x$}` round-trip, and `\\` or unknown commands
> in text are typed errors. See [CHANGELOG.md](CHANGELOG.md) for each change and its
> migration. 3.0.0 was published to crates.io on 2026-10-15.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE-MIT)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE-APACHE)

Repository: <https://github.com/jscarr64/latex-rust>

Pure Rust LaTeX math renderer. No JavaScript. No webview. No JavaScript runtime.

It parses LaTeX math into a typed AST, lays the AST out with a TeX-faithful box
model whose dimensions are exact rationals (`Dim`; no hardware `f32`/`f64` in the
layout path), and renders to SVG, PNG (`features = ["png"]`), or egui shapes
(`features = ["egui"]`).

## Features

- Parses LaTeX math to a typed AST
- TeX-faithful layout engine (Appendix G exact)
- SVG output — self-contained, scalable, no font embedding required
- PNG output (`features = ["png"]`) via tiny-skia
- egui integration (`features = ["egui"]`) for native desktop apps
- Full symbol coverage — Greek, AMS, arrows, operators, font styles
- Complete accent and decoration support
- Multiline environments — align, gather, multline, cases, array
- Color support — named, RGB, HTML, CMYK, gray, `\definecolor`
- 100% pure Rust — no C, no Python, no shell, no subprocesses
- MIT OR Apache-2.0

```
src/parser/     LaTeX → AST
src/layout/     AST → box model
src/font/       STIX Two Math metrics / TrueType loader
src/render/svg  box model → SVG
src/render/png  box model → PNG (`tiny-skia`, feature `png`)
src/render/egui box model → egui Shapes (feature `egui`)
golds/          gold tests (repository only)
benches/        parse / layout / render timings
```

This crate does not typeset documents. Text-mode LaTeX, TikZ, chemistry, and PDF
are out of scope and return `Err` — never a fake render.

Inventory: [capabilities](documents/CAPABILITIES.md). Patches: [CONTRIBUTING.md](CONTRIBUTING.md).

## Quick start

```toml
[dependencies]
latex-rust = "4.1"
```

```rust
use latex_rust::{parse, layout, latex_to_svg, MathFont, MathStyle, SvgOptions};

let ast = parse(r"\frac{1}{2}").expect("parse");
let font = MathFont::stix_two_math().expect("STIX Two Math");
let boxed = layout(&ast, &font, MathStyle::Text).expect("layout");
assert!(!boxed.width.is_zero());

let svg = latex_to_svg(r"\frac{1}{2}", &font, &SvgOptions::new()).expect("svg");
assert!(svg.contains("<svg"));
```

Layout math is exact rationals in this crate. It does not depend on a numeric
library.

MSRV is **1.99** (`rust-version = "1.99"`). `rust-toolchain.toml` pins that channel, with clippy and
rustfmt. Optional `egui` and `epaint` are 0.36.2 and stay off unless the
`egui` feature is on.

## Usage

### SVG

```rust
use latex_rust::{latex_to_svg, MathFont, SvgOptions};

let font = MathFont::stix_two_math().unwrap();
let svg = latex_to_svg(r"e^{i\pi}+1=0", &font, &SvgOptions::new()).unwrap();
```

### PNG

Enable with `features = ["png"]`. `tiny-skia` rasterizes the same `MathBox` tree
as the SVG backend. `tiny-skia` picks its own CPU path; no configuration is
needed.

Without the feature, `latex_to_png` / `render_png` return `Err(Unsupported)`.

```rust
# #[cfg(feature = "png")]
# {
use latex_rust::{latex_to_png, MathFont, PngOptions};

let font = MathFont::stix_two_math().unwrap();
let png = latex_to_png(r"\frac{1}{2}", &font, &PngOptions::new()).unwrap();
assert!(png.starts_with(b"\x89PNG"));
# }
```

### egui

Enable with `features = ["egui"]`. Glyphs become `egui::Mesh`; rules and color
boxes become `Shape::Rect`. No SVG intermediate. Callers should keep the
returned `Vec<Shape>` if the same expression is painted every frame (cache hit).

```rust
# #[cfg(feature = "egui")]
# {
use latex_rust::{latex_to_shapes, EguiOptions, MathFont};

let font = MathFont::stix_two_math().unwrap();
let (shapes, rect) =
    latex_to_shapes(r"x^2", &font, &EguiOptions::new(), egui::Pos2::ZERO, 1.0).unwrap();
assert!(!shapes.is_empty());
let _ = rect;
# }
```

## Supported LaTeX

Math mode only. Command and environment coverage is [`data/symbols.tsv`](data/symbols.tsv).
Look up a command with `latex_rust::lookup`. Missing glyphs and unknown commands
are `Err`.

Color: `named_color` / `parse_color_spec`. Channel values use `Dim`. `spot` and
unknown names return `Err`. SVG, PNG, and egui all take `Color::to_rgba8()`.

## Performance

Times below are median-of-batch averages from `cargo bench --features png,egui`
on this machine (release, in-crate `Dim` layout). Re-run the bench on your
hardware.

| Operation | Target | Measured |
|---|---|---|
| Parse `\frac{1}{2}` | < 50µs | 1.8µs |
| Parse full display equation | < 200µs | 3.3µs |
| Layout `\frac{1}{2}` | < 100µs | 13µs |
| Layout full display equation | < 500µs | 47µs |
| SVG `\frac{1}{2}` | < 500µs | 232µs |
| SVG full display equation | < 1ms | 951µs |
| PNG 144 DPI | < 5ms | 142µs |
| PNG 300 DPI | < 15ms | 350µs |
| egui inline (cache miss) | < 2ms | 216µs |
| egui inline (cache hit) | < 0.1ms | 29µs |

KaTeX cold start in a browser is typically **200–400ms** (JS parse + layout +
font). This crate’s first `MathFont::stix_two_math()` plus an SVG of a short
expression is on the order of the layout+SVG rows above after the face is loaded
(embedded STIX Two Math, no network). There is no JS runtime to warm up.

## Fonts

The crate embeds **STIX Two Math** 2.13 (SIL OFL 1.1). Horizontal metrics and
outlines come from `skrifa` in integer font units converted to `Dim`. The
OpenType MATH table is read in this crate. Glyph outlines become SVG `<path>`
elements (and PNG/egui meshes when those features are on). The optional
`egui` 0.36.2 feature uses `epaint` 0.36.2, which reads fonts with
`skrifa`. `ttf-parser` is not in the tree.

## Notes

4.1.0 is the current version (3.0.0 was published 2026-10-15; 3.0.1 changed metadata only; 3.0.2 lets spacing commands such as `\,` and `\quad` count as content, so `\underline{\quad}` and spaced matrix cells render; 3.0.3 adds the `gathered` environment, array rule spacing, and ink-safe SVG metrics, with TeX-checked rule dimensions; 3.1.0 corrects limits, x-arrows, `\vec`, `\boxed`/`\fbox`, compound-nucleus scripts, and fraction null-delimiter spacing against TeX; 4.0.0 adds user macros, starred and additional environments, extensible arrows/accents/layout commands, braket notation, true small caps via bundled STIX Two Text, exact binom/genfrac delimiter sizing, and marks five public enums `non_exhaustive`; 4.0.1 is a housekeeping cleanup (README/docs only, no behavior change) so the crates.io page carries the 4.0.0 breaking-release callout; 4.0.2 fixes quadratic macro expansion so parse time is linear in input size; 4.0.3 fixes the `\atop`/`\brace`/`\brack`/`\above` round trip caught by fuzz-nightly run 52560264059; 4.1.0 fixes the `\textsc`/`\textsl` non-letter round trip caught by fuzz-nightly run 53164693151, no breaking changes). Layout rules are the 2.1.x rules;
some parse trees change (see CHANGELOG.md). Since 2.1.1, `TealBlue` uses the upstream dvipsnames CMYK value, and `data/dvipsnames.tsv` carries its LPPL
notice. Mert Köklü (justmert) contributed the TeX-checked layout corrections in
pull request 24 (3.1.0): non-big-operator limits, amsmath x-arrows,
`\overset`/`\underset` class, `\vec` as a combining accent, `\boxed`/`\fbox`
framing, rule 18a scripts on compound nuclei including framed characters,
and fraction null-delimiter spacing with `\binom`/`\genfrac` delimiters in
place of the null ones. His commits are in the history under his name.
baselogic contributed the TeX and OpenType MATH layout work in pull
request 13. His commits are in the history under his name. They cover delimiter
sizing with a physical `\delimitershortfall`, fraction width without
null-delimiter padding, radical variant slack, large-operator limits, `ssty`
script alternates, `SpaceAfterScript`, row math italic correction, AMSMath
column spacing, display-integral side scripts, and the exact-rational and egui
index overflow checks.

`MathNode::to_latex` prints a canonical form that re-parses to the same
tree. Alias spelling is not preserved: aliases print under their
canonical name (`\bm` → `\boldsymbol`, `\thinspace` → `\,`). The tree
is stable and printing is idempotent; only the source spelling
normalizes, as after TeX expansion. Plain-TeX infix fractions
(`\atop`, `\brace`, `\brack`, `\above`) print braced and infix
(`{num \atop den}`), so the round trip holds nested in braced
arguments too (fuzz-nightly catch, run 52560264059).

Three rules were corrected on top of that work. A wide hat or tilde uses the
smallest MATH variant that covers the nucleus. AMSMath rows use LaTeX's 12 pt
`\baselineskip`, plus `\jot` in `aligned`. A radical degree is placed by the
bottom of its ink.

## Credits

The 68 dvips color names in `data/dvipsnames.tsv` come from `dvipsnam.def` in
the LaTeX graphics bundle (`drivers.dtx`, `%<*dvipsnames>`). Copyright 1994
David Carlisle and Sebastian Rahtz; 1995–1999 David Carlisle; 2000–2026 The
LaTeX Project. Licensed under LPPL-1.3c or later. The table is a modified
file: a tab-separated extract, rows sorted alphabetically by name, not the
original `dvipsnam.def`. See `NOTICE`.

STIX Two Math remains under the SIL Open Font License 1.1. See `NOTICE`.

## Acknowledgments

This crate was developed with help from AI assistants by SpaceXAI, Anthropic,
OpenAI, Google, and Meta.

## License

The Rust source is MIT OR Apache-2.0. STIX Two Math remains under the SIL Open
Font License 1.1. The dvips color names in `data/dvipsnames.tsv` remain under
LPPL-1.3c or later. See `NOTICE`.
