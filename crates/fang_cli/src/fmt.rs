//! `fmt`: rewrite source files in the one standard layout (P7.6, decision F39).
//!
//! This is Viper's formatter (`lang_cli/src/fmt.rs`, which is not in a library), with `css`
//! literals and markup added. It keeps the program's line structure and comments, and normalises
//! everything else: four spaces per indentation level, one space around binary operators and after
//! commas, none inside brackets, keyword arguments written `name=value` but annotated defaults
//! written `name: T = value`, continuation lines inside brackets indented one level, at most one
//! blank line inside a block and two at the top level, no trailing whitespace, and one newline at
//! the end of the file. Strings are left exactly as written, except that markup is laid out by
//! `fmt_markup`.
//!
//! It works on its own scan of the text, because the language's lexer drops comments. As a
//! safety net, the result is lexed with the real lexer and must give the same tokens as the
//! original; otherwise the file is left alone and the problem reported as a bug.

use crate::fmt_markup;
use lang_diag::{Diagnostics, SourceMap};
use lang_syntax::token::TokenKind;

/// A piece of source text, as the formatter sees it.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Word(String),
    Str(String),
    Op(String),
    Comment(String),
    /// A line break inside brackets, which the formatter keeps.
    Break,
}

/// One logical line: its original indentation width and its pieces. Blank lines and lines with
/// only a comment are logical lines too.
struct Line {
    width: usize,
    pieces: Vec<Piece>,
    /// The number of blank lines before it.
    blank_before: usize,
}

const KEYWORDS_BEFORE_OPERAND: &[&str] = &[
    "and", "as", "assert", "case", "elif", "else", "for", "from", "if", "import", "in", "is", "lambda", "match", "not",
    "or", "return", "spawn", "while", "with", "yield", "await",
];

/// Scan `text` into logical lines. Returns `None` for text this scanner does not understand,
/// which the real lexer will then have reported anyway.
fn scan(text: &str) -> Option<Vec<Line>> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut depth: i32 = 0;
    let mut width = 0;
    let mut at_line_start = true;
    let mut blank_run = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if at_line_start {
            let start = i;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'\n' || bytes[i] == b'\r') {
                blank_run += 1;
                i += if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                continue;
            }
            width = i - start;
            at_line_start = false;
            continue;
        }
        match c {
            b' ' | b'\t' => i += 1,
            b'\r' | b'\n' => {
                i += if c == b'\r' && bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                if depth > 0 {
                    pieces.push(Piece::Break);
                    // Skip the next line's indentation; it is recomputed.
                    while i < bytes.len() && bytes[i] == b' ' {
                        i += 1;
                    }
                } else {
                    lines.push(Line { width, pieces: std::mem::take(&mut pieces), blank_before: blank_run });
                    blank_run = 0;
                    at_line_start = true;
                }
            }
            b'#' => {
                let end = text[i..].find('\n').map_or(bytes.len(), |n| i + n);
                pieces.push(Piece::Comment(text[i..end].trim_end().to_string()));
                i = end;
            }
            b'"' | b'\'' => {
                let end = string_end(bytes, i)?;
                pieces.push(Piece::Str(text[i..end].to_string()));
                i = end;
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len() {
                    let b = bytes[i];
                    let exponent_sign = (b == b'+' || b == b'-')
                        && matches!(bytes[i - 1], b'e' | b'E')
                        && !text[start..i].starts_with("0x");
                    if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || exponent_sign {
                        i += 1;
                    } else {
                        break;
                    }
                }
                pieces.push(Piece::Word(text[start..i].to_string()));
            }
            _ if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] >= 0x80) {
                    i += 1;
                }
                let word = &text[start..i];
                // A string prefix: `f"..."` or `css"..."`.
                if matches!(word.to_ascii_lowercase().as_str(), "f" | "b" | "r" | "rb" | "br" | "rf" | "fr" | "css")
                    && matches!(bytes.get(i), Some(b'"' | b'\''))
                {
                    let end = string_end(bytes, i)?;
                    pieces.push(Piece::Str(text[start..end].to_string()));
                    i = end;
                } else {
                    pieces.push(Piece::Word(word.to_string()));
                }
            }
            _ => {
                const OPERATORS: &[&str] = &[
                    "//=", "**", "//", "->", "==", "!=", "<=", ">=", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "+",
                    "-", "*", "/", "%", "&", "|", "^", "~", "<", ">", "=", "(", ")", "[", "]", "{", "}", ":", ",", ".",
                    "@", "?", ";", "\\",
                ];
                let op = OPERATORS.iter().find(|op| text[i..].starts_with(**op))?;
                match *op {
                    "(" | "[" | "{" => depth += 1,
                    ")" | "]" | "}" => depth -= 1,
                    _ => {}
                }
                pieces.push(Piece::Op(op.to_string()));
                i += op.len();
            }
        }
    }
    if !pieces.is_empty() {
        lines.push(Line { width, pieces, blank_before: blank_run });
    }
    Some(lines)
}

