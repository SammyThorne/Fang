//! `build --emit-viper`: a file's `StaticHtml` functions as a Viper module that a server renders
//! with (P5.6, decision F44).
//!
//! What those functions use is copied as written. Only markup f-strings are rewritten, as text put
//! together with `+`, and what a hole becomes depends on its type in the checked program.

use fang_names::{CLI_NAME, LANGUAGE_NAME, SHARED_EXTENSION, SOURCE_EXTENSION};
use lang_diag::{Diagnostic, Diagnostics, FileId, SourceMap, Span, codes};
use lang_sema::hir;
use lang_sema::types::{Ty, TyKind};
use lang_syntax::ast::{self, Expr, ExprKind, FStringPart, Item, Stmt, StmtKind, TypeExpr, TypeExprKind};
use lang_syntax::markup::{self, AttrValue, Element, Node, VOID_ELEMENTS};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::path::Path;

const HELPERS: &str = include_str!("emit_viper.vi");

/// Attributes that hold an address: the `url` line of the front end's `html_data.txt`.
const URLS: &[&str] =
    &["action", "cite", "data", "formaction", "href", "itemid", "manifest", "ping", "poster", "src", "xlink:href"];

/// The value of an attribute that is present, as the checker writes it.
const PRESENT: &str = "\u{0}";

/// The Viper module for the program's main file, `file`, which is the first of `sources`.
pub fn emit(
    file: &Path,
    program: &hir::Program,
    sources: &SourceMap,
    styles: &fang_codegen_js::Styles,
    diags: &mut Diagnostics,
) -> String {
    let id = program_file();
    let src = &sources.get(id).text;
    let tokens = lang_syntax::lex_with_lambda_holes(id, src, &mut Diagnostics::default());
    let module = lang_syntax::parse_with_css(&tokens, &mut Diagnostics::default());
    let mut at = HashMap::new();
    fang_codegen_js::each_expr(program, &mut |e| {
        if e.span.file == id {
            at.entry((e.span.lo, e.span.hi)).or_insert(e);
        }
    });
    let mut emitter = Emitter {
        p: program,
        src,
        at,
        plain: HashSet::new(),
        scope: styles.scope(id),
        depth: 0,
        generic: false,
        diags,
    };
    let body = emitter.module(&module, file.parent().unwrap_or(Path::new("")));
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let (imports, items) = body;
    let mut out = format!("# Generated from {name} by `{CLI_NAME} build --emit-viper`: change that instead.\n");
    out.push_str(&imports);
    out.push_str(&helpers(&items));
    out.push_str(&items);
    out
}

/// The main file is read first.
fn program_file() -> FileId {
    FileId(0)
}

/// The helpers that `code` uses, and those that they use.
fn helpers(code: &str) -> String {
    let parts: Vec<&str> = HELPERS.split("\n\n").map(|part| part.trim_matches('\n')).collect();
    let mut used = words(code).collect::<HashSet<_>>();
    // The server uses `render`. The program may have a function of that name.
    if !code.contains("\ndef render(") && !code.contains("\npub def render(") {
        used.insert("render");
    }
    // Each helper comes after the ones it uses.
    let mut kept = Vec::new();
    for part in parts.iter().rev() {
        let own = part.contains("def _h_") || part.starts_with("pub def");
        if !own || words(part).skip_while(|w| *w != "def").nth(1).is_some_and(|n| used.contains(n)) {
            used.extend(words(part));
            kept.push(*part);
        }
    }
    kept.iter().rev().fold(String::new(), |out, part| out + "\n" + part + "\n")
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

fn literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c if c.is_control() || c == '\u{a0}' => write!(out, "\\u{{{:x}}}", c as u32).expect("a string"),
            c => out.push(c),
        }
    }
    out + "\""
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\u{a0}', "&nbsp;")
}

fn escape_attr(text: &str) -> String {
    escape(text).replace('"', "&quot;")
}

/// Text in pieces: what is known now, and expressions.
#[derive(Default)]
struct Text {
    terms: Vec<String>,
    known: String,
}

