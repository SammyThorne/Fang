//! JavaScript packages: `[npm]` in the project file, and bundling with Vite (P6.3, decision F36).

use crate::{EXIT_COMPILE_ERROR, Failure, node, write};
use fang_codegen_js::Output;
use fang_names::{CLI_NAME, MANIFEST_FILE, env_var};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A file's `file:` URL.
pub fn file_url(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let mut url = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => url.push(b as char),
            _ => url += &format!("%{b:02X}"),
        }
    }
    url
}

/// The version that projects get, next to their own packages.
pub const VITE: &str = "6.4.3";
/// The module with the element and event structs.
pub const DOM: &str = include_str!("../../../stdlib/fang/dom.lang");
const BUNDLE: &str = include_str!("npm_bundle.mjs");
/// The member of `package.json` that lists the packages taken from the project file.
const OWNED: &str = "//npm";

fn fail(message: String) -> Failure {
    eprintln!("error: {message}");
    Failure(EXIT_COMPILE_ERROR)
}

/// A folder with a project file, and its `[npm]`: versions by package.
pub struct Project {
    pub root: PathBuf,
    packages: BTreeMap<String, String>,
}

/// `[npm]` of a project file. `chart.js = "4.4.1"` is the key `js` in a table `chart` to TOML.
fn packages(text: &str) -> Result<BTreeMap<String, String>, String> {
    fn add(prefix: &str, table: &toml::Table, out: &mut BTreeMap<String, String>) -> Result<(), String> {
        for (key, value) in table {
            let name = format!("{prefix}{key}");
            match value {
                toml::Value::String(version) => {
                    out.insert(name, version.clone());
                }
                toml::Value::Table(inner) => add(&format!("{name}."), inner, out)?,
                _ => return Err(format!("the version of `{name}` in `[npm]` is not text, for example \"1.2.3\"")),
            }
        }
        Ok(())
    }
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string().trim_end().to_string())?;
    let mut out = BTreeMap::new();
    match table.get("npm") {
        Some(toml::Value::Table(npm)) => add("", npm, &mut out)?,
        Some(_) => return Err("`npm` is not a table".into()),
        None => {}
    }
    if let Some(name) = out.keys().find(|name| !is_package(name)) {
        return Err(format!("`{name}` in `[npm]` cannot name a package"));
    }
    Ok(out)
}

/// Names go into paths.
pub fn is_package(name: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~'))
    };
    match name.strip_prefix('@') {
        Some(scoped) => scoped.split_once('/').is_some_and(|(scope, name)| part(scope) && part(name)),
        None => part(name),
    }
}

/// The package that a module is of: `chart.js/auto` is of `chart.js`.
fn package_of(module: &str) -> &str {
    let parts = if module.starts_with('@') { 2 } else { 1 };
    module.match_indices('/').nth(parts - 1).map_or(module, |(at, _)| &module[..at])
}

/// The project that a source file is in, if any.
pub fn project(file: &Path) -> Result<Option<Project>, Failure> {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let Some(root) = file.ancestors().skip(1).find(|d| d.join(MANIFEST_FILE).is_file()) else { return Ok(None) };
    let path = root.join(MANIFEST_FILE);
    let text = fs::read_to_string(&path).map_err(|e| fail(format!("cannot read `{}`: {e}", path.display())))?;
    let packages = packages(&text).map_err(|e| fail(format!("`{}`: {e}", path.display())))?;
    Ok(Some(Project { root: root.to_path_buf(), packages }))
}

