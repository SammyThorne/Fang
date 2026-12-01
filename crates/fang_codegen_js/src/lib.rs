//! Code generation: typed HIR (from Viper's `lang_sema`) to one JavaScript module.
//!
//! The output is the runtime (`runtime/src/rt.js`, inlined), then the program: type
//! descriptors, struct classes, functions, vtables, and a call to `main`. Value representations
//! are described at the top of the runtime file.
//!
//! The checker merges every module of a program into one HIR program, so a program is one JS
//! file (decision F14). Names are made unique by suffixing the HIR index: `name_12`.
//!
//! Split across files: statements (`stmt.rs`), expressions and patterns (`expr.rs`), built-in
//! functions and methods (`builtins.rs`).

mod builtins;
mod css;
mod expr;
mod externs;
mod hot;
mod map;
mod markup;
mod purity;
mod routes;
mod shake;
mod stmt;
mod suspend;
mod walk;

use lang_diag::{FileId, SourceMap, Span};
use lang_sema::hir::{self, FuncId, LocalId, Program};
use lang_sema::types::{TraitId, Ty, TyKind};
use std::collections::HashMap;
use std::fmt::Write;

const RUNTIME: &str = include_str!("../../../runtime/src/rt.js");
const REACTIVE: &str = include_str!("../../../runtime/src/reactive.js");
const DOM: &str = include_str!("../../../runtime/src/dom.js");
const ROUTER: &str = include_str!("../../../runtime/src/router.js");
const EXTERN: &str = include_str!("../../../runtime/src/extern.js");
const HYDRATE: &str = include_str!("../../../runtime/src/hydrate.js");
const SSR: &str = include_str!("../../../runtime/src/ssr.js");
const TESTING: &str = include_str!("../../../runtime/src/testing.js");
const EXPORTS_MARKER: &str = "// --- exports";

/// The externs that are also given the types of their parameters and result (type
/// descriptors; for a function type, those of its parameters and result), as a last argument.
const TYPED_EXTERNS: &[&str] =
    &["lrt_h_on1", "lrt_h_bind", "lrt_h_ref_value", "lrt_h_key", "lrt_provide", "lrt_use", "lrt_test_find"];
/// Structs with more fields than this get their tracked accessors from `rt_fields` at load time.
const MANY_FIELDS: usize = 8;

pub struct Options {
    /// Debug builds check that `int` results stay exact (decision F7).
    pub debug: bool,
    /// Leave out what the entry cannot reach (on, but for debugging the compiler).
    pub shake: bool,
    /// Make each `@route` a chunk of its own (decision F32). The text is the output's file name
    /// without `.js`, which the chunks are named after.
    pub chunks: Option<String>,
    /// Code for the dev server, which is not shaken (P7.3).
    pub hot: bool,
    /// Make a source map. Only for debug builds: in release builds nothing is left to map.
    pub map: bool,
    /// Whether a server writes the program's markup (P5.6).
    pub server: Server,
}

/// What a program has to do with markup that a server wrote.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Server {
    #[default]
    None,
    /// `mount` attaches to it when it is there.
    Hydrate,
    /// The output is the module that writes it.
    Render,
}

/// A compiled program.
pub struct Output {
    pub js: String,
    /// The styles that the whole program needs; empty when there are none.
    pub css: String,
    /// Other files to write next to it: the chunks, by file name.
    pub files: Vec<(String, String)>,
    /// The JavaScript modules that the program's declarations name. With any, the files are ES
    /// modules that import those they use.
    pub modules: Vec<String>,
    /// Its source map, as JSON, when asked for.
    pub map: Option<String>,
}

pub use css::{Styles, scoped, styles};
pub use externs::with_import;
pub use hot::{RUNTIME_MODULE, runtime as hot_runtime};
pub use markup::{check_markup, is_address};
pub use purity::check as check_render;
pub use routes::check_links;
pub use walk::each_expr;

