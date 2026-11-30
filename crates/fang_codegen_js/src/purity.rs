//! `render` must not wait or write state (P3.2; spec "State and updates", errors F0303 and F0304).
//!
//! `render` runs once, and after that its holes run again whenever what they read changes. So
//! neither `render`, nor the holes and attribute values it builds, nor anything they call may
//! - wait (F0303): checked with the suspension analysis of `suspend.rs`;
//! - write a field, item or collection reachable from `self` (F0304).
//!
//! Event handlers and the setters of `bind:` and `ref=` are excluded: they run later, on events.
//!
//! Writes are found with a simple alias analysis. Each value carries two sets of parameters
//! ("roots"): those it may be part of (`id`), and those its fields and items may be part of
//! (`items`). A parameter is both. A field or item of a value may be part of anything the value
//! is or holds; a new list, struct or comprehension is part of nothing but holds what its
//! elements are; a call's result may be part of anything its arguments are or hold. Values of
//! types without fields (numbers, strings, booleans) have no roots. A write through a value
//! (`x.f = v`, `x[i] = v`, `x.append(v)`, ...) writes its `id` roots, and calling a function that
//! writes its parameter `j` writes the `id` roots of argument `j`. A function's written
//! parameters are found by iterating to a fixed point over the whole program.

use crate::suspend::{self, Suspension};
use lang_diag::{Diagnostic, Diagnostics, Span, codes};
use lang_sema::hir::{
    Block, Builtin, Expr, ExprKind, FPart, FuncId, LocalId, LoopSource, LoopTarget, Pattern, PatternKind, Place,
    Program, Stmt,
};
use lang_sema::types::TyKind;
use std::collections::{BTreeSet, HashMap};

type Roots = BTreeSet<usize>;

/// The root of what `use[T]()` gives: state that belongs to no parameter.
const STORE: usize = usize::MAX;

/// What a value may share memory with: see the module comment.
#[derive(Clone, Default, PartialEq)]
struct Val {
    id: Roots,
    items: Roots,
}

impl Val {
    fn param(i: usize) -> Val {
        Val { id: Roots::from([i]), items: Roots::from([i]) }
    }

    /// Everything the value is or holds.
    fn all(&self) -> Roots {
        self.id.union(&self.items).copied().collect()
    }

    /// A part of this value (a field or item): it may be anything the value is or holds.
    fn part(&self) -> Val {
        let all = self.all();
        Val { id: all.clone(), items: all }
    }

    /// A new value holding this one.
    fn holder(&self) -> Val {
        Val { id: Roots::new(), items: self.all() }
    }

    fn join(&mut self, other: Val) {
        self.id.extend(other.id);
        self.items.extend(other.items);
    }
}

/// Builtins that change their first argument.
fn mutates(op: Builtin) -> bool {
    use Builtin::*;
    matches!(
        op,
        ListAppend
            | ListExtend
            | ListInsert
            | ListPopLast
            | ListPopAt
            | ListRemove
            | ListClear
            | ListSort
            | ListSortBy
            | ListReverse
            | DictPop
            | DictDelete
            | SetAdd
            | SetDiscard
            | DictClear
    )
}

/// The markup builders whose function arguments run later, on an event: never during `render`.
const LATER: &[&str] = &["__h_on0", "__h_on1", "__h_ref"];

