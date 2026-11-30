//! Finding, reading and parsing the modules a program imports.
//!
//! Adapted from Viper's `lang_cli/src/loader.rs`. `import a.b` names `a/b.<ext>` under the
//! directory of the program's main file, trying the language's own extension first and then
//! Viper's (decision F3: shared `.vi` modules), and failing both, the standard library module
//! `a.b`. Modules are loaded depth-first; an import back into a module still being loaded is a
//! cycle, which is an error.

use fang_names::{SHARED_EXTENSION, SOURCE_EXTENSION};
use lang_diag::{Diagnostic, Diagnostics, FileId, SourceMap, Span, codes};
use lang_syntax::ast;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The language's own standard library modules (`stdlib/` in this repository), found before
/// Viper's.
const STDLIB: &[(&str, &str)] = &[
    ("fang", include_str!("../../../stdlib/fang.lang")),
    ("fang.router", include_str!("../../../stdlib/fang/router.lang")),
    ("fang.api", include_str!("../../../stdlib/fang/api.lang")),
    ("fang.dom", include_str!("../../../stdlib/fang/dom.lang")),
    ("fang.testing", include_str!("../../../stdlib/fang/testing.lang")),
    ("http", include_str!("../../../stdlib/http.lang")),
];

/// Viper's standard library modules that only servers have (`docs/stdlib-map.md`).
const SERVER_ONLY: &[&str] = &[
    "crypto", "template", "io", "os", "config", "postgres", "sqlite", "redis", "migrate", "jobs", "auth", "metrics",
    "trace",
];

fn stdlib_source(name: &str) -> Option<(String, &'static str)> {
    if let Some((_, source)) = STDLIB.iter().find(|(n, _)| *n == name) {
        return Some((format!("<stdlib>/{name}.lang"), source));
    }
    lang_sema::stdlib::source(name).map(|source| (lang_sema::stdlib::display_name(name), source))
}

/// `from a import b` where `b` is a module `a.b` rather than something `a` declares: it becomes
/// `import a.b as b`. Only for this language's own standard library (`from fang import router`).
fn split_submodules(module: &mut ast::Module) {
    let mut items = Vec::with_capacity(module.items.len());
    for item in std::mem::take(&mut module.items) {
        let ast::Item::Import(mut import) = item else {
            items.push(item);
            continue;
        };
        let parent: String = import.path.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(".");
        if let Some(names) = import.names.take() {
            let (modules, names): (Vec<_>, Vec<_>) =
                names.into_iter().partition(|(n, _)| STDLIB.iter().any(|(m, _)| *m == format!("{parent}.{}", n.name)));
            for (name, alias) in modules {
                let mut path = import.path.clone();
                path.push(name.clone());
                let alias = Some(alias.unwrap_or(name));
                items.push(ast::Item::Import(ast::ImportDecl { path, alias, names: None, span: import.span }));
            }
            if names.is_empty() {
                continue;
            }
            import.names = Some(names);
        }
        items.push(ast::Item::Import(import));
    }
    module.items = items;
}

/// A file's tokens, parsed, with `css` literals and stylesheet imports.
pub fn parse(tokens: &[lang_syntax::token::Token], diags: &mut Diagnostics) -> ast::Module {
    let mut module = lang_syntax::parse_with_css(tokens, diags);
    split_submodules(&mut module);
    module
}

fn has_routes(module: &ast::Module) -> bool {
    module
        .items
        .iter()
        .any(|item| matches!(item, ast::Item::Struct(s) if s.annotations.iter().any(|a| a.name.name == "route")))
}

pub struct LoadedModule {
    pub name: String,
    pub ast: ast::Module,
    pub stdlib: bool,
}

enum State {
    Loading,
    Done,
}

struct Loader<'a> {
    root: PathBuf,
    sources: &'a mut SourceMap,
    diags: &'a mut Diagnostics,
    states: HashMap<String, State>,
    stack: Vec<String>,
    order: Vec<LoadedModule>,
    stylesheets: Vec<FileId>,
    /// Imports of modules with `@route` components.
    route_imports: Vec<Span>,
}

/// What `load` gives.
pub struct Loaded {
    /// Dependencies first, the main module last.
    pub modules: Vec<LoadedModule>,
    /// The stylesheets they import, in order.
    pub stylesheets: Vec<FileId>,
    /// The imports of modules with `@route` components, which need no other use: importing them
    /// is what makes their pages part of the program.
    pub route_imports: Vec<Span>,
}

/// Load every module `main` imports, directly or not.
pub fn load(
    root: &Path,
    main_name: String,
    main: ast::Module,
    sources: &mut SourceMap,
    diags: &mut Diagnostics,
) -> Loaded {
    let mut loader = Loader {
        root: root.to_path_buf(),
        sources,
        diags,
        states: HashMap::new(),
        stack: Vec::new(),
        order: Vec::new(),
        stylesheets: Vec::new(),
        route_imports: Vec::new(),
    };
    loader.visit(main_name, main, false);
    Loaded { modules: loader.order, stylesheets: loader.stylesheets, route_imports: loader.route_imports }
}