fn strip(file: &'static str) -> &'static str {
    file.split(EXPORTS_MARKER).next().unwrap_or(file)
}

/// The whole program as one JavaScript file, runtime included, with the routes' code in files of
/// their own when asked. It runs inside a function, so it declares no globals on the page.
pub fn generate(program: &Program, sources: &SourceMap, styles: &Styles, options: &Options) -> Output {
    let mut g = Gen {
        p: program,
        sources,
        debug: options.debug,
        out: String::new(),
        tds: HashMap::new(),
        td_decls: String::new(),
        td_fills: String::new(),
        vtables: HashMap::new(),
        vt_decls: String::new(),
        vt_fills: String::new(),
        f: None,
        suspension: suspend::analyze(program),
        tmp: 0,
        indent: 0,
        uses_try: false,
        reactive: false,
        js_types: HashMap::new(),
        js_modules: Vec::new(),
        scopes: &styles.scopes,
        hot: options.hot,
        map: options.map && options.debug,
        server: options.server,
        hot_keys: Default::default(),
        uses_stores: program.functions.iter().any(|f| !f.generic && f.extern_symbol.as_deref() == Some("lrt_use")),
    };
    g.reactive = is_reactive(program);
    g.structs();
    for (index, function) in program.functions.iter().enumerate() {
        if !function.generic {
            g.function(FuncId(index));
        }
    }
    let lazies = g.routes(options.chunks.as_deref().filter(|_| options.shake));
    let entry = g.fname(program.entry);
    let entry_ret = program.functions[program.entry.0].ret;
    let main_call = if program.types.result_parts(entry_ret).is_some() {
        let td = g.td(entry_ret);
        // The error printer is passed, so programs whose `main` cannot fail leave it out.
        format!("rt_main({entry}, {td}, rt_error_text);\n")
    } else {
        format!("rt_main({entry});\n")
    };
    let main_call = match options.server {
        Server::Render => {
            format!("rt_ssr_start();\nexport const rendered = (url, api) => rt_ssr_render({entry}, url, api);\n")
        }
        _ => main_call,
    };
    if options.hot {
        return g.hot_output(styles, &main_call);
    }
    let runtime = strip(RUNTIME);
    let mut js = String::with_capacity(runtime.len() + REACTIVE.len() + DOM.len() + g.out.len() + 4096);
    js.push_str(runtime);
    js.push_str(strip(REACTIVE).trim_start_matches("// @ts-check\n"));
    js.push_str(DOM);
    js.push_str(strip(ROUTER).trim_start_matches("// @ts-check\n"));
    js.push_str(strip(EXTERN).trim_start_matches("// @ts-check\n"));
    if program.functions.iter().any(|f| f.extern_symbol.as_deref().is_some_and(|s| s.starts_with("lrt_test_"))) {
        js.push_str(TESTING.trim_start_matches("// @ts-check\n"));
    }
    if options.server != Server::None {
        js.push_str(HYDRATE);
    }
    if options.server == Server::Render {
        js.push_str(SSR);
    }
    js.push_str("\n/* ------------------------------------------------------------------ program */\n\n");
    js.push_str(&g.td_decls);
    js.push_str(&g.vt_decls);
    js.push_str(&g.out);
    js.push_str(&g.td_fills);
    js.push_str(&g.vt_fills);
    js.push_str(&main_call);
    // Keep only what the program reaches; release builds also drop comments and indentation.
    let (js, chunks) = if options.shake {
        let names: Vec<(&str, &str)> = lazies.iter().map(|l| (l.make.as_str(), l.shared.as_str())).collect();
        shake::shake(&js, !options.debug, &names)
    } else {
        (js, Vec::new())
    };
    // A file's styles go with the one chunk its markup is in, or with the main file.
    let mut css = styles.global.clone();
    let mut chunk_css = vec![String::new(); chunks.len()];
    for (scope, text) in &styles.scoped {
        // Alone or at the end of a `class` with other names.
        let users: Vec<usize> = (0..chunks.len()).filter(|i| chunks[*i].contains(scope.as_str())).collect();
        match users[..] {
            [one] if !js.contains(scope.as_str()) => chunk_css[one].push_str(text),
            _ => css.push_str(text),
        }
    }
    let mut files = Vec::new();
    for ((lazy, mut code), css) in lazies.iter().zip(chunks).zip(chunk_css) {
        if code.is_empty() {
            continue; // the program never shows its routes
        }
        if !css.is_empty() {
            let file = format!("{}.css", lazy.file);
            let _ = writeln!(code, "export const css = new URL({}, import.meta.url).href;", lit(&format!("./{file}")));
            files.push((file, css));
        }
        let imports = externs::imports(&code, &g.js_modules);
        files.push((format!("{}.js", lazy.file), imports + &code));
    }
    let imports = externs::imports(&js, &g.js_modules);
    let js = match options.server {
        Server::Render => imports + &js, // a module, for what it exports
        _ => format!("{imports}(() => {{\n{js}}})();\n"),
    };
    let (js, map) = if options.map { map::extract(&js, sources) } else { (js, String::new()) };
    Output { js, css, files, modules: g.js_modules, map: options.map.then_some(map) }
}

pub(crate) struct Gen<'a> {
    pub(crate) p: &'a Program,
    sources: &'a SourceMap,
    pub(crate) debug: bool,
    /// Struct classes and functions.
    pub(crate) out: String,
    /// Type descriptor names by type; declared empty, filled after the functions, so that
    /// recursive types and descriptors that point at functions both work.
    tds: HashMap<Ty, String>,
    td_decls: String,
    td_fills: String,
    vtables: HashMap<(Ty, TraitId), String>,
    vt_decls: String,
    vt_fills: String,
    /// The function being generated.
    pub(crate) f: Option<FuncId>,
    /// Which functions are emitted `async` (P1.9).
    pub(crate) suspension: suspend::Suspension,
    tmp: usize,
    pub(crate) indent: usize,
    /// The function being generated contains `?`, so its body catches the early return.
    pub(crate) uses_try: bool,
    /// The program has components, so struct fields and collections are signal-backed (P3.3).
    pub(crate) reactive: bool,
    /// The tables of types that cross to JavaScript, and the modules imported (P6.2).
    js_types: HashMap<Ty, String>,
    js_modules: Vec<String>,
    /// The scope class of each file with `css` literals (P4.7).
    pub(crate) scopes: &'a HashMap<FileId, String>,
    /// The program calls `use[T]()`.
    pub(crate) uses_stores: bool,
    hot: bool,
    map: bool,
    server: Server,
    hot_keys: std::collections::HashSet<String>,
}

