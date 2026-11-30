//! `lsp`: a language server over standard input and output (P7.4).
//!
//! Adapted from Viper's `lang_cli/src/lsp.rs`, with the same parts: diagnostics as you type, hover,
//! go to definition, completion and formatting. Here it also knows markup (`lsp_markup.rs`): tags,
//! attributes, props, events and bindings.
//!
//! Each change checks the whole program the document belongs to; imported modules are read from
//! disk.

use crate::lsp_markup::{self, Place};
use crate::{fmt, is_used, loader};
use fang_names::{CLI_NAME, LANGUAGE_NAME, SHARED_EXTENSION, SOURCE_EXTENSION};
use lang_diag::{Diagnostics, FileId, Severity, SourceMap, Span, codes};
use lang_sema::{Completions, Dialect, IndexEntry, Member, MemberKind};
use lang_syntax::ast;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

// ---- positions ----------------------------------------------------------------------------

/// A byte offset as an LSP position: a zero-based line, and a column in UTF-16 code units.
fn position(text: &str, offset: usize) -> Value {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character: usize = before[line_start..].chars().map(char::len_utf16).sum();
    json!({ "line": line, "character": character })
}

/// An LSP position as a byte offset.
fn offset(text: &str, position: &Value) -> usize {
    let line = position["line"].as_u64().unwrap_or(0);
    let character = position["character"].as_u64().unwrap_or(0) as usize;
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let mut units = 0;
    for (i, c) in text[start..].char_indices() {
        if units >= character || c == '\n' {
            return start + i;
        }
        units += c.len_utf16();
    }
    text.len()
}

fn range(text: &str, span: Span) -> Value {
    json!({ "start": position(text, span.lo as usize), "end": position(text, span.hi as usize) })
}

