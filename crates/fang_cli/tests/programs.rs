//! End-to-end tests against the real compiler executable (decision F13).
//!
//! - `tests/run/*.<ext>` and `tests/shared/*.vi`: each program is compiled and run with Node.js
//!   in debug and release builds. Its standard output must equal the `# expect:` comment lines,
//!   in order; `# expect-exit:` gives the exit status (default 0) and every `# expect-stderr:`
//!   line must appear in standard error. Same format as Viper's `tests/run`, plus
//!   `# debug-only: <reason>` for checks that only debug builds make.
//! - `tests/ui/*.<ext>`: each program is checked, and the compiler's standard error must equal
//!   the `.stderr` file next to it. Set `FANG_BLESS` (see `fang_names::env_var`) to rewrite the
//!   `.stderr` files from the current output.
//!
//! Node.js must be on the path, or named by `FANG_NODE`.

use fang_names::{CLI_NAME, SHARED_EXTENSION, SOURCE_EXTENSION, env_var};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn compiler() -> PathBuf {
    let variable = format!("CARGO_BIN_EXE_{CLI_NAME}");
    PathBuf::from(std::env::var_os(&variable).unwrap_or_else(|| panic!("cargo did not set {variable}")))
}

/// Source files with this extension directly in a directory under the root, relative to the root.
fn programs(dir: &str, ext: &str) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(repo_root().join(dir))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == ext))
        .map(|path| format!("{dir}/{}", path.file_name().unwrap().to_string_lossy()))
        .collect();
    found.sort();
    found
}

struct Expectations {
    stdout: String,
    exit: i32,
    stderr: Vec<String>,
    args: Vec<String>,
    /// `# debug-only:` (with a reason): the behaviour is a debug-build check (decision F7).
    debug_only: bool,
}

fn expectations(source: &str) -> Expectations {
    let directive = |prefix: &str| -> Vec<String> {
        source
            .lines()
            .filter_map(|line| line.strip_prefix(prefix))
            .map(|rest| rest.strip_prefix(' ').unwrap_or(rest).to_string())
            .collect()
    };
    Expectations {
        stdout: directive("# expect:").iter().map(|line| format!("{line}\n")).collect(),
        exit: directive("# expect-exit:").first().map_or(0, |code| code.trim().parse().expect("exit code")),
        stderr: directive("# expect-stderr:"),
        args: directive("# args:").iter().flat_map(|line| line.split_whitespace().map(String::from)).collect(),
        debug_only: !directive("# debug-only:").is_empty(),
    }
}

fn run_all(files: Vec<String>) {
    assert!(!files.is_empty(), "no programs found");
    let mut failures = Vec::new();
    for program in &files {
        let expected = expectations(&fs::read_to_string(repo_root().join(program)).unwrap());
        for release in [false, true] {
            if release && expected.debug_only {
                continue;
            }
            let mut command = Command::new(compiler());
            command.arg("run").arg(program).args(&expected.args).current_dir(repo_root());
            if release {
                command.env(env_var("RELEASE"), "1");
            }
            let output = command.output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let missing: Vec<&String> = expected.stderr.iter().filter(|line| !stderr.contains(line.as_str())).collect();
            if output.status.code() != Some(expected.exit) || stdout != expected.stdout || !missing.is_empty() {
                let mode = if release { "release" } else { "debug" };
                failures.push(format!(
                    "{program} ({mode}): {}, expected exit {}\n--- expected stdout\n{}--- actual stdout\n{stdout}--- stderr\n{stderr}--- missing from stderr: {missing:?}",
                    output.status, expected.exit, expected.stdout
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{} of {} programs failed:\n{}", failures.len(), files.len(), failures.join("\n"));
}

#[test]
fn run_programs() {
    run_all(programs("tests/run", SOURCE_EXTENSION));
}

/// Viper's own test programs, run by this compiler: the differential conformance suite (P1.11).
#[test]
fn shared_programs() {
    run_all(programs("tests/shared", SHARED_EXTENSION));
}

#[test]
fn ui_diagnostics() {
    let bless = std::env::var_os(env_var("BLESS")).is_some();
    let mut failures = Vec::new();
    let files = programs("tests/ui", SOURCE_EXTENSION);
    assert!(!files.is_empty(), "no programs in tests/ui");
    for program in files {
        let output = Command::new(compiler()).arg("check").arg(&program).current_dir(repo_root()).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let golden = repo_root().join(&program).with_extension("stderr");
        if bless {
            fs::write(&golden, &stderr).unwrap();
            continue;
        }
        let expected = fs::read_to_string(&golden).unwrap_or_default();
        let expected_exit = if expected.contains("error") { 1 } else { 0 };
        if stderr != expected || output.status.code() != Some(expected_exit) {
            failures.push(format!("{program}: {}\n--- expected\n{expected}--- actual\n{stderr}", output.status));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
