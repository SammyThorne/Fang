//! `@route` components (P4.5): the table the router searches, and links that go nowhere.

use crate::{Gen, lit, prop, suspend};
use lang_diag::{Diagnostic, Diagnostics, SourceMap, codes};
use lang_sema::hir::{self, FuncId, Program, RouteField};
use lang_sema::types::{StructId, Ty, TyKind};
use std::collections::HashSet;
use std::fmt::Write;

/// A route that is a chunk of its own.
pub(crate) struct Lazy {
    /// The function that makes its component, in the chunk.
    pub(crate) make: String,
    /// What stands for the names the chunk shares, in the main file (see `shake`).
    pub(crate) shared: String,
    /// The chunk's file name, without its extension.
    pub(crate) file: String,
}

impl Gen<'_> {
    /// The routes. With `stem`, each is a chunk of its own, named after the main file.
    pub(crate) fn routes(&mut self, stem: Option<&str>) -> Vec<Lazy> {
        let mut lazies: Vec<Lazy> = Vec::new();
        let Some(component) = self.component_trait() else { return lazies };
        let outlets = outlets(self.p);
        for (index, route) in self.p.routes.iter().enumerate() {
            let def = &self.p.structs[route.component.0];
            let make = format!("route_{index}");
            let mut fields = Vec::new();
            let mut args = Vec::new();
            for (field, source) in def.fields.iter().zip(&route.fields) {
                let default = match &field.default {
                    Some(d) => self.default(d),
                    None => "null".into(),
                };
                let at = fields.len();
                args.push(match source {
                    RouteField::Path => format!("a[{at}]"),
                    RouteField::Query => format!("(a[{at}] === undefined ? {default} : a[{at}])"),
                    RouteField::Default => default,
                });
                if *source != RouteField::Default {
                    let td = self.td(field.ty);
                    let from = i32::from(*source == RouteField::Query);
                    fields.push(format!("[{}, {}, {td}, {from}]", lit(&field.name), lit(&prop(&field.name))));
                }
            }
            let vt = self.vtable(def.ty, component);
            let class = self.struct_class(route.component);
            let _ = writeln!(
                self.out,
                "function {make}(a) {{\n  return {{ v: new {class}({}), vt: {vt} }};\n}}\n",
                args.join(", ")
            );
            let code = match stem {
                Some(stem) => {
                    let mut file = format!("{stem}.{}", slug(&route.path));
                    while lazies.iter().any(|l| l.file == file) {
                        file.push('_');
                    }
                    let shared = format!("$shared{index}$");
                    let load = format!("() => rt_route_chunk(import({}), {shared})", lit(&format!("./{file}.js")));
                    lazies.push(Lazy { make, shared, file });
                    format!("make: null, load: {load}")
                }
                None => format!("make: {make}, load: null"),
            };
            let _ = writeln!(
                self.vt_fills,
                "RT_ROUTES.push({{ path: {}, fields: [{}], layout: {}, {code} }});",
                lit(&route.path),
                fields.join(", "),
                outlets.contains(&route.component)
            );
        }
        lazies
    }

    fn component_trait(&self) -> Option<lang_sema::types::TraitId> {
        self.p.traits.iter().position(|t| t.name == "Component").map(lang_sema::types::TraitId)
    }
}

/// A file name for a route: `/notes/{id}` is `notes-id`.
fn slug(path: &str) -> String {
    let parts: Vec<String> = path
        .split('/')
        .map(|s| {
            s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect::<String>().to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    match path {
        "*" => "not-found".into(),
        _ if parts.is_empty() => "index".into(),
        _ => parts.join("-"),
    }
}

/// The components whose `render` renders `router.outlet()`, itself or in a component it renders.
fn outlets(p: &Program) -> HashSet<StructId> {
    let facts = suspend::reached(p);
    let renders = |id: StructId| -> Option<FuncId> {
        let component = p.traits.iter().position(|t| t.name == "Component")?;
        let imp = p.impls.iter().find(|i| i.trait_id.0 == component && i.ty == p.structs[id.0].ty)?;
        imp.methods.first().copied().flatten()
    };
    p.routes
        .iter()
        .map(|r| r.component)
        .filter(|id| {
            let mut seen = HashSet::new();
            let mut work: Vec<FuncId> = renders(*id).into_iter().collect();
            while let Some(f) = work.pop() {
                if !seen.insert(f) {
                    continue;
                }
                if p.functions[f.0].extern_symbol.as_deref() == Some("lrt_router_outlet") {
                    return true;
                }
                let (calls, made) = &facts[f.0];
                work.extend(calls);
                work.extend(made.iter().filter_map(|m| renders(m.id)));
            }
            false
        })
        .collect()
}

/// W0903: a `<Link to="...">` whose address no route matches.
pub fn check_links(p: &Program, sources: &SourceMap, diags: &mut Diagnostics) {
    let in_router = |f: &hir::Function| f.span.is_some_and(|s| sources.get(s.file).name == "<stdlib>/fang.router.lang");
    let Some(render) = p.functions.iter().find(|f| f.name == "Link.render" && in_router(f)) else { return };
    let Some(link) = render.params.first().map(|s| render.locals[s.0].ty) else { return };
    let TyKind::Struct(link) = *p.types.kind(link) else { return };
    if p.routes.is_empty() {
        return;
    }
    let mut dead: Vec<(String, lang_diag::Span)> = Vec::new();
    for (_, made) in suspend::reached(p) {
        for m in made.into_iter().filter(|m| m.id == link) {
            let Some(to) = m.text else { continue };
            if !matched(p, &to) && !dead.iter().any(|d| d.1 == m.span && d.0 == to) {
                dead.push((to, m.span));
            }
        }
    }
    for (to, span) in dead {
        diags.push(
            Diagnostic::warning(
                codes::DEAD_LINK,
                format!("no route matches the link to `{to}`"),
                span,
                "this link shows no page",
            )
            .with_help("add a `@route` for it, or change the address"),
        );
    }
}

/// Whether some route other than `*` matches an address, or the address is not for the router.
fn matched(p: &Program, to: &str) -> bool {
    if !to.starts_with('/') || to.starts_with("//") {
        return true;
    }
    let path = to.split(['?', '#']).next().unwrap_or(to);
    let got: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    p.routes.iter().filter(|r| r.path != "*").any(|r| {
        let want: Vec<&str> = r.path.split('/').filter(|s| !s.is_empty()).collect();
        let rest = want.last().is_some_and(|s| s.ends_with("...}"));
        if (rest && got.len() + 1 < want.len()) || (!rest && got.len() != want.len()) {
            return false;
        }
        want.iter().enumerate().all(|(i, segment)| {
            let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
                return got.get(i) == Some(segment);
            };
            let ty = p.structs[r.component.0].fields.iter().find(|f| f.name == name).map(|f| f.ty);
            got.get(i).is_none_or(|text| ty.is_none_or(|ty| fits(p, ty, text)))
        })
    })
}

fn fits(p: &Program, ty: Ty, text: &str) -> bool {
    match p.types.kind(ty) {
        TyKind::Int => text.parse::<i64>().is_ok(),
        TyKind::Float => text.parse::<f64>().is_ok(),
        TyKind::Bool => ["true", "false", "1", "0"].contains(&text.to_lowercase().as_str()),
        _ => true,
    }
}
