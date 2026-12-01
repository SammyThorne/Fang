//! Styles (P4.7): `css` literals, scoped to their file, and imported stylesheets.
//!
//! Every element that markup in a file creates gets the file's scope class (`Scopes`, used by the
//! code generator), and every selector in the file's `css` literals asks for it: `.card h2`
//! becomes `.card h2.s-1a2b3c`. `:global(...)` is left alone, and `@keyframes` names get the
//! scope as a suffix. The CSS is parsed, checked and minified by lightningcss (decision F31).

use lang_diag::{Diagnostic, Diagnostics, FileId, SourceMap, Span, codes};
use lang_sema::hir::Program;
use lightningcss::css_modules;
use lightningcss::declaration::DeclarationBlock;
use lightningcss::error::ErrorLocation;
use lightningcss::properties::Property;
use lightningcss::properties::animation::{AnimationName, AnimationNameList};
use lightningcss::rules::CssRule;
use lightningcss::rules::keyframes::KeyframesName;
use lightningcss::selector::{Combinator, Component, PseudoClass, Selector};
use lightningcss::stylesheet::{MinifyOptions, ParserOptions, PrinterOptions, StyleSheet};
use lightningcss::values::ident::CustomIdent;
use lightningcss::visit_types;
use lightningcss::visitor::{Visit, VisitTypes, Visitor};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;

/// The program's styles, minified.
#[derive(Default)]
pub struct Styles {
    /// Imported stylesheets, in the order they are imported.
    pub(crate) global: String,
    /// The CSS of each file that has `css` literals, with its scope class.
    pub(crate) scoped: Vec<(String, String)>,
    pub(crate) scopes: HashMap<FileId, String>,
}

impl Styles {
    /// The class of a file that has `css` literals.
    pub fn scope(&self, file: FileId) -> Option<&str> {
        self.scopes.get(&file).map(String::as_str)
    }
}

/// Check and compile a program's styles. `imports` are the stylesheets it imports. With `hot`, the
/// scope classes stay when the styles change, so that the code does too (P7.3).
pub fn styles(
    program: &Program,
    sources: &SourceMap,
    imports: &[FileId],
    hot: bool,
    diags: &mut Diagnostics,
) -> Styles {
    let mut out = Styles::default();
    for &file in imports {
        let text = &sources.get(file).text;
        let options = ParserOptions { filename: String::new(), ..ParserOptions::default() };
        if let Some(sheet) = parse(text, options, file, 0, diags) {
            out.global.push_str(&print(sheet, file, 0, diags));
        }
    }
    let mut files: Vec<FileId> = Vec::new();
    for sheet in &program.stylesheets {
        if !files.contains(&sheet.span.file) {
            files.push(sheet.span.file);
        }
    }
    for file in files {
        let literals: Vec<_> = program.stylesheets.iter().filter(|s| s.span.file == file).collect();
        let name = sources.get(file).name.replace('\\', "/");
        let part = if hot { &name } else { name.rsplit('/').next().unwrap_or(&name) };
        let mut hash = fnv(part, 0xcbf2_9ce4_8422_2325);
        for s in literals.iter().filter(|_| !hot) {
            hash = fnv(&s.text, hash);
        }
        let scope = format!("s-{:06x}", hash % (1 << 24));
        let literals: Vec<_> = literals.iter().map(|s| (s.text.as_str(), s.span.lo)).collect();
        let css = scoped(&literals, &scope, file, diags);
        out.scoped.push((scope.clone(), css));
        out.scopes.insert(file, scope);
    }
    out
}

/// The `css` literals of a file, each with where its text is, checked and scoped. The fuzzers call
/// this (`fuzz/`).
#[doc(hidden)]
pub fn scoped(literals: &[(&str, u32)], scope: &str, file: FileId, diags: &mut Diagnostics) -> String {
    let mut sheets = Vec::new();
    let mut keyframes = Keyframes(HashSet::new());
    for &(text, at) in literals {
        let options = ParserOptions {
            filename: String::new(),
            // Only for `:global(...)`: nothing is renamed by CSS modules.
            css_modules: Some(css_modules::Config {
                pattern: css_modules::Pattern::parse("[local]").expect("a valid pattern"),
                animation: false,
                grid: false,
                container: false,
                custom_idents: false,
                ..css_modules::Config::default()
            }),
            ..ParserOptions::default()
        };
        if let Some(mut sheet) = parse(text, options, file, at, diags) {
            let Ok(()) = sheet.visit(&mut keyframes);
            sheets.push((sheet, at));
        }
    }
    let mut css = String::new();
    for (mut sheet, at) in sheets {
        let Ok(()) = sheet.visit(&mut Scoper { scope, keyframes: &keyframes.0 });
        css.push_str(&print(sheet, file, at, diags));
    }
    css
}

