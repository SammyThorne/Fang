//! The markup in a checked program, as the calls that build it, and what the compiler warns about
//! in it: text that the browser runs (P8.1) and accessibility (P8.3).

use crate::walk::{block, each_child};
use lang_diag::{Diagnostic, Diagnostics, SourceMap, Span, codes};
use lang_sema::hir::{Expr, ExprKind, Function, Program};
use std::collections::HashSet;

/// The `url` line of the front end's `html_data.txt`, and the attributes of SVG's `<animate>` and
/// `<set>`, which can set an address. Browsers do not distinguish case in the HTML they read.
const ADDRESSES: &[&str] = &[
    "action",
    "by",
    "cite",
    "data",
    "formaction",
    "from",
    "href",
    "itemid",
    "manifest",
    "ping",
    "poster",
    "src",
    "to",
    "xlink:href",
];

/// Whether a `javascript:` address in an attribute could run.
pub fn is_address(attribute: &str) -> bool {
    ADDRESSES.iter().any(|name| name.eq_ignore_ascii_case(attribute))
}

/// A name or value in a list of `str?` is `Some` of the text.
pub(crate) fn text(e: &Expr) -> &Expr {
    if let ExprKind::Some(inner) = &e.kind { inner } else { e }
}

fn literal(e: &Expr) -> Option<&str> {
    match &text(e).kind {
        ExprKind::Str(s) => Some(s),
        _ => None,
    }
}

/// The name of the markup builder that is called, such as `__h_el`, and its arguments.
fn builder<'p>(p: &'p Program, e: &'p Expr) -> Option<(&'p str, &'p [Expr])> {
    match &e.kind {
        ExprKind::ToDyn { value, .. } | ExprKind::Upcast { value, .. } => builder(p, value),
        ExprKind::Call { func, args } => {
            let name = p.functions[func.0].name.split('[').next()?;
            name.starts_with("__h_").then_some((name, &args[..]))
        }
        _ => None,
    }
}

struct Element<'p> {
    tag: &'p str,
    /// `None` is a value that is not written in the program.
    attrs: Vec<(&'p str, Option<&'p str>)>,
    events: Vec<&'p str>,
    children: &'p [Expr],
    span: Span,
}

impl<'p> Element<'p> {
    /// `__h_el(...)`, in the calls that add what changes.
    fn of(p: &'p Program, e: &'p Expr) -> Option<Element<'p>> {
        let mut changing = Vec::new();
        let mut events = Vec::new();
        let mut node = e;
        let (tag, list, children) = loop {
            match builder(p, node)? {
                ("__h_el", [tag, attrs, children]) => {
                    let (ExprKind::List(attrs), ExprKind::List(children)) = (&attrs.kind, &children.kind) else {
                        return None;
                    };
                    break (literal(tag)?, attrs, children);
                }
                ("__h_attr", [inner, name, ..]) => {
                    changing.push(literal(name)?);
                    node = inner;
                }
                ("__h_on0" | "__h_on1", [inner, event, ..]) => {
                    events.push(literal(event)?);
                    node = inner;
                }
                ("__h_class" | "__h_style" | "__h_bind" | "__h_ref" | "__h_key", [inner, ..]) => node = inner,
                _ => return None,
            }
        };
        let attrs = list.chunks(2).filter_map(|pair| {
            let name = literal(&pair[0])?;
            Some((name, if changing.contains(&name) { None } else { literal(&pair[1]) }))
        });
        Some(Element { tag, attrs: attrs.collect(), events, children, span: e.span })
    }

    fn get(&self, name: &str) -> Option<Option<&'p str>> {
        self.attrs.iter().find(|a| a.0.eq_ignore_ascii_case(name)).map(|a| a.1)
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
}

/// What is around an element in its markup.
#[derive(Clone, Copy, Default)]
struct Around {
    label: bool,
    form: bool,
    /// A component or a function, which may put it in a label.
    unknown: bool,
}

