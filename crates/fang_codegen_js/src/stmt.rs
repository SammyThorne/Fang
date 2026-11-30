//! Statements.

use crate::Gen;
use lang_sema::hir::{Block, LoopSource, LoopTarget, Place, Stmt, WithExit};

impl Gen<'_> {
    pub(crate) fn block(&mut self, block: &Block) {
        for stmt in block {
            self.stmt(stmt);
        }
    }

    fn nested(&mut self, block: &Block) {
        self.indent += 1;
        self.block(block);
        self.indent -= 1;
    }

    pub(crate) fn stmt(&mut self, stmt: &Stmt) {
        self.mark(stmt);
        match stmt {
            Stmt::Assign { place, value } => {
                let value = self.expr(value);
                match place {
                    Place::Local(id) => {
                        let target = self.local(*id);
                        self.line(&format!("{target} = {value};"));
                    }
                    Place::Field { object, index } => {
                        let name = self.field_name(object.ty, *index);
                        let object = self.expr(object);
                        self.line(&format!("{object}.{name} = {value};"));
                    }
                    Place::Index { container, index, span } => {
                        let is_list = matches!(
                            self.kind(container.ty),
                            lang_sema::types::TyKind::List(_) | lang_sema::types::TyKind::FrozenList(_)
                        );
                        let c = self.expr(container);
                        let i = self.expr(index);
                        if is_list {
                            let at = self.where_(*span);
                            self.line(&format!("rt_lset({c}, {i}, {value}, {at});"));
                        } else {
                            self.line(&format!("{c}.set({i}, {value});"));
                        }
                    }
                }
            }
            Stmt::Expr(e) => {
                let e = self.expr(e);
                self.line(&format!("{e};"));
            }
            Stmt::Return(None) => self.line("return;"),
            Stmt::Return(Some(e)) => {
                let e = self.expr(e);
                self.line(&format!("return {e};"));
            }
            Stmt::If { cond, then, otherwise } => {
                let c = self.expr(cond);
                self.line(&format!("if ({c}) {{"));
                self.nested(then);
                if otherwise.is_empty() {
                    self.line("}");
                } else if let [Stmt::If { .. }] = otherwise.as_slice() {
                    // `elif`: keep the chain flat.
                    self.line("} else {");
                    self.nested(otherwise);
                    self.line("}");
                } else {
                    self.line("} else {");
                    self.nested(otherwise);
                    self.line("}");
                }
            }
            Stmt::While { cond, body } => {
                let c = self.expr(cond);
                self.line(&format!("while ({c}) {{"));
                self.nested(body);
                self.line("}");
            }
            Stmt::For { target, source, body } => self.for_loop(target, source, body),
            Stmt::Match { subject, cases } => {
                let s = self.fresh("m");
                let subject_js = self.expr(subject);
                self.line(&format!("{{ const {s} = {subject_js};"));
                for (i, case) in cases.iter().enumerate() {
                    let mut cond = self.pattern(&case.pattern, &s);
                    if let Some(guard) = &case.guard {
                        let g = self.expr(guard);
                        cond = format!("{cond} && {g}");
                    }
                    let keyword = if i == 0 { "if" } else { "} else if" };
                    self.line(&format!("{keyword} ({cond}) {{"));
                    self.nested(&case.body);
                }
                if !cases.is_empty() {
                    self.line("}");
                }
                self.line("}");
            }
            Stmt::Break => self.line("break;"),
            Stmt::Continue => self.line("continue;"),
            Stmt::With { object, exit, body } => {
                let obj = self.local(*object);
                match exit {
                    WithExit::Method(f) => {
                        let call = self.call_of(*f, format!("{}({obj})", self.fname(*f)));
                        self.line("try {");
                        self.nested(body);
                        self.line("} finally {");
                        self.line(&format!("  {call};"));
                        self.line("}");
                    }
                    WithExit::Unlock { value } => {
                        // The guarded value is written back only when the block ends without a
                        // panic; the lock is released either way (Viper, milestone 10).
                        let failure = self.fresh("failure");
                        self.line(&format!("let {failure} = null;"));
                        self.line("try {");
                        self.nested(body);
                        self.line(&format!("}} catch ($x) {{ {failure} = $x; throw $x; }} finally {{"));
                        if let Some(value) = value {
                            let v = self.local(*value);
                            self.line(&format!("  if (!({failure} instanceof RtPanic)) {obj}.value = {v};"));
                        }
                        self.line(&format!("  {obj}.unlock();"));
                        self.line("}");
                    }
                }
            }
        }
    }

    fn bind_target(&mut self, target: &LoopTarget, value: &str) {
        match target {
            LoopTarget::Local(id) => {
                let t = self.local(*id);
                self.line(&format!("  {t} = {value};"));
            }
            LoopTarget::Tuple(ids) => {
                let tmp = self.fresh("e");
                self.line(&format!("  const {tmp} = {value};"));
                for (i, id) in ids.iter().enumerate() {
                    let t = self.local(*id);
                    self.line(&format!("  {t} = {tmp}[{i}];"));
                }
            }
        }
    }

    fn for_loop(&mut self, target: &LoopTarget, source: &LoopSource, body: &Block) {
        match source {
            LoopSource::Range { start, stop, step } => {
                let (i, end, st) = (self.fresh("i"), self.fresh("end"), self.fresh("step"));
                let (a, b, c) = (self.expr(start), self.expr(stop), self.expr(step));
                let first = self.fresh("start");
                self.line(&format!("{{ const {first} = {a}, {end} = {b}, {st} = {c};"));
                self.line(&format!("if ({st} === 0) rt_panic(\"range() arg 3 must not be zero\");"));
                self.line(&format!("for (let {i} = {first}; {st} > 0 ? {i} < {end} : {i} > {end}; {i} += {st}) {{"));
                self.bind_target(target, &i);
                self.nested(body);
                self.line("}}");
                return;
            }
            LoopSource::List(list) => {
                let (xs, i) = (self.fresh("xs"), self.fresh("i"));
                let l = self.expr(list);
                self.line(&format!("for (let {i} = 0, {xs} = {l}; {i} < {xs}.length; {i}++) {{"));
                self.bind_target(target, &format!("{xs}[{i}]"));
            }
            LoopSource::Str(text) => {
                let c = self.fresh("c");
                let t = self.expr(text);
                self.line(&format!("for (const {c} of {t}) {{"));
                self.bind_target(target, &c);
            }
            LoopSource::DictKeys(d) | LoopSource::DictValues(d) | LoopSource::DictItems(d) => {
                let method = match source {
                    LoopSource::DictKeys(_) => "keys",
                    LoopSource::DictValues(_) => "values",
                    _ => "items",
                };
                let x = self.fresh("x");
                let d = self.expr(d);
                self.line(&format!("for (const {x} of {d}.{method}()) {{"));
                self.bind_target(target, &x);
            }
            LoopSource::Iterator { iterator, next } => {
                let (it, n) = (self.fresh("it"), self.fresh("n"));
                let next_id = next;
                let next = self.fname(*next);
                let iterator = self.expr(iterator);
                self.line(&format!("for (const {it} = {iterator}; ; ) {{"));
                let call = self.call_of(*next_id, format!("{next}({it})"));
                self.line(&format!("  const {n} = {call};"));
                self.line(&format!("  if ({n} === null) break;"));
                self.bind_target(target, &n);
            }
            LoopSource::Channel(ch) => {
                let (c, n) = (self.fresh("ch"), self.fresh("n"));
                let ch = self.expr(ch);
                self.line(&format!("for (const {c} = {ch}; ; ) {{"));
                self.line(&format!("  const {n} = {};", self.awaited(format!("{c}.recv()"))));
                self.line(&format!("  if ({n} === null) break;"));
                self.bind_target(target, &n);
            }
        }
        self.nested(body);
        self.line("}");
    }
}
