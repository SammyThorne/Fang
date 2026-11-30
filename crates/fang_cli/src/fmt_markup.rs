//! `fmt` inside markup f-strings (P7.6, decision F39).
//!
//! Markup is laid out from its source text, so that everything but the whitespace between nodes
//! stays as written. A line is only broken where whitespace means nothing: text that spans lines
//! has each line trimmed (the JSX rule), but on one line its spaces are content.

use lang_diag::{Diagnostics, FileId, SourceMap, Span};
use lang_syntax::ast::{Expr, ExprKind, FStringPart};
use lang_syntax::token::{FPiece, TokenKind};

pub const WIDTH: usize = 100;
const INDENT: usize = 4;

/// A child of an element, as written. Text is never empty.
enum Node {
    Text(String),
    /// With its braces, and the indentation of the line that it starts on.
    Hole(String, usize),
    Element(Element),
}

struct Element {
    tag: String,
    /// As written, without the whitespace around `=`; with the indentation for a hole's lines.
    attrs: Vec<(String, usize)>,
    /// None: `<tag />`.
    children: Option<Vec<Node>>,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    /// Indentation of the line at which the text starts.
    indent: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn take(&mut self, test: impl Fn(char) -> bool) -> String {
        let rest = self.rest();
        let end = rest.find(|c| !test(c)).unwrap_or(rest.len());
        let taken = rest[..end].to_string();
        self.at += end;
        taken
    }

    fn line_indent(&self) -> usize {
        match self.text[..self.at].rfind('\n') {
            Some(start) => self.text[start + 1..].chars().take_while(|c| *c == ' ').count(),
            None => self.indent,
        }
    }

    /// `{...}` as written.
    fn hole(&mut self) -> Option<String> {
        let start = self.at;
        let mut depth = 0;
        let mut quote = None;
        let bytes = self.text.as_bytes();
        while self.at < bytes.len() {
            let b = bytes[self.at];
            match (quote, b) {
                (Some(_), b'\\') => self.at += 1,
                (Some(q), _) if b == q => quote = None,
                (Some(_), _) => {}
                (None, b'\'' | b'"') => quote = Some(b),
                (None, b'(' | b'[' | b'{') => depth += 1,
                (None, b')' | b']') => depth -= 1,
                (None, b'}') => {
                    depth -= 1;
                    if depth == 0 {
                        self.at += 1;
                        let hole = &self.text[start..self.at];
                        // A string that spans lines inside a hole is not indented again.
                        let triple = hole.contains("\"\"\"") || hole.contains("'''");
                        return (!triple).then(|| hole.to_string());
                    }
                }
                _ => {}
            }
            self.at += 1;
        }
        None
    }

