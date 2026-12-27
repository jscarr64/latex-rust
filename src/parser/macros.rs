//! User macro definitions: `\newcommand`, `\renewcommand`, `\providecommand`,
//! `\def`, `\gdef`, `\let`, `\DeclareMathOperator` (and its starred form).
//!
//! Expansion is textual, before tokenization, scoped to one `parse()` call:
//! definitions never leak into the next parse. A definition made inside a
//! brace group is local to that group (TeX grouping); `\gdef` and
//! `\global\def` are global within the input. Expansion is bounded — a
//! self-referential macro is a typed error, never a hang.
//!
//! Honest gaps, reported as `Err` rather than faked: delimited `\def`
//! parameters (`\def\foo#1,#2{...}`), `\edef`/`\xdef`/`\expandafter`, and
//! catcode tricks. Text bodies (`\text{...}`, `\operatorname{...}`, `\label`,
//! `\ref`, `\tag`) are copied verbatim: macros do not expand inside them.

use std::collections::HashMap;

use crate::error::ParseError;

/// Most macro expansions in one input before refusing.
const MAX_EXPANSIONS: usize = 10_000;
/// Largest expanded output, in bytes, before refusing.
const MAX_OUTPUT: usize = 2_000_000;

#[derive(Clone)]
struct Macro {
    nargs: usize,
    /// Default for argument 1 when it is optional (`\newcommand{\x}[1][d]{..}`).
    optional_default: Option<String>,
    body: String,
    /// Brace depth at definition; dropped when the scan leaves that depth.
    /// `usize::MAX` marks a global definition.
    scope_depth: usize,
}

