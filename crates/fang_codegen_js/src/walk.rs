//! Every expression of a program, each before the ones inside it.

use lang_sema::hir::{Block, Expr, ExprKind, FPart, LoopSource, Pattern, PatternKind, Place, Program, Stmt};

/// Call `f` with every expression in the functions of `p`. Templates of generic functions are left
/// out: their instances are functions too.
pub fn each_expr<'p>(p: &'p Program, f: &mut dyn FnMut(&'p Expr)) {
    for function in p.functions.iter().filter(|function| !function.generic) {
        block(&function.body, &mut |e| expr(e, f));
    }
}

fn expr<'p>(e: &'p Expr, f: &mut dyn FnMut(&'p Expr)) {
    f(e);
    each_child(e, &mut |child| expr(child, f));
}

/// Call `f` with the outermost expressions of a block.
pub(crate) fn block<'p>(b: &'p Block, f: &mut dyn FnMut(&'p Expr)) {
    for st in b {
        stmt(st, f);
    }
}

fn stmt<'p>(st: &'p Stmt, f: &mut dyn FnMut(&'p Expr)) {
    match st {
        Stmt::Assign { place, value } => {
            match place {
                Place::Local(_) => {}
                Place::Field { object, .. } => f(object),
                Place::Index { container, index, .. } => {
                    f(container);
                    f(index);
                }
            }
            f(value);
        }
        Stmt::Expr(e) | Stmt::Return(Some(e)) => f(e),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        Stmt::If { cond, then, otherwise } => {
            f(cond);
            block(then, f);
            block(otherwise, f);
        }
        Stmt::While { cond, body } => {
            f(cond);
            block(body, f);
        }
        Stmt::For { source, body, .. } => {
            match source {
                LoopSource::Range { start, stop, step } => {
                    f(start);
                    f(stop);
                    f(step);
                }
                LoopSource::List(e)
                | LoopSource::Str(e)
                | LoopSource::DictKeys(e)
                | LoopSource::DictValues(e)
                | LoopSource::DictItems(e)
                | LoopSource::Channel(e) => f(e),
                LoopSource::Iterator { iterator, .. } => f(iterator),
            }
            block(body, f);
        }
        Stmt::Match { subject, cases } => {
            f(subject);
            for case in cases {
                pattern(&case.pattern, f);
                if let Some(guard) = &case.guard {
                    f(guard);
                }
                block(&case.body, f);
            }
        }
        Stmt::With { body, .. } => block(body, f),
    }
}

fn pattern<'p>(p: &'p Pattern, f: &mut dyn FnMut(&'p Expr)) {
    match &p.kind {
        PatternKind::Literal(e) => f(e),
        PatternKind::Variant { fields: items, .. } | PatternKind::Tuple(items) | PatternKind::Or(items) => {
            items.iter().for_each(|i| pattern(i, f));
        }
        PatternKind::Some(i) | PatternKind::Ok(i) | PatternKind::Err(i) => pattern(i, f),
        PatternKind::DynType { inner, .. } => pattern(inner, f),
        PatternKind::Wild | PatternKind::Bind(_) | PatternKind::None => {}
    }
}

/// Call `f` with the expressions directly inside `e`.
pub(crate) fn each_child<'p>(e: &'p Expr, f: &mut dyn FnMut(&'p Expr)) {
    let mut all = |es: &'p [Expr]| es.iter().for_each(&mut *f);
    match &e.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::None
        | ExprKind::Local(_)
        | ExprKind::Closure { .. }
        | ExprKind::FuncRef(_) => {}
        ExprKind::Some(x)
        | ExprKind::Unary { operand: x, .. }
        | ExprKind::Field { object: x, .. }
        | ExprKind::TupleGet { tuple: x, .. }
        | ExprKind::Ok(x)
        | ExprKind::Err(x)
        | ExprKind::ToDyn { value: x, .. }
        | ExprKind::Upcast { value: x, .. }
        | ExprKind::BoundMethod { receiver: x, .. }
        | ExprKind::Try { value: x, .. } => f(x),
        ExprKind::Call { args, .. } | ExprKind::Builtin { args, .. } => all(args),
        ExprKind::StructNew { fields: es, .. }
        | ExprKind::List(es)
        | ExprKind::Tuple(es)
        | ExprKind::Variant { fields: es, .. } => all(es),
        ExprKind::Binary { lhs, rhs, .. } | ExprKind::And(lhs, rhs) | ExprKind::Or(lhs, rhs) => {
            f(lhs);
            f(rhs);
        }
        ExprKind::IfElse { cond, then, otherwise } => {
            f(cond);
            f(then);
            f(otherwise);
        }
        ExprKind::Dict(entries) => {
            for (k, v) in entries {
                f(k);
                f(v);
            }
        }
        ExprKind::Index { container, index } => {
            f(container);
            f(index);
        }
        ExprKind::Slice { container, start, stop } => {
            f(container);
            start.iter().chain(stop).for_each(|e| f(e));
        }
        ExprKind::FString(parts) => {
            for part in parts {
                if let FPart::Value { expr: x, .. } = part {
                    f(x);
                }
            }
        }
        ExprKind::DynCall { receiver, args, .. } => {
            f(receiver);
            args.iter().for_each(&mut *f);
        }
        ExprKind::CallValue { callee, args } => {
            f(callee);
            args.iter().for_each(&mut *f);
        }
        ExprKind::Spawn { callee, args, .. } => {
            callee.iter().for_each(|e| f(e));
            args.iter().for_each(&mut *f);
        }
        ExprKind::Block { stmts, value } => {
            block(stmts, f);
            f(value);
        }
    }
}