/// Where the string starting at `start` (at its quote) ends.
fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = bytes[start];
    let triple = bytes.get(start + 1) == Some(&quote) && bytes.get(start + 2) == Some(&quote);
    let mut i = start + if triple { 3 } else { 1 };
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => {
                if !triple {
                    return Some(i + 1);
                }
                if bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote) {
                    return Some(i + 3);
                }
                i += 1;
            }
            b'\n' if !triple => return None,
            _ => i += 1,
        }
    }
    None
}

fn is_operand_end(piece: &Piece) -> bool {
    match piece {
        Piece::Word(w) => !KEYWORDS_BEFORE_OPERAND.contains(&w.as_str()),
        Piece::Str(_) => true,
        Piece::Op(op) => matches!(op.as_str(), ")" | "]" | "}" | "?"),
        _ => false,
    }
}

/// Write one logical line's pieces with normalised spacing. `indent` is its indentation.
///
/// `markup` says whether what the line returns is markup; `width` is its indentation as written.
fn render_line(line: &Line, indent: usize, markup: bool, out: &mut String) {
    let pieces = line.pieces.as_slice();
    // Per open bracket: the bracket, and whether a `:` (an annotation) has appeared in the
    // current element, which makes a following `=` a default rather than a keyword argument.
    let mut brackets: Vec<(String, bool)> = Vec::new();
    let mut prev: Option<&Piece> = None;
    // Whether the previous piece was a unary minus, plus or `~`, or `*`/`**` before a
    // parameter or argument name.
    let mut prev_unary = false;
    let first_word = pieces.iter().find_map(|p| if let Piece::Word(w) = p { Some(w.as_str()) } else { None });
    let lambda_depth = std::cell::Cell::new(None::<usize>);
    for (index, piece) in pieces.iter().enumerate() {
        let next = pieces.get(index + 1);
        let in_square = brackets.last().is_some_and(|(b, _)| b == "[");
        let space_before = match (prev, piece) {
            (None, _) => false,
            (Some(Piece::Break), _) => false,
            (_, Piece::Break) => false,
            (_, Piece::Comment(_)) => {
                out.push_str("  ");
                false
            }
            _ if prev_unary => false,
            (Some(Piece::Op(p)), _) if matches!(p.as_str(), "(" | "[" | "{" | "." | "@") => false,
            // The `...` of `tuple[T, ...]`.
            (Some(Piece::Op(p)), Piece::Op(op)) if p == "," && op == "." => true,
            (_, Piece::Op(op)) if matches!(op.as_str(), ")" | "]" | "}" | "," | "." | "?" | ";") => false,
            (Some(Piece::Op(p)), Piece::Op(op)) if p == "." && op == "." => false,
            (_, Piece::Op(op)) if op == ":" => false,
            (Some(Piece::Op(p)), _) if p == ":" => !(in_square && lambda_depth.get().is_none()),
            (Some(prev_piece), Piece::Op(op)) if matches!(op.as_str(), "(" | "[") => !is_operand_end(prev_piece),
            (Some(Piece::Op(p)), _) if p == "=" || op_is_binary(p) => true,
            (_, Piece::Op(op)) if op == "=" || op_is_binary(op) => true,
            _ => true,
        };
        // Keyword arguments and defaults without an annotation: `f(x=1)`.
        let tight_assign = |op: &str| {
            op == "="
                && brackets.last().is_some_and(|(b, annotated)| b == "(" && !annotated)
                && first_word != Some("type")
        };
        let space_before = match piece {
            Piece::Op(op) if tight_assign(op) => false,
            _ => match prev {
                Some(Piece::Op(p)) if tight_assign(p) => false,
                _ => space_before,
            },
        };
        if space_before {
            out.push(' ');
        }
        match piece {
            Piece::Break => {
                out.push('\n');
                let closing = matches!(next, Some(Piece::Op(op)) if matches!(op.as_str(), ")" | "]" | "}"));
                let level = indent + if closing { 0 } else { 4 };
                out.push_str(&" ".repeat(level));
            }
            Piece::Str(text) if markup || markup_call(&pieces[..index]) => {
                let start = out.rfind('\n').map_or(0, |n| n + 1);
                let column = out[start..].chars().count();
                let after = pieces[index + 1..].iter().take_while(|p| **p != Piece::Break).map(|p| match p {
                    Piece::Word(w) | Piece::Op(w) => w.len(),
                    _ => 0,
                });
                // Markup in brackets is indented once more than the line.
                let inside = indent + if brackets.is_empty() { 0 } else { 4 };
                let laid_out = fmt_markup::format(text, column, line.width, inside, after.sum());
                out.push_str(laid_out.as_deref().unwrap_or(text));
            }
            Piece::Word(w) | Piece::Str(w) | Piece::Op(w) | Piece::Comment(w) => out.push_str(w),
        }
        // Track brackets and what the next piece's spacing depends on.
        prev_unary = false;
        if let Piece::Op(op) = piece {
            match op.as_str() {
                // Type parameters of a declaration, `def first[T: Ord](...)`, are not a slice.
                "[" if brackets.is_empty()
                    && matches!(first_word, Some("def" | "struct" | "enum" | "impl" | "trait")) =>
                {
                    brackets.push(("<".to_string(), false))
                }
                "(" | "[" | "{" => brackets.push((op.clone(), false)),
                ")" | "]" | "}" => {
                    brackets.pop();
                }
                "," => {
                    if let Some(top) = brackets.last_mut() {
                        top.1 = false;
                    }
                }
                ":" => {
                    if let Some(top) = brackets.last_mut() {
                        top.1 = true;
                    }
                    if lambda_depth.get() == Some(brackets.len()) {
                        lambda_depth.set(None);
                    }
                }
                "-" | "+" | "~" | "*" | "**" => {
                    // Unary when nothing that ends an operand comes before it.
                    prev_unary = !prev.is_some_and(is_operand_end);
                }
                _ => {}
            }
        }
        if let Piece::Word(w) = piece
            && w == "lambda"
        {
            lambda_depth.set(Some(brackets.len()));
        }
        prev = Some(piece);
    }
}

