//! Built-in functions and methods of built-in types. Arguments are in order, receiver first.

use crate::{Gen, lit};
use lang_sema::hir::{Builtin, Expr};
use lang_sema::types::{Ty, TyKind};

impl Gen<'_> {
    fn elem_ty(&self, list_ty: Ty) -> Ty {
        match self.kind(list_ty) {
            TyKind::List(e) | TyKind::FrozenList(e) => *e,
            TyKind::Dict(k, _) | TyKind::FrozenDict(k, _) => *k,
            other => unreachable!("element type of {other:?}"),
        }
    }

    pub(crate) fn builtin(&mut self, op: Builtin, args: &[Expr], e: &Expr) -> String {
        use Builtin::*;
        let at = self.where_(e.span);
        // Arguments, generated in order.
        let a: Vec<String> = match op {
            Print | PrintWith => Vec::new(),
            _ => args.iter().map(|x| self.expr(x)).collect(),
        };
        let arg = |i: usize| a[i].clone();
        match op {
            Print => {
                let parts: Vec<String> = args.iter().map(|x| self.display(x)).collect();
                if parts.is_empty() {
                    "rt_write(\"\\n\")".into()
                } else {
                    format!("rt_write({} + \"\\n\")", parts.join(" + \" \" + "))
                }
            }
            PrintWith => {
                let n = args.len() - 3;
                let parts: Vec<String> = args[..n].iter().map(|x| self.display(x)).collect();
                let (sep, end, flush) = (self.expr(&args[n]), self.expr(&args[n + 1]), self.expr(&args[n + 2]));
                format!("(rt_write([{}].join({sep}) + {end}), ({flush} ? rt_flush() : undefined))", parts.join(", "))
            }
            Panic => {
                let where_ = a.get(1).cloned().unwrap_or(at);
                format!("rt_panic({}, {where_})", arg(0))
            }
            Len => match self.kind(args[0].ty) {
                TyKind::Str => format!("rt_slen({})", arg(0)),
                TyKind::Dict(..) | TyKind::FrozenDict(..) => format!("{}.size", arg(0)),
                _ => format!("{}.length", arg(0)),
            },
            ToStr => self.display_of(&a[0], args[0].ty),
            IntOfFloat => format!("rt_int_of_float({}, {at})", arg(0)),
            IntOfBool => format!("({} ? 1 : 0)", arg(0)),
            FloatOfInt => arg(0),
            AbsInt | AbsFloat => format!("Math.abs({})", arg(0)),
            StrUpper => format!("{}.toUpperCase()", arg(0)),
            StrLower => format!("{}.toLowerCase()", arg(0)),
            StrStrip => format!("rt_strip({}, 0)", arg(0)),
            StrLstrip => format!("rt_strip({}, 1)", arg(0)),
            StrRstrip => format!("rt_strip({}, 2)", arg(0)),
            StrSplit => format!("rt_ssplit({}, {}, {at})", arg(0), arg(1)),
            StrSplitWhitespace => format!("rt_split_ws({})", arg(0)),
            StrJoin => format!("{}.join({})", arg(1), arg(0)),
            StrReplace => format!("{}.replaceAll({}, {})", arg(0), arg(1), arg(2)),
            StrFind => format!("rt_sfind({}, {})", arg(0), arg(1)),
            StrStartsWith => format!("{}.startsWith({})", arg(0), arg(1)),
            StrEndsWith => format!("{}.endsWith({})", arg(0), arg(1)),
            StrContains => format!("{}.includes({})", arg(0), arg(1)),
            ListAppend if self.reactive => format!("rt_lpush({}, {})", arg(0), arg(1)),
            ListAppend => format!("{}.push({})", arg(0), arg(1)),
            ListWithCapacity => "[]".into(),
            ListExtend => format!("rt_lextend({}, {})", arg(0), arg(1)),
            ListInsert => format!("rt_linsert({}, {}, {})", arg(0), arg(1), arg(2)),
            ListPopLast => format!("rt_lpop({}, undefined, {at})", arg(0)),
            ListPopAt => format!("rt_lpop({}, {}, {at})", arg(0), arg(1)),
            ListRemove => {
                let td = self.td(self.elem_ty(args[0].ty));
                format!("rt_lremove({}, {}, {td}, {at})", arg(0), arg(1))
            }
            ListClear if self.reactive => format!("rt_lclear({})", arg(0)),
            ListClear => format!("({}.length = 0, undefined)", arg(0)),
            ListSort => {
                let td = self.td(self.elem_ty(args[0].ty));
                format!("rt_sort({}, (x, y) => rt_cmp(x, y, {td}))", arg(0))
            }
            ListSortBy => {
                let key_ty = match self.kind(args[1].ty) {
                    TyKind::Func(_, ret) => Some(*ret),
                    TyKind::Option(inner) => match self.kind(*inner) {
                        TyKind::Func(_, ret) => Some(*ret),
                        _ => None,
                    },
                    _ => None,
                };
                let td = self.td(key_ty.unwrap_or_else(|| self.elem_ty(args[0].ty)));
                format!("rt_sort_by({}, {}, {}, {td})", arg(0), arg(1), arg(2))
            }
            ListReverse if self.reactive => format!("rt_lreverse({})", arg(0)),
            ListReverse => format!("({}.reverse(), undefined)", arg(0)),
            ListIndex => {
                let td = self.td(self.elem_ty(args[0].ty));
                format!("rt_lindex_or_panic({}, {}, {td}, {at})", arg(0), arg(1))
            }
            ListCopy | Freeze => match self.kind(args[0].ty) {
                TyKind::Dict(..) | TyKind::FrozenDict(..) => format!("{}.copy()", arg(0)),
                _ => format!("{}.slice()", arg(0)),
            },
            DictGet => format!("rt_dget_opt({}, {})", arg(0), arg(1)),
            DictGetOr => format!("rt_dget_or({}, {}, {})", arg(0), arg(1), arg(2)),
            DictPop => format!("rt_dpop({}, {})", arg(0), arg(1)),
            DictDelete => {
                let td = self.td(self.elem_ty(args[0].ty));
                format!("rt_ddelete({}, {}, {td}, {at})", arg(0), arg(1))
            }
            SetAdd => format!("({}.set({}, undefined), undefined)", arg(0), arg(1)),
            SetDiscard => format!("{}.delete({})", arg(0), arg(1)),
            DictKeys => format!("{}.keys()", arg(0)),
            DictValues => format!("{}.values()", arg(0)),
            DictItems => format!("{}.items()", arg(0)),
            DictClear => format!("({}.clear(), undefined)", arg(0)),
            OptUnwrap => format!("rt_unwrap({}, {at})", arg(0)),
            OptUnwrapOr => format!("rt_or({}, {})", arg(0), arg(1)),
            OptIsSome => format!("({} !== null)", arg(0)),
            OptIsNone => format!("({} === null)", arg(0)),
            ResultUnwrap => {
                let td = self.td(args[0].ty);
                format!("rt_unwrap_result({}, {td}, {at})", arg(0))
            }
            ResultUnwrapOr => format!("rt_result_or({}, {})", arg(0), arg(1)),
            ResultUnwrapErr => format!("rt_unwrap_err({}, {at})", arg(0)),
            ResultIsOk => format!("{}.ok", arg(0)),
            ResultIsErr => format!("(!{}.ok)", arg(0)),
            ParseInt => {
                let class = self.struct_class(self.p.parse_error);
                format!("rt_parse_int({}, {class})", arg(0))
            }
            ParseFloat => {
                let class = self.struct_class(self.p.parse_error);
                format!("rt_parse_float({}, {class})", arg(0))
            }
            Copy => {
                let td = self.td(args[0].ty);
                format!("rt_copy({}, {td})", arg(0))
            }
            Hash => {
                let td = self.td(args[0].ty);
                format!("rt_hash({}, {td})", arg(0))
            }
            Cmp => {
                let td = self.td(args[0].ty);
                format!("rt_cmp({}, {}, {td})", arg(0), arg(1))
            }
            Min | Max => {
                let td = self.td(args[0].ty);
                let which = if op == Min { "-1" } else { "1" };
                format!("rt_extreme([{}], {td}, {which})", a.join(", "))
            }
            MinList | MaxList => {
                let td = self.td(self.elem_ty(args[0].ty));
                let which = if op == MinList { "-1" } else { "1" };
                format!("rt_extreme_list({}, {td}, {which}, {at})", arg(0))
            }
            Sum => {
                let start = a.get(1).cloned().unwrap_or_else(|| "0".into());
                match self.kind(e.ty) {
                    TyKind::Int if self.debug => format!("rt_ci_sum({}, {start})", arg(0)),
                    _ => format!("{}.reduce((s, x) => s + x, {start})", arg(0)),
                }
            }
            Enumerate => format!("{}.map((x, i) => [i, x])", arg(0)),
            Zip => format!("rt_zip({}, {})", arg(0), arg(1)),
            Any => format!("{}.some((x) => x)", arg(0)),
            All => format!("{}.every((x) => x)", arg(0)),
            NumConvert => {
                let target = self.kind(e.ty).clone();
                let source_is_float = matches!(self.kind(args[0].ty), TyKind::Float)
                    || matches!(self.kind(args[0].ty), TyKind::Sized(k) if k.is_float());
                match target {
                    TyKind::Float => arg(0),
                    TyKind::Sized(k) if k.is_float() => format!("Math.fround({})", arg(0)),
                    TyKind::Int => {
                        if source_is_float {
                            format!("rt_int_of_float({}, {at})", arg(0))
                        } else {
                            arg(0)
                        }
                    }
                    TyKind::Sized(k) => {
                        let value = if source_is_float { format!("Math.trunc({})", arg(0)) } else { arg(0) };
                        format!("rt_wrap({value}, {}, {})", k.bits(), k.is_signed())
                    }
                    _ => arg(0),
                }
            }
            Input => "rt_input()".into(),
            TaskJoin => {
                let js = format!("{}.join({at})", arg(0));
                self.awaited(js)
            }
            TaskJoinTimeout => {
                // For a task with no value, `join_timeout` says whether it finished (a `bool`).
                let finished_only = matches!(self.kind(e.ty), TyKind::Bool)
                    || matches!(self.kind(e.ty), TyKind::Option(inner) if matches!(self.kind(*inner), TyKind::None));
                let js = format!("{}.join_timeout({}, {finished_only}, {at})", arg(0), arg(1));
                self.awaited(js)
            }
            TaskIsDone => format!("{}.done", arg(0)),
            TaskPanicked => format!("{}.panicked", arg(0)),
            ChannelNew => format!("new RtChannel({})", a.first().cloned().unwrap_or_else(|| "0".into())),
            ChannelSend => {
                let js = format!("{}.send({}, {at})", arg(0), arg(1));
                self.awaited(js)
            }
            ChannelRecv => {
                let js = format!("{}.recv()", arg(0));
                self.awaited(js)
            }
            ChannelTryRecv => format!("{}.try_recv()", arg(0)),
            ChannelClose => format!("{}.close()", arg(0)),
            MutexNew => format!("new RtMutex({})", arg(0)),
            MutexLock => {
                let js = format!("{}.lock()", arg(0));
                self.awaited(js)
            }
            GuardGet => format!("{}.value", arg(0)),
            AtomicNew => format!("{{ value: {} }}", arg(0)),
            AtomicGet => format!("{}.value", arg(0)),
            AtomicSet => format!("({}.value = {}, undefined)", arg(0), arg(1)),
            AtomicAdd => format!("({}.value += {})", arg(0), arg(1)),
            AtomicCas => format!("rt_cas({}, {}, {})", arg(0), arg(1), arg(2)),
            JsonEncode => {
                let td = self.td(args[0].ty);
                format!("rt_json_encode({}, {td})", arg(0))
            }
            JsonDecode => {
                let td = self.td(e.ty);
                let json = self.p.json.expect("decoding needs the json module");
                let class = self.struct_class(json.error);
                format!("rt_json_decode({}, {td}, {class})", arg(0))
            }
            HttpServe => format!("rt_panic({}, {at})", lit("an HTTP server cannot run in the browser")),
        }
    }

    fn display_of(&mut self, js: &str, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::Str => js.to_string(),
            TyKind::Int => format!("String({js})"),
            _ => {
                let td = self.td(ty);
                format!("rt_disp({js}, {td})")
            }
        }
    }
}
