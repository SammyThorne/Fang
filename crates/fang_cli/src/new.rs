//! `new`: a project to start from (P7.1).

use crate::{EXIT_COMPILE_ERROR, Failure, write};
use fang_names::{CLI_NAME, MANIFEST_FILE, SOURCE_EXTENSION};
use std::fs;
use std::path::Path;

pub fn new(path: &Path) -> Result<(), Failure> {
    let fail = |message: String| {
        eprintln!("error: {message}");
        Failure(EXIT_COMPILE_ERROR)
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !name.chars().all(allowed) {
        return Err(fail(format!("`{name}` cannot name a project; use letters, digits, `-` and `_`")));
    }
    if fs::read_dir(path).is_ok_and(|mut d| d.next().is_some()) || path.is_file() {
        return Err(fail(format!("`{}` already exists and is not empty", path.display())));
    }
    let src = path.join("src");
    fs::create_dir_all(&src).map_err(|e| fail(format!("cannot create `{}`: {e}", src.display())))?;
    let files = [
        (path.join(MANIFEST_FILE), include_str!("../templates/new/fang.toml")),
        (path.join("index.html"), include_str!("../templates/new/index.html")),
        (path.join(".gitignore"), include_str!("../templates/new/gitignore")),
        (src.join("main").with_extension(SOURCE_EXTENSION), include_str!("../templates/new/main.lang")),
        (src.join("main_test").with_extension(SOURCE_EXTENSION), include_str!("../templates/new/main_test.lang")),
    ];
    for (file, text) in files {
        write(&file, &text.replace("{name}", &name))?;
    }
    println!("created {}\n\n  cd {0}\n  {CLI_NAME} dev", path.display());
    Ok(())
}
