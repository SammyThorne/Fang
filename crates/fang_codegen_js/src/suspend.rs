//! Suspension inference (P1.9, decision F8).
//!
//! The language has no `async` or `await`: `t.join()`, `ch.recv()` and `time.sleep(s)` look like
//! ordinary calls. In JavaScript they must wait on promises, so every function that can reach
//! one of them is emitted as an `async function`, and its callers `await` it.
//!
//! A function suspends when its body
//! - uses a waiting built-in (`join`, `join_timeout`, channel `send`/`recv`, `for x in channel`,
//!   `mutex.lock()`), or is bound to a waiting extern (`time.sleep`);
//! - calls a function that suspends, directly, as a user iterator's `next`, or as a `with`
//!   value's `exit`;
//! - calls a function value, when any function used as a value suspends (calls through values
//!   are not tracked to their targets);
//! - calls a trait method through a trait object, when any implementation of that method
//!   suspends.
//!
//! The target of `spawn` runs in its own task, so spawning never makes the spawner suspend.
//!
//! Not covered: a `sort(key=f)` whose key function suspends, and a user `Display`, `Eq` or
//! `Ord` method that suspends when the runtime calls it while printing, comparing or sorting.
//! Those callbacks are called synchronously.

use lang_diag::Span;
use lang_sema::hir::{
    Block, Builtin, Expr, ExprKind, FuncId, LoopSource, Pattern, PatternKind, Program, Stmt, WithExit,
};
use lang_sema::types::{StructId, TraitId};
use std::collections::HashSet;

/// Externs whose JS implementation returns a promise.
pub(crate) const WAITING_EXTERNS: &[&str] = &[
    "lrt_time_sleep",
    "lrt_http_exchange",
    "lrt_test_settle",
    "lrt_test_end",
    "lrt_test_render",
    "lrt_test_find",
    "lrt_test_html",
    "lrt_test_click",
    "lrt_test_type",
];

/// Built-ins that wait.
pub(crate) fn waits(op: Builtin) -> bool {
    matches!(
        op,
        Builtin::TaskJoin | Builtin::TaskJoinTimeout | Builtin::ChannelSend | Builtin::ChannelRecv | Builtin::MutexLock
    )
}

#[derive(Default)]
struct Facts {
    waits: bool,
    calls: Vec<FuncId>,
    calls_values: bool,
    dyn_calls: Vec<(TraitId, usize)>,
    made: Vec<Made>,
}

/// A struct made by a constructor call, with its first field when that is a string literal.
pub(crate) struct Made {
    pub(crate) id: StructId,
    pub(crate) text: Option<String>,
    pub(crate) span: Span,
}

/// For each function, the functions it calls or uses as values, and the structs it makes.
pub(crate) fn reached(p: &Program) -> Vec<(Vec<FuncId>, Vec<Made>)> {
    p.functions
        .iter()
        .map(|f| {
            let mut facts = Facts::default();
            let mut taken = HashSet::new();
            if !f.generic {
                block(&f.body, &mut facts, &mut taken);
            }
            facts.calls.extend(taken);
            (facts.calls, facts.made)
        })
        .collect()
}

pub(crate) struct Suspension {
    pub(crate) functions: HashSet<FuncId>,
    /// Some function used as a value suspends, so calls through function values are awaited.
    pub(crate) values: bool,
    /// Trait methods with an implementation that suspends, so calls through trait objects to
    /// them are awaited.
    pub(crate) dyn_methods: HashSet<(TraitId, usize)>,
}

