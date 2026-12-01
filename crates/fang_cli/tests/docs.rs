//! The code in the documentation compiles (P8.4), so that the pages can't rot.
//!
//! Spec page: every block of the language is checked. `data-in="NAME"` puts it at the `#HERE` of `tests/spec/NAME`,
//! `data-error="CODE"` says it must not compile, and `data-fragment="why"` leaves it out.
//! Markdown pages: a block of the language is run, and prints the `out` block after it. One with tests is tested, and
//! one that mounts a page is checked. A block with `file=PATH` must be part of that file.

use fang_names::SOURCE_EXTENSION;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fang(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fang")).args(args).current_dir(dir).output().unwrap()
}

/// A copy of `tests/spec`, for the modules that the blocks import.
fn workspace(name: &str) -> PathBuf {
    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &to);
            } else {
                fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    let dir = std::env::temp_dir().join(format!("docs-{name}-{}", std::process::id()));
    copy(&root().join("tests/spec"), &dir);
    dir
}

fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => text.push(c),
            _ => {}
        }
    }
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

/// The block in its place: at the `#HERE` of its file, as deep as that is, with a `main`.
fn in_place(dir: &Path, block: &str, name: Option<&str>) -> String {
    let mut text = block.to_string();
    if let Some(name) = name {
        let file = dir.join(format!("{name}.{SOURCE_EXTENSION}"));
        let around = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let (before, after) = around.split_once("#HERE").unwrap_or_else(|| panic!("no #HERE in {name}"));
        let line = before.rsplit('\n').next().unwrap();
        let deep = line.len() - line.trim_start().len();
        text = format!("{before}{}{after}", block.replace('\n', &format!("\n{}", " ".repeat(deep))));
    }
    if !text.contains("def main(") {
        text += "\n\ndef main():\n    pass\n";
    }
    text
}

#[test]
fn the_spec_page() {
    let page = fs::read_to_string(root().join("docs/spec/index.html")).unwrap();
    let dir = workspace("spec");
    let file = dir.join(format!("block.{SOURCE_EXTENSION}"));
    let open = format!("<code class=\"{SOURCE_EXTENSION}\"");
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (start, _) in page.match_indices(&open) {
        let line = page[..start].lines().count();
        let (attributes, rest) = page[start + open.len()..].split_once('>').unwrap();
        let (block, rest) = rest.split_once("</code>").unwrap();
        let attribute = |name: &str| {
            let (_, value) = attributes.split_once(&format!("data-{name}=\""))?;
            Some(value.split('"').next().unwrap())
        };
        if attribute("fragment").is_some() {
            continue;
        }
        fs::write(&file, in_place(&dir, &plain(block), attribute("in"))).unwrap();
        let output = fang(&dir, &["check", file.to_str().unwrap()]);
        let errors = String::from_utf8(output.stderr).unwrap();
        let right = match attribute("error") {
            // The message that the page shows is the one that the compiler gives.
            Some(code) => {
                let (_, shown) = rest.split_once("<span class=\"h\">").unwrap();
                let shown = plain(shown.split("</span>").next().unwrap());
                shown.contains(code) && errors.contains(&shown)
            }
            None => output.status.success() && !errors.contains("warning[W09"),
        };
        if !right {
            wrong.push(format!("docs/spec/index.html:{line}\n{errors}"));
        }
        checked += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(checked > 35, "only {checked} blocks");
    fs::remove_dir_all(dir).unwrap();
}

/// The fenced blocks of a Markdown page: line, info string and text.
fn fenced(page: &str) -> Vec<(usize, String, String)> {
    let mut blocks: Vec<(usize, String, String)> = Vec::new();
    let mut inside = false;
    for (n, line) in page.lines().enumerate() {
        match line.strip_prefix("```") {
            Some(info) if !inside => {
                blocks.push((n + 1, info.to_string(), String::new()));
                inside = true;
            }
            Some(_) => inside = false,
            None if inside => {
                let (_, _, text) = blocks.last_mut().unwrap();
                *text += line;
                text.push('\n');
            }
            None => {}
        }
    }
    blocks
}

#[test]
fn the_guides() {
    let dir = workspace("guides");
    let file = dir.join(format!("block.{SOURCE_EXTENSION}"));
    let mut wrong = Vec::new();
    let mut pages: Vec<PathBuf> =
        fs::read_dir(root().join("docs/guides")).unwrap().map(|e| e.unwrap().path()).collect();
    pages.sort();
    for page in pages {
        let blocks = fenced(&fs::read_to_string(&page).unwrap());
        for (i, (line, info, text)) in blocks.iter().enumerate() {
            let place = format!("{}:{line}", page.display());
            if let Some((_, path)) = info.split_once(" file=") {
                let source = fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{place}: {e}"));
                if !source.contains(text.as_str()) {
                    wrong.push(format!("{place}: not a part of {path}"));
                }
            } else if info == SOURCE_EXTENSION {
                fs::write(&file, text).unwrap();
                let command = match text {
                    t if t.contains("mount(\"") => "check",
                    t if t.contains("@test") => "test",
                    _ => "run",
                };
                let output = fang(&dir, &[command, file.to_str().unwrap()]);
                let errors = String::from_utf8(output.stderr).unwrap();
                let printed = String::from_utf8(output.stdout).unwrap();
                let want = blocks.get(i + 1).filter(|next| next.1 == "out").map_or("", |next| &next.2);
                if !output.status.success() || errors.contains("warning") || command == "run" && printed != want {
                    wrong.push(format!("{place}\n{errors}\n{printed}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    fs::remove_dir_all(dir).unwrap();
}
