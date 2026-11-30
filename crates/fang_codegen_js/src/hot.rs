//! Code for the dev server (P7.3, decision F41): the runtime is a module of its own, and what
//! the program declares is kept from one version of its code to the next (`runtime/src/hot.js`).

use crate::{DOM, EXTERN, Gen, REACTIVE, ROUTER, RUNTIME, strip};
use lang_sema::hir::{FuncId, Program};
use lang_sema::types::{Ty, TyKind};
use std::collections::{BTreeMap, HashSet};

const HOT: &str = include_str!("../../../runtime/src/hot.js");
/// The module name by which a program imports the runtime.
pub const RUNTIME_MODULE: &str = "virtual:fang-runtime";

/// The line of `rt_mount_in` after which its root can be recorded.
const MOUNT: &str = "  RT_BOUNDARY = root;\n";

/// The runtime as a module that exports all its names.
pub fn runtime() -> String {
    let mut text = strip(RUNTIME).to_string();
    // Only here does anything need to know the roots.
    let dom = DOM.replacen(MOUNT, &format!("{MOUNT}  RT_HOT_ROOTS.push({{ target, root }});\n"), 1);
    for part in [strip(REACTIVE), &dom, strip(ROUTER), strip(EXTERN), HOT] {
        text += part.trim_start_matches("// @ts-check\n");
    }
    let names = names(&text);
    text += &format!("\nexport {{ {} }};\n", names.join(", "));
    text
}

/// The names that a file declares at its top level.
fn names(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for line in text.lines() {
        let line = line.strip_prefix("async ").unwrap_or(line);
        let rest = ["function* ", "function ", "class ", "const ", "let "].iter().find_map(|k| line.strip_prefix(k));
        let Some(rest) = rest else { continue };
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '$'))).unwrap_or(rest.len());
        names.push(&rest[..end]);
    }
    names
}

/// The import of what a program's code uses of the runtime.
pub(crate) fn imports(code: &str) -> String {
    let used: HashSet<&str> = code.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '$'))).collect();
    let runtime = runtime();
    let names: Vec<&str> = names(&runtime).into_iter().filter(|n| used.contains(n)).collect();
    format!("import {{ {} }} from \"{RUNTIME_MODULE}\";\n", names.join(", "))
}

/// A type with the fields of the structs and enums in it, which values of it depend on.
pub(crate) fn signature(p: &Program, ty: Ty) -> String {
    let mut out = String::new();
    write_signature(p, ty, &mut Vec::new(), &mut out);
    out
}

fn write_signature(p: &Program, ty: Ty, seen: &mut Vec<Ty>, out: &mut String) {
    *out += &p.types.display(ty);
    if seen.contains(&ty) {
        return;
    }
    seen.push(ty);
    let parts: Vec<Ty> = match p.types.kind(ty) {
        TyKind::List(e) | TyKind::FrozenList(e) | TyKind::Option(e) => vec![*e],
        TyKind::Dict(k, v) | TyKind::FrozenDict(k, v) | TyKind::Result(k, v) => vec![*k, *v],
        TyKind::Tuple(items) => items.clone(),
        TyKind::Struct(id) => {
            for f in &p.structs[id.0].fields {
                *out += &format!(" {}:{}", f.name, p.types.display(f.ty));
            }
            p.structs[id.0].fields.iter().map(|f| f.ty).collect()
        }
        TyKind::Enum(id) => {
            let variants = &p.enums[id.0].variants;
            for v in variants {
                *out += &format!(" |{}", v.name);
                for f in &v.fields {
                    *out += &format!(" {}:{}", f.name, p.types.display(f.ty));
                }
            }
            variants.iter().flat_map(|v| v.fields.iter().map(|f| f.ty)).collect()
        }
        _ => Vec::new(),
    };
    for part in parts {
        out.push('(');
        write_signature(p, part, seen, out);
        out.push(')');
    }
}

/// The signatures of the types that are not components: values of these may be anywhere.
pub(crate) fn types(p: &Program) -> BTreeMap<String, String> {
    let component = p.traits.iter().position(|t| t.name == "Component");
    let is_component = |ty: Ty| component.is_some_and(|c| p.impl_of(lang_sema::types::TraitId(c), ty).is_some());
    let structs = p.structs.iter().filter(|s| !s.generic && !is_component(s.ty)).map(|s| s.ty);
    let enums = p.enums.iter().filter(|e| !e.generic).map(|e| e.ty);
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for ty in structs.chain(enums) {
        // Types of the same name are told apart by nothing: a change to either counts.
        *out.entry(p.types.display(ty)).or_default() += &signature(p, ty);
    }
    out
}

impl Gen<'_> {
    /// A key that no other struct class, type descriptor or vtable of this program has.
    pub(crate) fn hot_key(&mut self, kind: &str, text: &str) -> String {
        let mut key = text.to_string();
        while !self.hot_keys.insert(format!("{kind} {key}")) {
            key.push('\'');
        }
        key
    }

    /// The code of `main` and its lambdas, without what changes when other code does.
    pub(crate) fn main_text(&self, entry: FuncId) -> String {
        let name = &self.p.functions[entry.0].name;
        let mut text = String::new();
        let mut inside = false;
        for line in self.out.lines() {
            if line.starts_with("function ") || line.starts_with("async function ") {
                let declared = line.split("function ").nth(1).unwrap_or("");
                let stem = declared.split('(').next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit());
                inside = stem == format!("{name}_") || stem.starts_with(&format!("{name}__lambda_"));
            }
            if inside && !line.trim_start().starts_with("//@@") {
                text += line;
                text.push('\n');
            }
            inside = inside && !line.starts_with('}');
        }
        // Without the numbers of functions and types, and `:line:column`.
        let mut out = String::new();
        let mut rest = text.as_str();
        let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        while let Some(c) = rest.chars().next() {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            let n = digits(rest);
            if n > 0 && matches!(c, '_' | 'T' | '$') {
                rest = &rest[n..];
            } else if n > 0 && c == ':' && rest[n..].starts_with(':') {
                rest = &rest[n + 1..];
                rest = &rest[digits(rest)..];
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_exports_its_names() {
        assert_eq!(DOM.matches(MOUNT).count(), 1);
        let text = runtime();
        let names = names(&text);
        let unique: HashSet<&&str> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
        for name in ["rt_main", "RT_ROUTES", "rt_hot_main", "rt_mount_in"] {
            assert!(names.contains(&name), "{name}");
        }
    }
}