pub(crate) fn analyze(p: &Program) -> Suspension {
    let mut taken: HashSet<FuncId> = HashSet::new();
    let facts: Vec<Facts> = p
        .functions
        .iter()
        .map(|f| {
            let mut facts = Facts::default();
            if f.extern_symbol.as_deref().is_some_and(|s| WAITING_EXTERNS.contains(&s)) {
                facts.waits = true;
            }
            if !f.generic {
                block(&f.body, &mut facts, &mut taken);
            }
            facts
        })
        .collect();
    let mut s = Suspension { functions: HashSet::new(), values: false, dyn_methods: HashSet::new() };
    for (index, f) in facts.iter().enumerate() {
        if f.waits {
            s.functions.insert(FuncId(index));
        }
    }
    loop {
        s.values = taken.iter().any(|f| s.functions.contains(f));
        for imp in &p.impls {
            for (slot, method) in imp.methods.iter().enumerate() {
                if method.is_some_and(|m| s.functions.contains(&m)) {
                    s.dyn_methods.insert((imp.trait_id, slot));
                }
            }
        }
        let mut changed = false;
        for (index, f) in facts.iter().enumerate() {
            let id = FuncId(index);
            if s.functions.contains(&id) {
                continue;
            }
            let suspends = f.calls.iter().any(|c| s.functions.contains(c))
                || (f.calls_values && s.values)
                || f.dyn_calls.iter().any(|m| s.dyn_methods.contains(m));
            if suspends {
                s.functions.insert(id);
                changed = true;
            }
        }
        if !changed {
            return s;
        }
    }
}

fn block(b: &Block, facts: &mut Facts, taken: &mut HashSet<FuncId>) {
    for st in b {
        stmt(st, facts, taken);
    }
}

fn stmt(st: &Stmt, facts: &mut Facts, taken: &mut HashSet<FuncId>) {
    match st {
        Stmt::Assign { place, value } => {
            match place {
                lang_sema::hir::Place::Local(_) => {}
                lang_sema::hir::Place::Field { object, .. } => expr(object, facts, taken),
                lang_sema::hir::Place::Index { container, index, .. } => {
                    expr(container, facts, taken);
                    expr(index, facts, taken);
                }
            }
            expr(value, facts, taken);
        }
        Stmt::Expr(e) | Stmt::Return(Some(e)) => expr(e, facts, taken),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        Stmt::If { cond, then, otherwise } => {
            expr(cond, facts, taken);
            block(then, facts, taken);
            block(otherwise, facts, taken);
        }
        Stmt::While { cond, body } => {
            expr(cond, facts, taken);
            block(body, facts, taken);
        }
        Stmt::For { source, body, .. } => {
            match source {
                LoopSource::Range { start, stop, step } => {
                    expr(start, facts, taken);
                    expr(stop, facts, taken);
                    expr(step, facts, taken);
                }
                LoopSource::List(e)
                | LoopSource::Str(e)
                | LoopSource::DictKeys(e)
                | LoopSource::DictValues(e)
                | LoopSource::DictItems(e) => expr(e, facts, taken),
                LoopSource::Iterator { iterator, next } => {
                    expr(iterator, facts, taken);
                    facts.calls.push(*next);
                }
                LoopSource::Channel(e) => {
                    facts.waits = true;
                    expr(e, facts, taken);
                }
            }
            block(body, facts, taken);
        }
        Stmt::Match { subject, cases } => {
            expr(subject, facts, taken);
            for case in cases {
                pattern(&case.pattern, facts, taken);
                if let Some(g) = &case.guard {
                    expr(g, facts, taken);
                }
                block(&case.body, facts, taken);
            }
        }
        Stmt::With { exit, body, .. } => {
            if let WithExit::Method(f) = exit {
                facts.calls.push(*f);
            }
            block(body, facts, taken);
        }
    }
}

fn pattern(p: &Pattern, facts: &mut Facts, taken: &mut HashSet<FuncId>) {
    match &p.kind {
        PatternKind::Literal(e) => expr(e, facts, taken),
        PatternKind::Variant { fields: items, .. } | PatternKind::Tuple(items) | PatternKind::Or(items) => {
            for i in items {
                pattern(i, facts, taken);
            }
        }
        PatternKind::Some(i) | PatternKind::Ok(i) | PatternKind::Err(i) => pattern(i, facts, taken),
        PatternKind::DynType { inner, .. } => pattern(inner, facts, taken),
        PatternKind::Wild | PatternKind::Bind(_) | PatternKind::None => {}
    }
}

