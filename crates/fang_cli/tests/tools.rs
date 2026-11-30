//! The developer tools (Phase 7), run as commands.

use fang_names::{CLI_NAME, MANIFEST_FILE, SOURCE_EXTENSION};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn tool(dir: &Path, args: &[&str]) -> Output {
    let compiler = std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler");
    Command::new(compiler).args(args).current_dir(dir).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// P7.1.
#[test]
fn new_projects_build() {
    let dir = fresh("new");
    let made = tool(&dir, &["new", "my-app"]);
    assert!(made.status.success(), "{}", text(&made.stderr));
    let app = dir.join("my-app");
    for args in [&["build"][..], &["check"]] {
        let output = tool(&app, args);
        assert!(output.status.success() && output.stderr.is_empty(), "{}", text(&output.stderr));
    }
    let main = format!("src/main.{SOURCE_EXTENSION}");
    let test = format!("src/main_test.{SOURCE_EXTENSION}");
    for file in [MANIFEST_FILE, "index.html", ".gitignore", "dist/manifest.json", "dist/index.html", &main, &test] {
        assert!(app.join(file).is_file(), "{file}");
    }
    assert!(fs::read_to_string(app.join(MANIFEST_FILE)).unwrap().contains("name = \"my-app\""));
    // Nothing is written over, and names that are not plain are refused.
    for bad in ["my-app", "../x y", "1st", ".."] {
        assert_eq!(tool(&dir, &["new", bad]).status.code(), Some(1), "{bad}");
    }
}

/// P7.8: every code of the language's own has an entry, with the compiler's real output.
#[test]
fn error_reference() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for code in lang_diag::codes::FANG_ONLY {
        let output = tool(&root, &["explain", code]);
        let entry = text(&output.stdout);
        assert!(output.status.success() && entry.starts_with(&format!("{code}: ")), "{code}: {entry}");
        let (_, rest) = entry.split_once("\nFrom `").unwrap_or_else(|| panic!("{code} names no example"));
        let (file, rest) = rest.split_once("`:\n\n```text\n").unwrap();
        let (example, rest) = rest.split_once("\n```").unwrap();
        let golden = fs::read_to_string(root.join(file).with_extension("stderr")).unwrap();
        assert!(
            golden.contains(example) && example.contains(&format!("[{code}]")),
            "{code}: {file} does not say\n{example}"
        );
        assert!(rest.contains("**What to do.**"), "{code} has no fix");
    }
    assert!(text(&tool(&root, &["explain", "e0317"]).stderr).contains("Viper"));
    assert_eq!(tool(&root, &["explain", "F9999"]).status.code(), Some(2));
    let listed = fs::read_to_string(root.join("docs/errors.md")).unwrap().matches("\n## ").count();
    assert_eq!(listed, lang_diag::codes::FANG_ONLY.len());
}