/// FNV-1a: a hash that is the same in every build.
fn fnv(text: &str, start: u64) -> u64 {
    text.bytes().fold(start, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn parse<'t>(
    text: &'t str,
    options: ParserOptions<'t, 't>,
    file: FileId,
    at: u32,
    diags: &mut Diagnostics,
) -> Option<StyleSheet<'t, 't>> {
    if let Some((offset, message)) = unbalanced(text) {
        error(diags, file, at, offset, text, message);
        return None;
    }
    match StyleSheet::parse(text, options) {
        Ok(sheet) => {
            for rule in &sheet.rules.0 {
                if let CssRule::Import(import) = rule {
                    let offset = offset_of(text, import.loc.line, import.loc.column);
                    let message = "`@import` does not work here".to_string();
                    let span = span_at(file, at, offset, text);
                    diags.push(Diagnostic::error(codes::CSS_SYNTAX, message, span, "not supported").with_help(
                        "import a stylesheet with `import \"./name.css\"`, or link to it from the page's HTML",
                    ));
                    return None;
                }
            }
            Some(sheet)
        }
        Err(e) => {
            let offset = e.loc.as_ref().map_or(0, |l: &ErrorLocation| offset_of(text, l.line, l.column));
            let message = e.kind.to_string();
            error(diags, file, at, offset, text, message);
            None
        }
    }
}

fn print(mut sheet: StyleSheet, file: FileId, at: u32, diags: &mut Diagnostics) -> String {
    let printed = sheet.minify(MinifyOptions::default()).map_err(|e| e.kind.to_string()).and_then(|()| {
        sheet.to_css(PrinterOptions { minify: true, ..PrinterOptions::default() }).map_err(|e| e.kind.to_string())
    });
    match printed {
        Ok(css) => css.code,
        Err(message) => {
            error(diags, file, at, 0, "", message);
            String::new()
        }
    }
}

fn error(diags: &mut Diagnostics, file: FileId, at: u32, offset: usize, text: &str, message: String) {
    // lightningcss shows a word as `token Ident("red")`.
    let mut message = message;
    if let Some((before, word)) = message.split_once("token Ident(\"") {
        message = format!("{before}`{}`", word.trim_end_matches("\")"));
    }
    if let Some(first) = message.chars().next() {
        message.replace_range(..first.len_utf8(), &first.to_lowercase().to_string());
    }
    diags.push(Diagnostic::error(
        codes::CSS_SYNTAX,
        format!("the CSS is not valid: {message}"),
        span_at(file, at, offset, text),
        "here",
    ));
}

fn span_at(file: FileId, at: u32, offset: usize, text: &str) -> Span {
    let len = text[offset..].chars().next().filter(|c| *c != '\n').map_or(0, char::len_utf8);
    Span { file, lo: at + offset as u32, hi: at + (offset + len) as u32 }
}

/// The byte offset of a position: the line counts from 0, the column from 1, in UTF-16 units.
fn offset_of(text: &str, line: u32, column: u32) -> usize {
    let start = text.split_inclusive('\n').take(line as usize).map(str::len).sum::<usize>();
    let mut units = 1;
    for (i, c) in text[start..].char_indices() {
        if units >= column || c == '\n' {
            return start + i;
        }
        units += c.len_utf16() as u32;
    }
    text.len()
}

/// A bracket, comment or string that is not closed, or brackets inside too many others. CSS closes them at the end of the file, which
/// hides the mistake.
fn unbalanced(text: &str) -> Option<(usize, String)> {
    let b = text.as_bytes();
    let mut open: Vec<(u8, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'*') => match text[i + 2..].find("*/") {
                Some(end) => i += end + 3,
                None => return Some((i, "this comment is not closed".into())),
            },
            b'\\' => i += 1,
            q @ (b'"' | b'\'') => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if b.get(i) != Some(&q) {
                    return Some((start, "this string is not closed".into()));
                }
            }
            // An unquoted URL may hold anything up to its `)`.
            b'(' if text[..i].to_ascii_lowercase().ends_with("url")
                && !text[i + 1..].trim_start().starts_with(['"', '\'']) =>
            {
                match text[i..].find(')') {
                    Some(end) => i += end,
                    None => return Some((i, "this `(` is not closed".into())),
                }
            }
            // Reading CSS recurses into brackets, and the stack has an end.
            b'{' | b'(' | b'[' if open.len() == 100 => return Some((i, "this is nested too deeply".into())),
            c @ (b'{' | b'(' | b'[') => open.push((c, i)),
            c @ (b'}' | b')' | b']') => {
                let want = match c {
                    b'}' => b'{',
                    b')' => b'(',
                    _ => b'[',
                };
                match open.pop() {
                    Some((o, _)) if o == want => {}
                    Some((o, at)) => return Some((at, format!("this `{}` is not closed", o as char))),
                    None => return Some((i, format!("this `{}` closes nothing", c as char))),
                }
            }
            _ => {}
        }
        i += 1;
    }
    open.pop().map(|(o, at)| (at, format!("this `{}` is not closed", o as char)))
}

/// The names of a file's `@keyframes`.
struct Keyframes(HashSet<String>);

