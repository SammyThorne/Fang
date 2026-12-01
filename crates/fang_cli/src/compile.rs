//! `compile --json`: what build tools run (P7.2, decision F40). `vite-plugin-fang` is the one here.

use crate::{EXIT_USAGE, Failure, Front, frontend_in, is_used, usage};
use fang_names::env_var;
use lang_diag::{Diagnostic, FileId, Severity, SourceMap, Span, render};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The files that a program was read from, without the standard library's.
fn dependencies(sources: &mut SourceMap) -> Vec<PathBuf> {
    // The map does not tell how many files it has: a new one's number does.
    let end = sources.add("", "");
    let names = (0..end.0).map(|i| sources.get(FileId(i)).name.clone());
    names.filter(|n| !n.starts_with('<')).map(|n| std::path::absolute(&n).unwrap_or(n.into())).collect()
}

fn diagnostic(d: &Diagnostic, sources: &SourceMap) -> Value {
    let Span { file, lo, hi } = d.primary.span;
    let file = sources.get(file);
    let ((line, column), end) = (file.line_col(lo as usize), file.line_col(hi as usize));
    json!({
        "severity": if d.severity == Severity::Error { "error" } else { "warning" },
        "code": d.code,
        "message": d.message,
        "label": d.primary.message,
        "help": d.help,
        "file": std::path::absolute(&file.name).unwrap_or(file.name.clone().into()),
        "line": line,
        "column": column,
        "endLine": end.0,
        "endColumn": end.1,
        "rendered": render(d, sources),
    })
}

/// `compile --json [--hot | --debug | --release] <file>`, or `compile --runtime` for the module that code
/// made with `--hot` imports.
pub fn command(args: &[String]) -> Result<ExitCode, Failure> {
    let has = |option: &str| args.iter().any(|a| a == option);
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let known = |a: &String| !a.starts_with('-') || ["--json", "--hot", "--debug", "--release"].contains(&a.as_str());
    if args == ["--runtime"] {
        print!("{}", fang_codegen_js::hot_runtime());
        return Ok(ExitCode::SUCCESS);
    }
    let [file] = files[..] else { return wrong() };
    if !has("--json") || !args.iter().all(known) {
        return wrong();
    }
    let hot = has("--hot");
    let release = has("--release") && !hot && !has("--debug");
    let mut sources = SourceMap::default();
    let mut diagnostics = Vec::new();
    let front = Front { hot, ..Front::default() };
    let result = frontend_in(Path::new(file), front, &mut sources, &mut |sources, diags, routes| {
        let shown = diags.sorted().into_iter().filter(|d| !is_used(d, sources, routes));
        diagnostics = shown.map(|d| diagnostic(d, sources)).collect();
        if diags.has_errors() { Err(Failure(0)) } else { Ok(()) }
    });
    let mut out = json!({ "diagnostics": [] });
    match result {
        Ok(checked) => {
            let (program, styles) = checked.expect("no stage was asked for");
            let options = fang_codegen_js::Options {
                debug: !release,
                shake: !hot && std::env::var_os(env_var("NO_SHAKE")).is_none(),
                chunks: None,
                hot,
                map: !release,
                server: fang_codegen_js::Server::None,
            };
            let built = fang_codegen_js::generate(&program, &sources, &styles, &options);
            let map: Value = built.map.as_deref().map_or(Value::Null, |m| serde_json::from_str(m).expect("JSON"));
            out["js"] = built.js.into();
            out["css"] = built.css.into();
            out["map"] = map;
            out["modules"] = built.modules.into();
        }
        Err(Failure(0)) => {}
        // The file could not be read, which has been printed.
        Err(failure) => return Err(failure),
    }
    out["diagnostics"] = diagnostics.into();
    out["dependencies"] = dependencies(&mut sources).into_iter().map(|p| json!(p)).collect();
    println!("{out}");
    Ok(ExitCode::SUCCESS)
}

fn wrong() -> Result<ExitCode, Failure> {
    eprintln!("{}", usage());
    Err(Failure(EXIT_USAGE))
}
