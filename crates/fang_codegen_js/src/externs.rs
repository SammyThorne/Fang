//! Functions and classes of JavaScript modules (P6.2, decision F35): the imports, and the code
//! that converts what crosses (`runtime/src/extern.js`).

use crate::{Gen, ident, lit, prop};
use lang_sema::hir::{self, JsExtern};
use lang_sema::types::{Ty, TyKind};
use std::fmt::Write;

/// What the namespace of the `i`th imported module is called.
fn namespace(i: usize) -> String {
    format!("js${i}$")
}

/// `to_fixed` is `toFixed`, as methods of `@extern` structs are named by the front end.
fn camel(name: &str) -> String {
    let mut out = String::new();
    for (i, part) in name.split('_').filter(|p| !p.is_empty()).enumerate() {
        let mut chars = part.chars();
        match chars.next() {
            Some(first) if i > 0 => {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
            _ => out.push_str(part),
        }
    }
    out
}

/// The imports that a file's code uses, to go before it. Their names are in no other name.
pub(crate) fn imports(code: &str, modules: &[String]) -> String {
    let mut out = String::new();
    for (i, module) in modules.iter().enumerate() {
        if code.contains(&namespace(i)) {
            let _ = writeln!(out, "import * as {} from {};", namespace(i), lit(module));
        }
    }
    out
}

/// The code with its import of `module` from another address.
pub fn with_import(js: &str, module: &str, address: &str) -> String {
    let (old, new) = (format!(" from {};", lit(module)), format!(" from {};", lit(address)));
    let mut out = String::with_capacity(js.len());
    let mut imports = true;
    for line in js.split_inclusive('\n') {
        imports = imports && line.starts_with("import * as ");
        match imports {
            true => out += &line.replace(&old, &new),
            false => out += line,
        }
    }
    out
}

impl Gen<'_> {
    /// `js$0$.default.extend`: the export that a declaration names.
    fn js_path(&mut self, js: &JsExtern) -> String {
        let index = self.js_modules.iter().position(|m| *m == js.module).unwrap_or_else(|| {
            self.js_modules.push(js.module.clone());
            self.js_modules.len() - 1
        });
        format!("{}.{}", namespace(index), js.name)
    }

    /// The body of a function that stands for a JavaScript function or method.
    pub(crate) fn extern_js(&mut self, def: &hir::Function, js: &JsExtern) {
        let params: Vec<(String, Ty)> =
            def.params.iter().map(|p| (ident(&def.locals[p.0].name, p.0), def.locals[p.0].ty)).collect();
        let method = js.module.is_empty();
        let (receiver, params) = if method { params.split_at(1) } else { params.split_at(0) };
        let names: Vec<&str> = params.iter().map(|(name, _)| name.as_str()).collect();
        let types: Vec<String> = params.iter().map(|(_, ty)| self.js_type(*ty)).collect();
        let ret = self.js_type(def.ret);
        let callee = match receiver {
            [(this, _)] => format!("{this}[{}]", lit(&js.name)),
            _ => self.js_path(js),
        };
        let callee = if js.new { format!("new {callee}") } else { callee };
        // Arguments are converted first: a panic there is the program's.
        let _ = writeln!(
            self.out,
            "  const args$ = rt_js_args([{}], [{}]);\n  return rt_js_call({}, {ret}, {}, () => {callee}(...args$));\n}}\n",
            names.join(", "),
            types.join(", "),
            lit(&def.name),
            self.debug
        );
    }

    /// The table for a type, as `extern.js` describes.
    fn js_type(&mut self, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::None => return "\"none\"".into(),
            TyKind::Bool => return "\"bool\"".into(),
            TyKind::Int => return "\"int\"".into(),
            TyKind::Float => return "\"float\"".into(),
            TyKind::Str => return "\"str\"".into(),
            _ => {}
        }
        if let Some(name) = self.js_types.get(&ty) {
            return name.clone();
        }
        let name = format!("J{}$", self.js_types.len());
        self.js_types.insert(ty, name.clone());
        let _ = writeln!(self.td_decls, "const {name} = {{}};");
        let body = match self.kind(ty).clone() {
            TyKind::List(e) => format!("k: \"list\", e: {}", self.js_type(e)),
            TyKind::FrozenList(e) => format!("k: \"frozen\", e: {}", self.js_type(e)),
            TyKind::Tuple(items) => {
                let items: Vec<String> = items.iter().map(|t| self.js_type(*t)).collect();
                format!("k: \"tuple\", es: [{}]", items.join(", "))
            }
            TyKind::Dict(_, v) | TyKind::FrozenDict(_, v) => format!("k: \"dict\", e: {}", self.js_type(v)),
            TyKind::Option(e) => format!("k: \"opt\", e: {}", self.js_type(e)),
            TyKind::Func(params, ret) => {
                let params: Vec<String> = params.iter().map(|t| self.js_type(*t)).collect();
                let run = if self.reactive { "rt_batch" } else { "null" };
                format!("k: \"func\", ps: [{}], r: {}, run: {run}", params.join(", "), self.js_type(ret))
            }
            TyKind::Result(ok, error) => {
                let text = self.p.functions.iter().position(|f| f.name == "__text_error").expect("in the prelude");
                let text = self.fname(hir::FuncId(text));
                format!(
                    "k: \"res\", e: {}, err: {text}, text: (e) => rt_error_text(e, {})",
                    self.js_type(ok),
                    self.td(error)
                )
            }
            TyKind::Enum(_) => format!("k: \"value\", td: {}", self.td(ty)),
            TyKind::Struct(id) => self.js_struct(id),
            other => unreachable!("the front end lets no {other:?} cross"),
        };
        let _ = writeln!(self.td_fills, "Object.assign({name}, {{ {body} }});");
        name
    }

    fn js_struct(&mut self, id: lang_sema::types::StructId) -> String {
        let def = &self.p.structs[id.0];
        if let Some(js) = &def.extern_js {
            if !self.debug {
                return format!("k: \"js\", name: {}", lit(&def.name)); // not checked
            }
            let path = self.js_path(js);
            // A type that has no value, such as an interface, is not among the exports.
            return format!("k: \"js\", name: {}, cls: () => {}", lit(&def.name), path.replace('.', "?."));
        }
        if def.fields.iter().any(|f| f.name == "__handle") {
            return "k: \"handle\"".into();
        }
        let fields: Vec<String> = def
            .fields
            .iter()
            .map(|f| {
                let name = if f.json_named { f.json_name.clone() } else { camel(&f.name) };
                let default = f.default.as_ref().map_or("null".into(), |e| self.thunk(e));
                format!("[{}, {}, {}, {default}]", lit(&prop(&f.name)), lit(&name), self.js_type(f.ty))
            })
            .collect();
        format!(
            "k: \"struct\", name: {}, cls: {}, fields: [{}]",
            lit(&def.name),
            self.struct_class(id),
            fields.join(", ")
        )
    }
}