/// `package.json` with the project file's packages. Anything else in it stays.
fn package_json(old: &str, packages: &BTreeMap<String, String>) -> Result<String, String> {
    let mut json: Value = match old.trim().is_empty() {
        true => json!({ "private": true }),
        false => serde_json::from_str(old).map_err(|e| e.to_string())?,
    };
    let members = json.as_object_mut().ok_or("it is not an object")?;
    let owned = members.insert(OWNED.into(), packages.keys().cloned().collect::<Vec<_>>().into());
    for (member, name, version) in packages
        .iter()
        .map(|(name, version)| ("dependencies", name.as_str(), version.as_str()))
        .chain([("devDependencies", "vite", VITE)])
    {
        let table = members.entry(member).or_insert_with(|| json!({}));
        let table = table.as_object_mut().ok_or(format!("`{member}` is not an object"))?;
        table.insert(name.into(), version.into());
    }
    if let Some(table) = members.get_mut("dependencies").and_then(Value::as_object_mut) {
        for old in owned.iter().flat_map(|o| o.as_array()).flatten().filter_map(Value::as_str) {
            if !packages.contains_key(old) {
                table.shift_remove(old);
            }
        }
    }
    Ok(serde_json::to_string_pretty(&json).expect("plain JSON") + "\n")
}

impl Project {
    pub fn has_packages(&self) -> bool {
        !self.packages.is_empty()
    }

    /// Whether the modules' packages are the project's own.
    fn check(&self, modules: &[String], package_json: &str) -> Result<(), Failure> {
        let json: Value = serde_json::from_str(package_json).unwrap_or_default();
        for module in modules.iter().filter(|m| !m.starts_with('.') && !m.starts_with("node:")) {
            let package = package_of(module);
            if json["dependencies"][package].is_null() {
                return Err(fail(format!(
                    "the package `{package}` is not in `[npm]` of `{}`",
                    self.root.join(MANIFEST_FILE).display()
                )));
            }
        }
        Ok(())
    }

    /// Write `package.json` and install what it names, unless that is done.
    pub fn install(&self, modules: &[String]) -> Result<(), Failure> {
        let path = self.root.join("package.json");
        let read = |name: &str| fs::read_to_string(self.root.join(name)).unwrap_or_default();
        let old = read("package.json");
        let new = package_json(&old, &self.packages).map_err(|e| fail(format!("`{}`: {e}", path.display())))?;
        self.check(modules, &new)?;
        if new != old {
            write(&path, &new)?;
        }
        let state = || format!("{new}{}", read("package-lock.json"));
        let stamp = self.root.join("node_modules").join(format!(".{CLI_NAME}-installed"));
        if fs::read_to_string(&stamp).is_ok_and(|s| s == state()) {
            return Ok(());
        }
        self.npm(&[])?;
        write(&stamp, &state())
    }

    pub fn npm(&self, args: &[&str]) -> Result<(), Failure> {
        npm(&self.root, args)
    }
}

/// `npm install` in a folder. Packages' own scripts do not run: nothing here needs them, and they
/// can do anything.
pub fn npm(folder: &Path, args: &[&str]) -> Result<(), Failure> {
    let npm = std::env::var_os(env_var("NPM"));
    let npm = npm.unwrap_or_else(|| if cfg!(windows) { "npm.cmd".into() } else { "npm".into() });
    let output = Command::new(npm)
        .args(["install", "--ignore-scripts", "--no-audit", "--no-fund", "--loglevel=error"])
        .args(args)
        .current_dir(folder)
        .output()
        .map_err(|e| fail(format!("cannot start npm (set {} to its path): {e}", env_var("NPM"))))?;
    if !output.status.success() {
        let text = [output.stderr, output.stdout].concat();
        return Err(fail(format!("npm install failed\n{}", String::from_utf8_lossy(&text).trim_end())));
    }
    Ok(())
}

/// A bundled file.
pub struct File {
    pub path: String,
    pub bytes: Vec<u8>,
    pub entry: bool,
    /// The packages' style sheet.
    pub style: bool,
}

/// Bundle an entry with the packages it uses: modules, or with `script`, one file that is not a module.
pub fn bundle(source: &Path, name: &str, built: &Output, release: bool, script: bool) -> Result<Vec<File>, Failure> {
    let Some(project) = project(source)? else {
        return Err(fail(format!(
            "`{}` uses JavaScript modules, which needs a `{MANIFEST_FILE}` in its folder or one around it, with the packages in `[npm]`",
            source.display()
        )));
    };
    project.install(&built.modules)?;
    let source = source.canonicalize().unwrap_or_else(|_| source.to_path_buf());
    let folder = source.parent().unwrap_or(Path::new(""));
    let stage = project.root.join("node_modules").join(format!(".{CLI_NAME}-{name}-{}", std::process::id()));
    let files = staged(&project, &stage, folder, name, built, (release, script));
    let _ = fs::remove_dir_all(&stage);
    files
}