/// The path that a `file:` URL names.
fn path_of(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let code = raw.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match code.and_then(|h| u8::from_str_radix(h, 16).ok()).filter(|_| raw[i] == b'%') {
            Some(b) => {
                bytes.push(b);
                i += 3;
            }
            None => {
                bytes.push(raw[i]);
                i += 1;
            }
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `/C:/x` on Windows.
    let path = path.strip_prefix('/').filter(|p| p.as_bytes().get(1) == Some(&b':')).unwrap_or(&path);
    Some(PathBuf::from(path))
}

// ---- analysis -------------------------------------------------------------------------

/// The result of checking one document's program.
struct Analysis {
    sources: SourceMap,
    diagnostics: Diagnostics,
    index: Vec<IndexEntry>,
    completions: Completions,
    modules: Vec<loader::LoadedModule>,
    route_imports: Vec<Span>,
}

const MAIN_FILE: FileId = FileId(0);

/// The folder that a file's imports are relative to: the nearest around it in which they are
/// found, since a document may be a module of a program (`pages/list`) rather than its main file.
fn import_root(path: &Path, module: &ast::Module) -> PathBuf {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let paths = module.items.iter().filter_map(|item| match item {
        ast::Item::Import(i) => Some(i.path.iter().map(|p| p.name.as_str()).collect::<PathBuf>()),
        _ => None,
    });
    let found = |dir: &Path, import: &Path| {
        [SOURCE_EXTENSION, SHARED_EXTENSION].iter().any(|e| dir.join(import).with_extension(e).is_file())
    };
    let own: Vec<PathBuf> = paths.filter(|p| parent.ancestors().take(6).any(|dir| found(dir, p))).collect();
    let root = parent.ancestors().take(6).find(|dir| own.iter().all(|p| found(dir, p)));
    root.map(Path::to_path_buf).unwrap_or(parent)
}

/// `complete`: also what only the compiler checks after the types, for diagnostics.
fn analyze(path: &Path, text: &str, complete: bool) -> Analysis {
    let mut sources = SourceMap::default();
    let mut diagnostics = Diagnostics::default();
    let file = sources.add(path.display().to_string(), text.to_string());
    let tokens = lang_syntax::lex_with_lambda_holes(file, text, &mut diagnostics);
    let module = loader::parse(&tokens, &mut diagnostics);
    let name = path.file_stem().map_or("main".into(), |s| s.to_string_lossy().into_owned());
    let root = import_root(path, &module);
    let name = match path.parent().and_then(|p| p.strip_prefix(&root).ok()) {
        Some(inner) => inner.iter().map(|p| format!("{}.", p.to_string_lossy())).collect::<String>() + &name,
        None => name,
    };
    let has_main =
        |m: &ast::Module| m.items.iter().any(|i| matches!(i, ast::Item::Function(f) if f.name.name == "main"));
    let is_program = has_main(&module);
    let loader::Loaded { modules, stylesheets, route_imports } =
        loader::load(&root, name, module, &mut sources, &mut diagnostics);
    let inputs: Vec<lang_sema::ModuleInput> = modules
        .iter()
        .map(|m| lang_sema::ModuleInput { name: m.name.clone(), ast: &m.ast, stdlib: m.stdlib })
        .collect();
    let (index, completions) = match diagnostics.has_errors() {
        true => Default::default(),
        false => lang_sema::analyze_in(&inputs, &mut sources, &mut diagnostics, Dialect::Fang),
    };
    if complete && is_program && !diagnostics.has_errors() {
        let mut again = Diagnostics::default();
        if let Some(program) = lang_sema::check_program_in(&inputs, &mut sources, &mut again, "main", Dialect::Fang) {
            fang_codegen_js::check_render(&program, &mut diagnostics);
            fang_codegen_js::check_links(&program, &sources, &mut diagnostics);
            fang_codegen_js::styles(&program, &sources, &stylesheets, false, &mut diagnostics);
        }
    }
    Analysis { sources, diagnostics, index, completions, modules, route_imports }
}

impl Analysis {
    fn text(&self) -> &str {
        &self.sources.get(MAIN_FILE).text
    }

    /// The document's diagnostics in LSP form. A missing `main` is not reported: the file may
    /// be a module, not a program.
    fn diagnostics(&self) -> Value {
        let items = self.diagnostics.sorted().into_iter().filter(|d| {
            d.primary.span.file == MAIN_FILE
                && d.code != codes::NO_MAIN
                && !is_used(d, &self.sources, &self.route_imports)
        });
        let items = items.map(|d| {
            let mut message = d.message.clone();
            if !d.primary.message.is_empty() {
                message += &format!(" ({})", d.primary.message);
            }
            if let Some(help) = &d.help {
                message += &format!("\nhelp: {help}");
            }
            json!({
                "range": range(self.text(), d.primary.span),
                "severity": if d.severity == Severity::Error { 1 } else { 2 },
                "code": d.code,
                "source": CLI_NAME,
                "message": message,
            })
        });
        items.collect()
    }

    /// The innermost index entry covering `offset` in the document that has `what`.
    ///
    /// In a hole of markup, the entry is in the hole too: what markup is checked as has the whole
    /// f-string's span.
    fn entry_at(&self, offset: usize, what: impl Fn(&IndexEntry) -> bool) -> Option<&IndexEntry> {
        let hole = lsp_markup::hole_at(self.text(), offset).unwrap_or(0);
        self.index
            .iter()
            .filter(|e| e.span.file == MAIN_FILE && (e.span.lo as usize) <= offset && offset <= e.span.hi as usize)
            .filter(|e| e.span.lo as usize >= hole && what(e))
            .min_by_key(|e| e.span.hi - e.span.lo)
    }

    fn hover(&self, offset: usize) -> Value {
        if let Some(Place::Tag { tag, span, .. } | Place::Attribute { tag, span, .. }) =
            lsp_markup::at(self.text(), offset)
        {
            let Some(decl) = self.declaration(&tag) else { return Value::Null };
            return hover_text(&self.text_of(decl.0, decl.1), decl.2, json!(range(self.text(), span_of(span))));
        }
        if lsp_markup::in_markup(self.text(), offset) {
            return Value::Null;
        }
        let Some(entry) = self.entry_at(offset, |e| e.ty.is_some()) else { return Value::Null };
        let source = &self.text()[entry.span.lo as usize..entry.span.hi as usize];
        let ty = entry.ty.as_deref().unwrap_or("");
        let shown = if source.len() <= 60 && !source.contains('\n') { format!("{source}: {ty}") } else { ty.into() };
        hover_text(&shown, entry.doc.clone(), range(self.text(), entry.span))
    }

    /// The first line of a declaration and, for a struct, its fields.
    fn text_of(&self, name: Span, fields: &[ast::FieldDecl]) -> String {
        let file = self.sources.get(name.file);
        let (line, _) = file.line_col(name.lo as usize);
        let mut shown = file.line_text(line).trim().trim_start_matches("pub ").to_string();
        for field in fields.iter().filter(|f| f.visibility != ast::Visibility::Priv) {
            let (line, _) = file.line_col(field.name.span.lo as usize);
            shown += &format!("\n    {}", file.line_text(line).trim());
        }
        shown
    }

    /// Where the document's name `name` (`Card`, `ui.Card`) is declared: a struct or a function,
    /// in this file or in one it imports. With a struct's fields.
    fn declaration(&self, name: &str) -> Option<(Span, &[ast::FieldDecl], Option<String>)> {
        let main = &self.modules.last()?.ast;
        let find = |module: &'_ str, name: &str| {
            let module = self.modules.iter().find(|m| m.name == module)?;
            declared(&module.ast, name)
        };
        if let Some(found) = declared(main, name) {
            return Some(found);
        }
        let (qualifier, last) = match name.rsplit_once('.') {
            Some((q, l)) => (Some(q), l),
            None => (None, name),
        };
        main.items.iter().find_map(|item| {
            let ast::Item::Import(import) = item else { return None };
            let path = import.path.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(".");
            match (&import.names, qualifier) {
                (Some(names), None) => names.iter().find_map(|(n, alias)| {
                    let shown = alias.as_ref().unwrap_or(n);
                    if shown.name == last { find(&path, &n.name) } else { None }
                }),
                (None, Some(q)) => {
                    let shown = import.alias.as_ref().map_or(path.as_str(), |a| &a.name);
                    if shown == q { find(&path, last) } else { None }
                }
                _ => None,
            }
        })
    }

    /// The method that the word at `offset` names, after a receiver and a `.`. A method that is
    /// not called (`on:click={self.save}`) has no definition in the index.
    fn method(&self, offset: usize) -> Option<Span> {
        let (text, bytes) = (self.text(), self.text().as_bytes());
        let start = bytes[..offset].iter().rposition(|b| !is_word_byte(*b)).map_or(0, |i| i + 1);
        let end = offset + bytes[offset..].iter().take_while(|b| is_word_byte(**b)).count();
        let dot = start.checked_sub(1).filter(|i| bytes[*i] == b'.')?;
        let around = || text[..dot].lines().rev().find_map(|l| l.strip_prefix("impl ")).map(target_of);
        let ty = match text[..dot].strip_suffix("self") {
            Some(_) => around()?,
            None => self.entry_at(dot, |e| e.span.hi as usize == dot && e.ty.is_some())?.ty.as_deref()?,
        };
        let ty = ty.split(['[', '?']).next()?;
        let mut impls = self.modules.iter().rev().flat_map(|m| &m.ast.items).filter_map(|item| match item {
            ast::Item::Impl(i) if i.target.name == ty.rsplit('.').next().unwrap_or(ty) => Some(i),
            _ => None,
        });
        impls.find_map(|i| i.methods.iter().find(|m| m.name.name == text[start..end]).map(|m| m.name.span))
    }

    fn definition(&self, offset: usize) -> Value {
        let target = match lsp_markup::at(self.text(), offset) {
            Some(Place::Tag { tag, .. }) => self.declaration(&tag).map(|d| d.0),
            Some(Place::Attribute { tag, name, .. }) => {
                self.declaration(&tag).and_then(|d| d.1.iter().find(|f| f.name.name == name).map(|f| f.name.span))
            }
            _ => None,
        };
        let target = target.or_else(|| {
            if lsp_markup::in_markup(self.text(), offset) {
                return None;
            }
            let entry = self.entry_at(offset, |e| e.definition.is_some()).and_then(|e| e.definition);
            entry.or_else(|| self.method(offset))
        });
        let Some(target) = target else { return Value::Null };
        let file = self.sources.get(target.file);
        let path = Path::new(&file.name);
        if !path.is_file() {
            return Value::Null; // the prelude or the standard library, compiled in
        }
        json!({ "uri": crate::npm::file_url(path), "range": range(&file.text, target) })
    }
}