impl Text {
    fn push(&mut self, text: &str) {
        self.known.push_str(text);
    }

    fn code(&mut self, code: String) {
        self.flush();
        self.terms.push(code);
    }

    fn flush(&mut self) {
        if !self.known.is_empty() {
            self.terms.push(literal(&std::mem::take(&mut self.known)));
        }
    }

    fn done(mut self) -> String {
        self.flush();
        if self.terms.is_empty() { "\"\"".into() } else { self.terms.join(" + ") }
    }
}

struct Emitter<'a> {
    p: &'a hir::Program,
    src: &'a str,
    /// The outermost checked expression at each place in the file.
    at: HashMap<(u32, u32), &'a hir::Expr>,
    /// F-strings that are attribute values: text, not markup.
    plain: HashSet<(u32, u32)>,
    /// The class of the file's `css` literals.
    scope: Option<&'a str>,
    depth: usize,
    /// In a generic function, which is checked once for each type it is used with.
    generic: bool,
    diags: &'a mut Diagnostics,
}

impl<'a> Emitter<'a> {
    fn unsupported(&mut self, span: Span, message: &str) {
        self.diags.push(
            Diagnostic::error(codes::NOT_STATIC, message.to_string(), span, "not possible in Viper")
                .with_help("`--emit-viper` writes the `StaticHtml` functions of one file, and what they use"),
        );
    }

    /// The imports, and everything else.
    fn module(&mut self, module: &ast::Module, root: &Path) -> (String, String) {
        let line = |at: u32| self.src[..at as usize].rfind('\n').map_or(0, |i| i + 1);
        let start = |item: &Item| {
            let (annotations, ident): (&[ast::Annotation], Span) = match item {
                Item::Function(f) => (&f.annotations, f.name.span),
                Item::Struct(s) => (&s.annotations, s.name.span),
                Item::Enum(e) => (&e.annotations, e.name.span),
                Item::Trait(t) => (&[], t.name.span),
                Item::Impl(i) => (&[], i.target.span),
                Item::Const(c) => (&[], c.name.span),
                Item::Import(i) => (&[], i.span),
                Item::TypeAlias(t) => (&[], t.name.span),
            };
            line(annotations.first().map_or(ident.lo, |a| a.span.lo))
        };
        let mut starts: Vec<usize> = module.items.iter().map(start).collect();
        starts.extend(module.css_imports.iter().map(|i| line(i.span.lo)));
        starts.push(self.src.len());
        starts.sort_unstable();
        // Each item's place, without the comments before the next one.
        let place = |item: &Item| {
            let lo = start(item);
            let end = starts.iter().copied().find(|s| *s > lo).unwrap_or(self.src.len());
            let mut hi = lo;
            let mut at = lo;
            for l in self.src[lo..end].split_inclusive('\n') {
                at += l.len();
                if !l.trim().is_empty() && !l.starts_with('#') {
                    hi = at;
                }
            }
            (lo, hi)
        };
        let component = |name: &str| {
            module.items.iter().any(|i| {
                matches!(i, Item::Struct(s) if s.name.name == name && s.annotations.iter().any(|a| a.name.name == "component"))
            })
        };
        let names = |item: &Item| match item {
            Item::Function(f) if f.name.name != "main" => Some(f.name.name.clone()),
            Item::Struct(s) if !component(&s.name.name) => Some(s.name.name.clone()),
            Item::Enum(e) => Some(e.name.name.clone()),
            Item::Trait(t) => Some(t.name.name.clone()),
            Item::Impl(i) if !component(&i.target.name) => Some(i.target.name.clone()),
            Item::Const(c) if !matches!(c.value.kind, ExprKind::Css { .. }) => Some(c.name.name.clone()),
            Item::TypeAlias(t) => Some(t.name.name.clone()),
            _ => None,
        };
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        let mut taken: BTreeSet<usize> = BTreeSet::new();
        for (index, item) in module.items.iter().enumerate() {
            let gives = |f: &ast::Function| f.ret.as_ref().is_some_and(mentions_markup);
            let starts = match item {
                Item::Function(f) => gives(f),
                Item::Impl(i) => i.methods.iter().any(gives),
                _ => false,
            };
            if starts && names(item).is_some() {
                taken.insert(index);
            }
        }
        if taken.is_empty() {
            self.unsupported(module.start, "there is no function that returns `StaticHtml` in this file");
        }
        let mut seen = 0;
        while seen != taken.len() {
            seen = taken.len();
            for index in &taken {
                let (lo, hi) = place(&module.items[*index]);
                wanted.extend(words(&self.src[lo..hi]).map(str::to_string));
            }
            for (index, item) in module.items.iter().enumerate() {
                if names(item).is_some_and(|n| wanted.contains(&n)) {
                    taken.insert(index);
                }
            }
        }
        let places: Vec<(&Item, (usize, usize))> =
            taken.iter().map(|i| (&module.items[*i], place(&module.items[*i]))).collect();
        let mut items = String::new();
        for (item, (lo, hi)) in places {
            let mut edits = Vec::new();
            self.item(item, &mut edits);
            items.push('\n');
            items.push_str(&self.splice(lo, hi, edits));
            if !items.ends_with('\n') {
                items.push('\n');
            }
        }
        let used: HashSet<&str> = words(&items).collect();
        let mut imports = String::new();
        for item in &module.items {
            if let Item::Import(import) = item {
                self.import(import, &used, root, &mut imports);
            }
        }
        if !imports.is_empty() {
            imports.insert(0, '\n');
        }
        (imports, items)
    }