fn staged(
    project: &Project,
    stage: &Path,
    folder: &Path,
    name: &str,
    built: &Output,
    (release, one_script): (bool, bool),
) -> Result<Vec<File>, Failure> {
    fs::create_dir_all(stage).map_err(|e| fail(format!("cannot create `{}`: {e}", stage.display())))?;
    write(&stage.join(format!("{name}.js")), &built.js)?;
    for (file, text) in &built.files {
        write(&stage.join(file), text)?;
    }
    let script = stage.join("bundle.mjs");
    write(&script, BUNDLE)?;
    let output = Command::new(node())
        .arg(&script)
        .args([&project.root, folder])
        .args([release.to_string(), one_script.to_string()])
        .arg(name)
        .args(&built.modules)
        .current_dir(&project.root)
        .output()
        .map_err(|e| fail(format!("cannot start Node.js (set {} to its path): {e}", env_var("NODE"))))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(fail(format!("cannot bundle `{name}`\n{}", stderr.trim_end())));
    }
    eprint!("{stderr}");
    let files: Value = serde_json::from_slice(&output.stdout).map_err(|e| fail(format!("Vite's output: {e}")))?;
    let files = files.as_array().into_iter().flatten().map(|f| {
        Some(File {
            path: f["path"].as_str()?.to_string(),
            bytes: base64(f["base64"].as_str()?)?,
            entry: f["entry"] == true,
            style: f["style"] == true,
        })
    });
    files.collect::<Option<Vec<_>>>().ok_or_else(|| fail("Vite's output is not as expected".into()))
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_of_a_project_file() {
        let found = packages("[npm]\nchart.js = \"4.4.1\"\n\"@a/b.c\" = \"^1\"\nplain = \"2\"\n").unwrap();
        let found: Vec<(&str, &str)> = found.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        assert_eq!(found, [("@a/b.c", "^1"), ("chart.js", "4.4.1"), ("plain", "2")]);
        assert!(packages("[package]\nname = \"x\"\n").unwrap().is_empty());
        for bad in ["[npm]\nx = 1\n", "npm = 1\n", "[npm]\n\"../x\" = \"1\"\n", "[npm]\n\"a/b\" = \"1\"\n", "[npm"] {
            assert!(packages(bad).is_err(), "{bad}");
        }
        assert_eq!(["a", "a/b/c", "@s/a", "@s/a/b"].map(package_of), ["a", "a", "@s/a", "@s/a"]);
    }

    #[test]
    fn package_json_keeps_what_is_not_the_project_files() {
        let one = BTreeMap::from([("a".to_string(), "1".to_string()), ("b".to_string(), "2".to_string())]);
        let first = package_json("{\"name\": \"n\", \"dependencies\": {\"mine\": \"3\", \"a\": \"0\"}}", &one).unwrap();
        let json: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(json["dependencies"], json!({ "mine": "3", "a": "1", "b": "2" }));
        assert_eq!((&json["name"], &json["devDependencies"]["vite"]), (&json!("n"), &json!(VITE)));
        assert_eq!(package_json(&first, &one).unwrap(), first);
        let second = package_json(&first, &BTreeMap::new()).unwrap();
        let json: Value = serde_json::from_str(&second).unwrap();
        assert_eq!(json["dependencies"], json!({ "mine": "3" }));
        assert!(package_json("[]", &one).is_err());
    }

    #[test]
    fn decodes_base64() {
        for (text, bytes) in [("", &b""[..]), ("YQ==", b"a"), ("YWI=", b"ab"), ("YWL/", &[b'a', b'b', 255])] {
            assert_eq!(base64(text).unwrap(), bytes);
        }
    }
}