/// Whether what comes next is the first argument of a function that takes markup.
fn markup_call(before: &[Piece]) -> bool {
    let word = |p: &Piece| matches!(p, Piece::Word(w) if matches!(w.as_str(), "mount" | "render"));
    matches!(before, [.., name, Piece::Op(open)] if open == "(" && word(name))
}

/// For a `def`: whether it returns markup.
fn returns_markup(pieces: &[Piece]) -> bool {
    let arrow = pieces.iter().position(|p| matches!(p, Piece::Op(op) if op == "->"));
    arrow.is_some_and(|at| {
        pieces[at..].iter().any(|p| matches!(p, Piece::Word(w) if matches!(w.as_str(), "Html" | "StaticHtml")))
    })
}

fn op_is_binary(op: &str) -> bool {
    matches!(
        op,
        "+" | "-"
            | "*"
            | "/"
            | "//"
            | "%"
            | "**"
            | "<<"
            | ">>"
            | "&"
            | "|"
            | "^"
            | "<"
            | ">"
            | "<="
            | ">="
            | "=="
            | "!="
            | "->"
            | "+="
            | "-="
            | "*="
            | "/="
            | "//="
            | "%="
    )
}

/// Format a whole file. `None` if the scanner could not follow it.
pub fn format(text: &str) -> Option<String> {
    let lines = scan(text)?;
    let mut out = String::new();
    // Indentation widths of the open blocks, as written; the levels are their positions.
    let mut widths: Vec<usize> = vec![0];
    let levels: Vec<usize> = {
        let mut levels = Vec::with_capacity(lines.len());
        for line in &lines {
            let comment_only = matches!(line.pieces.as_slice(), [Piece::Comment(_)]);
            if comment_only {
                levels.push(usize::MAX);
                continue;
            }
            while line.width < *widths.last().unwrap() {
                widths.pop();
            }
            if line.width > *widths.last().unwrap() {
                widths.push(line.width);
            }
            levels.push(widths.len() - 1);
        }
        // A comment line is indented like the code line after it (or before it, at the end).
        let mut next_level = 0;
        for level in levels.iter_mut().rev() {
            if *level == usize::MAX {
                *level = next_level;
            } else {
                next_level = *level;
            }
        }
        levels
    };
    // The `def`s around the current line: their levels, and whether they return markup.
    let mut defs: Vec<(usize, bool)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let level = levels[index];
        if !matches!(line.pieces.as_slice(), [Piece::Comment(_)]) {
            while defs.last().is_some_and(|(at, _)| *at >= level) {
                defs.pop();
            }
        }
        let first = line.pieces.iter().find_map(|p| if let Piece::Word(w) = p { Some(w.as_str()) } else { None });
        if first == Some("def") {
            defs.push((level, returns_markup(&line.pieces)));
        }
        let markup = first == Some("return") && defs.last().is_some_and(|(_, markup)| *markup);
        if index > 0 && line.blank_before > 0 {
            let most = if level == 0 { 2 } else { 1 };
            out.push_str(&"\n".repeat(line.blank_before.min(most)));
        }
        let indent = level * 4;
        out.push_str(&" ".repeat(indent));
        render_line(line, indent, markup, &mut out);
        out.push('\n');
    }
    Some(out)
}