    fn import(&mut self, import: &ast::ImportDecl, used: &HashSet<&str>, root: &Path, out: &mut String) {
        let path: Vec<&str> = import.path.iter().map(|p| p.name.as_str()).collect();
        let own = path[0] == CLI_NAME;
        let bound = |name: &ast::Ident, alias: &Option<ast::Ident>| alias.as_ref().unwrap_or(name).name.clone();
        let names: Vec<&(ast::Ident, Option<ast::Ident>)> = import
            .names
            .iter()
            .flatten()
            .filter(|(n, a)| used.contains(bound(n, a).as_str()))
            .filter(|(n, a)| !(own && a.is_none() && path.len() == 1 && n.name == "render"))
            .collect();
        let needed = match &import.names {
            Some(_) => !names.is_empty(),
            None => used.contains(import.alias.as_ref().unwrap_or(&import.path[import.path.len() - 1]).name.as_str()),
        };
        if !needed {
            return;
        }
        if own {
            self.unsupported(
                import.span,
                &format!("a `StaticHtml` function can only use `render` of {LANGUAGE_NAME}'s modules"),
            );
            return;
        }
        let file = root.join(path.iter().collect::<std::path::PathBuf>()).with_extension(SOURCE_EXTENSION);
        if file.is_file() {
            self.unsupported(
                import.span,
                &format!("a `StaticHtml` function can only use other modules that end in `.{SHARED_EXTENSION}`"),
            );
            return;
        }
        let renamed = |name: &str, alias: &Option<ast::Ident>| match alias {
            Some(alias) => format!("{name} as {}", alias.name),
            None => name.to_string(),
        };
        let path = path.join(".");
        if import.names.is_some() {
            let names: Vec<String> = names.iter().map(|(n, a)| renamed(&n.name, a)).collect();
            writeln!(out, "from {path} import {}", names.join(", ")).expect("a string");
        } else {
            writeln!(out, "import {}", renamed(&path, &import.alias)).expect("a string");
        }
    }

    fn splice(&self, lo: usize, hi: usize, mut edits: Vec<(Span, String)>) -> String {
        edits.sort_by_key(|(span, _)| span.lo);
        let mut out = String::new();
        let mut at = lo;
        for (span, text) in edits {
            out.push_str(&self.src[at..span.lo as usize]);
            out.push_str(&text);
            at = span.hi as usize;
        }
        out + &self.src[at..hi]
    }

    // ---- What is copied ----

