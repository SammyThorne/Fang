//! The dev server and what build tools run (P5.4, P7.2, P7.3): `tests/dev/run.mjs` changes a
//! project's files while Chromium shows it.

use fang_names::{CLI_NAME, SOURCE_EXTENSION, env_var};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tool(dir: &Path, args: &[&str]) -> Output {
    let compiler = std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler");
    Command::new(compiler).args(args).current_dir(dir).output().unwrap()
}

fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn dev_server() {
    let chromium = std::env::var_os("CHROMIUM").unwrap_or_else(|| "chromium".into());
    if Command::new(&chromium).arg("--version").output().is_err() {
        eprintln!("skipped: no Chromium (set CHROMIUM to run the dev server tests)");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    // Any browser test puts Playwright in the cache.
    let dir = fresh("dev-playwright");
    fs::write(dir.join(format!("t.{SOURCE_EXTENSION}")), "@test\ndef t():\n    pass\n").unwrap();
    let output = tool(&dir, &["test", "--browser"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let node = std::env::var_os(env_var("NODE")).unwrap_or_else(|| "node".into());
    let output = Command::new(node)
        .arg(root.join("tests/dev/run.mjs"))
        .arg(std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler"))
        .arg(fresh("dev-app"))
        .env("CHROMIUM", chromium)
        .output()
        .expect("node runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn compile_for_tools() {
    let dir = fresh("compile");
    let file = format!("main.{SOURCE_EXTENSION}");
    let compile = || -> serde_json::Value {
        let output = tool(&dir, &["compile", "--json", &file]);
        assert!(output.status.success() && output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice(&output.stdout).unwrap()
    };
    fs::write(dir.join("x.css"), "p { color: red }").unwrap();
    fs::write(dir.join(&file), "import \"./x.css\"\n\ndef main():\n    x = 1\n    print(2)\n").unwrap();
    let out = compile();
    assert!(out["js"].as_str().unwrap().contains("main"));
    assert!(out["css"].as_str().unwrap().contains("color"));
    assert_eq!(out["map"]["version"], 3);
    assert_eq!(out["dependencies"], serde_json::json!([dir.join(&file), dir.join("x.css")]));
    let d = &out["diagnostics"][0];
    assert_eq!((&d["severity"], &d["line"], &d["column"]), (&"warning".into(), &4.into(), &5.into()), "{d}");
    // The files are told even if they have errors, so that tools know what to watch.
    fs::write(dir.join(&file), "import \"./x.css\"\n\ndef main():\n    print(y)\n").unwrap();
    let out = compile();
    assert!(out["js"].is_null());
    assert_eq!(out["dependencies"].as_array().unwrap().len(), 2);
    assert_eq!(out["diagnostics"][0]["file"], serde_json::json!(dir.join(&file)));
    assert!(out["diagnostics"][0]["rendered"].as_str().unwrap().contains("unknown name `y`"));
    assert!(!tool(&dir, &["compile", "--json", "none"]).status.success());
}