impl Loader<'_> {
    fn visit(&mut self, name: String, module: ast::Module, stdlib: bool) {
        self.states.insert(name.clone(), State::Loading);
        self.stack.push(name.clone());
        for item in &module.items {
            if let ast::Item::Import(import) = item {
                self.follow(import);
                let path: Vec<&str> = import.path.iter().map(|p| p.name.as_str()).collect();
                let path = path.join(".");
                if self.order.iter().any(|m| m.name == path && has_routes(&m.ast)) {
                    self.route_imports.push(import.span);
                }
            }
        }
        for import in &module.css_imports {
            self.stylesheet(import);
        }
        self.stack.pop();
        self.states.insert(name.clone(), State::Done);
        self.order.push(LoadedModule { name, ast: module, stdlib });
    }

    /// `import "./x.css"`: the path is relative to the file with the import.
    fn stylesheet(&mut self, import: &ast::CssImport) {
        let from = PathBuf::from(&self.sources.get(import.span.file).name);
        let path = from.parent().unwrap_or(Path::new("")).join(&import.path);
        let display = path.components().filter(|c| *c != std::path::Component::CurDir).collect::<PathBuf>();
        let display = display.display().to_string();
        match fs::read_to_string(&path) {
            Ok(text) => {
                let id = |f: &FileId| self.sources.get(*f).name == display;
                if !self.stylesheets.iter().any(id) {
                    let file = self.sources.add(display, text);
                    self.stylesheets.push(file);
                }
            }
            Err(error) => self.diags.push(Diagnostic::error(
                codes::UNKNOWN_MODULE,
                format!("cannot read the stylesheet `{display}`: {error}"),
                import.span,
                "could not be read",
            )),
        }
    }

    fn follow(&mut self, import: &ast::ImportDecl) {
        let name: String = import.path.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(".");
        let span: Span = import.path[0].span.to(import.path.last().expect("a path").span);
        match self.states.get(&name) {
            Some(State::Done) => return,
            Some(State::Loading) if self.stack.len() == 1 && stdlib_source(&name).is_some() => {
                self.diags.push(
                    Diagnostic::error(
                        codes::IMPORT_CYCLE,
                        format!("this file is named `{name}`, which hides the standard library module `{name}`"),
                        span,
                        "imports the file itself",
                    )
                    .with_help("rename the file"),
                );
                return;
            }
            Some(State::Loading) => {
                let start = self.stack.iter().position(|n| *n == name).unwrap_or(0);
                let mut cycle: Vec<&str> = self.stack[start..].iter().map(String::as_str).collect();
                cycle.push(&name);
                self.diags.push(
                    Diagnostic::error(
                        codes::IMPORT_CYCLE,
                        format!("modules import each other: {}", cycle.join(" -> ")),
                        span,
                        "this import closes the cycle",
                    )
                    .with_help("move what both modules need into a third module that both import"),
                );
                return;
            }
            None => {}
        }
        let relative: PathBuf = import.path.iter().map(|p| p.name.as_str()).collect();
        let candidates = [
            self.root.join(&relative).with_extension(SOURCE_EXTENSION),
            self.root.join(&relative).with_extension(SHARED_EXTENSION),
        ];
        let mut stdlib = false;
        let (display, text) = if let Some(path) = candidates.iter().find(|p| p.is_file()) {
            match fs::read_to_string(path) {
                Ok(text) => (path.display().to_string(), text),
                Err(error) => {
                    self.diags.push(Diagnostic::error(
                        codes::UNKNOWN_MODULE,
                        format!("cannot read module `{name}` from `{}`: {error}", path.display()),
                        span,
                        "could not be read",
                    ));
                    return;
                }
            }
        } else if SERVER_ONLY.contains(&name.as_str()) {
            let mut chain: Vec<&str> = self.stack.iter().map(String::as_str).collect();
            chain.push(&name);
            self.diags.push(
                Diagnostic::error(
                    codes::SERVER_ONLY,
                    format!("`{name}` is only available on the server: {}", chain.join(" -> ")),
                    span,
                    "not in the browser",
                )
                .with_help("keep what the browser and the server share in modules that do not import it"),
            );
            return;
        } else if let Some((display, source)) = stdlib_source(&name) {
            stdlib = true;
            (display, source.to_string())
        } else {
            self.diags.push(
                Diagnostic::error(
                    codes::UNKNOWN_MODULE,
                    format!("cannot find module `{name}`"),
                    span,
                    "no such module",
                )
                .with_help(format!(
                    "looked for `{}`, `{}` and a standard library module",
                    candidates[0].display(),
                    candidates[1].display()
                )),
            );
            return;
        };
        let file = self.sources.add(display, text);
        let tokens = lang_syntax::lex_with_lambda_holes(file, &self.sources.get(file).text, self.diags);
        let module = parse(&tokens, self.diags);
        self.visit(name, module, stdlib);
    }
}
