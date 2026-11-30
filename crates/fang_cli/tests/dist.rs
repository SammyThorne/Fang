//! `build` for a server (P5.3): hashed files, the manifest, and the page shell.

use fang_names::{CLI_NAME, SOURCE_EXTENSION};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn build(folder: &Path, args: &[&str]) -> Output {
    let compiler = std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler");
    Command::new(compiler).arg("build").args(args).current_dir(folder).output().unwrap()
}

fn project(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("{CLI_NAME}-dist-{name}-{}", std::process::id()));
    fs::create_dir_all(folder.join("src")).unwrap();
    folder
}

fn source(folder: &Path, name: &str, text: &str) {
    fs::write(folder.join("src").join(format!("{name}.{SOURCE_EXTENSION}")), text).unwrap();
}

fn assets(folder: &Path) -> BTreeSet<String> {
    let found = fs::read_dir(folder.join("dist/assets")).unwrap();
    found.map(|f| f.unwrap().file_name().into_string().unwrap()).collect()
}

/// The strings of a manifest's entry, one for each line with a path.
fn listed(folder: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(folder.join("dist/manifest.json")).unwrap();
    text.split('"').filter_map(|s| s.strip_prefix("assets/")).map(str::to_string).collect()
}

fn page(color: &str) -> String {
    format!(
        "from {CLI_NAME} import mount
from {CLI_NAME}.router import outlet

const STYLES = css\"\"\"
.top {{ margin: 0; }}
\"\"\"

@component
@route(\"/\")
pub struct Home:
    pass

impl Component for Home:
    def render(self) -> Html:
        return f\"<p>home</p>\"

@component
pub struct App:
    pass

impl Component for App:
    def render(self) -> Html:
        return f'<main class=\"top\" style=\"color: {color}\">{{outlet()}}</main>'

def main():
    mount(\"#app\", App())
"
    )
}

#[test]
fn a_project() {
    let folder = project("project");
    fs::write(folder.join("index.html"), "<html><HEAD></HEAD><body><div id=app></div></body></html>").unwrap();
    source(&folder, "main", &page("red"));
    let output = build(&folder, &["--release"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // The manifest lists every file, and every name is the one that the others use.
    let first = assets(&folder);
    assert_eq!(first, listed(&folder));
    let main = first.iter().find(|f| f.starts_with("main-") && f.ends_with(".js")).expect("the main file");
    let chunk = first.iter().find(|f| f.starts_with("main.index-") && f.ends_with(".js")).expect("the route's file");
    let css = first.iter().find(|f| f.starts_with("main-") && f.ends_with(".css")).expect("the styles");
    let js = fs::read_to_string(folder.join("dist/assets").join(main)).unwrap();
    assert!(js.contains(&format!("import(\"./{chunk}\")")));
    let shell = fs::read_to_string(folder.join("dist/index.html")).unwrap();
    assert_eq!(
        shell,
        format!(
            "<html><HEAD><link rel=\"stylesheet\" href=\"/assets/{css}\">\n\
             <script type=\"module\" src=\"/assets/{main}\"></script>\n</HEAD><body><div id=app></div></body></html>"
        )
    );

    // The same source gives the same names. A change gives new ones only where it matters, and
    // the old files go; a file that is not a build's stays.
    fs::write(folder.join("dist/assets/mine.png"), "x").unwrap();
    assert!(build(&folder, &["--release"]).status.success());
    let mut expected = first.clone();
    expected.insert("mine.png".into());
    assert_eq!(assets(&folder), expected);
    source(&folder, "main", &page("blue"));
    assert!(build(&folder, &["--release"]).status.success());
    let second = assets(&folder);
    assert_eq!(second.len(), expected.len());
    assert!(second.contains(chunk) && second.contains("mine.png") && !second.contains(main));
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn several_entries() {
    let folder = project("entries");
    source(&folder, "notes", "def main():\n    print(\"notes\")\n");
    source(&folder, "chat", "def main():\n    print(\"chat\")\n");
    let files = [format!("src/notes.{SOURCE_EXTENSION}"), format!("src/chat.{SOURCE_EXTENSION}")];
    let output = build(&folder, &[&files[0], &files[1], "--dist", "dist"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let manifest = fs::read_to_string(folder.join("dist/manifest.json")).unwrap();
    assert!(manifest.contains("\"notes\": {") && manifest.contains("\"chat\": {"), "{manifest}");
    assert_eq!(assets(&folder), listed(&folder));
    assert!(!folder.join("dist/index.html").exists());

    let output = build(&folder, &[&files[0], &files[0], "--dist", "dist"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("two entries are named `notes`"));
    let output = build(&folder, &[]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("name the file to build"));
    fs::remove_dir_all(&folder).unwrap();
}