    fn nodes(&mut self, open: Option<&str>) -> Option<Vec<Node>> {
        let mut nodes: Vec<Node> = Vec::new();
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return open.is_none().then_some(nodes);
            }
            if let Some(close) = rest.strip_prefix("</") {
                let end = close.find('>')?;
                if open != Some(close[..end].trim_end()) {
                    return None;
                }
                self.at += end + 3;
                return Some(nodes);
            }
            if rest.starts_with('<') {
                nodes.push(Node::Element(self.element()?));
            } else if rest.starts_with('{') && !rest.starts_with("{{") {
                let indent = self.line_indent();
                nodes.push(Node::Hole(self.hole()?, indent));
            } else {
                let mut text = String::new();
                loop {
                    let rest = self.rest();
                    let n = match rest.chars().next() {
                        None | Some('<') => break,
                        Some('{') if rest.starts_with("{{") => 2,
                        Some('{') => break,
                        // An escape can stand for a line break.
                        Some('\\') if !matches!(rest.as_bytes().get(1), Some(b'"' | b'\'')) => return None,
                        Some('\\') => 2,
                        Some('\r' | '\t') => return None,
                        Some(c) => c.len_utf8(),
                    };
                    text.push_str(&rest[..n]);
                    self.at += n;
                }
                nodes.push(Node::Text(text));
            }
        }
    }

    fn element(&mut self) -> Option<Element> {
        self.at += 1;
        let tag = self.take(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        let mut attrs = Vec::new();
        loop {
            self.take(char::is_whitespace);
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.at += 2;
                return Some(Element { tag, attrs, children: None });
            }
            if rest.starts_with('>') {
                self.at += 1;
                let children = Some(self.nodes(Some(&tag))?);
                return Some(Element { tag, attrs, children });
            }
            let mut attr = self.take(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.' | '@'));
            if attr.is_empty() {
                return None;
            }
            self.take(char::is_whitespace);
            let mut indent = 0;
            if self.peek() == Some('=') {
                self.at += 1;
                self.take(char::is_whitespace);
                attr.push('=');
                indent = self.line_indent();
                if self.peek() == Some('{') {
                    attr += &self.hole()?;
                } else {
                    attr += &self.quoted()?;
                }
            }
            attrs.push((attr, indent));
        }
    }

    /// An attribute's quoted text. The quotes can be escaped, as in `f"<p class=\"a\">"`.
    fn quoted(&mut self) -> Option<String> {
        let rest = self.rest();
        let open = if rest.starts_with('\\') { &rest[..2] } else { &rest[..rest.chars().next()?.len_utf8()] };
        if !matches!(open.trim_start_matches('\\'), "\"" | "'") {
            return None;
        }
        // What ends it is the same character, escaped or not.
        let quote = open.chars().last()?;
        let body = &rest[open.len()..];
        let end = body.find(quote)?;
        let text = &body[..end + 1];
        if text.contains('\n') || text.replace(&format!("\\{quote}"), "").contains('\\') {
            return None;
        }
        let taken = format!("{open}{text}");
        self.at += taken.len();
        Some(taken)
    }
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Text that is only a line break and indentation is not a node.
fn is_gap(node: &Node) -> bool {
    matches!(node, Node::Text(t) if t.contains('\n') && blank(t))
}

impl Element {
    fn flat_tag(&self) -> String {
        let attrs: String = self.attrs.iter().map(|(a, _)| format!(" {a}")).collect();
        format!("<{}{attrs}{}", self.tag, if self.children.is_some() { ">" } else { " />" })
    }

    /// On one line. None if it was written over several, or holds code that is.
    fn flat(&self) -> Option<String> {
        let mut out = self.flat_tag();
        if let Some(children) = &self.children {
            for child in children {
                match child {
                    Node::Text(t) | Node::Hole(t, _) => out.push_str(t),
                    Node::Element(e) => out.push_str(&e.flat()?),
                }
            }
            out += &format!("</{}>", self.tag);
        }
        (!out.contains('\n')).then_some(out)
    }
}

/// Code that spans lines moves with the line it starts on.
fn reindent(code: &str, from: usize, to: usize) -> String {
    let mut lines = code.split('\n');
    let mut out = lines.next().unwrap_or("").trim_end().to_string();
    for line in lines {
        let own = line.len() - line.trim_start().len();
        out.push('\n');
        if !blank(line) {
            out += &" ".repeat((own + to).saturating_sub(from));
            out += line.trim();
        }
    }
    out
}

struct Writer {
    out: String,
}

impl Writer {
    fn line(&mut self, indent: usize) {
        let end = self.out.trim_end_matches(' ').len();
        if self.out[..end].ends_with('\n') || end == 0 {
            self.out.truncate(end);
        } else {
            self.out.push('\n');
        }
        self.out += &" ".repeat(indent);
    }

    fn column(&self) -> usize {
        let start = self.out.rfind('\n').map_or(0, |n| n + 1);
        self.out[start..].chars().count()
    }

    fn element(&mut self, element: &Element, indent: usize, after: usize) {
        if let Some(flat) = element.flat()
            && self.column() + flat.chars().count() + after <= WIDTH
        {
            self.out += &flat;
            return;
        }
        let flat = element.flat_tag();
        if flat.contains('\n') || self.column() + flat.chars().count() > WIDTH && !element.attrs.is_empty() {
            self.out += &format!("<{}", element.tag);
            for (attr, from) in &element.attrs {
                self.line(indent + INDENT);
                self.out += &reindent(attr, *from, indent + INDENT);
            }
            self.line(indent);
            self.out += if element.children.is_some() { ">" } else { "/>" };
        } else {
            self.out += &flat;
        }
        let Some(children) = &element.children else { return };
        if children.iter().all(is_gap) {
            // Nothing inside.
        } else if breaks(children) {
            self.line(indent + INDENT);
            self.nodes(children, indent + INDENT);
            self.line(indent);
        } else {
            // A space at an edge is content: the first and last child stay at the tags.
            self.nodes(children, indent + INDENT);
        }
        self.out += &format!("</{}>", element.tag);
    }

    fn nodes(&mut self, nodes: &[Node], indent: usize) {
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 && separate(&nodes[index - 1], node) && !is_gap(node) {
                self.line(indent);
            }
            let after = match nodes.get(index + 1) {
                Some(Node::Text(t)) => t.split('\n').next().unwrap_or("").trim_end().chars().count(),
                _ => 0,
            };
            match node {
                _ if is_gap(node) => {}
                Node::Text(text) => self.text(text, indent),
                Node::Hole(code, from) => self.out += &reindent(code, *from, indent),
                Node::Element(e) => self.element(e, indent, after),
            }
        }
    }

    fn text(&mut self, text: &str, indent: usize) {
        let mut lines = text.split('\n').peekable();
        let mut first = true;
        while let Some(line) = lines.next() {
            let mut line = line;
            if !first {
                line = line.trim_start();
            }
            if lines.peek().is_some() {
                line = line.trim_end();
            }
            if !blank(line) || text.trim().is_empty() && !text.contains('\n') {
                let at_start = self.out.rsplit('\n').next().is_some_and(blank);
                if !first && !at_start {
                    self.line(indent);
                }
                self.out += line;
            }
            first = false;
        }
    }
}