/// The type that the rest of an `impl` line is for: `App` in `Component for App:`.
fn target_of(line: &str) -> &str {
    let line = line.split_once(" for ").map_or(line, |(_, target)| target);
    line.split([':', '[']).next().unwrap_or(line).trim()
}

fn span_of((lo, hi): (usize, usize)) -> Span {
    Span::new(MAIN_FILE, lo, hi)
}

fn hover_text(shown: &str, doc: Option<String>, range: Value) -> Value {
    let mut value = format!("```{}\n{shown}\n```", LANGUAGE_NAME.to_lowercase());
    if let Some(doc) = doc {
        value += &format!("\n\n{doc}");
    }
    json!({ "contents": { "kind": "markdown", "value": value }, "range": range })
}

/// A module's struct or function, with its fields and docstring.
fn declared<'a>(module: &'a ast::Module, name: &str) -> Option<(Span, &'a [ast::FieldDecl], Option<String>)> {
    module.items.iter().find_map(|item| match item {
        ast::Item::Struct(s) if s.name.name == name => Some((s.name.span, &s.fields[..], None)),
        ast::Item::Function(f) if f.name.name == name => Some((f.name.span, &[][..], doc_of(&f.body))),
        _ => None,
    })
}

fn doc_of(body: &[ast::Stmt]) -> Option<String> {
    match &body.first()?.kind {
        ast::StmtKind::Expr(ast::Expr { kind: ast::ExprKind::Str(text), .. }) => Some(text.trim().to_string()),
        _ => None,
    }
}

