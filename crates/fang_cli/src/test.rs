//! `test`: run `@test` functions (P7.7, decision F39).
//!
//! Each file with tests is a program whose entry is generated source added at its end. It runs
//! each test in a task of its own, so that a failing `assert` (a panic) ends only that test, and
//! prints a line per test, which is counted here.

use crate::{
    EXIT_COMPILE_ERROR, EXIT_USAGE, Failure, Front, frontend_with, generate, loader, node, stage, tools, usage, write,
};
use fang_names::{SHARED_EXTENSION, SOURCE_EXTENSION};
use lang_diag::{Diagnostics, SourceMap};
use lang_syntax::ast::{
    Expr, ExprKind, FStringPart, Function, Ident, Item, Module, Stmt, StmtKind, Target, TargetKind, TypeExprKind,
    UnaryOp,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// The function that runs the tests.
pub const ENTRY: &str = "__test_main";
const SETTLE: &str = "__test_settle";
const IN_NODE: &str = include_str!("test_node.mjs");
const IN_BROWSER: &str = include_str!("test_browser.mjs");

/// The tests of a file that are to run: their names, and whether each returns a `Result`.
pub struct Tests(Vec<(String, bool)>);

fn is_test(f: &Function) -> bool {
    f.annotations.iter().any(|a| a.name.name == "test")
}

impl Tests {
    /// The `@test` functions of a file. None if it does not parse: compiling it reports why.
    fn find(file: &Path, filter: Option<&str>) -> Option<Tests> {
        let text = fs::read_to_string(file).ok()?;
        if !text.contains("@test") {
            return Some(Tests(Vec::new()));
        }
        let mut sources = SourceMap::default();
        let mut diags = Diagnostics::default();
        let id = sources.add(file.display().to_string(), text);
        let tokens = lang_syntax::lex_with_lambda_holes(id, &sources.get(id).text, &mut diags);
        let module = loader::parse(&tokens, &mut diags);
        if diags.has_errors() {
            return None;
        }
        let tests = module.items.iter().filter_map(|item| match item {
            Item::Function(f) if is_test(f) && filter.is_none_or(|t| f.name.name.contains(t)) => {
                let returns = matches!(&f.ret, Some(t) if !matches!(t.kind, TypeExprKind::None));
                Some((f.name.name.clone(), returns))
            }
            _ => None,
        });
        Some(Tests(tests.collect()))
    }

    /// Source that runs the tests, to add to the file: names are looked up in the file that they
    /// are written in.
    pub fn runner(&self) -> String {
        if self.0.is_empty() {
            return String::new();
        }
        let mut text = format!(
            "\n\n@extern(\"lrt_test_settle\")\ndef {SETTLE}()\n\n@extern(\"lrt_test_begin\")\ndef __test_begin()\n\n\
             @extern(\"lrt_test_done\")\ndef __test_done()\n\n\
             @extern(\"lrt_test_end\")\ndef __test_end(name: str, task: Task[None])\n\n"
        );
        let mut main = format!("def {ENTRY}():\n");
        for (index, (name, returns_result)) in self.0.iter().enumerate() {
            // A test that returns `Err` fails: a wrapper turns that into a panic.
            let target = if *returns_result {
                text += &format!(
                    "def __test_{index}():\n    match {name}():\n        case Ok(_):\n            pass\n        case Err(__error):\n            panic(f\"the test returned an error: {{__error.message()}}\")\n\n"
                );
                format!("__test_{index}")
            } else {
                name.clone()
            };
            main += &format!("    __test_begin()\n    __test_end(\"{name}\", spawn {target}())\n");
        }
        text + &main + "    __test_done()\n"
    }
}

/// Make the `assert`s of a file's tests wait until everything has settled, and say what failed.
pub fn prepare(module: &mut Module, sources: &SourceMap) {
    for item in &mut module.items {
        if let Item::Function(f) = item
            && is_test(f)
        {
            block(&mut f.body, sources, &mut 0);
        }
    }
}

fn block(stmts: &mut Vec<Stmt>, sources: &SourceMap, n: &mut usize) {
    for mut stmt in std::mem::take(stmts) {
        if assertion(&stmt, sources).is_some() {
            expand(stmt, stmts, sources, n);
            continue;
        }
        match &mut stmt.kind {
            StmtKind::If { branches, otherwise } => {
                for (_, body) in branches {
                    block(body, sources, n);
                }
                if let Some(body) = otherwise {
                    block(body, sources, n);
                }
            }
            StmtKind::While { body, .. } | StmtKind::For { body, .. } | StmtKind::With { body, .. } => {
                block(body, sources, n)
            }
            StmtKind::Match { cases, .. } => cases.iter_mut().for_each(|c| block(&mut c.body, sources, n)),
            _ => {}
        }
        stmts.push(stmt);
    }
}

/// The condition of an `assert`, which the parser turns into `if not cond: panic(message)`.
fn assertion<'a>(stmt: &'a Stmt, sources: &SourceMap) -> Option<&'a Expr> {
    let text = &sources.get(stmt.span.file).text;
    let StmtKind::If { branches, .. } = &stmt.kind else { return None };
    match &branches[0].0.kind {
        ExprKind::Unary { operand, .. } if text[stmt.span.lo as usize..].starts_with("assert") => Some(operand),
        _ => None,
    }
}