impl<'i> Visitor<'i> for Keyframes {
    type Error = Infallible;

    fn visit_types(&self) -> VisitTypes {
        visit_types!(RULES)
    }

    fn visit_rule(&mut self, rule: &mut CssRule<'i>) -> Result<(), Infallible> {
        if let CssRule::Keyframes(k) = rule {
            self.0.insert(keyframes_name(&k.name));
        }
        rule.visit_children(self)
    }
}

fn keyframes_name(name: &KeyframesName) -> String {
    match name {
        KeyframesName::Ident(i) => i.0.to_string(),
        KeyframesName::Custom(s) => s.to_string(),
    }
}

struct Scoper<'a> {
    scope: &'a str,
    keyframes: &'a HashSet<String>,
}

impl Scoper<'_> {
    fn animation(&self, name: &mut AnimationName) {
        let old = match name {
            AnimationName::Ident(i) => i.0.to_string(),
            AnimationName::String(s) => s.0.to_string(),
            AnimationName::None => return,
        };
        if self.keyframes.contains(&old) {
            *name = AnimationName::Ident(CustomIdent(format!("{old}-{}", self.scope).into()));
        }
    }

    fn names(&self, names: &mut AnimationNameList) {
        names.iter_mut().for_each(|n| self.animation(n));
    }
}

impl<'i> Visitor<'i> for Scoper<'_> {
    type Error = Infallible;

    fn visit_types(&self) -> VisitTypes {
        visit_types!(RULES | PROPERTIES | SELECTORS)
    }

    fn visit_rule(&mut self, rule: &mut CssRule<'i>) -> Result<(), Infallible> {
        if let CssRule::Keyframes(k) = rule {
            let name = format!("{}-{}", keyframes_name(&k.name), self.scope);
            k.name = KeyframesName::Ident(CustomIdent(name.into()));
        }
        rule.visit_children(self)
    }

    fn visit_declaration_block(&mut self, block: &mut DeclarationBlock<'i>) -> Result<(), Infallible> {
        block.visit_children(self)
    }

    fn visit_property(&mut self, property: &mut Property<'i>) -> Result<(), Infallible> {
        match property {
            Property::Animation(list, _) => list.iter_mut().for_each(|a| self.animation(&mut a.name)),
            Property::AnimationName(names, _) => self.names(names),
            _ => {}
        }
        property.visit_children(self)
    }

    fn visit_selector(&mut self, selector: &mut Selector<'i>) -> Result<(), Infallible> {
        scope_selector(selector, self.scope);
        Ok(())
    }
}

/// Add the scope class to the last part of a selector that is not `:global(...)`. A part with `&`
/// has the class already.
fn scope_selector(selector: &mut Selector, scope: &str) {
    // Parts, last first; each is followed by the combinator on its left.
    let mut parts: Vec<(Vec<Component>, Option<Combinator>)> = vec![(Vec::new(), None)];
    for component in selector.iter_raw_match_order() {
        if let Component::Combinator(c) = component {
            parts.last_mut().expect("a part").1 = Some(*c);
            parts.push((Vec::new(), None));
        } else {
            parts.last_mut().expect("a part").0.push(component.clone());
        }
    }
    let is_global =
        |c: &Component| matches!(c, Component::NonTSPseudoClass(p) if matches!(p, PseudoClass::Global { .. }));
    // A pseudo-element is a part of its own, which cannot hold a class.
    let mut target = None;
    for (index, (part, _)) in parts.iter().enumerate() {
        let of_pseudo_element = part.iter().any(|c| matches!(c, Component::PseudoElement(_) | Component::Part(_)));
        if of_pseudo_element || part.iter().any(is_global) {
            continue;
        }
        target = Some(index);
        break;
    }
    if let Some(index) = target {
        let part = &mut parts[index].0;
        if !part.iter().any(|c| matches!(c, Component::Nesting)) {
            // Before the pseudo-classes: `.a.s-1:hover`.
            let at = part.iter().position(|c| !is_name(c)).unwrap_or(part.len());
            part.insert(at, Component::Class(scope.to_string().into()));
        }
    }
    let mut all: Vec<Component> = Vec::new();
    for (part, combinator) in parts.into_iter().rev() {
        if let Some(c) = combinator {
            all.push(Component::Combinator(c));
        }
        all.extend(part);
    }
    *selector = Selector::from(all);
}

/// Whether a component is a name, class or attribute, rather than a pseudo-class.
fn is_name(c: &Component) -> bool {
    matches!(
        c,
        Component::ExplicitAnyNamespace
            | Component::ExplicitNoNamespace
            | Component::DefaultNamespace(_)
            | Component::Namespace(..)
            | Component::ExplicitUniversalType
            | Component::LocalName(_)
            | Component::ID(_)
            | Component::Class(_)
            | Component::AttributeInNoNamespaceExists { .. }
            | Component::AttributeInNoNamespace { .. }
            | Component::AttributeOther(_)
    )
}
