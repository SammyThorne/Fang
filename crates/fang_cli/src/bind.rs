//! `bind`: drafts of declarations for a package, from its TypeScript types (P6.4).

use crate::npm::{self, Project, is_package};
use crate::{EXIT_COMPILE_ERROR, EXIT_USAGE, Failure, api, node, usage, write};
use fang_names::{CLI_NAME, MANIFEST_FILE, env_var};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

const SCRIPT: &str = include_str!("../../../tools/bind/bind.mjs");
/// What the script reads types with. It is installed next to the project's packages, and is not
/// one of them.
const TYPESCRIPT: &str = "5.9.3";

fn fail(message: String) -> Failure {
    eprintln!("error: {message}");
    Failure(EXIT_COMPILE_ERROR)
}

/// The version of a package that is installed.
fn installed(project: &Project, package: &str) -> Option<String> {
    let text = fs::read_to_string(project.root.join("node_modules").join(package).join("package.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    json["version"].as_str().map(str::to_string)
}

/// The draft, or `None` if the package has no types that the script finds.
fn draft(project: &Project, package: &str, command: &str) -> Result<Option<String>, Failure> {
    let script = project.root.join("node_modules").join(format!(".{CLI_NAME}-bind-{}.mjs", std::process::id()));
    write(&script, SCRIPT)?;
    let structs = npm::DOM.lines().filter_map(|l| l.strip_prefix("pub struct ")?.strip_suffix(':'));
    let output = Command::new(node()).arg(&script).arg(&project.root).args([package, command]).args(structs).output();
    let _ = fs::remove_file(&script);
    let output =
        output.map_err(|e| fail(format!("cannot start Node.js (set {} to its path): {e}", env_var("NODE"))))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.code() == Some(3) {
        return Ok(None);
    }
    eprint!("{stderr}");
    if !output.status.success() {
        return Err(Failure(EXIT_COMPILE_ERROR));
    }
    Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
}

pub fn bind(args: &[String]) -> Result<ExitCode, Failure> {
    let package = &args[0];
    let name = package.rsplit('/').next().unwrap_or(package);
    let mut module: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    match &args[1..] {
        [] => {}
        [option, name] if option == "--module" && api::is_module(name) => module = name.clone(),
        _ => {
            eprintln!("error: bad options\n\n{}", usage());
            return Err(Failure(EXIT_USAGE));
        }
    }
    if !is_package(package) || !api::is_module(&module) {
        return Err(fail(format!("`{package}` cannot name a package and a module")));
    }
    let output = api::module_path(&module);
    if output.exists() {
        return Err(fail(format!(
            "`{}` exists; delete it to draft it again, or give another name with `--module`",
            output.display()
        )));
    }
    let Some(project) = npm::project(Path::new(MANIFEST_FILE))? else {
        return Err(fail(format!("there is no `{MANIFEST_FILE}` here, to list `{package}` in `[npm]`")));
    };
    project.install(std::slice::from_ref(package))?;
    if installed(&project, "typescript").as_deref() != Some(TYPESCRIPT) {
        project.npm(&["--no-save", &format!("typescript@{TYPESCRIPT}")])?;
    }
    let command = format!("{CLI_NAME} bind {package}");
    let mut text = draft(&project, package, &command)?;
    if text.is_none() {
        // The types that others wrote for it are for the same major version.
        let version = installed(&project, package).unwrap_or_default();
        let major = version.split('.').next().unwrap_or_default();
        let types = package.strip_prefix('@').map_or(package.clone(), |p| p.replace('/', "__"));
        let types = format!("@types/{types}@{major}");
        project
            .npm(&["--no-save", &types, &format!("typescript@{TYPESCRIPT}")])
            .map_err(|_| fail(format!("`{package}` has no TypeScript types, and `{types}` cannot be installed")))?;
        text = draft(&project, package, &command)?;
    }
    let text = text.ok_or_else(|| fail(format!("`{package}` has no TypeScript types")))?;
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| fail(format!("cannot create `{}`: {e}", parent.display())))?;
    }
    write(&output, &text)?;
    println!("  wrote  {}", output.display());
    Ok(ExitCode::SUCCESS)
}