/// Whether a line may and should end between two nodes.
fn separate(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Text(t), _) => t.trim_end_matches(' ').ends_with('\n'),
        (_, Node::Text(t)) => t.trim_start_matches(' ').starts_with('\n'),
        (Node::Hole(..), Node::Hole(..)) => false,
        _ => true,
    }
}

/// Whether these nodes can have lines of their own inside their element: not if there is a space
/// at an edge, which would be lost.
fn breaks(nodes: &[Node]) -> bool {
    let first = match nodes.first() {
        Some(Node::Text(t)) => !t.starts_with(' ') || t.trim_start_matches(' ').starts_with('\n'),
        _ => true,
    };
    let last = match nodes.last() {
        Some(Node::Text(t)) => !t.ends_with(' ') || t.trim_end_matches(' ').ends_with('\n'),
        _ => true,
    };
    first && last
}

/// The whole f-string `text` laid out anew, or None to leave it as it is. `column` is where it
/// starts in its new line, `line_indent` that line's indentation as it was written, `indent` the
/// indentation for the markup, and `after` the width of what follows on the line.
pub fn format(text: &str, column: usize, line_indent: usize, indent: usize, after: usize) -> Option<String> {
    let quoted = text.strip_prefix('f')?;
    let quote = if quoted.starts_with("\"\"\"") {
        "\"\"\""
    } else if quoted.starts_with("'''") {
        "'''"
    } else {
        &quoted[..1]
    };
    let body = &quoted[quote.len()..quoted.len() - quote.len()];
    if !body.trim_start().starts_with('<') || body.contains('\r') {
        return None;
    }
    if !body.contains('\n') && column + text.chars().count() + after <= WIDTH {
        return None;
    }
    let mut body = body.to_string();
    let new_quote = if quote.len() == 3 { quote } else { "\"\"\"" };
    if quote.len() == 1 {
        body = unescape(&body, quote)?;
        if body.contains("\"\"\"") {
            return None;
        }
    }
    let nodes = Reader { text: &body, at: 0, indent: line_indent }.nodes(None)?;
    if !breaks(&nodes) || !nodes.iter().any(|n| matches!(n, Node::Element(_))) {
        return None;
    }
    let mut writer = Writer { out: String::new() };
    writer.out.push('\n');
    writer.line(indent);
    writer.nodes(&nodes, indent);
    writer.line(indent);
    Some(format!("f{new_quote}{}{new_quote}", writer.out))
}

/// The text with `\"` as `"` outside holes, for an f-string that gets three quotes.
fn unescape(body: &str, quote: &str) -> Option<String> {
    let escaped = format!("\\{quote}");
    let mut reader = Reader { text: body, at: 0, indent: 0 };
    let mut out = String::new();
    while let Some(c) = reader.peek() {
        if reader.rest().starts_with("{{") {
            out += "{{";
            reader.at += 2;
        } else if c == '{' {
            out += &reader.hole()?;
        } else if reader.rest().starts_with(&escaped) {
            out += quote;
            reader.at += 2;
        } else {
            out.push(c);
            reader.at += c.len_utf8();
        }
    }
    Some(out)
}

/// What an f-string means, for checking that formatting changed nothing: its markup and its
/// holes' code, or else its text.
pub fn meaning(text: &str) -> String {
    let mut sources = SourceMap::default();
    let file = sources.add("<fmt>", text.to_string());
    let mut diags = Diagnostics::default();
    let tokens = lang_syntax::lex_with_lambda_holes(file, text, &mut diags);
    let Some(TokenKind::FString(pieces)) = tokens.first().map(|t| &t.kind) else { return text.to_string() };
    let mut holes = Vec::new();
    let span = Span::new(FileId(0), 0, 0);
    let parts: Vec<FStringPart> = pieces
        .iter()
        .map(|piece| match piece {
            FPiece::Literal(text) => FStringPart::Literal(text.clone()),
            FPiece::Code { text, spec, conversion, .. } => {
                // Where the code is in the file is not part of what it means.
                let code: String = text.split_whitespace().collect();
                holes.push((code, spec.as_ref().map(|s| s.0.clone()), *conversion));
                let expr = Expr { kind: ExprKind::Name("x".into()), span };
                FStringPart::Expr { expr, spec: None, conversion: None }
            }
        })
        .collect();
    match lang_syntax::markup::parse(&parts) {
        Ok(nodes) if !diags.has_errors() => format!("{nodes:?} {holes:?}"),
        _ => text.to_string(),
    }
}