// ---- completion -----------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "and", "as", "assert", "break", "case", "const", "continue", "def", "del", "elif", "else", "enum", "False", "for",
    "from", "if", "impl", "import", "in", "is", "lambda", "match", "None", "not", "or", "pass", "priv", "pub",
    "return", "self", "spawn", "struct", "trait", "True", "while", "with",
];

/// The language server's numbers for the kinds of completion items.
fn item_kind(kind: MemberKind) -> u8 {
    match kind {
        MemberKind::Method => 2,
        MemberKind::Function => 3,
        MemberKind::Field => 5,
        MemberKind::Type => 7,
        MemberKind::Module => 9,
        MemberKind::Constant => 21,
    }
}

fn item(name: &str, kind: u8, detail: &str) -> Value {
    match detail {
        "" => json!({ "label": name, "kind": kind }),
        _ => json!({ "label": name, "kind": kind, "detail": detail }),
    }
}

fn member(m: &Member) -> Value {
    item(&m.name, item_kind(m.kind), &m.detail)
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Which built-in type's methods a type shown as `shown` has.
fn builtin_prefix(shown: &str) -> Option<&'static str> {
    Some(match shown {
        "str" => "str",
        "int" => "int",
        "float" => "float",
        "bool" => "bool",
        "Atomic" => "atomic",
        s if s.ends_with('?') => "option",
        s if s.starts_with("list[") => "list",
        s if s.starts_with("set[") => "set",
        s if s.starts_with("dict[") => "dict",
        s if s.starts_with("tuple[") && s.ends_with(", ...]") => "tuple",
        s if s.starts_with("frozendict[") => "frozendict",
        s if s.starts_with("Result[") => "result",
        s if s.starts_with("Task[") => "task",
        s if s.starts_with("Channel[") => "channel",
        s if s.starts_with("Mutex[") => "mutex",
        _ => return None,
    })
}