/// Report F0303 and F0304 for every component's `render`.
pub fn check(p: &Program, diags: &mut Diagnostics) {
    let Some(component) = p.traits.iter().position(|t| t.name == "Component") else { return };
    let Some(slot) = p.traits[component].methods.iter().position(|m| m.name == "render") else { return };
    let suspension = suspend::analyze(p);
    let writes = param_writes(p);
    for imp in &p.impls {
        if imp.trait_id.0 != component {
            continue;
        }
        if let TyKind::Struct(id) = p.types.kind(imp.ty)
            && p.structs[id.0].name == "ErrorBoundary"
        {
            continue;
        }
        let Some(render) = imp.methods.get(slot).copied().flatten() else { continue };
        let f = &p.functions[render.0];
        if f.generic || f.params.is_empty() {
            continue;
        }
        let mut walker = Walker::new(p, &writes, Some(&suspension));
        walker.vals.insert(f.params[0], Val::param(0));
        walker.run(render, &f.body);
        if let Some((span, what)) = walker.waits.first() {
            diags.push(
                Diagnostic::error(codes::RENDER_WAITS, format!("`render` cannot wait: {what}"), *span, "waits here")
                    .with_help("load data with a `Resource`, or wait in a handler or in `mount`"),
            );
        }
        if let Some((span, what)) = walker.violations.first() {
            diags.push(
                Diagnostic::error(
                    codes::RENDER_WRITES,
                    format!("`render` cannot change state: {what}"),
                    *span,
                    "writes state",
                )
                .with_help("make the change in a handler or in `mount`; `render` only describes the page"),
            );
        }
    }
}

/// For every function, the parameters it may write through.
fn param_writes(p: &Program) -> Vec<BTreeSet<usize>> {
    let mut writes: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); p.functions.len()];
    loop {
        let mut changed = false;
        for (index, f) in p.functions.iter().enumerate() {
            if f.generic || f.extern_symbol.is_some() || f.extern_js.is_some() {
                continue;
            }
            let mut walker = Walker::new(p, &writes, None);
            for (i, param) in f.params.iter().enumerate() {
                walker.vals.insert(*param, Val::param(i));
            }
            walker.run(FuncId(index), &f.body);
            let found: BTreeSet<usize> = walker.written;
            if !found.is_subset(&writes[index]) {
                writes[index].extend(found);
                changed = true;
            }
        }
        if !changed {
            return writes;
        }
    }
}

struct Walker<'a> {
    p: &'a Program,
    writes: &'a [BTreeSet<usize>],
    /// Set when checking a `render`: also collect waits, and follow holes' functions.
    suspension: Option<&'a Suspension>,
    vals: HashMap<LocalId, Val>,
    /// The locals' roots in each closure walked as part of this function.
    closures: HashMap<FuncId, HashMap<LocalId, Val>>,
    /// The function whose body is being walked, for its locals' names.
    func: FuncId,
    written: BTreeSet<usize>,
    /// Writes of root 0 (`self` of a `render`), with where and what.
    violations: Vec<(Span, String)>,
    waits: Vec<(Span, String)>,
    /// A local's roots changed during this pass, so another is needed.
    grew: bool,
}

impl<'a> Walker<'a> {
    fn new(p: &'a Program, writes: &'a [BTreeSet<usize>], suspension: Option<&'a Suspension>) -> Self {
        Walker {
            p,
            writes,
            suspension,
            vals: HashMap::new(),
            closures: HashMap::new(),
            func: FuncId(0),
            written: BTreeSet::new(),
            violations: Vec::new(),
            waits: Vec::new(),
            grew: false,
        }
    }

    /// Walk a body until the locals' roots stop growing (loops can carry aliases backwards).
    fn run(&mut self, func: FuncId, body: &Block) {
        self.func = func;
        for _ in 0..8 {
            self.grew = false;
            self.violations.clear();
            self.waits.clear();
            self.block(body);
            if !self.grew {
                break;
            }
        }
    }

    fn local(&self, local: LocalId) -> Val {
        self.vals.get(&local).cloned().unwrap_or_default()
    }

    fn assign_local(&mut self, local: LocalId, val: Val) {
        let entry = self.vals.entry(local).or_default();
        let before = entry.clone();
        entry.join(val);
        if *entry != before {
            self.grew = true;
        }
    }

