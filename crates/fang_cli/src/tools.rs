//! The JavaScript packages that the compiler's own commands use (decision F38): pinned, and
//! installed once in the user's cache, apart from any project's packages.

use crate::{EXIT_COMPILE_ERROR, Failure, npm, write};
use fang_names::{CLI_NAME, env_var};
use std::fs;
use std::path::PathBuf;

/// The DOM that `test` runs in.
pub const HAPPY_DOM: &str = "happy-dom@20.14.6";
/// Drives a browser for `test --browser`.
pub const PLAYWRIGHT: &str = "playwright-core@1.65.1";

fn fail(message: String) -> Failure {
    eprintln!("error: {message}");
    Failure(EXIT_COMPILE_ERROR)
}

/// The cache folder: `FANG_CACHE`, or the platform's.
pub fn cache() -> Result<PathBuf, Failure> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    var(&env_var("CACHE"))
        .or_else(|| var("XDG_CACHE_HOME").map(|d| d.join(CLI_NAME)))
        .or_else(|| var("LOCALAPPDATA").map(|d| d.join(CLI_NAME)))
        .or_else(|| var("HOME").map(|d| d.join(".cache").join(CLI_NAME)))
        .ok_or_else(|| fail(format!("there is no folder for a cache (set {} to one)", env_var("CACHE"))))
}

/// The folder in which Node.js finds a package, after installing it there unless that is done.
pub fn package(package: &str) -> Result<PathBuf, Failure> {
    let folder = cache()?.join(package.replace('/', "+"));
    let stamp = folder.join("node_modules").join(".complete");
    if stamp.is_file() {
        return Ok(folder);
    }
    // Two commands may install at once: each in its own folder, which then gets the name.
    let work = folder.with_extension(format!("new-{}", std::process::id()));
    fs::create_dir_all(&work).map_err(|e| fail(format!("cannot create `{}`: {e}", work.display())))?;
    write(&work.join("package.json"), "{ \"private\": true }\n")?;
    eprintln!("installing {package}");
    npm::npm(&work, &["--no-save", package])?;
    write(&work.join("node_modules").join(".complete"), "")?;
    if fs::rename(&work, &folder).is_err() {
        // Another command was first, unless what is there was never finished.
        if !stamp.is_file() {
            let _ = fs::remove_dir_all(&folder);
            fs::rename(&work, &folder).map_err(|e| fail(format!("cannot write `{}`: {e}", folder.display())))?;
        }
        let _ = fs::remove_dir_all(&work);
    }
    Ok(folder)
}