fn is_literal(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_))
}

fn expand(stmt: Stmt, out: &mut Vec<Stmt>, sources: &SourceMap, n: &mut usize) {
    let span = stmt.span;
    let ex = |kind: ExprKind| Expr { kind, span };
    let name = |text: &str| ex(ExprKind::Name(text.to_string()));
    let st = |kind: StmtKind| Stmt { kind, span };
    out.push(st(StmtKind::Expr(ex(ExprKind::Call { callee: Box::new(name(SETTLE)), args: Vec::new() }))));
    let mut condition = assertion(&stmt, sources).expect("an assert").clone();
    let StmtKind::If { mut branches, .. } = stmt.kind else { unreachable!() };
    let StmtKind::Expr(Expr { kind: ExprKind::Call { args, .. }, .. }) = &mut branches[0].1[0].kind else {
        unreachable!("an assert's panic")
    };
    let message = &mut args[0].value;
    // Without a message of its own: the condition, and what was compared with a literal.
    if matches!(&message.kind, ExprKind::Str(s) if s == "assertion failed") && message.span == condition.span {
        let source = &sources.get(span.file).text[condition.span.lo as usize..condition.span.hi as usize];
        let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut parts = vec![FStringPart::Literal(format!("assertion failed: {source}"))];
        if let ExprKind::Binary { lhs, rhs, .. } = &mut condition.kind {
            let side = match (is_literal(lhs), is_literal(rhs)) {
                (false, true) => Some(lhs),
                (true, false) => Some(rhs),
                _ => None,
            };
            if let Some(side) = side {
                let local = format!("__found_{n}");
                *n += 1;
                let value = std::mem::replace(&mut **side, name(&local));
                let target = Target { kind: TargetKind::Name(Ident { name: local.clone(), span }), span };
                out.push(st(StmtKind::Assign { target, ty: None, value }));
                parts.push(FStringPart::Literal("\n  found: ".into()));
                parts.push(FStringPart::Expr { expr: name(&local), spec: None, conversion: Some('r') });
            }
        }
        *message = ex(ExprKind::FString(parts));
    }
    let not = ex(ExprKind::Unary { op: UnaryOp::Not, operand: Box::new(condition) });
    let call = std::mem::take(&mut branches[0].1);
    out.push(st(StmtKind::If { branches: vec![(not, call)], otherwise: None }));
}

/// The source files under a path, without those of packages, builds and hidden folders.
pub fn source_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut entries: Vec<PathBuf> =
            fs::read_dir(path).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).collect();
        entries.sort();
        for entry in entries {
            let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let skipped = name.starts_with('.') || matches!(name.as_str(), "node_modules" | "dist" | "target");
            let source = entry.extension().is_some_and(|e| e == SOURCE_EXTENSION || e == SHARED_EXTENSION);
            if !skipped && (entry.is_dir() || source) {
                source_files(&entry, out);
            }
        }
    } else {
        out.push(path.to_path_buf());
    }
}

