//! `api import`: a typed client from an API's OpenAPI document (P5.2).

use crate::{EXIT_COMPILE_ERROR, EXIT_USAGE, Failure, node, plural, usage, write};
use fang_names::{CLI_NAME, SOURCE_EXTENSION, env_var};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

/// Fetches a document with Node.js, which programs need anyway, rather than with a TLS stack of
/// our own.
const FETCH: &str = "fetch(process.argv[1], { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(30000) })
  .then(async (r) => { const t = await r.text(); if (!r.ok) throw new Error('HTTP ' + r.status); process.stdout.write(t); })
  .catch((e) => { console.error(String((e.cause && e.cause.message) || e.message)); process.exitCode = 1; });";

fn is_url(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://")
}

fn read(source: &str) -> Result<String, String> {
    if !is_url(source) {
        return fs::read_to_string(source).map_err(|e| format!("cannot read `{source}`: {e}"));
    }
    let output = Command::new(node())
        .args(["-e", FETCH, "--", source])
        .output()
        .map_err(|e| format!("cannot start Node.js (set {} to its path): {e}", env_var("NODE")))?;
    if !output.status.success() {
        return Err(format!("cannot fetch `{source}`: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("`{source}` is not text"))
}

/// Where a module's file is: in `src/`, if there is such a folder.
pub fn module_path(module: &str) -> PathBuf {
    let relative: PathBuf = module.split('.').collect::<PathBuf>().with_extension(SOURCE_EXTENSION);
    if Path::new("src").is_dir() { Path::new("src").join(relative) } else { relative }
}

pub fn is_module(name: &str) -> bool {
    name.split('.').all(|part| {
        part.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Write the module for a document.
fn generate(document: &str, command: &str, output: &Path) -> Result<(), Failure> {
    let client = fang_openapi::generate(document, command).map_err(|e| {
        eprintln!("error: {e}");
        Failure(EXIT_COMPILE_ERROR)
    })?;
    for warning in &client.warnings {
        eprintln!("warning: {warning}");
    }
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            eprintln!("error: cannot create `{}`: {e}", parent.display());
            Failure(EXIT_COMPILE_ERROR)
        })?;
    }
    write(output, &client.source)?;
    println!(
        "  wrote  {}   ({}, {})",
        output.display(),
        plural(client.functions, "function"),
        plural(client.types, "type")
    );
    Ok(())
}

pub fn import(args: &[String]) -> Result<ExitCode, Failure> {
    let source = &args[0];
    let mut module = "api".to_string();
    let mut watch = false;
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        match (arg.as_str(), rest.as_slice().first()) {
            ("--module", Some(name)) if is_module(name) => {
                module = name.clone();
                rest.next();
            }
            ("--watch", _) => watch = true,
            _ => {
                eprintln!("error: bad option `{arg}`\n\n{}", usage());
                return Err(Failure(EXIT_USAGE));
            }
        }
    }
    let output = module_path(&module);
    let command = format!("{CLI_NAME} api import {} --module {module}", source.replace(['\n', '\r'], ""));
    let fail = |message: String| {
        eprintln!("error: {message}");
        Failure(EXIT_COMPILE_ERROR)
    };
    let mut document = read(source).map_err(fail)?;
    let first = generate(&document, &command, &output);
    if !watch {
        return first.map(|()| ExitCode::SUCCESS);
    }
    println!("  watch  {source}");
    let mut failed: Option<String> = None;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        match read(source) {
            Ok(text) if text != document => {
                document = text;
                failed = None;
                // What is wrong has been reported. The next change may put it right.
                let _ = generate(&document, &command, &output);
            }
            Ok(_) => failed = None,
            // A server that restarts is away for a moment; say so once.
            Err(message) => {
                if failed.as_ref() != Some(&message) {
                    eprintln!("error: {message}");
                    failed = Some(message);
                }
            }
        }
    }
}