    fn write(&mut self, roots: &Roots, span: Span, what: impl FnOnce() -> String) {
        self.written.extend(roots.iter().copied());
        if self.suspension.is_some() && (roots.contains(&0) || roots.contains(&STORE)) {
            self.violations.push((span, what()));
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in block {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Assign { place, value } => {
                let val = self.expr(value);
                match place {
                    Place::Local(local) => self.assign_local(*local, val),
                    Place::Field { object, index } => {
                        let target = self.expr(object);
                        let name = self.field_name(object, *index);
                        self.write(&target.id, object.span.to(value.span), || format!("it sets `{name}`"));
                        self.holds(object, val);
                    }
                    Place::Index { container, index, span } => {
                        let target = self.expr(container);
                        self.expr(index);
                        self.write(&target.id, *span, || "it sets an item of a collection it reads".into());
                        self.holds(container, val);
                    }
                }
            }
            Stmt::Expr(e) => {
                self.expr(e);
            }
            Stmt::Return(e) => {
                if let Some(e) = e {
                    self.expr(e);
                }
            }
            Stmt::If { cond, then, otherwise } => {
                self.expr(cond);
                self.block(then);
                self.block(otherwise);
            }
            Stmt::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            Stmt::For { target, source, body } => {
                let val = match source {
                    LoopSource::Range { start, stop, step } => {
                        self.expr(start);
                        self.expr(stop);
                        self.expr(step);
                        Val::default()
                    }
                    LoopSource::List(e)
                    | LoopSource::Str(e)
                    | LoopSource::DictKeys(e)
                    | LoopSource::DictValues(e)
                    | LoopSource::DictItems(e)
                    | LoopSource::Channel(e) => self.expr(e).part(),
                    LoopSource::Iterator { iterator, next } => {
                        let val = self.expr(iterator);
                        self.call_effects(*next, std::slice::from_ref(iterator), iterator.span);
                        val.part()
                    }
                };
                match target {
                    LoopTarget::Local(l) => self.assign_local(*l, val),
                    LoopTarget::Tuple(ls) => {
                        for l in ls {
                            self.assign_local(*l, val.clone());
                        }
                    }
                }
                self.block(body);
            }
            Stmt::Match { subject, cases } => {
                let val = self.expr(subject).part();
                for case in cases {
                    self.bind(&case.pattern, &val);
                    if let Some(g) = &case.guard {
                        self.expr(g);
                    }
                    self.block(&case.body);
                }
            }
            Stmt::Break | Stmt::Continue => {}
            Stmt::With { body, .. } => self.block(body),
        }
    }

    /// `object` now holds `val`: when it is a local, what it holds grows.
    fn holds(&mut self, object: &Expr, val: Val) {
        if let ExprKind::Local(l) = object.kind {
            self.assign_local(l, Val { id: Roots::new(), items: val.all() });
        }
    }

    fn bind(&mut self, pattern: &Pattern, val: &Val) {
        match &pattern.kind {
            PatternKind::Bind(l) => self.assign_local(*l, val.clone()),
            PatternKind::Variant { fields, .. } | PatternKind::Tuple(fields) | PatternKind::Or(fields) => {
                for f in fields {
                    self.bind(f, val);
                }
            }
            PatternKind::Some(inner) | PatternKind::Ok(inner) | PatternKind::Err(inner) => self.bind(inner, val),
            PatternKind::DynType { inner, .. } => self.bind(inner, val),
            PatternKind::Wild | PatternKind::Literal(_) | PatternKind::None => {}
        }
    }

    fn field_name(&self, object: &Expr, index: usize) -> String {
        let owner = match &object.kind {
            ExprKind::Local(l) => self.p.functions[self.func.0].locals.get(l.0).map(|l| l.name.clone()),
            _ => None,
        };
        let field = match self.p.types.kind(object.ty) {
            TyKind::Struct(id) => self.p.structs[id.0].fields.get(index).map(|f| f.name.clone()),
            _ => None,
        };
        match (owner, field) {
            (Some(o), Some(f)) => format!("{o}.{f}"),
            (None, Some(f)) => format!("...{f}"),
            _ => "a field".into(),
        }
    }

    /// The effects of calling `func` with `args`: its waits and the writes through its parameters.
    fn call_effects(&mut self, func: FuncId, args: &[Expr], span: Span) {
        if let Some(s) = self.suspension
            && s.functions.contains(&func)
        {
            let name = &self.p.functions[func.0].name;
            self.waits.push((span, format!("it calls `{name}`, which waits")));
        }
        let written = self.writes.get(func.0).cloned().unwrap_or_default();
        for j in written {
            if j == STORE {
                let name = self.p.functions[func.0].name.clone();
                self.write(&Roots::from([STORE]), span, || format!("it calls `{name}`, which changes a store"));
            } else if let Some(arg) = args.get(j) {
                let val = self.expr_quiet(arg);
                let name = self.p.functions[func.0].name.clone();
                self.write(&val.id, span, || format!("it calls `{name}`, which changes the state it is given"));
            }
        }
    }

    /// An expression's roots, without recording its effects a second time.
    fn expr_quiet(&mut self, e: &Expr) -> Val {
        let (v, w, g) = (self.violations.len(), self.waits.len(), self.grew);
        let val = self.expr(e);
        self.violations.truncate(v);
        self.waits.truncate(w);
        self.grew = g;
        val
    }

    /// A value made from these: it may be part of, and hold, anything they are or hold.
    fn mixed(&mut self, es: &[Expr]) -> Val {
        let mut all = Roots::new();
        for e in es {
            all.extend(self.expr(e).all());
        }
        Val { id: all.clone(), items: all }
    }

    /// A new value holding these.
    fn holding(&mut self, es: &[Expr]) -> Val {
        let mut items = Roots::new();
        for e in es {
            items.extend(self.expr(e).all());
        }
        Val { id: Roots::new(), items }
    }

    /// Walk a closure passed to a markup builder as part of `render`.
    fn closure_body(&mut self, func: FuncId, captures: &[LocalId]) {
        let f = &self.p.functions[func.0];
        let captured: Vec<(LocalId, LocalId)> = f
            .locals
            .iter()
            .enumerate()
            .filter_map(|(i, local)| Some((LocalId(i), *captures.get(local.capture?)?)))
            .collect();
        let given: Vec<Val> = captured.iter().map(|(_, outer)| self.local(*outer)).collect();
        // Local ids are per function, so the closure's locals have their own map. It is kept for
        // the next pass, so that loops inside the closure settle too.
        let inner = self.closures.remove(&func).unwrap_or_default();
        let outer_vals = std::mem::replace(&mut self.vals, inner);
        for ((local, _), val) in captured.iter().zip(given) {
            self.assign_local(*local, val);
        }
        let saved = self.func;
        self.func = func;
        self.block(&f.body);
        self.func = saved;
        let inner = std::mem::replace(&mut self.vals, outer_vals);
        for (local, outer) in captured {
            let val = inner.get(&local).cloned().unwrap_or_default();
            self.assign_local(outer, val);
        }
        self.closures.insert(func, inner);
    }

    fn expr(&mut self, e: &Expr) -> Val {
        let val = self.expr_kind(e);
        // Values without fields or items cannot be written through.
        match self.p.types.kind(e.ty) {
            TyKind::Int | TyKind::Float | TyKind::Bool | TyKind::Str | TyKind::None | TyKind::Sized(_) => {
                Val::default()
            }
            _ => val,
        }
    }

    fn expr_kind(&mut self, e: &Expr) -> Val {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::None => {
                Val::default()
            }
            ExprKind::FuncRef(_) | ExprKind::Closure { .. } => Val::default(),
            ExprKind::Local(l) => self.local(*l),
            ExprKind::Some(x) | ExprKind::Ok(x) | ExprKind::Err(x) => self.expr(x),
            ExprKind::Unary { operand, .. } => {
                self.expr(operand);
                Val::default()
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::And(lhs, rhs) | ExprKind::Or(lhs, rhs) => {
                self.expr(lhs);
                self.expr(rhs);
                Val::default()
            }
            ExprKind::IfElse { cond, then, otherwise } => {
                self.expr(cond);
                let mut val = self.expr(then);
                val.join(self.expr(otherwise));
                val
            }
            ExprKind::StructNew { fields, .. } | ExprKind::Variant { fields, .. } => self.holding(fields),
            ExprKind::List(items) | ExprKind::Tuple(items) => self.holding(items),
            ExprKind::Dict(pairs) => {
                let mut items = Roots::new();
                for (k, v) in pairs {
                    items.extend(self.expr(k).all());
                    items.extend(self.expr(v).all());
                }
                Val { id: Roots::new(), items }
            }
            ExprKind::Field { object, .. } | ExprKind::TupleGet { tuple: object, .. } => self.expr(object).part(),
            ExprKind::Index { container, index } => {
                self.expr(index);
                self.expr(container).part()
            }
            ExprKind::Slice { container, start, stop } => {
                if let Some(s) = start {
                    self.expr(s);
                }
                if let Some(s) = stop {
                    self.expr(s);
                }
                self.expr(container).holder()
            }
            ExprKind::FString(parts) => {
                for part in parts {
                    if let FPart::Value { expr, .. } = part {
                        self.expr(expr);
                    }
                }
                Val::default()
            }
            ExprKind::ToDyn { value, .. } | ExprKind::Upcast { value, .. } | ExprKind::Try { value, .. } => {
                self.expr(value)
            }
            ExprKind::BoundMethod { receiver, .. } => self.expr(receiver).holder(),
            ExprKind::Builtin { op, args } => {
                if self.suspension.is_some() && suspend::waits(*op) {
                    self.waits.push((e.span, "it waits for a task, channel or lock".into()));
                }
                if mutates(*op)
                    && let Some(first) = args.first()
                {
                    let target = self.expr(first);
                    self.write(&target.id, e.span, || "it changes a collection it reads".into());
                    let added = self.holding(&args[1..]);
                    self.holds(first, added.clone());
                    // What a pop or get returns comes out of the collection.
                    return target.part();
                }
                match op {
                    Builtin::ListCopy | Builtin::Copy | Builtin::Freeze => {
                        let val = self.mixed(args);
                        Val { id: Roots::new(), items: val.items }
                    }
                    _ => self.mixed(args),
                }
            }
            ExprKind::Call { func, args } => {
                // Instances of generic builders are named like `__h_on0[None]`.
                let full = self.p.functions[func.0].name.as_str();
                let name = full.split('[').next().unwrap_or(full);
                if self.suspension.is_some() && name.starts_with("__h_") {
                    // A markup builder: its functions run as part of `render`, except handlers
                    // and the setters of bindings and refs.
                    let later = LATER.contains(&name);
                    let closures: Vec<(usize, FuncId, Vec<LocalId>)> = args
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| match &a.kind {
                            ExprKind::Closure { func, captures } => Some((i, *func, captures.clone())),
                            _ => None,
                        })
                        .collect();
                    let last = closures.last().map(|c| c.0);
                    for (i, func, captures) in closures {
                        let setter = name == "__h_bind" && Some(i) == last;
                        if !later && !setter {
                            self.closure_body(func, &captures);
                        }
                    }
                    for a in args {
                        if !matches!(a.kind, ExprKind::Closure { .. }) {
                            self.expr(a);
                        }
                    }
                    return Val::default();
                }
                if self.p.functions[func.0].extern_symbol.as_deref() == Some("lrt_use") {
                    return Val::param(STORE);
                }
                let val = self.mixed(args);
                self.call_effects(*func, args, e.span);
                val
            }
            ExprKind::DynCall { receiver, trait_id, method, args, .. } => {
                if let Some(s) = self.suspension
                    && s.dyn_methods.contains(&(*trait_id, *method))
                {
                    self.waits.push((e.span, "it calls a method that waits".into()));
                }
                let mut val = self.expr(receiver).part();
                val.join(self.mixed(args));
                val
            }
            ExprKind::CallValue { callee, args } => {
                if let Some(s) = self.suspension
                    && s.values
                {
                    self.waits
                        .push((e.span, "it calls a function value, and some function used as a value waits".into()));
                }
                let mut val = self.expr(callee).part();
                val.join(self.mixed(args));
                val
            }
            ExprKind::Spawn { callee, args, .. } => {
                if let Some(c) = callee {
                    self.expr(c);
                }
                self.mixed(args);
                Val::default()
            }
            ExprKind::Block { stmts, value } => {
                self.block(stmts);
                self.expr(value)
            }
        }
    }
}