pub fn test(args: &[String]) -> Result<ExitCode, Failure> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut filter = None;
    let mut browser = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--filter" if !rest.as_slice().is_empty() => filter = rest.next().map(String::as_str),
            "--browser" => browser = true,
            path if !path.starts_with('-') && Path::new(path).exists() => paths.push(PathBuf::from(path)),
            path if !path.starts_with('-') => {
                eprintln!("error: there is no `{path}`");
                return Err(Failure(EXIT_USAGE));
            }
            other => {
                eprintln!("error: unknown option `{other}`\n\n{}", usage());
                return Err(Failure(EXIT_USAGE));
            }
        }
    }
    if paths.is_empty() {
        paths.push(PathBuf::from("."));
    }
    let mut files = Vec::new();
    paths.iter().for_each(|p| source_files(p, &mut files));
    let (mut passed, mut failed, mut broken) = (0, 0, 0);
    for file in files {
        let file = file.strip_prefix("./").unwrap_or(&file);
        let tests = Tests::find(file, filter).unwrap_or(Tests(Vec::new()));
        let count = tests.0.len();
        // A file that does not parse is compiled for its errors.
        if count == 0 && Tests::find(file, None).is_some() {
            continue;
        }
        let Ok(Some(checked)) = frontend_with(file, Front { tests: Some(&tests), ..Front::default() }) else {
            broken += 1;
            continue;
        };
        let built = generate(&checked, None, false, fang_codegen_js::Server::None);
        let uses_dom = checked.program.functions.iter().any(|f| f.extern_symbol.as_deref() == Some("lrt_test_render"));
        let script = stage(file, &built)?;
        let ran = run(&script, file, browser, uses_dom);
        let _ = fs::remove_dir_all(script.parent().expect("a folder of its own"));
        let output = ran?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = |end: &str| stdout.lines().filter(|l| l.starts_with("test ") && l.ends_with(end)).count();
        let (ok, bad) = (line(" ... ok"), line(" ... FAILED"));
        // Places in generated code say nothing to who reads this.
        let written = fs::read_to_string(file).map_or(0, |t| t.lines().count());
        let place = format!("  --> {}:", file.display());
        for line in stdout.lines() {
            let at = line.strip_prefix(&place).and_then(|l| l.split(':').next()?.parse::<usize>().ok());
            if !line.starts_with("  --> <") && at.is_none_or(|at| at <= written) {
                println!("{line}");
            }
        }
        eprint!("{stderr}");
        if ok + bad < count || !output.status.success() {
            eprintln!("error: the tests in `{}` stopped early", file.display());
            broken += 1;
        }
        passed += ok;
        failed += bad;
    }
    let mut result = format!("{passed} passed");
    if failed > 0 {
        result += &format!(", {failed} failed");
    }
    if broken > 0 {
        result += &format!(", {broken} {} could not run", if broken == 1 { "file" } else { "files" });
    }
    println!("{result}");
    if failed + broken > 0 { Err(Failure(EXIT_COMPILE_ERROR)) } else { Ok(ExitCode::SUCCESS) }
}

fn run(script: &Path, source: &Path, browser: bool, uses_dom: bool) -> Result<std::process::Output, Failure> {
    let mut command = Command::new(node());
    if browser {
        let runner = script.with_file_name("browser.mjs");
        write(&runner, IN_BROWSER)?;
        command.arg(runner).arg(tools::package(tools::PLAYWRIGHT)?).arg(script);
    } else if uses_dom {
        let runner = script.with_file_name("node.mjs");
        write(&runner, IN_NODE)?;
        command.arg(runner).arg(tools::package(tools::HAPPY_DOM)?).arg(script);
    } else {
        command.arg(script);
    }
    command.output().map_err(|e| {
        eprintln!("error: cannot start Node.js for `{}`: {e}", source.display());
        Failure(EXIT_COMPILE_ERROR)
    })
}