    fn item(&mut self, item: &Item, out: &mut Vec<(Span, String)>) {
        match item {
            Item::Function(f) => self.function(f, out),
            Item::Struct(s) => {
                for field in &s.fields {
                    self.type_(&field.ty);
                    field.default.iter().for_each(|e| self.edits(e, out));
                }
            }
            Item::Trait(t) => t.methods.iter().for_each(|f| self.function(f, out)),
            Item::Impl(i) => {
                self.generic = !i.generics.is_empty();
                i.methods.iter().for_each(|f| self.function(f, out));
                self.generic = false;
            }
            Item::Const(c) => self.edits(&c.value, out),
            Item::Enum(_) | Item::Import(_) | Item::TypeAlias(_) => {}
        }
    }

    /// `Html` is only for the browser.
    fn type_(&mut self, ty: &TypeExpr) {
        match &ty.kind {
            TypeExprKind::Named { name, args } => {
                if name == "Html" {
                    self.unsupported(ty.span, "`Html` needs the browser; a server's markup is `StaticHtml`");
                }
                args.iter().for_each(|a| self.type_(a));
            }
            TypeExprKind::Optional(inner) => self.type_(inner),
            TypeExprKind::Func { params, ret } => params.iter().chain(ret.as_deref()).for_each(|t| self.type_(t)),
            TypeExprKind::None => {}
        }
    }

    fn function(&mut self, f: &ast::Function, out: &mut Vec<(Span, String)>) {
        f.params.iter().filter_map(|p| p.ty.as_ref()).chain(&f.ret).for_each(|t| self.type_(t));
        f.params.iter().filter_map(|p| p.default.as_ref()).for_each(|e| self.edits(e, out));
        let outer = self.generic;
        self.generic |= !f.generics.is_empty();
        self.block(&f.body, out);
        self.generic = outer;
    }

    fn block(&mut self, body: &[Stmt], out: &mut Vec<(Span, String)>) {
        for stmt in body {
            match &stmt.kind {
                StmtKind::Expr(e) | StmtKind::Return(Some(e)) | StmtKind::Del(e) => self.edits(e, out),
                StmtKind::Assign { target, ty, value } => {
                    ty.iter().for_each(|t| self.type_(t));
                    self.target(target, out);
                    self.edits(value, out);
                }
                StmtKind::AugAssign { target, value, .. } => {
                    self.target(target, out);
                    self.edits(value, out);
                }
                StmtKind::If { branches, otherwise } => {
                    for (cond, body) in branches {
                        self.edits(cond, out);
                        self.block(body, out);
                    }
                    otherwise.iter().for_each(|body| self.block(body, out));
                }
                StmtKind::While { cond, body } => {
                    self.edits(cond, out);
                    self.block(body, out);
                }
                StmtKind::For { target, iter, body } => {
                    self.target(target, out);
                    self.edits(iter, out);
                    self.block(body, out);
                }
                StmtKind::Match { subject, cases } => {
                    self.edits(subject, out);
                    self.cases(cases, out);
                }
                StmtKind::Def(f) => self.function(f, out),
                StmtKind::With { value, body, .. } => {
                    self.edits(value, out);
                    self.block(body, out);
                }
                StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
            }
        }
    }

    fn cases(&mut self, cases: &[ast::Case], out: &mut Vec<(Span, String)>) {
        for case in cases {
            case.guard.iter().for_each(|e| self.edits(e, out));
            self.block(&case.body, out);
        }
    }

    fn target(&mut self, target: &ast::Target, out: &mut Vec<(Span, String)>) {
        match &target.kind {
            ast::TargetKind::Name(_) => {}
            ast::TargetKind::Attr { object, .. } => self.edits(object, out),
            ast::TargetKind::Index { object, index } => {
                self.edits(object, out);
                self.edits(index, out);
            }
            ast::TargetKind::Tuple(targets) => targets.iter().for_each(|t| self.target(t, out)),
        }
    }

    fn clauses(&mut self, clauses: &[ast::CompClause], out: &mut Vec<(Span, String)>) {
        for clause in clauses {
            self.target(&clause.target, out);
            self.edits(&clause.iter, out);
            clause.conditions.iter().for_each(|e| self.edits(e, out));
        }
    }