struct Lints<'a> {
    p: &'a Program,
    sources: &'a SourceMap,
    diags: &'a mut Diagnostics,
    /// What `<label for>` names in the program, and whether some name is not written there.
    labelled: HashSet<&'a str>,
    any_label: bool,
    /// Functions being read, and warnings given: a generic function is read once per instance.
    inside: Vec<usize>,
    given: HashSet<(&'static str, Span, String)>,
}

/// W0904 to W0908.
pub fn check_markup(p: &Program, sources: &SourceMap, diags: &mut Diagnostics) {
    let mut labelled = HashSet::new();
    let mut any_label = false;
    crate::each_expr(p, &mut |e| {
        let label = Element::of(p, e).filter(|e| e.tag == "label").and_then(|e| e.get("for"));
        match label {
            Some(Some(id)) => {
                labelled.insert(id);
            }
            Some(None) => any_label = true,
            None => {}
        }
    });
    let mut lints = Lints { p, sources, diags, labelled, any_label, inside: Vec::new(), given: HashSet::new() };
    // Lambdas and nested functions are read where they are made, in the markup around them.
    for f in p.functions.iter().filter(|f| !f.generic && !f.closure) {
        block(&f.body, &mut |e| lints.expr(e, Around::default()));
    }
}

impl<'a> Lints<'a> {
    fn expr(&mut self, e: &'a Expr, around: Around) {
        if self.sources.get(e.span.file).name.starts_with('<') {
            return each_child(e, &mut |c| self.expr(c, around));
        }
        if let Some(element) = Element::of(self.p, e) {
            self.element(&element, around);
            let around = Around {
                label: around.label || element.tag == "label",
                form: around.form || element.tag == "form",
                ..around
            };
            for child in element.children {
                self.expr(child, around);
            }
            return self.changing(e, around);
        }
        let mut around = around;
        match &e.kind {
            ExprKind::Closure { func, .. } => {
                let f: &'a Function = &self.p.functions[func.0];
                if !self.inside.contains(&func.0) {
                    self.inside.push(func.0);
                    block(&f.body, &mut |e| self.expr(e, around));
                    self.inside.pop();
                }
            }
            ExprKind::Call { func, args } => {
                let f = &self.p.functions[func.0];
                if f.extern_symbol.as_deref() == Some("lrt_unsafe_html") && !args.iter().all(|a| literal(a).is_some()) {
                    self.unsafe_html(e.span);
                }
                around.unknown |= !f.name.starts_with("__h_");
            }
            ExprKind::CallValue { .. } | ExprKind::DynCall { .. } | ExprKind::StructNew { .. } => around.unknown = true,
            _ => {}
        }
        each_child(e, &mut |c| self.expr(c, around));
    }

    /// What is in an element's changing attributes and handlers.
    fn changing(&mut self, e: &'a Expr, around: Around) {
        match builder(self.p, e) {
            Some(("__h_el", [_, attrs, _])) => each_child(attrs, &mut |c| self.expr(c, around)),
            Some((_, [node, rest @ ..])) => {
                self.changing(node, around);
                rest.iter().for_each(|c| self.expr(c, around));
            }
            _ => {}
        }
    }

    fn warn(&mut self, code: &'static str, span: Span, message: String, label: &str, help: &str) {
        if self.given.insert((code, span, message.clone())) {
            self.diags.push(Diagnostic::warning(code, message, span, label).with_help(help));
        }
    }

    fn unsafe_html(&mut self, span: Span) {
        self.warn(
            codes::UNSAFE_HTML,
            span,
            "`unsafe_html` puts this text in the page as HTML, without escaping it".into(),
            "is this text trusted?",
            "put markup or plain text in the hole instead; if the text must be HTML, sanitise it first",
        );
    }

