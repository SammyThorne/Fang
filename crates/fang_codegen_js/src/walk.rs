//! Every expression of a program, each before the ones inside it.

use lang_sema::hir::{Block, Expr, ExprKind, FPart, LoopSource, Pattern, PatternKind, Place, Program, Stmt};

/// Call `f` with every expression in the functions of `p`. Templates of generic functions are left
/// out: their instances are functions too.
pub fn each_expr<'p>(p: &'p Program, f: &mut dyn FnMut(&'p Expr)) {
    for function in p.functions.iter().filter(|function| !function.generic) {
        block(&function.body, f);
    }
}

fn block<'p>(b: &'p Block, f: &mut dyn FnMut(&'p Expr)) {
    for st in b {
        stmt(st, f);
    }
}

fn stmt<'p>(st: &'p Stmt, f: &mut dyn FnMut(&'p Expr)) {
    match st {
        Stmt::Assign { place, value } => {
            match place {
                Place::Local(_) => {}
                Place::Field { object, .. } => expr(object, f),
                Place::Index { container, index, .. } => {
                    expr(container, f);
                    expr(index, f);
                }
            }
            expr(value, f);
        }
        Stmt::Expr(e) | Stmt::Return(Some(e)) => expr(e, f),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        Stmt::If { cond, then, otherwise } => {
            expr(cond, f);
            block(then, f);
            block(otherwise, f);
        }
        Stmt::While { cond, body } => {
            expr(cond, f);
            block(body, f);
        }
        Stmt::For { source, body, .. } => {
            match source {
                LoopSource::Range { start, stop, step } => {
                    expr(start, f);
                    expr(stop, f);
                    expr(step, f);
                }
                LoopSource::List(e)
                | LoopSource::Str(e)
                | LoopSource::DictKeys(e)
                | LoopSource::DictValues(e)
                | LoopSource::DictItems(e)
                | LoopSource::Channel(e) => expr(e, f),
                LoopSource::Iterator { iterator, .. } => expr(iterator, f),
            }
            block(body, f);
        }
        Stmt::Match { subject, cases } => {
            expr(subject, f);
            for case in cases {
                pattern(&case.pattern, f);
                if let Some(guard) = &case.guard {
                    expr(guard, f);
                }
                block(&case.body, f);
            }
        }
        Stmt::With { body, .. } => block(body, f),
    }
}

fn pattern<'p>(p: &'p Pattern, f: &mut dyn FnMut(&'p Expr)) {
    match &p.kind {
        PatternKind::Literal(e) => expr(e, f),
        PatternKind::Variant { fields: items, .. } | PatternKind::Tuple(items) | PatternKind::Or(items) => {
            items.iter().for_each(|i| pattern(i, f));
        }
        PatternKind::Some(i) | PatternKind::Ok(i) | PatternKind::Err(i) => pattern(i, f),
        PatternKind::DynType { inner, .. } => pattern(inner, f),
        PatternKind::Wild | PatternKind::Bind(_) | PatternKind::None => {}
    }
}

fn expr<'p>(e: &'p Expr, f: &mut dyn FnMut(&'p Expr)) {
    f(e);
    let mut all = |es: &'p [Expr]| es.iter().for_each(|e| expr(e, f));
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
        | ExprKind::Try { value: x, .. } => expr(x, f),
        ExprKind::Call { args, .. } | ExprKind::Builtin { args, .. } => all(args),
        ExprKind::StructNew { fields: es, .. }
        | ExprKind::List(es)
        | ExprKind::Tuple(es)
        | ExprKind::Variant { fields: es, .. } => all(es),
        ExprKind::Binary { lhs, rhs, .. } | ExprKind::And(lhs, rhs) | ExprKind::Or(lhs, rhs) => {
            expr(lhs, f);
            expr(rhs, f);
        }
        ExprKind::IfElse { cond, then, otherwise } => {
            expr(cond, f);
            expr(then, f);
            expr(otherwise, f);
        }
        ExprKind::Dict(entries) => {
            for (k, v) in entries {
                expr(k, f);
                expr(v, f);
            }
        }
        ExprKind::Index { container, index } => {
            expr(container, f);
            expr(index, f);
        }
        ExprKind::Slice { container, start, stop } => {
            expr(container, f);
            start.iter().chain(stop).for_each(|e| expr(e, f));
        }
        ExprKind::FString(parts) => {
            for part in parts {
                if let FPart::Value { expr: x, .. } = part {
                    expr(x, f);
                }
            }
        }
        ExprKind::DynCall { receiver, args, .. } => {
            expr(receiver, f);
            args.iter().for_each(|e| expr(e, f));
        }
        ExprKind::CallValue { callee, args } => {
            expr(callee, f);
            args.iter().for_each(|e| expr(e, f));
        }
        ExprKind::Spawn { callee, args, .. } => {
            callee.iter().for_each(|e| expr(e, f));
            args.iter().for_each(|e| expr(e, f));
        }
        ExprKind::Block { stmts, value } => {
            block(stmts, f);
            expr(value, f);
        }
    }
}