/// The tokens of `text` as comparable strings, for checking that formatting changed nothing.
pub fn token_fingerprint(text: &str) -> Option<Vec<String>> {
    let mut sources = SourceMap::default();
    let file = sources.add("<fmt>", text.to_string());
    let mut diags = Diagnostics::default();
    let tokens = lang_syntax::lex_with_lambda_holes(file, text, &mut diags);
    if diags.has_errors() {
        return None;
    }
    Some(
        tokens
            .iter()
            .map(|t| match &t.kind {
                // F-string pieces record their offsets; compare their text instead.
                TokenKind::FString(_) => {
                    format!("f:{}", fmt_markup::meaning(&text[t.span.lo as usize..t.span.hi as usize]))
                }
                kind => format!("{kind:?}"),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::format;

    fn check(input: &str, expected: &str) {
        assert_eq!(format(input).unwrap(), expected);
        assert_eq!(format(expected).unwrap(), expected, "formatting is not idempotent");
    }

    #[test]
    fn spacing() {
        check(
            "def f( x:int=1,*,y : str='a' )->int:\n  return x+y*-2\n",
            "def f(x: int = 1, *, y: str = 'a') -> int:\n    return x + y * -2\n",
        );
        check("print(a[1:2],g(k=3), {'a':1})\n", "print(a[1:2], g(k=3), {'a': 1})\n");
        check("x=lambda a,b:a+b\n", "x = lambda a, b: a + b\n");
        check("xs: tuple[int,...] = (1,2)\n", "xs: tuple[int, ...] = (1, 2)\n");
        check(
            "def first[T:Ord](xs:list[T])->T:\n    return xs[0:1][0]\n",
            "def first[T: Ord](xs: list[T]) -> T:\n    return xs[0:1][0]\n",
        );
        check(
            "@http.get( '/a', status=201 )\ndef g()->str?:\n    pass\n",
            "@http.get('/a', status=201)\ndef g() -> str?:\n    pass\n",
        );
        check("if not x and -y>2 :\n\tpass\n".replace('\t', "    ").as_str(), "if not x and -y > 2:\n    pass\n");
    }

    #[test]
    fn one_line_blocks_stay_on_one_line() {
        check("if x>0:   return 1\nelse:return 2\n", "if x > 0: return 1\nelse: return 2\n");
        check("def f():\n  for i in xs:total+=i\n", "def f():\n    for i in xs: total += i\n");
        check("match v:\n  case 1:pass\n  case _ :print(v)\n", "match v:\n    case 1: pass\n    case _: print(v)\n");
    }

    #[test]
    fn comments_blank_lines_and_continuations() {
        check(
            "import io\n\n\n\n# about f\ndef f():\n    x = [1,\n  2,\n        ]   # trailing\n\n\n    return x\n",
            "import io\n\n\n# about f\ndef f():\n    x = [1,\n        2,\n    ]  # trailing\n\n    return x\n",
        );
    }

    #[test]
    fn css_literals_are_left_alone() {
        check("x=css\"\"\"\n p  { a:b }\n\"\"\"\n", "x = css\"\"\"\n p  { a:b }\n\"\"\"\n");
    }

    #[test]
    fn markup() {
        // What fits on its line stays there, and so does text that is not markup.
        let short = "def f() -> Html:\n    return f\"<p class=\\\"a\\\">{x}</p>\"\n";
        check(short, short);
        let long = "y".repeat(70);
        let text = format!("def f() -> str:\n    return f\"<p><b>{long}</b><i>{{x}}</i></p>\"\n");
        check(&text, &text);
        check(
            &format!("def f() -> Html:\n  return f\"<p class=\\\"a\\\"><b>{long}</b><i>{{x}}</i></p>\"\n"),
            &format!(
                "def f() -> Html:\n    return f\"\"\"\n    <p class=\"a\">\n        <b>{long}</b>\n        <i>{{x}}</i>\n    </p>\n    \"\"\"\n"
            ),
        );
        // Spaces on one line are content, and stay.
        check(
            "def f():\n    mount(f\"\"\"\n<p>\n   <b>a</b> {n} left<i>c</i>\n</p><hr/>\n\"\"\", \"#app\")\n",
            "def f():\n    mount(f\"\"\"\n        <p>\n            <b>a</b> {n} left<i>c</i>\n        </p>\n        <hr />\n        \"\"\", \"#app\")\n",
        );
        check(
            "def f() -> Html:\n    return f\"\"\"\n    <p> a <b>\n x</b> </p>\n    \"\"\"\n",
            "def f() -> Html:\n    return f\"\"\"\n    <p> a <b>\n            x\n        </b> </p>\n    \"\"\"\n",
        );
        // Attributes are wrapped together, and code that spans lines moves with its first line.
        check(
            "def f() -> Html:\n    return f\"\"\"\n  <A x = 'one' y={[1,\n      2]} hidden/>\n\"\"\"\n",
            "def f() -> Html:\n    return f\"\"\"\n    <A\n        x='one'\n        y={[1,\n            2]}\n        hidden\n    />\n    \"\"\"\n",
        );
    }
}