    /// What to change in an expression's source text.
    fn edits(&mut self, e: &Expr, out: &mut Vec<(Span, String)>) {
        let found = self.checked(e.span);
        if matches!(e.kind, ExprKind::FString(_)) && (found.is_none() || self.generic) {
            self.unsupported(e.span, "an f-string in a generic function: what its holes are differs by type");
            return;
        }
        if let ExprKind::FString(parts) = &e.kind
            && found.is_some_and(|h| self.is_markup(h.ty))
            && !self.plain.contains(&(e.span.lo, e.span.hi))
        {
            let text = self.markup(parts);
            out.push((e.span, format!("StaticHtml({text})")));
            return;
        }
        // Text where markup is expected.
        if found.is_some_and(|h| self.calls(h, "__h_text")) {
            let text = self.inner(e);
            out.push((e.span, format!("_h_text({text})")));
            return;
        }
        self.inside(e, out);
    }

    fn inside(&mut self, e: &Expr, out: &mut Vec<(Span, String)>) {
        match &e.kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Css { .. }
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Name(_)
            | ExprKind::SetPlace { .. } => {}
            ExprKind::FString(parts) => {
                for part in parts {
                    if let FStringPart::Expr { expr, .. } = part {
                        self.edits(expr, out);
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                self.edits(callee, out);
                args.iter().for_each(|a| self.edits(&a.value, out));
            }
            ExprKind::Attr { object: x, .. }
            | ExprKind::Unary { operand: x, .. }
            | ExprKind::Try(x)
            | ExprKind::Spawn(x)
            | ExprKind::Lambda { body: x, .. } => self.edits(x, out),
            ExprKind::Index { object: a, index: b } | ExprKind::Binary { lhs: a, rhs: b, .. } => {
                self.edits(a, out);
                self.edits(b, out);
            }
            ExprKind::Slice { object, start, stop } => {
                self.edits(object, out);
                start.iter().chain(stop).for_each(|e| self.edits(e, out));
            }
            ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
                items.iter().for_each(|e| self.edits(e, out));
            }
            ExprKind::Dict(entries) => {
                for (k, v) in entries {
                    self.edits(k, out);
                    self.edits(v, out);
                }
            }
            ExprKind::Match { subject, cases } => {
                self.edits(subject, out);
                self.cases(cases, out);
            }
            ExprKind::IfElse { cond, then, otherwise } => {
                self.edits(cond, out);
                self.edits(then, out);
                self.edits(otherwise, out);
            }
            ExprKind::ListComp { element, clauses } | ExprKind::SetComp { element, clauses } => {
                self.edits(element, out);
                self.clauses(clauses, out);
            }
            ExprKind::DictComp { key, value, clauses } => {
                self.edits(key, out);
                self.edits(value, out);
                self.clauses(clauses, out);
            }
        }
    }

    /// An expression's source text, rewritten, with the parentheses that make it one operand. The
    /// parentheses also let it have several lines.
    fn rewritten(&mut self, e: &Expr, change: fn(&mut Self, &Expr, &mut Vec<(Span, String)>)) -> String {
        let mut edits = Vec::new();
        change(self, e, &mut edits);
        let text = self.splice(e.span.lo as usize, e.span.hi as usize, edits);
        match e.kind {
            ExprKind::Name(_) | ExprKind::Str(_) | ExprKind::Call { .. } | ExprKind::Attr { .. } | ExprKind::Int(_)
                if !text.contains('\n') =>
            {
                text
            }
            _ => format!("({text})"),
        }
    }

    fn inner(&mut self, e: &Expr) -> String {
        self.rewritten(e, Self::inside)
    }

    // ---- What the checker found ----

    fn is_markup(&self, ty: Ty) -> bool {
        matches!(self.p.types.kind(ty), TyKind::Struct(id) if self.p.structs[id.0].name == "StaticHtml")
    }

    fn calls(&self, e: &hir::Expr, name: &str) -> bool {
        self.callee(e) == Some(name)
    }