/// Whether a program has state that markup reads: a component of its own.
fn is_reactive(program: &Program) -> bool {
    let Some(component) = program.traits.iter().position(|t| t.name == "Component") else { return false };
    program.impls.iter().any(|imp| {
        imp.trait_id.0 == component
            && match program.types.kind(imp.ty) {
                TyKind::Struct(id) => program.structs[id.0].name != "ErrorBoundary",
                _ => true,
            }
    })
}

/// Whether values of a type are collections whose items are tracked.
fn is_collection(kind: &TyKind) -> bool {
    matches!(kind, TyKind::List(_) | TyKind::Dict(..))
}

/// A JS identifier from a source name: letters, digits and `_`, then `_<index>`.
fn ident(name: &str, index: usize) -> String {
    let mut s = String::with_capacity(name.len() + 6);
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            s.push(c);
        } else {
            s.push('_');
        }
    }
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    let _ = write!(s, "_{index}");
    s
}

/// A JS property name for a struct field. Names that would clash with what every JS object
/// already has get a `$`.
pub(crate) fn prop(name: &str) -> String {
    match name {
        "constructor"
        | "__proto__"
        | "prototype"
        | "hasOwnProperty"
        | "toString"
        | "valueOf"
        | "isPrototypeOf"
        | "propertyIsEnumerable"
        | "toLocaleString" => format!("{name}$"),
        _ => name.to_string(),
    }
}