fn exprs(es: &[Expr], facts: &mut Facts, taken: &mut HashSet<FuncId>) {
    for e in es {
        expr(e, facts, taken);
    }
}

fn expr(e: &Expr, facts: &mut Facts, taken: &mut HashSet<FuncId>) {
    match &e.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::None
        | ExprKind::Local(_) => {}
        ExprKind::Some(x)
        | ExprKind::Unary { operand: x, .. }
        | ExprKind::Field { object: x, .. }
        | ExprKind::TupleGet { tuple: x, .. }
        | ExprKind::Ok(x)
        | ExprKind::Err(x)
        | ExprKind::ToDyn { value: x, .. }
        | ExprKind::Upcast { value: x, .. }
        | ExprKind::Try { value: x, .. } => expr(x, facts, taken),
        ExprKind::Call { func, args } => {
            facts.calls.push(*func);
            exprs(args, facts, taken);
        }
        ExprKind::Builtin { op, args } => {
            if waits(*op) {
                facts.waits = true;
            }
            exprs(args, facts, taken);
        }
        ExprKind::Binary { lhs, rhs, .. } | ExprKind::And(lhs, rhs) | ExprKind::Or(lhs, rhs) => {
            expr(lhs, facts, taken);
            expr(rhs, facts, taken);
        }
        ExprKind::IfElse { cond, then, otherwise } => {
            expr(cond, facts, taken);
            expr(then, facts, taken);
            expr(otherwise, facts, taken);
        }
        ExprKind::StructNew { id, fields } => {
            let text = fields.first().and_then(|f| match &f.kind {
                ExprKind::Str(s) => Some(s.clone()),
                _ => None,
            });
            facts.made.push(Made { id: *id, text, span: e.span });
            exprs(fields, facts, taken);
        }
        ExprKind::List(items) | ExprKind::Tuple(items) | ExprKind::Variant { fields: items, .. } => {
            exprs(items, facts, taken)
        }
        ExprKind::Dict(entries) => {
            for (k, v) in entries {
                expr(k, facts, taken);
                expr(v, facts, taken);
            }
        }
        ExprKind::Index { container, index } => {
            expr(container, facts, taken);
            expr(index, facts, taken);
        }
        ExprKind::Slice { container, start, stop } => {
            expr(container, facts, taken);
            if let Some(s) = start {
                expr(s, facts, taken);
            }
            if let Some(s) = stop {
                expr(s, facts, taken);
            }
        }
        ExprKind::FString(parts) => {
            for part in parts {
                if let lang_sema::hir::FPart::Value { expr: x, .. } = part {
                    expr(x, facts, taken);
                }
            }
        }
        ExprKind::DynCall { receiver, trait_id, method, args, .. } => {
            facts.dyn_calls.push((*trait_id, *method));
            expr(receiver, facts, taken);
            exprs(args, facts, taken);
        }
        ExprKind::Closure { func, .. } | ExprKind::FuncRef(func) => {
            taken.insert(*func);
        }
        ExprKind::BoundMethod { receiver, func } => {
            taken.insert(*func);
            expr(receiver, facts, taken);
        }
        ExprKind::CallValue { callee, args } => {
            facts.calls_values = true;
            expr(callee, facts, taken);
            exprs(args, facts, taken);
        }
        ExprKind::Spawn { callee, args, .. } => {
            // The spawned call runs in its own task, which awaits it: spawning never waits.
            if let Some(c) = callee {
                expr(c, facts, taken);
            }
            exprs(args, facts, taken);
        }
        ExprKind::Block { stmts, value } => {
            block(stmts, facts, taken);
            expr(value, facts, taken);
        }
    }
}