    fn callee(&self, e: &hir::Expr) -> Option<&'a str> {
        let hir::ExprKind::Call { func, .. } = &e.kind else { return None };
        let name = self.p.functions[func.0].name.as_str();
        Some(name.split('[').next().unwrap_or(name))
    }

    /// What is at a place, without the conversions the checker put around it.
    fn checked(&self, span: Span) -> Option<&'a hir::Expr> {
        self.at.get(&(span.lo, span.hi)).map(|e| converted(e))
    }

    /// The type of a hole's value, within what the checker put around it to make markup or text of
    /// it. `STR` also for what is shown as text.
    fn value_type(&self, e: &'a hir::Expr) -> Option<Ty> {
        let e = converted(e);
        match &e.kind {
            hir::ExprKind::Call { args, .. } => match self.callee(e)? {
                "__h_node" | "__h_static" | "__h_html" | "__h_url" => self.value_type(args.first()?),
                "__h_text" => Some(Ty::STR),
                "__h_frag" => match &args.first()?.kind {
                    // A comprehension over the value, which is read first.
                    hir::ExprKind::Block { stmts, .. } => {
                        let list = stmts.iter().find_map(|s| match s {
                            hir::Stmt::Assign { value, .. } => Some(value),
                            hir::Stmt::For { source: hir::LoopSource::List(list), .. } => Some(list),
                            _ => None,
                        })?;
                        match &list.kind {
                            hir::ExprKind::Call { args, .. } if self.calls(list, "__h_some") => Some(args[0].ty),
                            _ => Some(list.ty),
                        }
                    }
                    _ => Some(e.ty),
                },
                _ => Some(e.ty),
            },
            hir::ExprKind::Builtin { op: hir::Builtin::ToStr, args } if args[0].span == e.span => {
                self.value_type(&args[0])
            }
            hir::ExprKind::IfElse { cond, then, .. } => match &converted(then).kind {
                hir::ExprKind::Str(text) if text == PRESENT => Some(cond.ty),
                _ => Some(e.ty),
            },
            _ => Some(e.ty),
        }
    }

    /// The type of a hole, reporting one that cannot be known.
    fn hole_type(&mut self, e: &Expr) -> Ty {
        let ty = self.at.get(&(e.span.lo, e.span.hi)).and_then(|h| self.value_type(h));
        ty.unwrap_or_else(|| {
            self.unsupported(e.span, "the type of this hole is not known");
            Ty::ERROR
        })
    }

    // ---- Markup ----

    /// Code for the HTML text of an f-string's markup.
    fn markup(&mut self, parts: &[FStringPart]) -> String {
        let mut text = Text::default();
        let nodes = markup::parse(parts).unwrap_or_default();
        self.nodes(&nodes, parts, &mut text);
        text.done()
    }

    fn nodes(&mut self, nodes: &[Node], parts: &[FStringPart], out: &mut Text) {
        for node in nodes {
            match node {
                Node::Text(text) => out.push(&escape(text)),
                Node::Hole(index) => self.hole(&parts[*index], out),
                Node::Element(element) if element.is_component() => self.component(element, parts, out),
                Node::Element(element) => self.element(element, parts, out),
            }
        }
    }

    /// `f"{value:spec}"`, for a hole that has more than a value.
    fn formatted(&mut self, part: &FStringPart) -> Option<String> {
        let FStringPart::Expr { expr, spec, conversion } = part else { return None };
        if spec.is_none() && conversion.is_none() {
            return None;
        }
        let value = self.rewritten(expr, Self::inside);
        let conversion = conversion.map_or(String::new(), |c| format!("!{c}"));
        let spec = spec.as_ref().map_or(String::new(), |(s, _)| format!(":{s}"));
        Some(format!("f\"\"\"{{{value}{conversion}{spec}}}\"\"\""))
    }

    fn hole(&mut self, part: &FStringPart, out: &mut Text) {
        if let Some(text) = self.formatted(part) {
            out.code(format!("_h_escape({text})"));
            return;
        }
        let FStringPart::Expr { expr, .. } = part else { return };
        if let ExprKind::FString(parts) = &expr.kind {
            let nodes = markup::parse(parts).unwrap_or_default();
            self.nodes(&nodes, parts, out);
            return;
        }
        let ty = self.hole_type(expr);
        let value = self.rewritten(expr, Self::inside);
        let shown = self.shown(ty, value, expr);
        out.code(shown);
    }

    /// Code for the HTML text of a value.
    fn shown(&mut self, ty: Ty, value: String, e: &Expr) -> String {
        let element = match self.p.types.kind(ty) {
            _ if self.is_markup(ty) => return format!("{value}.html"),
            TyKind::Dyn(_) => {
                self.unsupported(e.span, "`Html` needs the browser; a server's markup is `StaticHtml`");
                return value;
            }
            TyKind::List(elem) | TyKind::FrozenList(elem) => (*elem, value),
            TyKind::Option(elem) => (*elem, format!("_h_some({value})")),
            _ if matches!(e.kind, ExprKind::Str(_)) => return format!("_h_escape({value})"),
            _ => return format!("_h_escape(str({value}))"),
        };
        let name = format!("_h_item{}", self.depth);
        self.depth += 1;
        let shown = self.shown(element.0, name.clone(), e);
        self.depth -= 1;
        format!("\"\".join([{shown} for {name} in {}])", element.1)
    }

    /// `Price(amount=19.5).html`. It has no children: those are `Html`.
    fn component(&mut self, element: &Element, parts: &[FStringPart], out: &mut Text) {
        let mut args = Vec::new();
        for attr in element.attrs.iter().filter(|a| a.name != "key") {
            let value = match &attr.value {
                AttrValue::Present => "True".to_string(),
                AttrValue::Text(text) => literal(text),
                AttrValue::Hole(index) => match (self.formatted(&parts[*index]), &parts[*index]) {
                    (Some(text), _) => text,
                    (None, FStringPart::Expr { expr, .. }) => self.rewritten(expr, Self::edits),
                    (None, FStringPart::Literal(_)) => continue,
                },
            };
            args.push(format!("{}={value}", attr.name));
        }
        out.code(format!("{}({}).html", element.tag, args.join(", ")));
    }

    fn element(&mut self, element: &Element, parts: &[FStringPart], out: &mut Text) {
        out.push("<");
        out.push(&element.tag);
        // `class:` and `style:` add to the attribute, or to one after the others.
        let mut classes: Vec<String> = self.scope.iter().map(|s| literal(s)).collect();
        let mut styles = Vec::new();
        for attr in &element.attrs {
            if let Some(class) = attr.name.strip_prefix("class:") {
                let on = match &attr.value {
                    AttrValue::Hole(index) => self.attr_code(&parts[*index]).1,
                    _ => "True".into(),
                };
                classes.push(format!("{} if {on} else \"\"", literal(class)));
            } else if let Some(property) = attr.name.strip_prefix("style:") {
                styles.push(match &attr.value {
                    AttrValue::Hole(index) => {
                        let (_, value) = self.attr_code(&parts[*index]);
                        format!("{} + str({value})", literal(&format!("{property}: ")))
                    }
                    AttrValue::Text(text) => literal(&format!("{property}: {text}")),
                    AttrValue::Present => continue,
                });
            }
        }
        if let Some(last) = styles.last_mut() {
            last.push_str(" + \";\"");
        }
        let (has_class, has_style) = {
            let has = |name: &str| element.attrs.iter().any(|a| a.name == name);
            (has("class"), has("style"))
        };
        for attr in &element.attrs {
            if attr.name == "key" || attr.name.starts_with("class:") || attr.name.starts_with("style:") {
                continue;
            }
            let more: &[String] = match attr.name.as_str() {
                "class" => &classes,
                "style" => &styles,
                _ => &[],
            };
            self.attribute(&attr.name, &attr.value, more, parts, out);
        }
        for (name, has, more) in [("class", has_class, &classes), ("style", has_style, &styles)] {
            if has || more.is_empty() {
                continue;
            }
            if name == "class" && more.len() == 1 && self.scope.is_some() {
                let scope = self.scope.unwrap_or_default();
                out.push(&format!(" class=\"{scope}\""));
            } else {
                out.code(format!("_h_joined({}, None, {}, [{}])", literal(name), separator(name), more.join(", ")));
            }
        }
        out.push(">");
        if !VOID_ELEMENTS.contains(&element.tag.as_str()) {
            self.nodes(&element.children, parts, out);
            out.push(&format!("</{}>", element.tag));
        }
    }

    fn attribute(&mut self, name: &str, value: &AttrValue, more: &[String], parts: &[FStringPart], out: &mut Text) {
        let index = match value {
            AttrValue::Hole(index) => *index,
            AttrValue::Text(text) if more.is_empty() => return out.push(&format!(" {name}=\"{}\"", escape_attr(text))),
            AttrValue::Text(text) => {
                let code = format!(
                    "_h_joined({}, Some({}), {}, [{}])",
                    literal(name),
                    literal(text),
                    separator(name),
                    more.join(", ")
                );
                return out.code(code);
            }
            AttrValue::Present if more.is_empty() => return out.push(&format!(" {name}=\"\"")),
            AttrValue::Present => {
                return out.code(format!(
                    "_h_joined({}, Some(\"\"), {}, [{}])",
                    literal(name),
                    separator(name),
                    more.join(", ")
                ));
            }
        };
        let (ty, code) = self.attr_code(&parts[index]);
        let optional = matches!(self.p.types.kind(ty), TyKind::Option(_));
        let url = URLS.contains(&name);
        if !more.is_empty() {
            let base = match ty {
                _ if optional => code,
                Ty::BOOL => format!("(Some(\"\") if {code} else None)"),
                _ => format!("Some(str({code}))"),
            };
            out.code(format!("_h_joined({}, {base}, {}, [{}])", literal(name), separator(name), more.join(", ")));
        } else if ty == Ty::BOOL {
            out.code(format!("({} if {code} else \"\")", literal(&format!(" {name}=\"\""))));
        } else if optional {
            let code = if url { format!("_h_url_option({code})") } else { code };
            out.code(format!("_h_option({}, {code})", literal(name)));
        } else {
            out.push(&format!(" {name}=\""));
            let text = if ty == Ty::STR { code } else { format!("str({code})") };
            let text = if url { format!("_h_url({text})") } else { text };
            out.code(format!("_h_attr({text})"));
            out.push("\"");
        }
    }

    /// The type and code of a hole that is an attribute's value.
    fn attr_code(&mut self, part: &FStringPart) -> (Ty, String) {
        if let Some(text) = self.formatted(part) {
            return (Ty::STR, text);
        }
        let FStringPart::Expr { expr, .. } = part else { return (Ty::ERROR, String::new()) };
        if self.texts(expr) {
            return (Ty::STR, self.rewritten(expr, Self::inside));
        }
        let ty = self.hole_type(expr);
        (ty, self.rewritten(expr, Self::inside))
    }

    /// Whether a value is an f-string, or a choice of them: text in an attribute, not markup.
    fn texts(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::FString(_) => {
                self.plain.insert((e.span.lo, e.span.hi));
                true
            }
            ExprKind::IfElse { then, otherwise, .. } => {
                let (a, b) = (self.texts(then), self.texts(otherwise));
                a || b
            }
            _ => false,
        }
    }
}

/// An expression without the conversions put around it, which are at the same place.
fn converted(mut e: &hir::Expr) -> &hir::Expr {
    use hir::ExprKind::{Err, Ok, Some, ToDyn, Upcast};
    while let Some(inner) | Ok(inner) | Err(inner) | ToDyn { value: inner, .. } | Upcast { value: inner, .. } = &e.kind
        && inner.span == e.span
    {
        e = inner;
    }
    e
}

/// Between a `class` or `style` and what `class:` and `style:` add.
fn separator(name: &str) -> &'static str {
    if name == "style" { "\"; \"" } else { "\" \"" }
}

fn mentions_markup(ty: &TypeExpr) -> bool {
    match &ty.kind {
        TypeExprKind::Named { name, args } => name == "StaticHtml" || args.iter().any(mentions_markup),
        TypeExprKind::Optional(inner) => mentions_markup(inner),
        TypeExprKind::Func { .. } | TypeExprKind::None => false,
    }
}