/// A JS string literal.
pub(crate) fn lit(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('"');
    for c in text.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            '\u{2028}' => s.push_str("\\u2028"),
            '\u{2029}' => s.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(s, "\\x{:02x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

impl<'a> Gen<'a> {
    /// The program's own module for the dev server.
    fn hot_output(self, styles: &Styles, main_call: &str) -> Output {
        let types: Vec<String> = hot::types(self.p).iter().map(|(n, s)| format!("{}: {}", lit(n), lit(s))).collect();
        let main = lit(&self.main_text(self.p.entry));
        let mut js = String::from("rt_hot_begin();\n");
        for part in [&self.td_decls, &self.vt_decls, &self.out, &self.td_fills, &self.vt_fills] {
            js.push_str(part);
        }
        let main_call = main_call.trim_end().trim_end_matches(';');
        let _ = writeln!(js, "rt_hot_main(() => {main_call}, {main}, {{ {} }});", types.join(", "));
        let js = hot::imports(&js) + &externs::imports(&js, &self.js_modules) + &js;
        let (js, map) = map::extract(&js, self.sources);
        let mut css = styles.global.clone();
        styles.scoped.iter().for_each(|(_, text)| css.push_str(text));
        Output { js, css, files: Vec::new(), modules: self.js_modules, map: Some(map) }
    }

    pub(crate) fn kind(&self, ty: Ty) -> &'a TyKind {
        self.p.types.kind(ty)
    }

    pub(crate) fn fname(&self, id: FuncId) -> String {
        ident(&self.p.functions[id.0].name, id.0)
    }

    pub(crate) fn struct_class(&self, id: lang_sema::types::StructId) -> String {
        format!("S_{}", ident(&self.p.structs[id.0].name, id.0))
    }

    /// Whether the function being generated is `async`.
    pub(crate) fn is_async(&self) -> bool {
        self.f.is_some_and(|f| self.suspension.functions.contains(&f))
    }

    /// `await`, after which `use[T]()` still finds the stores provided to the component the
    /// function was called for (P4.3).
    pub(crate) fn awaited(&self, js: String) -> String {
        if self.uses_stores { format!("rt_at($owner, await {js})") } else { format!("(await {js})") }
    }

    /// `await`, when calling a function that suspends.
    pub(crate) fn call_of(&self, callee: FuncId, call: String) -> String {
        if self.suspension.functions.contains(&callee) { self.awaited(call) } else { call }
    }

    pub(crate) fn func(&self) -> &'a hir::Function {
        &self.p.functions[self.f.expect("inside a function").0]
    }

    /// How a local is read or written.
    pub(crate) fn local(&self, id: LocalId) -> String {
        let local = &self.func().locals[id.0];
        match local.capture {
            Some(slot) => format!("$env[{slot}].v"),
            None if local.boxed => format!("{}.v", ident(&local.name, id.0)),
            None => ident(&local.name, id.0),
        }
    }

    /// The cell holding a captured local, for building a closure's environment.
    pub(crate) fn local_cell(&self, id: LocalId) -> String {
        let local = &self.func().locals[id.0];
        match local.capture {
            Some(slot) => format!("$env[{slot}]"),
            None => ident(&local.name, id.0),
        }
    }

    pub(crate) fn fresh(&mut self, base: &str) -> String {
        self.tmp += 1;
        format!("${base}{}", self.tmp)
    }

    /// `"file:line:col"` for a span, as a JS string literal: where a panic points.
    pub(crate) fn where_(&self, span: Span) -> String {
        let file = self.sources.get(span.file);
        let (line, col) = file.line_col(span.lo as usize);
        lit(&format!("{}:{line}:{col}", file.name))
    }

    pub(crate) fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    /* ---------------------------------------------------------------- structs */

    fn structs(&mut self) {
        for (index, def) in self.p.structs.iter().enumerate() {
            if def.generic {
                continue;
            }
            self.struct_(index, def);
            if self.hot {
                let class = self.struct_class(lang_sema::types::StructId(index));
                let key = self.hot_key("class", &hot::signature(self.p, def.ty));
                let _ = writeln!(self.out, "{class} = rt_hot_class({}, {class});", lit(&key));
            }
        }
        self.out.push('\n');
    }

    fn struct_(&mut self, index: usize, def: &hir::StructDef) {
        let class = self.struct_class(lang_sema::types::StructId(index));
        let params: Vec<String> = (0..def.fields.len()).map(|i| format!("a{i}")).collect();
        if self.reactive && def.fields.len() > MANY_FIELDS {
            // The same accessors as below, made by the runtime: written out, the `fang.dom`
            // element structs would be most of a program's size.
            let names: Vec<String> = def.fields.iter().map(|f| format!("\"{}\"", prop(&f.name))).collect();
            let collections: Vec<String> = def
                .fields
                .iter()
                .enumerate()
                .filter(|(_, f)| is_collection(self.kind(f.ty)))
                .map(|(i, _)| i.to_string())
                .collect();
            let _ = writeln!(
                self.out,
                "class {class} {{\n  constructor(...a) {{ for (let i = 0; i < a.length; i++) this[\"$\" + i] = a[i]; }}\n  static {{ rt_fields(this, [{}], [{}]); }}\n}}",
                names.join(", "),
                collections.join(", ")
            );
            return;
        }
        if self.reactive {
            // Each field is kept in `$i`; reading it inside an effect records the dependency
            // and writing a different value tells the readers (runtime/src/reactive.js).
            let assigns: Vec<String> = (0..def.fields.len()).map(|i| format!("this.${i} = a{i};")).collect();
            let _ = writeln!(
                self.out,
                "class {class} {{\n  constructor({}) {{ {} }}",
                params.join(", "),
                assigns.join(" ")
            );
            for (i, field) in def.fields.iter().enumerate() {
                let name = prop(&field.name);
                if is_collection(self.kind(field.ty)) {
                    let _ = writeln!(
                        self.out,
                        "  get {name}() {{ const v = this.${i}; if (RT_OBS) {{ rt_track(this, {i}); rt_track_c(v); }} return v; }}"
                    );
                } else {
                    let _ =
                        writeln!(self.out, "  get {name}() {{ if (RT_OBS) rt_track(this, {i}); return this.${i}; }}");
                }
                let _ = writeln!(
                    self.out,
                    "  set {name}(v) {{ if (this.${i} !== v) {{ this.${i} = v; rt_wrote(this, {i}); }} }}"
                );
            }
            self.out.push_str("}\n");
            return;
        }
        let assigns: Vec<String> =
            def.fields.iter().enumerate().map(|(i, f)| format!("this.{} = a{i};", prop(&f.name))).collect();
        let _ =
            writeln!(self.out, "class {class} {{ constructor({}) {{ {} }} }}", params.join(", "), assigns.join(" "));
    }

    /* ---------------------------------------------------------------- functions */

    fn function(&mut self, id: FuncId) {
        let def = &self.p.functions[id.0];
        self.f = Some(id);
        self.uses_try = false;
        let name = self.fname(id);
        let mut params: Vec<String> = Vec::new();
        if def.closure {
            params.push("$env".into());
        }
        for &param in &def.params {
            params.push(ident(&def.locals[param.0].name, param.0));
        }
        let keyword = if self.is_async() { "async function" } else { "function" };
        let _ = writeln!(self.out, "{keyword} {name}({}) {{", params.join(", "));
        if let Some(js) = &def.extern_js {
            self.extern_js(def, js);
            self.f = None;
            return;
        }
        if let Some(symbol) = &def.extern_symbol {
            let mut args: Vec<String> = def.params.iter().map(|p| ident(&def.locals[p.0].name, p.0)).collect();
            if TYPED_EXTERNS.contains(&symbol.as_str()) {
                let mut tys: Vec<String> = def.params.iter().map(|p| self.ty_info(def.locals[p.0].ty)).collect();
                tys.push(self.ty_info(def.ret));
                args.push(format!("[{}]", tys.join(", ")));
            }
            let symbol = match symbol.as_str() {
                "lrt_mount" if self.server != Server::None => "lrt_hydrate",
                other => other,
            };
            let _ = writeln!(self.out, "  return rt_extern({}, [{}]);\n}}\n", lit(symbol), args.join(", "));
            self.f = None;
            return;
        }
        // Parameters captured by a closure move into cells.
        let mut header = Vec::new();
        for &param in &def.params {
            let local = &def.locals[param.0];
            if local.boxed && local.capture.is_none() {
                let n = ident(&local.name, param.0);
                header.push(format!("{n} = {{ v: {n} }};"));
            }
        }
        if self.uses_stores && self.is_async() {
            header.push("const $owner = RT_BOUNDARY;".into());
        }
        let mut decls = Vec::new();
        for (index, local) in def.locals.iter().enumerate().skip(def.params.len()) {
            if local.capture.is_some() {
                continue;
            }
            let n = ident(&local.name, index);
            decls.push(if local.boxed { format!("{n} = {{ v: undefined }}") } else { n });
        }
        // Generate the body first: whether it needs the `?` catch is known afterwards.
        let saved = std::mem::take(&mut self.out);
        self.indent = 2;
        self.block(&def.body);
        let body = std::mem::replace(&mut self.out, saved);
        for line in header {
            let _ = writeln!(self.out, "  {line}");
        }
        if !decls.is_empty() {
            let _ = writeln!(self.out, "  let {};", decls.join(", "));
        }
        if self.uses_try {
            self.out.push_str("  try {\n");
            self.out.push_str(&body);
            self.out
                .push_str("  } catch ($e) {\n    if ($e instanceof RtReturn) return $e.value;\n    throw $e;\n  }\n");
        } else {
            // Re-indent: the body was generated two levels deep.
            for l in body.lines() {
                self.out.push_str(l.strip_prefix("  ").unwrap_or(l));
                self.out.push('\n');
            }
        }
        self.out.push_str("}\n\n");
        self.indent = 0;
        self.f = None;
    }

    /* ---------------------------------------------------------------- type descriptors */

    /// A JS expression for the type descriptor of `ty`.
    pub(crate) fn td(&mut self, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::None => return "RT_T.none".into(),
            TyKind::Bool => return "RT_T.bool".into(),
            TyKind::Int => return "RT_T.int".into(),
            TyKind::Float => return "RT_T.float".into(),
            TyKind::Str => return "RT_T.str".into(),
            TyKind::Func(..) => return "RT_T.func".into(),
            TyKind::Dyn(_) | TyKind::SelfType(_) => return "RT_T.dyn".into(),
            _ => {}
        }
        if let Some(name) = self.tds.get(&ty) {
            return name.clone();
        }
        let name = format!("T{}", self.tds.len());
        self.tds.insert(ty, name.clone());
        if self.hot {
            let key = self.hot_key("type", &hot::signature(self.p, ty));
            let _ = writeln!(self.td_decls, "const {name} = rt_hot_td({});", lit(&key));
        } else {
            let _ = writeln!(self.td_decls, "const {name} = {{}};");
        }
        let body = match self.kind(ty).clone() {
            TyKind::List(e) => format!("k: \"list\", elem: {}", self.td(e)),
            TyKind::FrozenList(e) => format!("k: \"frozenlist\", elem: {}", self.td(e)),
            TyKind::Dict(k, v) => format!("k: \"dict\", key: {}, val: {}", self.td(k), self.td(v)),
            TyKind::FrozenDict(k, v) => format!("k: \"frozendict\", key: {}, val: {}", self.td(k), self.td(v)),
            TyKind::Tuple(items) => {
                let items: Vec<String> = items.iter().map(|t| self.td(*t)).collect();
                format!("k: \"tuple\", items: [{}]", items.join(", "))
            }
            TyKind::Option(inner) => format!("k: \"opt\", inner: {}", self.td(inner)),
            TyKind::Result(ok, err) => format!("k: \"res\", ok: {}, err: {}", self.td(ok), self.td(err)),
            TyKind::Sized(kind) => format!("k: \"sized\", float: {}", kind.is_float()),
            TyKind::Struct(id) => {
                let def = &self.p.structs[id.0];
                let fields: Vec<String> = def
                    .fields
                    .iter()
                    .map(|f| {
                        format!("[{}, {}, {}, {}]", lit(&f.name), lit(&prop(&f.name)), self.td(f.ty), lit(&f.json_name))
                    })
                    .collect();
                let defaults: Vec<String> =
                    def.fields.iter().map(|f| f.default.as_ref().map_or("null".into(), |e| self.thunk(e))).collect();
                let class = if def.generic { "null".to_string() } else { self.struct_class(id) };
                format!(
                    "k: \"struct\", name: {}, cls: {class}, fields: [{}], defaults: [{}], strict: {}, {}",
                    lit(&def.name),
                    fields.join(", "),
                    defaults.join(", "),
                    def.json_strict,
                    self.user_traits(ty)
                )
            }
            TyKind::Enum(id) => {
                let def = &self.p.enums[id.0];
                let variants: Vec<String> = def
                    .variants
                    .iter()
                    .map(|v| {
                        let fields: Vec<String> = v
                            .fields
                            .iter()
                            .map(|f| format!("[{}, {}, {}]", lit(&f.name), self.td(f.ty), lit(&f.json_name)))
                            .collect();
                        format!("[{}, [{}]]", lit(&v.name), fields.join(", "))
                    })
                    .collect();
                let json_value = self.p.json.is_some_and(|j| j.value == id);
                format!(
                    "k: \"enum\", name: {}, variants: [{}], jsonValue: {json_value}, {}",
                    lit(&def.name),
                    variants.join(", "),
                    self.user_traits(ty)
                )
            }
            TyKind::Task(_) => "k: \"task\"".into(),
            TyKind::Channel(_) => "k: \"channel\"".into(),
            TyKind::Mutex(_) | TyKind::Guard(_) => "k: \"mutex\"".into(),
            TyKind::Atomic => "k: \"atomic\"".into(),
            _ => "k: \"opaque\"".into(),
        };
        let _ = writeln!(self.td_fills, "Object.assign({name}, {{ {body} }});");
        name
    }

    /// What a typed extern is told about a type: its descriptor, or for a function type, the
    /// descriptors of its parameters and result.
    fn ty_info(&mut self, ty: Ty) -> String {
        match self.kind(ty).clone() {
            TyKind::Func(params, ret) => {
                let mut parts: Vec<String> = params.iter().map(|p| self.td(*p)).collect();
                parts.push(self.td(ret));
                format!("[{}]", parts.join(", "))
            }
            _ => self.td(ty),
        }
    }

    /// A field default as a function that makes a fresh value each time it is called. Defaults
    /// are constant expressions, generated outside any function.
    fn thunk(&mut self, default: &hir::Expr) -> String {
        let value = self.default(default);
        // An object literal (an enum value) needs parentheses to be the arrow's result.
        if value.starts_with('{') { format!("() => ({value})") } else { format!("() => {value}") }
    }

    /// A field default's value.
    pub(crate) fn default(&mut self, default: &hir::Expr) -> String {
        let saved = self.f.take();
        let value = self.expr(default);
        self.f = saved;
        value
    }

    /// The user-written implementations of the built-in traits that the runtime's generic
    /// helpers defer to.
    fn user_traits(&self, ty: Ty) -> String {
        let b = self.p.builtins;
        let explicit = |trait_id: TraitId, slot: usize| -> String {
            match self.p.impl_of(trait_id, ty) {
                Some(imp) if !imp.derived => {
                    imp.methods.get(slot).copied().flatten().map_or("null".into(), |f| self.fname(f))
                }
                _ => "null".into(),
            }
        };
        let derived_display = self.p.impl_of(b.display, ty).is_some_and(|i| i.derived);
        // `JsonString`: written as the string `to_json_string` gives, read with `from_json_string`.
        let json_string = match (explicit(b.json_string, 0), explicit(b.json_string, 1)) {
            (to, from) if to != "null" && from != "null" => format!("[{to}, {from}]"),
            _ => "null".into(),
        };
        format!(
            "display: {}, derivedDisplay: {derived_display}, error: {}, eq: {}, hash: {}, cmp: {}, jsonString: {json_string}",
            explicit(b.display, 0),
            explicit(b.error, 0),
            explicit(b.eq, 0),
            explicit(b.hash, 0),
            explicit(b.ord, 0),
        )
    }

    /* ---------------------------------------------------------------- vtables */

    /// The vtable of `ty` as an implementation of `trait_id`: its descriptor, the vtables of the
    /// trait's required traits, then its methods.
    pub(crate) fn vtable(&mut self, ty: Ty, trait_id: TraitId) -> String {
        if let Some(name) = self.vtables.get(&(ty, trait_id)) {
            return name.clone();
        }
        let name = format!("VT{}", self.vtables.len());
        self.vtables.insert((ty, trait_id), name.clone());
        if self.hot {
            let key = format!("{} of {}", self.p.traits[trait_id.0].name, hot::signature(self.p, ty));
            let key = self.hot_key("vtable", &key);
            let _ = writeln!(self.vt_decls, "const {name} = rt_hot_vt({});", lit(&key));
        } else {
            let _ = writeln!(self.vt_decls, "const {name} = [];");
        }
        let td = self.td(ty);
        let mut entries = vec![td.clone()];
        let def = &self.p.traits[trait_id.0];
        for &sup in &def.supertraits {
            entries.push(self.vtable(ty, sup));
        }
        let imp = self.p.impl_of(trait_id, ty);
        for (slot, method) in def.methods.iter().enumerate() {
            let explicit = imp.and_then(|i| i.methods.get(slot).copied().flatten());
            entries.push(match explicit {
                Some(f) => self.fname(f),
                None => match method.name.as_str() {
                    "to_str" => format!("(x) => rt_disp(x, {td})"),
                    "eq" => format!("(a, b) => rt_eq(a, b, {td})"),
                    "hash" => format!("(x) => rt_hash(x, {td})"),
                    "cmp" => format!("(a, b) => rt_cmp(a, b, {td})"),
                    "copy" => format!("(x) => rt_copy(x, {td})"),
                    other => format!("() => rt_panic({})", lit(&format!("`{other}` is not implemented in this build"))),
                },
            });
        }
        let _ = writeln!(self.vt_fills, "{name}.push({});", entries.join(", "));
        name
    }
}