/// The names a function's body has bound before `offset`: its parameters, assigned variables,
/// loop variables and `with` names, found in the tokens, which are there even when the text
/// does not parse.
fn locals_before(text: &str, offset: usize) -> Vec<String> {
    use lang_syntax::token::TokenKind as T;
    let mut diags = Diagnostics::default();
    let tokens = lang_syntax::lex_with_lambda_holes(MAIN_FILE, text, &mut diags);
    let before: Vec<&lang_syntax::token::Token> = tokens.iter().filter(|t| (t.span.hi as usize) <= offset).collect();
    // The enclosing function: from the last `def` that starts a line.
    let start = before
        .iter()
        .rposition(|t| t.kind == T::Def && (t.span.lo == 0 || text.as_bytes()[t.span.lo as usize - 1] != b'.'))
        .unwrap_or(0);
    let tokens = &before[start..];
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    };
    let mut depth = 0i32;
    let mut in_header = false;
    let mut loop_target = false;
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            T::Def => in_header = true,
            T::LParen | T::LBracket | T::LBrace => depth += 1,
            T::RParen | T::RBracket | T::RBrace => {
                depth -= 1;
                if depth <= 0 && in_header && token.kind == T::RParen {
                    in_header = false;
                }
            }
            T::For => loop_target = true,
            T::In => loop_target = false,
            T::Name(name) => {
                let next = tokens.get(i + 1).map(|t| &t.kind);
                let previous = i.checked_sub(1).map(|p| &tokens[p].kind);
                let binds =
                    (in_header && depth == 1 && matches!(next, Some(T::Colon | T::Assign | T::Comma | T::RParen)))
                        || (depth == 0 && matches!(next, Some(T::Assign)))
                        || (depth == 0
                            && matches!(next, Some(T::Colon))
                            && matches!(previous, Some(T::Newline | T::Indent | T::Dedent) | None))
                        || loop_target
                        || matches!(previous, Some(T::As));
                if binds && name != "self" {
                    add(name);
                }
            }
            _ => {}
        }
    }
    names
}

/// The components a document can use, as tags: structs with `render`, and functions that give
/// markup. With `module.` before those of imported modules.
fn components(analysis: &Analysis) -> Vec<Value> {
    let is_component = |m: &Member| {
        m.name.starts_with(|c: char| c.is_ascii_uppercase())
            && match m.kind {
                MemberKind::Type => {
                    let methods = analysis.completions.by_type.get(&m.name);
                    methods.is_some_and(|all| all.iter().any(|m| m.name == "render" && m.detail.contains("Component")))
                        || m.name == "ErrorBoundary"
                }
                MemberKind::Function => m.detail.ends_with("-> Html") || m.detail.ends_with("-> StaticHtml"),
                _ => false,
            }
    };
    analysis.completions.scope.iter().filter(|m| is_component(m)).map(|m| item(&m.name, 7, &m.detail)).collect()
}

/// What markup can have at a place in it.
fn complete_markup(path: &Path, text: &str, place: &Place) -> Vec<Value> {
    let names = lang_sema::html_names();
    let start = match place {
        Place::Tag { span, .. } | Place::Attribute { span, .. } => span.0,
        Place::Close { .. } | Place::Other => 0,
    };
    // The text without what is being typed, which usually parses.
    let analysis = || {
        let end = match place {
            Place::Tag { span, .. } | Place::Attribute { span, .. } => span.1,
            _ => start,
        };
        let whole = analyze(path, text, false);
        match whole.diagnostics.has_errors() && whole.completions.scope.is_empty() {
            true => analyze(path, &format!("{}{}", &text[..start], &text[end..]), false),
            false => whole,
        }
    };
    match place {
        Place::Other => Vec::new(),
        Place::Close { open } => open.iter().map(|tag| item(tag, 10, "")).collect(),
        Place::Tag { .. } => {
            let elements = names.elements.keys().chain(&names.foreign).map(|name| item(name, 10, "element"));
            components(&analysis()).into_iter().chain(elements).collect()
        }
        Place::Attribute { tag, name, .. } if !lsp_markup::is_component(tag) => {
            let events = || names.events.iter().map(|(e, types)| (format!("on:{e}"), types.join(", ")));
            let binds: &[(&str, &str)] = match tag.as_str() {
                "input" => &[
                    ("value", "`str`, `int` or `float`"),
                    ("checked", "`bool`"),
                    ("group", "`str` or an enum"),
                    ("files", "`list[File]`"),
                ],
                "textarea" | "select" => &[("value", "`str`")],
                _ => &[],
            };
            let binds = || binds.iter().map(|(b, ty)| (format!("bind:{b}"), ty.to_string()));
            // Editors take `:` for the end of a word: after it, what follows it is completed.
            if let Some((prefix, _)) = name.split_once(':') {
                let all: Vec<(String, String)> = match prefix {
                    "on" => events().collect(),
                    "bind" => binds().collect(),
                    _ => Vec::new(),
                };
                let last = |n: &str| n.split_once(':').map_or(String::new(), |(_, n)| n.to_string());
                return all
                    .iter()
                    .map(|(n, detail)| item(&last(n), if prefix == "on" { 23 } else { 5 }, detail))
                    .collect();
            }
            let own = names.elements.get(tag.as_str()).cloned().unwrap_or_default();
            let mut items: Vec<Value> = own.iter().map(|a| item(a, 5, "attribute")).collect();
            items.extend(events().map(|(n, detail)| item(&n, 23, &detail)));
            items.extend(binds().map(|(n, detail)| item(&n, 5, &detail)));
            items.extend(
                [("key", "what an item of a list is known by"), ("ref", "a field for the element")]
                    .map(|(n, d)| item(n, 5, d)),
            );
            items.extend(
                [("class:", "a class, while a condition holds"), ("style:", "one style property")]
                    .map(|(n, d)| item(n, 5, d)),
            );
            items
        }
        Place::Attribute { tag, .. } => {
            let analysis = analysis();
            let mut items = Vec::new();
            if let Some((_, fields, _)) = analysis.declaration(tag) {
                for f in fields.iter().filter(|f| f.visibility != ast::Visibility::Priv && f.name.name != "children") {
                    let file = analysis.sources.get(f.name.span.file);
                    let (line, _) = file.line_col(f.name.span.lo as usize);
                    let detail = file.line_text(line).trim().trim_start_matches("pub ").to_string();
                    items.push(item(&f.name.name, 5, &detail));
                }
            }
            // A function's parameters are its props.
            let of = analysis.completions.scope.iter().find(|m| m.name == *tag && m.kind == MemberKind::Function);
            for param in of.iter().flat_map(|m| lsp_markup::params(&m.detail)) {
                items.push(item(param.0, 5, param.1));
            }
            items.push(item("key", 5, "what an item of a list is known by"));
            items
        }
    }
}

