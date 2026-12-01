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
    let mut later = 0;
    for code in lang_diag::codes::FANG_ONLY {
        let output = tool(&root, &["explain", code]);
        let entry = text(&output.stdout);
        // Phase 8's lints, which `programs.rs` lists until they are written.
        if ["W0904", "W0905", "W0906", "W0907", "W0908"].contains(code) {
            assert!(entry.is_empty(), "{code} has an entry: it is not later any more");
            later += 1;
            continue;
        }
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
    assert_eq!(listed, lang_diag::codes::FANG_ONLY.len() - later);
}

/// P7.7. Needs npm, and a network or a warm cache.
#[test]
fn tests_run() {
    let dir = fresh("tests");
    let source = format!(
        "{}{}",
        r##"import http
import time
from fang import mount
from fang.testing import render, click, type_text, find

struct Bad:
    what: str

impl Error for Bad:
    def message(self) -> str:
        return self.what

@component
struct Counter:
    label: str
    priv n: int = 0
    priv q: str = ""

impl Counter:
    def inc(self):
        self.n += 1

    def load(self):
        match http.get("/api/x"):
            case Ok(reply):
                self.q = reply.text().unwrap_or("?")
            case Err(e):
                self.q = e.message()

    def fail(self):
        panic("handler failed")

    def render(self) -> Html:
        return f"<p><button on:click={self.inc}>{self.label}: {self.n}</button><input bind:value={self.q} /><i on:click={self.load}>{self.q}</i><b title=\"t\" on:click={self.fail}></b></p>"

def check_title(title: str) -> Result[str]:
    if title == "":
        return Err(Bad("no title"))
    return Ok(title)

"##,
        r##"@test
def counter_counts():
    view = render(f"<Counter label=\"Hits\" />")
    click(view.find("button"))
    click(view.find("button"))
    assert view.find("button").text == "Hits: 2"

@test
def title_rules():
    assert check_title("").is_err()

@test
def mocked():
    def answer(method: str, url: str, body: str) -> tuple[int, str]:
        time.sleep(0.05)
        return (200, "hi " + url)
    http.mock(answer)
    view = render(f"<Counter label=\"Hits\" />")
    type_text(view.find("input"), "abc")
    assert view.find("i").text == "abc"
    click(find("i"))
    assert view.find("i").text == "hi /api/x"
    assert len(view.find_all("button")) == 1 and view.find("b").attr("title") == "t"

@test
def bad():
    view = render(f"<Counter label=\"Hits\" />")
    if True:
        assert view.find("button").text == "Hits: 2"

@test
def missing():
    render(f"<Counter label=\"Hits\" />").find("h1")

@test
def own_message():
    assert 1 == 2, "not equal"

@test
def errs() -> Result[None]:
    check_title("")?
    return Ok(None)

def main():
    mount(f"<Counter label=\"x\" />", "#app")
"##
    );
    let file = format!("app.{SOURCE_EXTENSION}");
    fs::write(dir.join(&file), source).unwrap();
    let expected = r#"test counter_counts ... ok
test title_rules ... ok
test mocked ... ok
test bad ... FAILED
  assertion failed: view.find("button").text == "Hits: 2"
    found: 'Hits: 0'
  --> app.EXT:69:9
test missing ... FAILED
  nothing matches `h1` in <p><button>Hits: 0</button><input value=""><i></i><b title="t"></b></p>
test own_message ... FAILED
  not equal
  --> app.EXT:77:5
test errs ... FAILED
  the test returned an error: no title
3 passed, 4 failed
"#
    .replace("EXT", SOURCE_EXTENSION);
    let output = tool(&dir, &["test"]);
    assert_eq!(text(&output.stdout), expected, "{}", text(&output.stderr));
    assert_eq!(output.status.code(), Some(1));
    let output = tool(&dir, &["test", &file, "--filter", "title"]);
    assert_eq!(text(&output.stdout), "test title_rules ... ok\n1 passed\n");
    assert!(output.status.success());
    if Command::new(std::env::var_os("CHROMIUM").unwrap_or("chromium".into())).arg("--version").output().is_ok() {
        let output = tool(&dir, &["test", "--browser"]);
        assert_eq!(text(&output.stdout), expected, "{}", text(&output.stderr));
    }
    // A file that does not compile fails, and the other files still run.
    fs::write(dir.join(format!("broken.{SOURCE_EXTENSION}")), "@test\ndef t():\n    x\n").unwrap();
    let output = tool(&dir, &["test", "--filter", "t"]);
    assert!(text(&output.stdout).ends_with("2 passed, 1 file could not run\n"), "{}", text(&output.stdout));
    assert!(text(&output.stderr).contains("unknown name `x`"));
    // A new project's own test.
    tool(&dir, &["new", "fresh"]);
    let output = tool(&dir.join("fresh"), &["test"]);
    assert_eq!(text(&output.stdout), "test counter_counts ... ok\n1 passed\n", "{}", text(&output.stderr));
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            if !path.ends_with("node_modules") && !path.ends_with("dist") {
                copy(&path, &target);
            }
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

/// P7.6: formatting every source file here keeps its meaning (which the command checks) and is
/// idempotent.
#[test]
fn formatting() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = fresh("fmt");
    for folder in ["tests", "examples", "bench", "crates/fang_cli/templates"] {
        copy(&root.join(folder), &dir.join(folder));
    }
    let template = dir.join("crates/fang_cli/templates/new/main.lang");
    fs::rename(&template, template.with_extension(SOURCE_EXTENSION)).unwrap();
    let before = text(&tool(&dir, &["fmt", "--check"]).stdout);
    assert!(before.lines().count() > 10 && !before.contains("templates"), "{before}");
    let output = tool(&dir, &["fmt"]);
    assert!(output.status.success() && output.stderr.is_empty(), "{}", text(&output.stderr));
    let after = tool(&dir, &["fmt", "--check"]);
    assert!(after.status.success() && after.stdout.is_empty(), "{}", text(&after.stdout));
    // Syntax errors are left to `check`.
    fs::write(dir.join(format!("bad.{SOURCE_EXTENSION}")), "x = \"\n").unwrap();
    let output = tool(&dir, &["fmt", "--check", &format!("bad.{SOURCE_EXTENSION}")]);
    assert!(!output.status.success() && text(&output.stderr).contains("has syntax errors"));
}
