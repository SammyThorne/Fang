//! End-to-end tests against the real compiler executable (decision F13).
//!
//! - `tests/run/*.<ext>` and `tests/shared/*.vi`: each program is compiled and run with Node.js
//!   in debug and release builds. Its standard output must equal the `# expect:` comment lines,
//!   in order; `# expect-exit:` gives the exit status (default 0) and every `# expect-stderr:`
//!   line must appear in standard error. Same format as Viper's `tests/run`, plus
//!   `# debug-only: <reason>` for checks that only debug builds make. `# env: NAME=value` sets an
//!   environment variable for the run.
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
    /// `# env: NAME=value` lines.
    env: Vec<(String, String)>,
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
        env: directive("# env:")
            .iter()
            .map(|line| line.split_once('=').expect("# env: NAME=value"))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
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
            command.envs(expected.env.iter().map(|(name, value)| (name, value)));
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
    let mut seen = std::collections::BTreeSet::new();
    let files = programs("tests/ui", SOURCE_EXTENSION);
    assert!(!files.is_empty(), "no programs in tests/ui");
    for program in files {
        let output = Command::new(compiler()).arg("check").arg(&program).current_dir(repo_root()).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        for line in stderr.lines() {
            if let Some((code, _)) = line
                .strip_prefix("error[")
                .or_else(|| line.strip_prefix("warning["))
                .and_then(|rest| rest.split_once(']'))
            {
                seen.insert(code.to_owned());
            }
        }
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
    for &code in lang_diag::codes::FANG_ONLY {
        assert!(seen.contains(code), "{code}: a UI fixture must produce it");
    }
}

/// The program part of the output, after the inlined runtime.
fn program_js(program: &str) -> String {
    let output =
        Command::new(compiler()).args(["build", program, "--emit=js"]).current_dir(repo_root()).output().unwrap();
    assert!(output.status.success(), "{program} did not build: {}", String::from_utf8_lossy(&output.stderr));
    let js = String::from_utf8(output.stdout).unwrap();
    let start = js.find("------ program */").expect("the program marker");
    js[start..].to_string()
}

/// Suspension inference (P1.9) makes only waiting functions `async`: a program without tasks
/// has none, and in one with tasks exactly the waiting functions are.
#[test]
fn async_only_where_needed() {
    let sync = program_js(&format!("tests/run/basics.{SOURCE_EXTENSION}"));
    assert!(!sync.contains("async ") && !sync.contains("await "), "basics has no waiting code:\n{sync}");
    let tasks = program_js(&format!("tests/run/tasks.{SOURCE_EXTENSION}"));
    let mut async_fns: Vec<&str> =
        tasks.lines().filter_map(|l| l.strip_prefix("async function ")).map(|l| l.split('(').next().unwrap()).collect();
    async_fns.sort();
    let names: Vec<String> = async_fns.iter().map(|n| n.rsplit_once('_').unwrap().0.to_string()).collect();
    for expected in ["pinger", "ponger", "slow_double", "apply", "total", "send_one", "main", "Slow_run", "Gate_exit"] {
        assert!(names.iter().any(|n| n == expected), "{expected} should be async: {names:?}");
    }
    assert!(!names.iter().any(|n| n == "Gate_enter"), "Gate.enter does not wait: {names:?}");
}

/// Generated code never builds code from strings (P1 exit criterion; CSP, docs/spec #js-mapping).
#[test]
fn no_eval_in_output() {
    for program in programs("tests/run", SOURCE_EXTENSION) {
        let js = program_js(&program);
        assert!(!js.contains("eval(") && !js.contains("new Function"), "{program} uses eval or new Function");
    }
}

/// P8.1: what is nested deeply is compiled, or refused with a message. The compiler does not die.
#[test]
fn deep_nesting() {
    let dir = std::env::temp_dir().join(format!("deep-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let nested = |open: &str, inner: &str, close: &str| open.repeat(3000) + inner + &close.repeat(3000);
    let markup = nested("<b>", "x", "</b>");
    let programs = [
        (format!("def main():\n    x: StaticHtml = f\"{markup}\"\n    print(x)\n"), None),
        (format!("const S = css\"\"\"{}\"\"\"\ndef main():\n    pass\n", nested(".a {", "", "}")), Some("too deeply")),
        (
            format!("const S = css\"\"\"{} {{}}\"\"\"\ndef main():\n    pass\n", nested(":is(", "a", ")")),
            Some("too deeply"),
        ),
    ];
    for (i, (text, error)) in programs.iter().enumerate() {
        let file = dir.join(format!("deep{i}.{SOURCE_EXTENSION}"));
        fs::write(&file, text).unwrap();
        let output = Command::new(compiler()).arg("check").arg(&file).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(i32::from(error.is_some())), "{i}: {}", &stderr[..stderr.len().min(300)]);
        assert!(error.is_none_or(|e| stderr.contains(e)), "{i}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
