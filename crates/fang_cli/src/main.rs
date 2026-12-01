//! The `fang` command: check, build and run programs.

mod api;
mod bind;
mod compile;
mod dev;
mod dist;
mod emit_viper;
mod explain;
mod fmt;
mod fmt_markup;
mod loader;
mod lsp;
mod lsp_markup;
mod new;
mod npm;
mod test;
mod tools;

use fang_codegen_js::Server;
use fang_names::{CLI_NAME, LANGUAGE_NAME, SHARED_EXTENSION, SOURCE_EXTENSION, env_var};
use lang_diag::render;
use lang_diag::{Diagnostic, Diagnostics, SourceMap, Span, codes};
use lang_sema::hir;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const EXIT_COMPILE_ERROR: u8 = 1;
const EXIT_USAGE: u8 = 2;

struct Failure(u8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Emit {
    Tokens,
    Ast,
    Hir,
    Js,
}

fn usage() -> String {
    format!(
        "{LANGUAGE_NAME} compiler

usage:
  {CLI_NAME} new <name>                   create a project
  {CLI_NAME} check [file]                 type-check a program
  {CLI_NAME} build [file...] [--release] [--dist dir]
                                  write `dist/` for a server: pages' files and a manifest
    --static                      write a page that opens from disk, and from any folder of a site
    --ssr                         also write `dist-server/`, which renders pages in Node.js
    --api <url>                   where prerendered pages get their data while building
  {CLI_NAME} build <file> -o out.js       compile a program to JavaScript and CSS files
  {CLI_NAME} build <file> --emit=<stage>  print a stage: tokens, ast, hir or js
  {CLI_NAME} build <file> --emit-viper [-o out.vi]
                                  write a file's `StaticHtml` functions as a Viper module
  {CLI_NAME} run <file> [args...]         compile and run a program with Node.js
  {CLI_NAME} dev [file] [--port number]    serve a program, and update the page as files change
  {CLI_NAME} test [paths] [--filter text] [--browser]
                                  run `@test` functions
  {CLI_NAME} fmt [--check] [paths]         format source files
  {CLI_NAME} api import <url or file> [--module api] [--watch]
                                  write a client for an API from its OpenAPI document
  {CLI_NAME} bind <package> [--module name]
                                  draft declarations for a JavaScript package
  {CLI_NAME} lsp                          language server for editors
  {CLI_NAME} explain <code>               explain an error code
  {CLI_NAME} --version

Source files end in `.{SOURCE_EXTENSION}`; `.{SHARED_EXTENSION}` files are compiled the same way."
    )
}

fn main() -> ExitCode {
    // Reading and checking recurse into what is nested, deeper than a program's usual stack lets them.
    let compiler = std::thread::Builder::new().stack_size(512 << 20).spawn(start).expect("a thread");
    compiler.join().unwrap_or(ExitCode::from(101))
}

fn start() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version") => {
            println!("{CLI_NAME} {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Some("new") if args.len() == 2 => new::new(Path::new(&args[1])).map(|()| ExitCode::SUCCESS),
        Some("check") if args.len() == 1 => main_file().and_then(|file| check(&file)),
        Some("check") if args.len() == 2 => check(Path::new(&args[1])),
        Some("build") => build_command(&args[1..]),
        Some("run") if args.len() >= 2 => run(Path::new(&args[1]), &args[2..]),
        Some("dev") => dev::dev(&args[1..]),
        Some("compile") if args.len() >= 2 => compile::command(&args[1..]),
        Some("test") => test::test(&args[1..]),
        Some("fmt") => format_command(&args[1..]),
        Some("api") if args.len() >= 3 && args[1] == "import" => api::import(&args[2..]),
        Some("explain") if args.len() == 2 => explain::explain(&args[1]).map(|()| ExitCode::SUCCESS),
        Some("lsp") => Ok(ExitCode::from(lsp::serve(&mut std::io::stdin().lock(), &mut std::io::stdout().lock()))),
        Some("bind") if args.len() >= 2 => bind::bind(&args[1..]),
        Some("help" | "--help" | "-h") => {
            println!("{}", usage());
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            eprintln!("{}", usage());
            Err(Failure(EXIT_USAGE))
        }
    };
    result.unwrap_or_else(|Failure(code)| ExitCode::from(code))
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// Whether an import reported as unused is not: its module has routes, or its name is a tag in the
/// file's markup, which the shared front end's check does not look at (`from fang.router import
/// Link`, then `<Link to="/">`).
fn is_used(diagnostic: &Diagnostic, sources: &SourceMap, routes: &[Span]) -> bool {
    if diagnostic.code != codes::UNUSED_IMPORT {
        return false;
    }
    let at = diagnostic.primary.span;
    if routes.iter().any(|r| r.file == at.file && r.lo <= at.lo && at.hi <= r.hi) {
        return true;
    }
    let Some(name) = diagnostic.message.strip_prefix('`').and_then(|m| m.split('`').next()) else { return false };
    let text = &sources.get(at.file).text;
    let tag = format!("<{name}");
    text.match_indices(&tag)
        .any(|(at, _)| !text[at + tag.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Print every diagnostic, then fail if any of them was an error.
fn report(display: &str, sources: &SourceMap, diags: &Diagnostics, routes: &[Span]) -> Result<(), Failure> {
    for diagnostic in diags.sorted().into_iter().filter(|d| !is_used(d, sources, routes)) {
        eprintln!("{}", render(diagnostic, sources));
    }
    if diags.has_errors() {
        eprintln!("error: could not compile `{display}` due to {}", plural(diags.error_count(), "error"));
        return Err(Failure(EXIT_COMPILE_ERROR));
    }
    Ok(())
}

/// How the front end is run.
#[derive(Default)]
struct Front<'a> {
    emit: Option<Emit>,
    /// Tests to run instead of `main`.
    tests: Option<&'a test::Tests>,
    /// For the dev server.
    hot: bool,
}

/// What gets the diagnostics, and whether it is an error that there are any.
type Report<'a> = dyn FnMut(&SourceMap, &Diagnostics, &[Span]) -> Result<(), Failure> + 'a;

/// A program without errors.
struct Checked {
    program: hir::Program,
    sources: SourceMap,
    styles: fang_codegen_js::Styles,
}

/// Lex, parse, load imports and type-check. `None` when an `--emit` stage was printed instead.
fn frontend(file: &Path, emit: Option<Emit>) -> Result<Option<Checked>, Failure> {
    frontend_with(file, Front { emit, ..Front::default() })
}

fn frontend_with(file: &Path, front: Front) -> Result<Option<Checked>, Failure> {
    let display = file.display().to_string();
    let mut sources = SourceMap::default();
    let checked =
        frontend_in(file, front, &mut sources, &mut |sources, diags, routes| report(&display, sources, diags, routes))?;
    Ok(checked.map(|(program, styles)| Checked { program, sources, styles }))
}

/// The same, with the files in `sources` even if there are errors.
fn frontend_in(
    file: &Path,
    Front { emit, tests, hot }: Front,
    sources: &mut SourceMap,
    report: &mut Report,
) -> Result<Option<(hir::Program, fang_codegen_js::Styles)>, Failure> {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext != SOURCE_EXTENSION && ext != SHARED_EXTENSION {
        eprintln!(
            "error: `{}` is not a {LANGUAGE_NAME} source file; expected a `.{SOURCE_EXTENSION}` or `.{SHARED_EXTENSION}` file",
            file.display()
        );
        return Err(Failure(EXIT_COMPILE_ERROR));
    }
    let mut text = fs::read_to_string(file).map_err(|error| {
        eprintln!("error: cannot read `{}`: {error}", file.display());
        Failure(EXIT_COMPILE_ERROR)
    })?;
    if let Some(tests) = tests {
        text += &tests.runner();
    }
    let display = file.display().to_string();
    let mut diags = Diagnostics::default();
    let file_id = sources.add(display.clone(), text);

    let tokens = lang_syntax::lex_with_lambda_holes(file_id, &sources.get(file_id).text, &mut diags);
    if emit == Some(Emit::Tokens) {
        let source = sources.get(file_id);
        for token in &tokens {
            let (line, col) = source.line_col(token.span.lo as usize);
            println!("{line}:{col} {}", token.kind);
        }
        report(sources, &diags, &[])?;
        return Ok(None);
    }
    let mut module = loader::parse(&tokens, &mut diags);
    if tests.is_some() {
        test::prepare(&mut module, sources);
    }
    if emit == Some(Emit::Ast) {
        println!("{module:#?}");
        report(sources, &diags, &[])?;
        return Ok(None);
    }
    if diags.has_errors() {
        report(sources, &diags, &[])?;
    }
    let module_name = file.file_stem().map_or("main".into(), |stem| stem.to_string_lossy().into_owned());
    let root = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let loader::Loaded { modules, stylesheets, route_imports } =
        loader::load(&root, module_name, module, sources, &mut diags);
    if diags.has_errors() {
        report(sources, &diags, &[])?;
    }
    let inputs: Vec<lang_sema::ModuleInput> = modules
        .iter()
        .map(|m| lang_sema::ModuleInput { name: m.name.clone(), ast: &m.ast, stdlib: m.stdlib })
        .collect();
    // `FANG_DIALECT=viper` checks as Viper does: for comparing diagnostics with Viper's own
    // goldens when the shared front end changes.
    let dialect = match std::env::var(env_var("DIALECT")).as_deref() {
        Ok("viper") => lang_sema::Dialect::Viper,
        _ => lang_sema::Dialect::Fang,
    };
    let mut styles = fang_codegen_js::Styles::default();
    let entry = if tests.is_some() { test::ENTRY } else { "main" };
    let program = lang_sema::check_program_in(&inputs, sources, &mut diags, entry, dialect);
    if let Some(program) = &program
        && !diags.has_errors()
    {
        fang_codegen_js::check_render(program, &mut diags);
        fang_codegen_js::check_links(program, sources, &mut diags);
        fang_codegen_js::check_markup(program, sources, &mut diags);
        styles = fang_codegen_js::styles(program, sources, &stylesheets, hot, &mut diags);
    }
    report(sources, &diags, &route_imports)?;
    let program = program.expect("the checker returns a program when it reports no errors");
    if emit == Some(Emit::Hir) {
        println!("{program:#?}");
        return Ok(None);
    }
    Ok(Some((program, styles)))
}

fn check(file: &Path) -> Result<ExitCode, Failure> {
    frontend(file, None)?;
    Ok(ExitCode::SUCCESS)
}

/// `chunks` is the output's file name without `.js`, when routes get files of their own.
fn compile(file: &Path, chunks: Option<String>, release: bool) -> Result<Option<fang_codegen_js::Output>, Failure> {
    let Some(checked) = frontend(file, None)? else { return Ok(None) };
    Ok(Some(generate(&checked, chunks, release, Server::None)))
}

fn generate(checked: &Checked, chunks: Option<String>, release: bool, server: Server) -> fang_codegen_js::Output {
    let options = fang_codegen_js::Options {
        debug: !release && std::env::var_os(env_var("RELEASE")).is_none(),
        shake: std::env::var_os(env_var("NO_SHAKE")).is_none(),
        chunks,
        hot: false,
        map: false,
        server,
    };
    fang_codegen_js::generate(&checked.program, &checked.sources, &checked.styles, &options)
}

fn write(path: &Path, text: &str) -> Result<(), Failure> {
    fs::write(path, text).map_err(|e| {
        eprintln!("error: cannot write `{}`: {e}", path.display());
        Failure(EXIT_COMPILE_ERROR)
    })
}

/// The project's main file, for commands that are not given one.
fn main_file() -> Result<PathBuf, Failure> {
    let main = PathBuf::from(format!("src/main.{SOURCE_EXTENSION}"));
    if !main.is_file() {
        eprintln!("error: there is no `{}` here; name the file\n\n{}", main.display(), usage());
        return Err(Failure(EXIT_USAGE));
    }
    Ok(main)
}

fn build_command(args: &[String]) -> Result<ExitCode, Failure> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut dist: Option<PathBuf> = None;
    let mut release = false;
    let mut output: Option<PathBuf> = None;
    let mut emit = None;
    let mut rendering = dist::Rendering::default();
    let mut viper = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--release" => release = true,
            "--dist" if !rest.as_slice().is_empty() => dist = rest.next().map(PathBuf::from),
            "--static" => rendering.from_disk = true,
            "--ssr" => rendering.module = true,
            "--api" if !rest.as_slice().is_empty() => rendering.api = rest.next().cloned().unwrap_or_default(),
            "-o" if !rest.as_slice().is_empty() => output = rest.next().map(PathBuf::from),
            "--emit-viper" => viper = true,
            "--emit=tokens" => emit = Some(Emit::Tokens),
            "--emit=ast" => emit = Some(Emit::Ast),
            "--emit=hir" => emit = Some(Emit::Hir),
            "--emit=js" => emit = Some(Emit::Js),
            file if !file.starts_with('-') => files.push(PathBuf::from(file)),
            other => {
                eprintln!("error: unknown option `{other}`\n\n{}", usage());
                return Err(Failure(EXIT_USAGE));
            }
        }
    }
    if rendering.from_disk {
        let other = [
            ("--ssr", rendering.module),
            ("-o", output.is_some()),
            ("--emit-viper", viper),
            ("--emit", emit.is_some()),
        ];
        if let Some((other, _)) = other.iter().find(|(_, given)| *given) {
            eprintln!("error: `--static` cannot be used with `{other}`\n\n{}", usage());
            return Err(Failure(EXIT_USAGE));
        }
        dist = dist.or_else(|| Some(PathBuf::from("dist")));
    }
    if viper {
        let [file] = &files[..] else {
            eprintln!("error: name one file\n\n{}", usage());
            return Err(Failure(EXIT_USAGE));
        };
        return emit_viper(file, output);
    }
    if files.is_empty() && output.is_none() && emit.is_none() {
        files.push(main_file()?);
        dist = dist.or_else(|| Some(PathBuf::from("dist")));
    }
    if rendering.module && output.is_none() && emit.is_none() {
        dist = dist.or_else(|| Some(PathBuf::from("dist")));
    }
    if let Some(dist) = dist.filter(|_| output.is_none() && emit.is_none()) {
        dist::build(&files, &dist, release, &rendering)?;
        return Ok(ExitCode::SUCCESS);
    }
    let [file] = &files[..] else {
        eprintln!("error: name one file, or give `--dist <folder>` to build several\n\n{}", usage());
        return Err(Failure(EXIT_USAGE));
    };
    if matches!(emit, Some(Emit::Tokens | Emit::Ast | Emit::Hir)) {
        frontend(file, emit)?;
        return Ok(ExitCode::SUCCESS);
    }
    if emit == Some(Emit::Js) {
        let Some(output) = compile(file, None, release)? else { return Ok(ExitCode::SUCCESS) };
        print!("{}", output.js);
        return Ok(ExitCode::SUCCESS);
    }
    let output = output.unwrap_or_else(|| {
        let stem = file.file_stem().map_or("main".into(), |s| s.to_string_lossy().into_owned());
        PathBuf::from("out").join(format!("{stem}.js"))
    });
    let stem = output.file_stem().map_or("main".into(), |s| s.to_string_lossy().into_owned());
    let Some(built) = compile(file, Some(stem), release)? else { return Ok(ExitCode::SUCCESS) };
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            eprintln!("error: cannot create `{}`: {e}", parent.display());
            Failure(EXIT_COMPILE_ERROR)
        })?;
    }
    write(&output, &built.js)?;
    if !built.css.is_empty() {
        write(&output.with_extension("css"), &built.css)?;
    }
    for (name, text) in &built.files {
        write(&output.with_file_name(name), text)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// `build --emit-viper`: by default next to the file, with a name that is not that of its module.
fn emit_viper(file: &Path, output: Option<PathBuf>) -> Result<ExitCode, Failure> {
    let Some(Checked { program, sources, styles }) = frontend(file, None)? else { return Ok(ExitCode::SUCCESS) };
    let output = output.unwrap_or_else(|| {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        file.with_file_name(format!("{stem}_html.{SHARED_EXTENSION}"))
    });
    let mut diags = Diagnostics::default();
    let text = emit_viper::emit(file, &program, &sources, &styles, &mut diags);
    report(&file.display().to_string(), &sources, &diags, &[])?;
    write(&output, &text)?;
    Ok(ExitCode::SUCCESS)
}

/// `fmt`: format files in place, or with `--check`, only report the ones that would change.
fn format_command(args: &[String]) -> Result<ExitCode, Failure> {
    let check = args.iter().any(|a| a == "--check");
    let mut files = Vec::new();
    for arg in args.iter().filter(|a| *a != "--check") {
        if !Path::new(arg).exists() {
            eprintln!("error: there is no `{arg}`");
            return Err(Failure(EXIT_USAGE));
        }
        test::source_files(Path::new(arg), &mut files);
    }
    if args.iter().all(|a| a == "--check") {
        test::source_files(Path::new("."), &mut files);
    }
    let mut unformatted = 0;
    let mut failed = false;
    for path in files {
        let path = path.strip_prefix("./").unwrap_or(&path);
        let text = fs::read_to_string(path).map_err(|error| {
            eprintln!("error: cannot read `{}`: {error}", path.display());
            Failure(EXIT_COMPILE_ERROR)
        })?;
        let Some(before) = fmt::token_fingerprint(&text) else {
            eprintln!("error: `{}` has syntax errors; run `{CLI_NAME} check` on it", path.display());
            failed = true;
            continue;
        };
        let formatted = match fmt::format(&text) {
            Some(formatted) if fmt::token_fingerprint(&formatted).as_ref() == Some(&before) => formatted,
            _ => {
                eprintln!(
                    "internal error: formatting `{}` would change its meaning; it was left alone",
                    path.display()
                );
                failed = true;
                continue;
            }
        };
        if formatted == text {
            continue;
        }
        unformatted += 1;
        if check {
            println!("{}", path.display());
        } else {
            write(path, &formatted)?;
        }
    }
    if failed || (check && unformatted > 0) {
        return Err(Failure(EXIT_COMPILE_ERROR));
    }
    Ok(ExitCode::SUCCESS)
}

/// The Node.js executable: `FANG_NODE` if set, otherwise `node` on the path.
fn node() -> std::ffi::OsString {
    std::env::var_os(env_var("NODE")).unwrap_or_else(|| "node".into())
}

/// Write a program as a script that Node.js can run, in a new folder, and install the packages
/// it uses.
fn stage(file: &Path, built: &fang_codegen_js::Output) -> Result<PathBuf, Failure> {
    let name = format!("{CLI_NAME}-run-{}", std::process::id());
    if built.modules.iter().any(|m| !m.starts_with('.') && !m.starts_with("node:"))
        && let Some(project) = npm::project(file)?
    {
        project.install(&built.modules)?;
    }
    // Node finds packages from where the script is.
    let folder = file.canonicalize().ok().and_then(|f| f.parent().map(Path::to_path_buf)).unwrap_or_default();
    let packages = folder.ancestors().map(|d| d.join("node_modules")).find(|d| d.is_dir());
    let dir = match packages.filter(|_| !built.modules.is_empty()) {
        Some(packages) => packages.join(format!(".{name}")),
        None => std::env::temp_dir().join(name),
    };
    fs::create_dir_all(&dir).map_err(|e| {
        eprintln!("error: cannot create `{}`: {e}", dir.display());
        Failure(EXIT_COMPILE_ERROR)
    })?;
    let script = dir.join("main.mjs");
    let mut js = built.js.clone();
    for module in built.modules.iter().filter(|m| m.starts_with('.')) {
        let url = npm::file_url(&folder.join(module));
        js = fang_codegen_js::with_import(&js, module, &url);
    }
    write(&script, &js)?;
    Ok(script)
}

fn run(file: &Path, args: &[String]) -> Result<ExitCode, Failure> {
    let Some(built) = compile(file, None, false)? else { return Ok(ExitCode::SUCCESS) };
    let script = stage(file, &built)?;
    let status = Command::new(node()).arg(&script).args(args).status();
    let _ = fs::remove_dir_all(script.parent().expect("a folder of its own"));
    let status = status.map_err(|e| {
        eprintln!("error: cannot start Node.js (set {} to its path): {e}", env_var("NODE"));
        Failure(EXIT_COMPILE_ERROR)
    })?;
    Ok(ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8))
}
