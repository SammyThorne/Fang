//! DOM tests: `tests/dom/*` run in headless Chromium by `tests/dom/run.mjs` (see that file for
//! the `# dom:` step format). Chromium is found as `chromium` on the path or named by the
//! `CHROMIUM` variable; without it the test is skipped with a message.

use fang_names::CLI_NAME;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn dom_programs() {
    run("", "");
}

/// The same programs, whose pages a server has rendered (P5.6).
#[test]
fn rendered_by_a_server() {
    run("SSR", "1");
}

/// The same programs, opened from disk (F47), as debug and release builds.
#[test]
fn opened_from_disk() {
    run("STATIC", "debug");
    run("STATIC", "release");
}

/// `mode` is the variable that says how the programs are run, if it is not the usual way.
fn run(mode: &str, value: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let chromium = std::env::var_os("CHROMIUM").unwrap_or_else(|| "chromium".into());
    if Command::new(&chromium).arg("--version").output().is_err() {
        eprintln!("skipped: no Chromium (set CHROMIUM to run the DOM tests)");
        return;
    }
    let compiler = PathBuf::from(std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler"));
    let node = std::env::var_os(fang_names::env_var("NODE")).unwrap_or_else(|| "node".into());
    let output = Command::new(node)
        .arg(root.join("tests/dom/run.mjs"))
        .arg(compiler)
        .env("CHROMIUM", chromium)
        .envs([("SSR", ""), ("STATIC", "")])
        .envs((!mode.is_empty()).then_some((mode, value)))
        .output()
        .expect("node runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", String::from_utf8_lossy(&output.stderr));
}