    fn element(&mut self, e: &Element<'a>, around: Around) {
        let Element { tag, span, .. } = *e;
        let on = |name: &str| name.len() > 2 && name[..2].eq_ignore_ascii_case("on") && !tag.contains('-');
        for (name, value) in &e.attrs {
            let runs = on(name)
                || *name == "srcdoc"
                || (tag == "meta" && *name == "content" && e.has("http-equiv"))
                || (matches!(tag, "animate" | "set") && *name == "values");
            if value.is_none() && runs {
                self.warn(
                    codes::UNSAFE_HTML,
                    span,
                    format!("the browser may run what is in `{name}` of `<{tag}>`, and escaping does not stop it"),
                    "is this text trusted?",
                    "write the value in the markup; for an event, use `on:event={handler}`",
                );
            }
        }
        if matches!(tag, "script" | "style") && !e.children.iter().all(|c| self.is_text(c)) {
            self.warn(
                codes::UNSAFE_HTML,
                span,
                format!("what is in `<{tag}>` is code, and escaping does not make text safe there"),
                "is this text trusted?",
                "pass values in `data-` attributes; use a `css` literal or `style:property={...}` for styles",
            );
        }
        if tag == "img" && !e.has("alt") {
            self.warn(
                codes::IMAGE_WITHOUT_ALT,
                span,
                "`<img>` has no `alt`".into(),
                "people who cannot see the image get nothing",
                "describe the image in `alt=\"...\"`, or write `alt=\"\"` for one that is only decoration",
            );
        }
        let no_label_needed = match (tag, e.get("type")) {
            ("input", Some(kind)) => {
                kind.is_none_or(|kind| ["hidden", "submit", "reset", "button", "image"].contains(&kind))
            }
            ("input" | "select" | "textarea", _) => false,
            _ => true,
        };
        let named = ["aria-label", "aria-labelledby", "title"].iter().any(|a| e.has(a));
        let by_id = match e.get("id") {
            Some(Some(id)) => self.any_label || self.labelled.contains(id),
            Some(None) => true,
            None => false,
        };
        if !no_label_needed && !named && !by_id && !around.label && !around.unknown {
            self.warn(
                codes::UNLABELLED_CONTROL,
                span,
                format!("`<{tag}>` has no label"),
                "a screen reader cannot say what this is for",
                "put it in a `<label>`, name its `id` in a `<label for=\"...\">`, or add `aria-label=\"...\"`",
            );
        }
        if tag == "button" && around.form && !e.has("type") {
            self.warn(
                codes::BUTTON_WITHOUT_TYPE,
                span,
                "`<button>` in a form has no `type`".into(),
                "this button sends the form",
                "write `type=\"submit\"` if that is what it is for, or `type=\"button\"`",
            );
        }
        let mouse = ["click", "dblclick", "mousedown", "mouseup"].iter().find(|m| e.events.contains(m));
        let key = e.events.iter().any(|e| ["keydown", "keyup", "keypress"].contains(e));
        let decoration = matches!(e.get("role"), Some(Some("presentation" | "none")));
        if let Some(event) = mouse
            && !INTERACTIVE.contains(&tag)
            && !tag.contains('-')
            && !decoration
            && !(key && e.has("role"))
        {
            self.warn(
                codes::MOUSE_ONLY,
                span,
                format!("`on:{event}` on `<{tag}>` cannot be used without a mouse"),
                "this element is not a control",
                "use a `<button>`, or add a `role`, `tabindex=\"0\"` and an `on:keydown` handler; if the handler only adds to the controls inside, add `role=\"presentation\"`",
            );
        }
    }

    fn is_text(&self, child: &Expr) -> bool {
        match builder(self.p, child) {
            Some(("__h_node" | "__h_text", [inner])) => literal(inner).is_some() || self.is_text(inner),
            _ => false,
        }
    }
}

const INTERACTIVE: &[&str] = &[
    "a", "area", "audio", "button", "details", "embed", "iframe", "input", "label", "option", "select", "summary",
    "textarea", "video",
];