/// Expand user macros in `input`, returning the rewritten source.
///
/// Inputs with no definition commands and no defined-macro uses come back
/// byte-identical.
pub(crate) fn expand_macros(input: &str) -> Result<String, ParseError> {
    let mut macros: HashMap<String, Macro> = HashMap::new();
    let mut out = String::with_capacity(input.len());
    let mut depth = 0usize;
    let mut expansions = 0usize;
    // Stack of source frames to scan, last first. Each frame is an owned
    // chunk plus a byte offset into it; scanning advances the offset
    // instead of copying the unconsumed tail (copying the tail per chunk
    // made expansion quadratic in input size). Macro expansions are
    // pushed ahead of the unconsumed remainder, so bodies rescan in place.
    let mut pending: Vec<(String, usize)> = vec![(input.to_string(), 0)];

    while let Some((cur, mut pos)) = pending.pop() {
        loop {
            if pos >= cur.len() {
                break;
            }
            let (chunk, tail) = split_first(&cur[pos..]);
            match chunk {
                Chunk::Text(text) => {
                    for ch in text.chars() {
                        match ch {
                            '{' => depth += 1,
                            '}' => {
                                depth = depth.saturating_sub(1);
                                if !macros.is_empty() {
                                    macros.retain(|_, m| {
                                        m.scope_depth == usize::MAX || m.scope_depth <= depth
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                    out.push_str(text);
                    pos = cur.len() - tail.len();
                }
                Chunk::Command(name, after) => {
                    let name = name.to_string();
                    let mut src: &str = after;
                    let expansion = handle_command(
                        &name,
                        &mut src,
                        &mut macros,
                        depth,
                        &mut out,
                        &mut expansions,
                    )?;
                    if expansion.is_none() {
                        out.push('\\');
                        out.push_str(&name);
                    }
                    pos = cur.len() - src.len();
                    if let Some(expanded) = expansion {
                        if !expanded.is_empty() {
                            pending.push((cur, pos));
                            pending.push((expanded, 0));
                            break;
                        }
                    }
                }
            }
            if out.len() > MAX_OUTPUT {
                return Err(ParseError::Malformed(
                    "macro expansion exceeds size limit".into(),
                ));
            }
        }
    }
    Ok(out)
}

enum Chunk<'a> {
    Text(&'a str),
    /// Command name (letters, or one non-letter) and the text after it.
    Command(&'a str, &'a str),
}

/// Split off the first text run or control sequence. A `\%` stays text so a
/// comment or escaped percent is never read as a command.
fn split_first(s: &str) -> (Chunk<'_>, &str) {
    let bytes = s.as_bytes();
    if bytes[0] == b'\\' && bytes.len() > 1 {
        let name_len = if bytes[1].is_ascii_alphabetic() {
            let mut n = 1;
            while n < bytes.len() && bytes[n].is_ascii_alphabetic() {
                n += 1;
            }
            n - 1
        } else {
            // Control symbol: one character (may be multi-byte).
            s[1..].chars().next().map_or(1, char::len_utf8)
        };
        let name = &s[1..1 + name_len];
        let after = &s[1 + name_len..];
        return (Chunk::Command(name, after), "");
    }
    // Text up to the next backslash (or end). A trailing lone backslash is
    // left for the tokenizer to reject.
    let mut end = 0;
    while end < bytes.len() && !(bytes[end] == b'\\' && end + 1 < bytes.len()) {
        end += 1;
    }
    if end == 0 {
        end = s.len();
    }
    (Chunk::Text(&s[..end]), &s[end..])
}

/// Commands whose braced body is literal text: copied verbatim, no expansion.
const VERBATIM_BODY: &[&str] = &[
    "text",
    "mbox",
    "operatorname",
    "label",
    "ref",
    "eqref",
    "tag",
    "textbf",
    "textit",
    "textrm",
    "textsf",
    "texttt",
    "textnormal",
    "textup",
    "textsl",
    "textsc",
    "emph",
];

/// Returns the expansion to rescan, or `None` when the command was copied
/// to `out` verbatim (or was a definition, which emits nothing).
fn handle_command(
    name: &str,
    src: &mut &str,
    macros: &mut HashMap<String, Macro>,
    depth: usize,
    out: &mut String,
    expansions: &mut usize,
) -> Result<Option<String>, ParseError> {
    match name {
        "newcommand" | "renewcommand" | "providecommand" => {
            let star = eat_star(src);
            let _ = star; // starred form only affects \par in args; same here
            let target = parse_command_name(src, name)?;
            let (nargs, optional_default) = parse_arg_spec(src, name)?;
            let body = parse_group(src, name)?;
            check_body(&body, nargs, name)?;
            let exists = macros.contains_key(&target) || is_builtin(&target);
            match name {
                "newcommand" if exists => {
                    return Err(ParseError::Malformed(format!(
                        "\\newcommand: \\{target} is already defined; use \\renewcommand"
                    )));
                }
                "renewcommand" if !exists => {
                    return Err(ParseError::Malformed(format!(
                        "\\renewcommand: \\{target} is not defined; use \\newcommand"
                    )));
                }
                "providecommand" if exists => return Ok(Some(String::new())),
                _ => {}
            }
            macros.insert(
                target,
                Macro {
                    nargs,
                    optional_default,
                    body,
                    scope_depth: depth,
                },
            );
            Ok(Some(String::new()))
        }
        "def" | "gdef" | "edef" | "xdef" => {
            if name == "edef" || name == "xdef" {
                return Err(ParseError::Unsupported(format!(
                    "\\{name} (expanded definitions) is not supported"
                )));
            }
            define_def(src, macros, if name == "gdef" { usize::MAX } else { depth })?;
            Ok(Some(String::new()))
        }
        "global" | "long" => {
            // Prefixes: \global\def, \long\def, \global\long\def, \global\let.
            let mut global = name == "global";
            loop {
                skip_ws(src);
                let Some(next) = peek_command(src) else {
                    return Err(ParseError::Malformed(format!(
                        "\\{name} must prefix \\def or \\let"
                    )));
                };
                match next.as_str() {
                    "global" => global = true,
                    "long" => {}
                    "def" | "gdef" => {
                        consume_command(src);
                        define_def(
                            src,
                            macros,
                            if global || next == "gdef" {
                                usize::MAX
                            } else {
                                depth
                            },
                        )?;
                        return Ok(Some(String::new()));
                    }
                    "let" => {
                        consume_command(src);
                        define_let(src, macros, if global { usize::MAX } else { depth })?;
                        return Ok(Some(String::new()));
                    }
                    _ => {
                        return Err(ParseError::Unsupported(format!(
                            "\\{name}\\{next} is not supported"
                        )));
                    }
                }
                consume_command(src);
            }
        }
        "let" => {
            define_let(src, macros, depth)?;
            Ok(Some(String::new()))
        }
        "DeclareMathOperator" => {
            let star = eat_star(src);
            let target = parse_command_name(src, name)?;
            let body_text = parse_group(src, name)?;
            if macros.contains_key(&target) || is_builtin(&target) {
                return Err(ParseError::Malformed(format!(
                    "\\DeclareMathOperator: \\{target} is already defined"
                )));
            }
            let body = if star {
                format!("\\operatorname*{{{body_text}}}")
            } else {
                format!("\\operatorname{{{body_text}}}")
            };
            macros.insert(
                target,
                Macro {
                    nargs: 0,
                    optional_default: None,
                    body,
                    scope_depth: depth,
                },
            );
            Ok(Some(String::new()))
        }
        "expandafter" => Err(ParseError::Unsupported(
            "\\expandafter is not supported".into(),
        )),
        _ if VERBATIM_BODY.contains(&name) => {
            // Copy the command, an optional star, and its braced body as-is.
            let saved = *src;
            out.push('\\');
            out.push_str(name);
            if eat_star(src) {
                out.push('*');
            }
            if !src.trim_start().starts_with('{') {
                // No body to protect: put the source back byte for byte
                // (the star/space handling above must not eat the space
                // in `\text x` and fuse it into `\textx`).
                if out.ends_with('*') {
                    out.pop();
                }
                *src = saved;
                return Ok(Some(String::new()));
            }
            if src.trim_start().starts_with('{') {
                match parse_group(src, name) {
                    Ok(body) => {
                        out.push('{');
                        out.push_str(&body);
                        out.push('}');
                    }
                    Err(_) => {
                        // Unclosed body: hand the source to the parser
                        // untouched so its error stays the canonical one.
                        if out.ends_with('*') {
                            out.pop();
                        }
                        *src = saved;
                    }
                }
            }
            // No braced body: leave src untouched, so `\text x` keeps its
            // space and the parser reports the missing group, not `\textx`.
            Ok(Some(String::new()))
        }
        _ => {
            let Some(m) = macros.get(name).cloned() else {
                return Ok(None);
            };
            *expansions += 1;
            if *expansions > MAX_EXPANSIONS {
                return Err(ParseError::Malformed(format!(
                    "macro expansion limit exceeded at \\{name} (recursive macro?)"
                )));
            }
            let mut args: Vec<String> = Vec::new();
            for i in 0..m.nargs {
                if i == 0 {
                    if let Some(default) = &m.optional_default {
                        skip_ws(src);
                        if src.starts_with('[') {
                            args.push(parse_bracket(src, name)?);
                        } else {
                            args.push(default.clone());
                        }
                        continue;
                    }
                }
                args.push(parse_arg(src, name)?);
            }
            Ok(Some(substitute(&m.body, &args)))
        }
    }
}

fn define_def(
    src: &mut &str,
    macros: &mut HashMap<String, Macro>,
    scope_depth: usize,
) -> Result<(), ParseError> {
    skip_ws(src);
    let target = parse_command_name(src, "def")?;
    // Parameter text up to the body group: only #1..#9 in order is supported.
    let mut nargs = 0usize;
    loop {
        skip_ws(src);
        if src.starts_with('{') {
            break;
        }
        if let Some(rest) = src.strip_prefix('#') {
            let digit = rest.chars().next().ok_or_else(|| {
                ParseError::Malformed("\\def: dangling # in parameter text".into())
            })?;
            let n = digit.to_digit(10).ok_or_else(|| {
                ParseError::Unsupported("\\def: delimited parameters are not supported".into())
            })? as usize;
            if n != nargs + 1 || n == 0 {
                return Err(ParseError::Malformed(format!(
                    "\\def: parameters must be #1.. in order, got #{n}"
                )));
            }
            nargs = n;
            *src = &rest[digit.len_utf8()..];
        } else if src.is_empty() {
            return Err(ParseError::Malformed("\\def: missing body".into()));
        } else {
            return Err(ParseError::Unsupported(
                "\\def: delimited parameters are not supported".into(),
            ));
        }
    }
    let body = parse_group(src, "def")?;
    check_body(&body, nargs, "def")?;
    macros.insert(
        target,
        Macro {
            nargs,
            optional_default: None,
            body,
            scope_depth,
        },
    );
    Ok(())
}

fn define_let(
    src: &mut &str,
    macros: &mut HashMap<String, Macro>,
    scope_depth: usize,
) -> Result<(), ParseError> {
    skip_ws(src);
    let target = parse_command_name(src, "let")?;
    skip_ws(src);
    if let Some(rest) = src.strip_prefix('=') {
        *src = rest;
        skip_ws(src);
    }
    let source = parse_command_name(src, "let")?;
    // Snapshot semantics: copy a user macro; alias a builtin by name.
    let m = if let Some(existing) = macros.get(&source) {
        let mut copy = existing.clone();
        copy.scope_depth = scope_depth;
        copy
    } else {
        Macro {
            nargs: 0,
            optional_default: None,
            body: format!("\\{source}"),
            scope_depth,
        }
    };
    macros.insert(target, m);
    Ok(())
}

/// Is `name` a command the parser already knows? Used only for the
/// `\newcommand` already-defined check; unknown names may be defined freely.
fn is_builtin(name: &str) -> bool {
    crate::symbols::lookup(name).is_some()
        || matches!(
            name,
            "frac"
                | "dfrac"
                | "tfrac"
                | "binom"
                | "dbinom"
                | "tbinom"
                | "genfrac"
                | "sqrt"
                | "left"
                | "right"
                | "begin"
                | "end"
                | "text"
                | "operatorname"
                | "sum"
                | "prod"
                | "int"
                | "lim"
                | "sin"
                | "cos"
                | "tan"
                | "log"
                | "ln"
                | "exp"
                | "max"
                | "min"
                | "sup"
                | "inf"
                | "det"
                | "ker"
                | "dim"
                | "gcd"
                | "Pr"
                | "arg"
                | "color"
                | "textcolor"
                | "colorbox"
                | "fcolorbox"
                | "definecolor"
                | "phantom"
                | "boxed"
                | "overline"
                | "underline"
                | "hat"
                | "bar"
                | "vec"
                | "dot"
                | "ddot"
                | "tilde"
                | "mathbf"
                | "mathrm"
                | "mathit"
                | "mathbb"
                | "mathcal"
                | "mathfrak"
                | "mathscr"
                | "mathsf"
                | "mathtt"
                | "boldsymbol"
                | "pmb"
                | "quad"
                | "qquad"
                | "hspace"
                | "overset"
                | "underset"
                | "stackrel"
                | "substack"
                | "tag"
                | "label"
                | "ref"
                | "nonumber"
                | "notag"
                | "intertext"
                | "hline"
                | "bra"
                | "ket"
                | "braket"
                | "Bra"
                | "Ket"
                | "Braket"
                | "limits"
                | "nolimits"
                | "displaystyle"
                | "textstyle"
                | "scriptstyle"
                | "scriptscriptstyle"
        )
}

fn skip_ws(src: &mut &str) {
    *src = src.trim_start();
}

fn eat_star(src: &mut &str) -> bool {
    skip_ws(src);
    if let Some(rest) = src.strip_prefix('*') {
        *src = rest;
        true
    } else {
        false
    }
}

/// Read `{\foo}` or a bare `\foo` as a definition target.
fn parse_command_name(src: &mut &str, ctx: &str) -> Result<String, ParseError> {
    skip_ws(src);
    if src.starts_with('{') {
        let inner = parse_group(src, ctx)?;
        let inner = inner.trim();
        let name = inner.strip_prefix('\\').ok_or_else(|| {
            ParseError::Malformed(format!("\\{ctx}: expected a command name, got {{{inner}}}"))
        })?;
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(ParseError::Malformed(format!(
                "\\{ctx}: \\{name} is not a definable command name"
            )));
        }
        return Ok(name.to_string());
    }
    if let Some(rest) = src.strip_prefix('\\') {
        let n = rest
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .map(char::len_utf8)
            .sum::<usize>();
        if n == 0 {
            return Err(ParseError::Malformed(format!(
                "\\{ctx}: expected a command name"
            )));
        }
        let name = rest[..n].to_string();
        *src = &rest[n..];
        return Ok(name);
    }
    Err(ParseError::Malformed(format!(
        "\\{ctx}: expected a command name"
    )))
}

/// `[n]` and optional `[default]` after `\newcommand{\foo}`.
fn parse_arg_spec(src: &mut &str, ctx: &str) -> Result<(usize, Option<String>), ParseError> {
    skip_ws(src);
    if !src.starts_with('[') {
        return Ok((0, None));
    }
    let spec = parse_bracket(src, ctx)?;
    let nargs: usize = spec
        .trim()
        .parse()
        .map_err(|_| ParseError::Malformed(format!("\\{ctx}: bad argument count [{spec}]")))?;
    if nargs > 9 {
        return Err(ParseError::Malformed(format!(
            "\\{ctx}: at most 9 arguments, got {nargs}"
        )));
    }
    skip_ws(src);
    let default = if nargs > 0 && src.starts_with('[') {
        Some(parse_bracket(src, ctx)?)
    } else {
        None
    };
    Ok((nargs, default))
}

/// Balanced `{...}` group; returns the inner text. `\{`/`\}` do not count.
fn parse_group(src: &mut &str, ctx: &str) -> Result<String, ParseError> {
    skip_ws(src);
    if !src.starts_with('{') {
        return Err(ParseError::Malformed(format!(
            "\\{ctx}: expected '{{' group"
        )));
    }
    let mut depth = 0usize;
    let mut prev_backslash = false;
    for (i, ch) in src.char_indices() {
        match ch {
            '{' if !prev_backslash => depth += 1,
            '}' if !prev_backslash => {
                depth -= 1;
                if depth == 0 {
                    let inner = src[1..i].to_string();
                    *src = &src[i + 1..];
                    return Ok(inner);
                }
            }
            _ => {}
        }
        prev_backslash = ch == '\\' && !prev_backslash;
    }
    Err(ParseError::Malformed(format!("\\{ctx}: unclosed group")))
}

/// Balanced `[...]`; braces inside shield brackets.
fn parse_bracket(src: &mut &str, ctx: &str) -> Result<String, ParseError> {
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut prev_backslash = false;
    for (i, ch) in src.char_indices() {
        match ch {
            '{' if !prev_backslash => brace_depth += 1,
            '}' if !prev_backslash => brace_depth = brace_depth.saturating_sub(1),
            '[' if !prev_backslash && brace_depth == 0 => bracket_depth += 1,
            ']' if !prev_backslash && brace_depth == 0 => {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    let inner = src[1..i].to_string();
                    *src = &src[i + 1..];
                    return Ok(inner);
                }
            }
            _ => {}
        }
        prev_backslash = ch == '\\' && !prev_backslash;
    }
    Err(ParseError::Malformed(format!("\\{ctx}: unclosed '['")))
}

/// One macro argument: a braced group (braces stripped) or a single token
/// (control sequence or one character).
fn parse_arg(src: &mut &str, name: &str) -> Result<String, ParseError> {
    skip_ws(src);
    if src.is_empty() {
        return Err(ParseError::Malformed(format!("\\{name}: missing argument")));
    }
    if src.starts_with('{') {
        return parse_group(src, name);
    }
    if let Some(rest) = src.strip_prefix('\\') {
        let n = if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            rest.chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .map(char::len_utf8)
                .sum()
        } else {
            rest.chars().next().map_or(0, char::len_utf8)
        };
        if n == 0 {
            return Err(ParseError::Malformed(format!("\\{name}: missing argument")));
        }
        let arg = src[..1 + n].to_string();
        *src = &src[1 + n..];
        return Ok(arg);
    }
    let ch = src.chars().next().expect("non-empty checked");
    let arg = ch.to_string();
    *src = &src[ch.len_utf8()..];
    Ok(arg)
}

fn check_body(body: &str, nargs: usize, ctx: &str) -> Result<(), ParseError> {
    let mut chars = body.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '#' {
            match chars.next() {
                Some('#') => {}
                Some(d) if d.is_ascii_digit() => {
                    let n = d.to_digit(10).expect("digit") as usize;
                    if n == 0 || n > nargs {
                        return Err(ParseError::Malformed(format!(
                            "\\{ctx}: body uses #{n} but only {nargs} argument(s) declared"
                        )));
                    }
                }
                _ => {
                    return Err(ParseError::Malformed(format!(
                        "\\{ctx}: stray # in macro body (use ## for a literal #)"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn substitute(body: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '#' {
            match chars.next() {
                Some('#') => out.push('#'),
                Some(d) if d.is_ascii_digit() => {
                    let n = d.to_digit(10).expect("digit") as usize;
                    if let Some(arg) = args.get(n - 1) {
                        out.push_str(arg);
                    }
                }
                other => {
                    out.push('#');
                    if let Some(c) = other {
                        out.push(c);
                    }
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn peek_command(src: &str) -> Option<String> {
    let rest = src.strip_prefix('\\')?;
    let n: usize = rest
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .map(char::len_utf8)
        .sum();
    if n == 0 {
        None
    } else {
        Some(rest[..n].to_string())
    }
}

fn consume_command(src: &mut &str) {
    if let Some(name) = peek_command(src) {
        *src = &src[1 + name.len()..];
    }
}
