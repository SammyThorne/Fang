//! Expressions and patterns. Every compound expression is parenthesised, so JS precedence never
//! matters.

use crate::markup::{is_address, text};
use crate::{Gen, lit, prop};
use lang_diag::FileId;
use lang_sema::hir::{BinaryOp, Conversion, Expr, ExprKind, FPart, Pattern, PatternKind, Stmt, UnaryOp};
use lang_sema::types::{Ty, TyKind};

impl Gen<'_> {
    pub(crate) fn field_name(&self, object_ty: Ty, index: usize) -> String {
        match self.kind(object_ty) {
            TyKind::Struct(id) => prop(&self.p.structs[id.0].fields[index].name),
            other => unreachable!("field access on {other:?}"),
        }
    }

    fn is_simple_scalar(&self, ty: Ty) -> bool {
        matches!(
            self.kind(ty),
            TyKind::Int | TyKind::Float | TyKind::Bool | TyKind::Str | TyKind::Sized(_) | TyKind::None
        )
    }

    /// An `int` operation; debug builds check that its result is exact (decision F7).
    fn int_op(&self, ty: Ty, op: &str, a: &str, b: &str) -> String {
        if self.debug && matches!(self.kind(ty), TyKind::Int) {
            return format!("rt_ci(\"{op}\", {a}, {b})");
        }
        match op {
            "neg" => format!("(-{a})"),
            "**" => format!("({a} ** {b})"),
            _ => format!("({a} {op} {b})"),
        }
    }

    /// An argument of a markup builder: a closure captures copies of its cells, and remembers
    /// its function and captures so the runtime can tell when one made again is the same.
    fn markup_arg(&mut self, arg: &Expr) -> String {
        match &arg.kind {
            ExprKind::Closure { func, captures } => {
                let f = self.fname(*func);
                let cells: Vec<String> =
                    captures.iter().map(|c| format!("{{ v: {}.v }}", self.local_cell(*c))).collect();
                format!("rt_cl({f}, [{}])", cells.join(", "))
            }
            _ => self.expr(arg),
        }
    }

    /// In a file with `css` literals, the elements that markup makes have the file's scope class
    /// (P4.7): in the `class` attribute written there, or in one added for it.
    ///
    /// An address from a hole goes through the URL filter here whatever type the hole has: the
    /// front end filters the ones that are plain `str` (P8.1).
    fn finish_markup(&mut self, builder: &str, args: &[Expr], file: FileId, parts: &mut [String]) {
        let scope = self.scopes.get(&file).map(String::as_str);
        let is_url = |e: &Expr| matches!(&text(e).kind, ExprKind::Str(name) if is_address(name));
        let is_class = |e: &Expr| matches!(&text(e).kind, ExprKind::Str(name) if name == "class");
        match (builder, args) {
            ("__h_el", [_, Expr { kind: ExprKind::List(attrs), .. }, _]) => {
                let mut texts: Vec<String> = attrs.iter().map(|a| self.expr(a)).collect();
                for i in (0..attrs.len()).step_by(2).filter(|i| is_url(&attrs[*i])) {
                    if !self.filtered(text(&attrs[i + 1])) {
                        texts[i + 1] = format!("rt_h_url({})", texts[i + 1]);
                    }
                }
                match ((0..attrs.len()).step_by(2).find(|i| is_class(&attrs[*i])), scope) {
                    (_, None) => {}
                    (None, Some(scope)) => texts.extend([lit("class"), lit(scope)]),
                    (Some(i), Some(scope)) => {
                        match &text(&attrs[i + 1]).kind {
                            ExprKind::Str(s) if s.trim_matches('\0').is_empty() => texts[i + 1] = lit(scope),
                            ExprKind::Str(s) => texts[i + 1] = lit(&format!("{s} {scope}")),
                            // What a `__h_attr` around this call fills in.
                            ExprKind::None => {}
                            _ => texts[i + 1] = format!("rt_scope({}, {})", texts[i + 1], lit(scope)),
                        }
                    }
                }
                parts[1] = format!("[{}]", texts.join(", "));
            }
            ("__h_attr", [_, name, _]) if is_class(name) => {
                if let Some(scope) = scope {
                    parts[2] = format!("rt_scoped({}, {})", parts[2], lit(scope));
                }
            }
            ("__h_attr", [_, name, value]) if is_url(name) && !self.filtered(value) => {
                parts[2] = format!("rt_url_of({})", parts[2]);
            }
            _ => {}
        }
    }

    /// Whether an attribute's value, or what a function for it returns, is written in the program
    /// or is already filtered.
    fn filtered(&self, value: &Expr) -> bool {
        match &text(value).kind {
            ExprKind::Str(_) | ExprKind::None => true,
            ExprKind::Call { func, .. } => self.p.functions[func.0].name == "__h_url",
            ExprKind::Closure { func, .. } | ExprKind::FuncRef(func) => {
                matches!(&self.p.functions[func.0].body[..], [Stmt::Return(Some(e))] if self.filtered(e))
            }
            _ => false,
        }
    }

    fn args(&mut self, args: &[Expr]) -> String {
        let parts: Vec<String> = args.iter().map(|a| self.expr(a)).collect();
        parts.join(", ")
    }

    /// The text `print`, `str()` and f-strings show for a value.
    pub(crate) fn display(&mut self, value: &Expr) -> String {
        let js = self.expr(value);
        match self.kind(value.ty) {
            TyKind::Str => js,
            TyKind::Int => format!("String({js})"),
            _ => {
                let td = self.td(value.ty);
                format!("rt_disp({js}, {td})")
            }
        }
    }

    pub(crate) fn expr(&mut self, e: &Expr) -> String {
        let js = self.expr_value(e);
        // A nested container or a captured alias need not go through a struct getter
        // inside the effect that uses it. Subscribe that effect to the value it reads.
        // Field getters already do this; fresh literals have no other owners.
        if self.reactive
            && crate::is_collection(self.kind(e.ty))
            && !matches!(e.kind, ExprKind::Field { .. } | ExprKind::List(_) | ExprKind::Dict(_))
        {
            format!("rt_track_c({js})")
        } else {
            js
        }
    }

    fn expr_value(&mut self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(n) => {
                if *n < 0 {
                    format!("({n})")
                } else {
                    n.to_string()
                }
            }
            ExprKind::Float(x) => {
                if x.is_nan() {
                    "NaN".into()
                } else if x.is_infinite() {
                    if *x > 0.0 { "Infinity".into() } else { "(-Infinity)".into() }
                } else {
                    let text = format!("{x:?}");
                    if text.starts_with('-') { format!("({text})") } else { text }
                }
            }
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Str(s) => lit(s),
            ExprKind::None => match self.kind(e.ty) {
                TyKind::None => "undefined".into(),
                _ => "null".into(),
            },
            ExprKind::Some(inner) => self.expr(inner),
            ExprKind::Local(id) => self.local(*id),
            ExprKind::Call { func, args } => {
                let f = self.fname(*func);
                // Functions passed to the markup builders (`__h_dyn`, `__h_on0`, ...) keep the
                // values they close over as they were when the markup was made, so a handler
                // made in a loop sees its own item (decision F23).
                let a = if self.p.functions[func.0].name.starts_with("__h_") {
                    let mut parts: Vec<String> = args.iter().map(|a| self.markup_arg(a)).collect();
                    self.finish_markup(&self.p.functions[func.0].name, args, e.span.file, &mut parts);
                    parts.join(", ")
                } else {
                    self.args(args)
                };
                self.call_of(*func, format!("{f}({a})"))
            }
            ExprKind::Builtin { op, args } => self.builtin(*op, args, e),
            ExprKind::Unary { op, operand } => {
                let x = self.expr(operand);
                match op {
                    UnaryOp::IntNeg => self.int_op(e.ty, "neg", &x, "0"),
                    UnaryOp::FloatNeg => format!("(-{x})"),
                    UnaryOp::Not => format!("(!{x})"),
                    UnaryOp::IntInvert => format!("(-{x} - 1)"),
                }
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, e),
            ExprKind::And(a, b) => {
                let (a, b) = (self.expr(a), self.expr(b));
                format!("({a} && {b})")
            }
            ExprKind::Or(a, b) => {
                let (a, b) = (self.expr(a), self.expr(b));
                format!("({a} || {b})")
            }
            ExprKind::IfElse { cond, then, otherwise } => {
                let (c, t, o) = (self.expr(cond), self.expr(then), self.expr(otherwise));
                format!("({c} ? {t} : {o})")
            }
            ExprKind::StructNew { id, fields } => {
                let class = self.struct_class(*id);
                let a = self.args(fields);
                format!("new {class}({a})")
            }
            ExprKind::Field { object, index } => {
                let name = self.field_name(object.ty, *index);
                let o = self.expr(object);
                format!("{o}.{name}")
            }
            ExprKind::List(items) | ExprKind::Tuple(items) => {
                let a = self.args(items);
                format!("[{a}]")
            }
            ExprKind::Dict(entries) => {
                let key_ty = match self.kind(e.ty) {
                    TyKind::Dict(k, _) | TyKind::FrozenDict(k, _) => *k,
                    other => unreachable!("dict literal of type {other:?}"),
                };
                let td = self.td(key_ty);
                let parts: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| {
                        let (k, v) = (self.expr(k), self.expr(v));
                        format!("[{k}, {v}]")
                    })
                    .collect();
                format!("rt_dict({td}, [{}])", parts.join(", "))
            }
            ExprKind::TupleGet { tuple, index } => {
                let t = self.expr(tuple);
                format!("{t}[{index}]")
            }
            ExprKind::Index { container, index } => {
                let at = self.where_(e.span);
                let (c, i) = (self.expr(container), self.expr(index));
                match self.kind(container.ty) {
                    TyKind::List(_) | TyKind::FrozenList(_) => format!("rt_lidx({c}, {i}, {at})"),
                    TyKind::Dict(k, _) | TyKind::FrozenDict(k, _) => {
                        let td = self.td(*k);
                        format!("rt_dget({c}, {i}, {td}, {at})")
                    }
                    TyKind::Tuple(_) => format!("{c}[{i}]"),
                    other => unreachable!("indexing {other:?}"),
                }
            }
            ExprKind::Slice { container, start, stop } => {
                let c = self.expr(container);
                let a = start.as_ref().map_or("undefined".into(), |s| self.expr(s));
                let b = stop.as_ref().map_or("undefined".into(), |s| self.expr(s));
                match self.kind(container.ty) {
                    TyKind::Str => format!("rt_sslice({c}, {a}, {b})"),
                    _ => format!("rt_lslice({c}, {a}, {b})"),
                }
            }
            ExprKind::FString(parts) => self.fstring(parts),
            ExprKind::Variant { index, fields } => {
                let a = self.args(fields);
                format!("{{ t: {index}, f: [{a}] }}")
            }
            ExprKind::Ok(v) => {
                let v = self.expr(v);
                format!("{{ ok: true, v: {v} }}")
            }
            ExprKind::Err(v) => {
                let v = self.expr(v);
                format!("{{ ok: false, e: {v} }}")
            }
            ExprKind::ToDyn { value, trait_id } => {
                let vt = self.vtable(value.ty, *trait_id);
                let v = self.expr(value);
                format!("{{ v: {v}, vt: {vt} }}")
            }
            ExprKind::Upcast { value, path } => {
                let v = self.expr(value);
                let steps: String = path.iter().map(|p| format!("[{}]", p + 1)).collect();
                format!("((r) => ({{ v: r.v, vt: r.vt{steps} }}))({v})")
            }
            ExprKind::DynCall { receiver, trait_id, path, method, args } => {
                let r = self.expr(receiver);
                let a = self.args(args);
                let steps: String = path.iter().map(|p| format!("[{}]", p + 1)).collect();
                let slot = 1 + self.p.traits[trait_id.0].supertraits.len() + method;
                let comma = if a.is_empty() { "" } else { ", " };
                // Arguments are evaluated outside the arrow function, where `await` is allowed.
                let call = format!("((r, ...a) => r.vt{steps}[{slot}](r.v, ...a))({r}{comma}{a})");
                if self.suspension.dyn_methods.contains(&(*trait_id, *method)) && self.is_async() {
                    self.awaited(call)
                } else {
                    call
                }
            }
            ExprKind::Try { value, conversion } => {
                self.uses_try = true;
                let v = self.expr(value);
                match self.kind(value.ty) {
                    TyKind::Option(_) => format!("rt_try_option({v})"),
                    TyKind::Result(_, err) => {
                        let err = *err;
                        match conversion {
                            Conversion::Identity => format!("rt_try_result({v})"),
                            Conversion::ToDyn(trait_id) => {
                                let vt = self.vtable(err, *trait_id);
                                format!("rt_try_result({v}, (x) => ({{ v: x, vt: {vt} }}))")
                            }
                            Conversion::Upcast(path) => {
                                let steps: String = path.iter().map(|p| format!("[{}]", p + 1)).collect();
                                format!("rt_try_result({v}, (x) => ({{ v: x.v, vt: x.vt{steps} }}))")
                            }
                        }
                    }
                    other => unreachable!("`?` on {other:?}"),
                }
            }
            ExprKind::Closure { func, captures } => {
                let f = self.fname(*func);
                let cells: Vec<String> = captures.iter().map(|c| self.local_cell(*c)).collect();
                format!("((e) => (...a) => {f}(e, ...a))([{}])", cells.join(", "))
            }
            ExprKind::FuncRef(func) => self.fname(*func),
            ExprKind::BoundMethod { receiver, func } => {
                let f = self.fname(*func);
                let r = self.expr(receiver);
                format!("((r) => (...a) => {f}(r, ...a))({r})")
            }
            ExprKind::CallValue { callee, args } => {
                let c = self.expr(callee);
                let a = self.args(args);
                if self.suspension.values && self.is_async() {
                    self.awaited(format!("({c})({a})"))
                } else {
                    format!("({c})({a})")
                }
            }
            ExprKind::Spawn { func, callee, args } => {
                let a = self.args(args);
                let target = match (func, callee) {
                    (Some(f), _) => self.fname(*f),
                    (None, Some(c)) => format!("({})", self.expr(c)),
                    (None, None) => unreachable!("spawn of nothing"),
                };
                let start = format!("() => {target}(...a)");
                let start = if self.uses_stores { format!("rt_bound({start})") } else { start };
                format!("((...a) => new RtTask({start}))({a})")
            }
            ExprKind::Block { stmts, value } => {
                // Statements inside an expression: an arrow function called at once. Locals
                // are declared at the top of the enclosing function, so it can assign them.
                let saved = std::mem::take(&mut self.out);
                let saved_indent = self.indent;
                // Nested under the current line, so no line of it starts a column (the
                // tree-shaker's rule) once the function body is re-indented.
                self.indent = saved_indent.max(1) + 1;
                self.block(stmts);
                let v = self.expr(value);
                self.line(&format!("return {v};"));
                let body = std::mem::replace(&mut self.out, saved);
                self.indent = saved_indent;
                if self.is_async() {
                    self.awaited(format!("(async () => {{\n{body}}})()"))
                } else {
                    format!("(() => {{\n{body}}})()")
                }
            }
        }
    }

    fn fstring(&mut self, parts: &[FPart]) -> String {
        if parts.is_empty() {
            return "\"\"".into();
        }
        let mut pieces = Vec::new();
        for part in parts {
            pieces.push(match part {
                FPart::Literal(text) => lit(text),
                FPart::Value { expr, spec: None, repr: false } => self.display(expr),
                FPart::Value { expr, spec: None, repr: true } => {
                    let td = self.td(expr.ty);
                    let v = self.expr(expr);
                    format!("rt_repr({v}, {td})")
                }
                FPart::Value { expr, spec: Some(spec), repr } => {
                    let v = self.expr(expr);
                    let spec = lit(spec);
                    if *repr {
                        let td = self.td(expr.ty);
                        format!("rt_fmt_str(rt_repr({v}, {td}), {spec})")
                    } else {
                        match self.kind(expr.ty) {
                            TyKind::Int => format!("rt_fmt_int({v}, {spec})"),
                            TyKind::Sized(k) if !k.is_float() => format!("rt_fmt_int({v}, {spec})"),
                            TyKind::Float | TyKind::Sized(_) => format!("rt_fmt_float({v}, {spec})"),
                            TyKind::Str => format!("rt_fmt_str({v}, {spec})"),
                            _ => {
                                let td = self.td(expr.ty);
                                format!("rt_fmt_str(rt_disp({v}, {td}), {spec})")
                            }
                        }
                    }
                }
            });
        }
        format!("({})", pieces.join(" + "))
    }

    fn binary(&mut self, op: BinaryOp, lhs: &Expr, rhs: &Expr, e: &Expr) -> String {
        use BinaryOp::*;
        let operand_ty = lhs.ty;
        if matches!(op, Is | IsNot) && matches!(rhs.kind, ExprKind::None) {
            let a = self.expr(lhs);
            return if op == Is { format!("({a} === null)") } else { format!("({a} !== null)") };
        }
        if matches!(op, In | NotIn) {
            let (a, b) = (self.expr(lhs), self.expr(rhs));
            let test = match self.kind(rhs.ty) {
                TyKind::Str => format!("{b}.includes({a})"),
                TyKind::List(elem) | TyKind::FrozenList(elem) => {
                    let td = self.td(*elem);
                    format!("rt_lin({a}, {b}, {td})")
                }
                TyKind::Tuple(_) => {
                    let td = self.td(lhs.ty);
                    format!("rt_lin({a}, {b}, {td})")
                }
                _ => format!("{b}.has({a})"),
            };
            return if op == In { format!("({test})") } else { format!("(!{test})") };
        }
        let (a, b) = (self.expr(lhs), self.expr(rhs));
        let at = || self.where_(e.span);
        match op {
            IntAdd => self.int_op(e.ty, "+", &a, &b),
            IntSub => self.int_op(e.ty, "-", &a, &b),
            IntMul => self.int_op(e.ty, "*", &a, &b),
            IntFloorDiv => format!("rt_floordiv({a}, {b}, {})", at()),
            IntMod => format!("rt_mod({a}, {b}, {})", at()),
            IntPow => {
                let checked = self.debug && matches!(self.kind(e.ty), TyKind::Int);
                format!("rt_ipow({a}, {b}, {}, {checked})", at())
            }
            IntAnd => format!("rt_bits(\"&\", {a}, {b})"),
            IntOr => format!("rt_bits(\"|\", {a}, {b})"),
            IntXor => format!("rt_bits(\"^\", {a}, {b})"),
            IntShl => format!("rt_bits(\"<<\", {a}, {b})"),
            IntShr => format!("rt_bits(\">>\", {a}, {b})"),
            IntTrueDiv => format!("rt_truediv({a}, {b}, {})", at()),
            FloatAdd => format!("({a} + {b})"),
            FloatSub => format!("({a} - {b})"),
            FloatMul => format!("({a} * {b})"),
            FloatDiv => format!("({a} / {b})"),
            FloatFloorDiv => format!("Math.floor({a} / {b})"),
            FloatMod => format!("rt_fmod({a}, {b})"),
            FloatPow => format!("({a} ** {b})"),
            StrConcat => format!("({a} + {b})"),
            StrRepeat => format!("rt_srepeat({a}, {b})"),
            ListConcat => format!("[...{a}, ...{b}]"),
            Is => format!("({a} === {b})"),
            IsNot => format!("({a} !== {b})"),
            Eq | NotEq => {
                let test = if self.is_simple_scalar(operand_ty) {
                    format!("{a} === {b}")
                } else {
                    let td = self.td(operand_ty);
                    format!("rt_eq({a}, {b}, {td})")
                };
                if op == Eq { format!("({test})") } else { format!("(!({test}))") }
            }
            Lt | Le | Gt | Ge => {
                let sym = match op {
                    Lt => "<",
                    Le => "<=",
                    Gt => ">",
                    _ => ">=",
                };
                match self.kind(operand_ty) {
                    TyKind::Int | TyKind::Float | TyKind::Sized(_) => format!("({a} {sym} {b})"),
                    _ => {
                        let td = self.td(operand_ty);
                        format!("(rt_cmp({a}, {b}, {td}) {sym} 0)")
                    }
                }
            }
            In | NotIn => unreachable!("handled above"),
        }
    }

    /// A JS condition that is true when `subject` (a JS name) matches, assigning bound locals as
    /// it goes.
    pub(crate) fn pattern(&mut self, pattern: &Pattern, subject: &str) -> String {
        match &pattern.kind {
            PatternKind::Wild => "true".into(),
            PatternKind::Bind(id) => {
                let l = self.local(*id);
                format!("(({l} = {subject}), true)")
            }
            PatternKind::Literal(value) => {
                let v = self.expr(value);
                format!("{subject} === {v}")
            }
            PatternKind::Variant { index, fields } => {
                let mut parts = vec![format!("{subject}.t === {index}")];
                for (i, field) in fields.iter().enumerate() {
                    if !matches!(field.kind, PatternKind::Wild) {
                        parts.push(self.pattern(field, &format!("{subject}.f[{i}]")));
                    }
                }
                format!("({})", parts.join(" && "))
            }
            PatternKind::Some(inner) => {
                let p = self.pattern(inner, subject);
                format!("({subject} !== null && {p})")
            }
            PatternKind::None => format!("{subject} === null"),
            PatternKind::Ok(inner) => {
                let p = self.pattern(inner, &format!("{subject}.v"));
                format!("({subject}.ok && {p})")
            }
            PatternKind::Err(inner) => {
                let p = self.pattern(inner, &format!("{subject}.e"));
                format!("(!{subject}.ok && {p})")
            }
            PatternKind::Tuple(items) => {
                let parts: Vec<String> =
                    items.iter().enumerate().map(|(i, item)| self.pattern(item, &format!("{subject}[{i}]"))).collect();
                if parts.is_empty() { "true".into() } else { format!("({})", parts.join(" && ")) }
            }
            PatternKind::Or(alternatives) => {
                let parts: Vec<String> = alternatives.iter().map(|alt| self.pattern(alt, subject)).collect();
                format!("({})", parts.join(" || "))
            }
            PatternKind::DynType { ty, inner } => {
                let td = self.td(*ty);
                let p = self.pattern(inner, &format!("{subject}.v"));
                format!("({subject}.vt[0] === {td} && {p})")
            }
        }
    }
}