/// The completions at `offset` of `text`, the document at `path`. `trigger` is what was typed, if
/// that is why the editor asks.
fn complete(path: &Path, text: &str, offset: usize, trigger: Option<&str>) -> Value {
    let list = |items: Vec<Value>| json!({ "isIncomplete": false, "items": items });
    if let Some(place) = lsp_markup::at(text, offset) {
        return list(complete_markup(path, text, &place));
    }
    if matches!(trigger, Some("<" | ":" | " " | "/")) {
        return list(Vec::new());
    }
    let bytes = text.as_bytes();
    let mut start = offset;
    while start > 0 && is_word_byte(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = offset;
    while end < bytes.len() && is_word_byte(bytes[end]) {
        end += 1;
    }
    if start > 0 && bytes[start - 1] == b'.' {
        // After a dot: analyse the text without what is being typed, which usually parses, and
        // ask what type the expression before the dot has.
        let dot = start - 1;
        let repaired = format!("{}{}", &text[..dot], &text[end..]);
        let analysis = analyze(path, &repaired, false);
        let receiver = analysis
            .index
            .iter()
            .filter(|e| e.span.file == MAIN_FILE && e.span.hi as usize == dot)
            .filter(|e| e.ty.is_some())
            .max_by_key(|e| e.span.hi - e.span.lo);
        let mut word = dot;
        while word > 0 && is_word_byte(bytes[word - 1]) {
            word -= 1;
        }
        let word = &text[word..dot];
        // `bind:value={self.` has no type without a field: the `impl` around it tells.
        let around = || text[..dot].lines().rev().find_map(|l| l.strip_prefix("impl "));
        let shown = receiver.and_then(|e| e.ty.clone()).or_else(|| {
            let name = around().filter(|_| word == "self")?;
            let name = name.rsplit(" for ").next()?.trim_end_matches(':');
            Some(name.trim().to_string())
        });
        let members = shown.as_deref().and_then(|shown| {
            let completions = &analysis.completions;
            completions.by_type.get(shown).or_else(|| builtin_prefix(shown).and_then(|p| completions.builtin.get(p)))
        });
        let members = members.or_else(|| analysis.completions.modules.get(word));
        let mut items: Vec<Value> = members.into_iter().flatten().map(member).collect();
        // `self` has its private fields too.
        if word == "self"
            && let Some((_, fields, _)) = shown.as_deref().and_then(|s| analysis.declaration(s))
        {
            let private = fields.iter().filter(|f| f.visibility == ast::Visibility::Priv);
            items.extend(private.map(|f| item(&f.name.name, 5, "priv")));
        }
        return list(items);
    }
    // Elsewhere: what is in scope, and the keywords.
    let mut analysis = analyze(path, text, false);
    if analysis.completions.scope.is_empty() {
        analysis = analyze(path, &format!("{}pass{}", &text[..start], &text[end..]), false);
    }
    let mut seen: Vec<String> = Vec::new();
    let mut items = Vec::new();
    for name in locals_before(text, offset) {
        items.push(item(&name, 6, "variable"));
        seen.push(name);
    }
    for m in &analysis.completions.scope {
        if !seen.contains(&m.name) {
            items.push(member(m));
            seen.push(m.name.clone());
        }
    }
    for keyword in KEYWORDS {
        if !seen.iter().any(|n| n == keyword) {
            items.push(item(keyword, 14, ""));
        }
    }
    list(items)
}

// ---- the server -----------------------------------------------------------------------

fn read_message(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0u8; length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn send(output: &mut impl Write, message: Value) {
    let text = message.to_string();
    let _ = write!(output, "Content-Length: {}\r\n\r\n{text}", text.len());
    let _ = output.flush();
}

/// Serve until the client says `exit`. Returns the process's exit status.
pub fn serve(input: &mut impl BufRead, output: &mut impl Write) -> u8 {
    let mut documents: HashMap<String, String> = HashMap::new();
    let mut shutting_down = false;
    while let Some(message) = read_message(input) {
        let method = message["method"].as_str().unwrap_or("");
        let params = &message["params"];
        let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        let document = documents.get(&uri).zip(path_of(&uri));
        let result = match method {
            "exit" => return if shutting_down { 0 } else { 1 },
            "initialize" => json!({
                "capabilities": {
                    "textDocumentSync": 1,
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "completionProvider": { "triggerCharacters": [".", "<", ":", " ", "/"] },
                    "documentFormattingProvider": true,
                },
                "serverInfo": { "name": CLI_NAME, "version": env!("CARGO_PKG_VERSION") },
            }),
            "shutdown" => {
                shutting_down = true;
                Value::Null
            }
            "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave" => {
                let text = match method {
                    "textDocument/didOpen" => params["textDocument"]["text"].as_str(),
                    "textDocument/didChange" => {
                        params["contentChanges"].as_array().and_then(|c| c.last()).and_then(|c| c["text"].as_str())
                    }
                    _ => None,
                };
                if let Some(text) = text {
                    documents.insert(uri.clone(), text.to_string());
                }
                if let Some((text, path)) = documents.get(&uri).zip(path_of(&uri)) {
                    let diagnostics = analyze(&path, text, true).diagnostics();
                    let params = json!({ "uri": uri, "diagnostics": diagnostics });
                    let method = "textDocument/publishDiagnostics";
                    send(output, json!({ "jsonrpc": "2.0", "method": method, "params": params }));
                }
                continue;
            }
            "textDocument/didClose" => {
                documents.remove(&uri);
                continue;
            }
            "textDocument/hover" | "textDocument/definition" => document.map_or(Value::Null, |(text, path)| {
                let analysis = analyze(&path, text, false);
                let at = offset(text, &params["position"]);
                if method == "textDocument/hover" { analysis.hover(at) } else { analysis.definition(at) }
            }),
            "textDocument/completion" => document.map_or(Value::Null, |(text, path)| {
                let trigger = params["context"]["triggerCharacter"].as_str();
                complete(&path, text, offset(text, &params["position"]), trigger)
            }),
            "textDocument/formatting" => document.map_or(Value::Null, |(text, _)| match fmt::format(text) {
                Some(new) if new != *text && fmt::token_fingerprint(&new) == fmt::token_fingerprint(text) => {
                    let whole = json!({ "start": position(text, 0), "end": position(text, text.len()) });
                    json!([{ "range": whole, "newText": new }])
                }
                _ => json!([]),
            }),
            // A request this server does not handle, or a notification it does not need.
            _ => {
                if !message["id"].is_null() {
                    let error = json!({ "code": -32601, "message": format!("`{method}` is not supported") });
                    send(output, json!({ "jsonrpc": "2.0", "id": message["id"], "error": error }));
                }
                continue;
            }
        };
        send(output, json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }));
    }
    1
}
