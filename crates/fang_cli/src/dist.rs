//! `build` without `-o`: `dist/`, with hashed files and a manifest that backends read (P5.3,
//! decision F34), or with `--static`, a page that needs no server (F47).

use crate::{EXIT_COMPILE_ERROR, Failure, frontend, generate, node, write};
use fang_codegen_js::{Output, Server};
use fang_names::env_var;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

fn fail(message: String) -> Failure {
    eprintln!("error: {message}");
    Failure(EXIT_COMPILE_ERROR)
}

/// Eight hex digits that change when the text does (FNV-1a).
fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", (h ^ (h >> 32)) as u32)
}

/// `main.notes-id.js` with its hash: `main.notes-id-3f9a1c02.js`.
fn hashed(name: &str, text: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').expect("an extension");
    format!("{stem}-{}.{ext}", hash(text))
}

/// The files that the manifest of an earlier build lists. Only plain names in `assets/`, as they
/// are deleted: a manifest is a file that anything could have written.
fn listed(manifest: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut todo: Vec<Value> = serde_json::from_str(manifest).into_iter().collect();
    while let Some(value) = todo.pop() {
        match value {
            Value::Object(members) => todo.extend(members.into_iter().map(|(_, v)| v)),
            Value::Array(items) => todo.extend(items),
            Value::String(file) => {
                if let Some(name) = file.strip_prefix("assets/")
                    && !name.is_empty()
                    && !name.contains(['/', '\\'])
                    && !name.starts_with('.')
                {
                    found.insert(file);
                } else if file != "index.html" && is_page(&file) {
                    found.insert(file);
                }
            }
            _ => {}
        }
    }
    found
}

/// A prerendered page that the manifest of an earlier build lists, `about/index.html`: a path
/// below `dist/` and nothing else.
fn is_page(path: &str) -> bool {
    path.ends_with(".html")
        && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
        && !path.contains('\\')
}

/// The tags of an entry, for a page's head: its styles, and its script.
///
/// For a page that is opened from disk, the addresses are relative to it, and the script is not a
/// module, which browsers only load from a server. Its encoding is said, as a module's is known.
fn tags(entry: &Value, from_disk: bool) -> (String, String) {
    let (root, kind) = if from_disk { ("", "defer charset=\"utf-8\"") } else { ("/", "type=\"module\"") };
    let mut styles = String::new();
    for css in entry["css"].as_array().into_iter().flatten() {
        styles += &format!("<link rel=\"stylesheet\" href=\"{root}{}\">\n", css.as_str().unwrap_or(""));
    }
    let script = format!("<script {kind} src=\"{root}{}\"></script>\n", entry["js"].as_str().unwrap_or(""));
    (styles, script)
}

/// How pages are written before a browser asks for them.
#[derive(Default)]
pub struct Rendering {
    /// Write the module that renders pages.
    pub module: bool,
    /// Where prerendered pages get their data.
    pub api: String,
    /// Write a page that needs no server: one script, which is not a module.
    pub from_disk: bool,
}

/// Where a prerendered page goes: `/about` is `about/index.html`.
fn page_file(path: &str) -> String {
    let path = path.trim_matches('/');
    if path.is_empty() { "index.html".into() } else { format!("{path}/index.html") }
}

/// The path to `to` from the folder `from`, as an import names it.
fn import_path(from: &Path, to: &Path) -> String {
    let full = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (from, to) = (full(from), full(to));
    let same = from.components().zip(to.components()).take_while(|(a, b)| a == b).count();
    let mut path = "../".repeat(from.components().count() - same);
    if path.is_empty() {
        path = "./".into();
    }
    let rest: Vec<_> = to.components().skip(same).map(|c| c.as_os_str().to_string_lossy()).collect();
    path + &rest.join("/")
}

/// The text of the module that renders an entry's pages.
fn module(built: &Output, entry: &Value, shell: Option<&str>, source: &Path, folder: &Path) -> String {
    let (mut styles, script) = tags(entry, false);
    // A chunk's styles come with its code, which the page may have none of.
    for css in entry["preload"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if css.ends_with(".css") {
            styles += &format!("<link rel=\"stylesheet\" href=\"/{css}\">\n");
        }
    }
    let mut js = built.js.clone();
    for import in built.modules.iter().filter(|m| m.starts_with('.')) {
        let file = source.parent().unwrap_or(Path::new("")).join(import);
        js = fang_codegen_js::with_import(&js, import, &import_path(folder, &file));
    }
    js.replacen("export const rendered", "const rendered", 1)
        + &format!("const SHELL = {};\n", json!(shell))
        + &format!("const STYLES = {};\nconst SCRIPT = {};\n", json!(styles), json!(script))
        + include_str!("ssr_module.mjs")
}

/// The pages of the routes that say `prerender=True`, as files of `dist/`.
fn prerender(module: &str, folder: &Path, paths: &[&str], api: &str) -> Result<Vec<(String, String)>, Failure> {
    let files = folder.join(format!(".pages-{}", std::process::id()));
    fs::create_dir_all(&files).map_err(|e| fail(format!("cannot create `{}`: {e}", files.display())))?;
    let pages = prerender_in(&files, module, paths, api);
    let _ = fs::remove_dir_all(&files);
    pages
}

fn prerender_in(folder: &Path, module: &str, paths: &[&str], api: &str) -> Result<Vec<(String, String)>, Failure> {
    let (program, driver, output) = (folder.join("main.mjs"), folder.join("run.mjs"), folder.join("pages.json"));
    write(&program, module)?;
    write(&driver, include_str!("prerender.mjs"))?;
    let status = Command::new(node())
        .arg(&driver)
        .args([&program, &output])
        .arg(api)
        .args(paths)
        .status()
        .map_err(|e| fail(format!("cannot start Node.js (set {} to its path): {e}", env_var("NODE"))))?;
    let text = fs::read_to_string(&output).unwrap_or_default();
    let pages: Value = serde_json::from_str(&text).unwrap_or_default();
    let (true, Some(pages)) = (status.success(), pages.as_array()) else {
        return Err(fail("cannot prerender the pages".into()));
    };
    let mut out = Vec::new();
    for page in pages {
        let path = page["path"].as_str().unwrap_or("");
        if let Some(why) = page["errors"].as_array().and_then(|e| e.first()).and_then(Value::as_str) {
            let hint = if api.is_empty() { "\nhelp: `--api <url>` says where its data comes from" } else { "" };
            return Err(fail(format!("cannot prerender `{path}`: {why}{hint}")));
        }
        out.push((page_file(path), page["html"].as_str().unwrap_or("").to_string()));
    }
    Ok(out)
}

/// Put an entry's tags in the page shell, at the end of its head.
fn page(shell: &str, entry: &Value, from_disk: bool) -> Result<String, String> {
    let at = shell.to_ascii_lowercase().find("</head>").ok_or("`index.html` has no `</head>`")?;
    let (styles, script) = tags(entry, from_disk);
    Ok(format!("{}{styles}{script}{}", &shell[..at], &shell[at..]))
}

/// The manifest's entry for what Vite made. Files that are neither code nor styles, such as a
/// package's images, are listed so that the next build can delete them.
fn bundled(css: Option<&str>, files: &[crate::npm::File]) -> Value {
    let paths = |wanted: &dyn Fn(&crate::npm::File) -> bool| -> Vec<&str> {
        files.iter().filter(|f| wanted(f)).map(|f| f.path.as_str()).collect()
    };
    let code = |f: &crate::npm::File| f.path.ends_with(".js") || f.path.ends_with(".css");
    let mut styles = paths(&|f| f.style);
    styles.extend(css);
    let mut entry = json!({
        "js": paths(&|f| f.entry).first(),
        "css": styles,
        "preload": paths(&|f| code(f) && !f.entry && !f.style),
    });
    let other = paths(&|f| !code(f));
    if !other.is_empty() {
        entry["files"] = json!(other);
    }
    entry
}

pub fn build(files: &[PathBuf], dist: &Path, release: bool, rendering: &Rendering) -> Result<(), Failure> {
    let from_disk = rendering.from_disk;
    // The page shell gets the first entry.
    let shell = fs::read_to_string("index.html").ok();
    if from_disk && shell.is_none() {
        return Err(fail("`--static` needs an `index.html` to put the program in".into()));
    }
    let mut manifest = Map::new();
    let mut outputs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut servers: Vec<(String, PathBuf, Output, Vec<String>)> = Vec::new();
    for file in files {
        let name = file.file_stem().map_or("main".into(), |s| s.to_string_lossy().into_owned());
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(fail(format!("`{name}` cannot name an entry; use letters, digits, `_` and `-`")));
        }
        if manifest.contains_key(&name) {
            return Err(fail(format!("two entries are named `{name}`")));
        }
        let Some(checked) = frontend(file, None)? else { continue };
        if let Some(route) = checked.program.routes.first().filter(|_| from_disk) {
            return Err(fail(format!(
                "`--static` cannot build `{}`: it has routes, and `{}` is an address that a server answers\n\
                 help: show the pages from one component, or build without `--static` and serve `{}`",
                file.display(),
                route.path,
                dist.display()
            )));
        }
        let prerendered: Vec<String> =
            checked.program.routes.iter().filter(|r| r.prerender).map(|r| r.path.clone()).collect();
        let server = rendering.module || !prerendered.is_empty();
        let client = if server { Server::Hydrate } else { Server::None };
        let built = generate(&checked, Some(name.clone()), release, client);
        if server {
            let renders = generate(&checked, None, release, Server::Render);
            servers.push((name.clone(), file.clone(), renders, prerendered));
        }
        if !built.modules.is_empty() {
            let css = (!built.css.is_empty()).then(|| format!("assets/{}", hashed(&format!("{name}.css"), &built.css)));
            let files = crate::npm::bundle(file, &name, &built, release, from_disk)?;
            manifest.insert(name, bundled(css.as_deref(), &files));
            outputs.extend(css.map(|path| (path, built.css.into_bytes())));
            outputs.extend(files.into_iter().map(|f| (f.path, f.bytes)));
            continue;
        }
        // A module is strict, and a script only if it says so.
        let mut js = if from_disk { format!("\"use strict\";\n{}", built.js) } else { built.js };
        let (styles, scripts): (Vec<_>, Vec<_>) = built.files.into_iter().partition(|(n, _)| n.ends_with(".css"));
        let mut preload = Vec::new();
        // A file's name depends on what it loads: styles first, then chunks, then the main file.
        for (chunk, mut code) in scripts {
            let mut css = None;
            for (style, text) in &styles {
                if style.strip_suffix(".css") == chunk.strip_suffix(".js") {
                    let new = hashed(style, text);
                    code = code.replace(&format!("new URL(\"./{style}\""), &format!("new URL(\"./{new}\""));
                    outputs.push((format!("assets/{new}"), text.clone().into_bytes()));
                    css = Some(format!("assets/{new}"));
                }
            }
            let new = hashed(&chunk, &code);
            js = js.replace(&format!("import(\"./{chunk}\")"), &format!("import(\"./{new}\")"));
            preload.push(format!("assets/{new}"));
            preload.extend(css);
            outputs.push((format!("assets/{new}"), code.into_bytes()));
        }
        let mut css = Vec::new();
        if !built.css.is_empty() {
            let path = format!("assets/{}", hashed(&format!("{name}.css"), &built.css));
            outputs.push((path.clone(), built.css.into_bytes()));
            css.push(path);
        }
        let path = format!("assets/{}", hashed(&format!("{name}.js"), &js));
        manifest.insert(name, json!({ "js": path, "css": css, "preload": preload }));
        outputs.push((path, js.into_bytes()));
    }
    fs::create_dir_all(dist.join("assets"))
        .map_err(|e| fail(format!("cannot create `{}`: {e}", dist.join("assets").display())))?;
    if let Some(shell) = &shell
        && let Some((_, entry)) = manifest.iter().next()
    {
        outputs.insert(0, ("index.html".into(), page(shell, entry, from_disk).map_err(fail)?.into_bytes()));
    }
    let mut modules = Vec::new();
    for (name, source, renders, paths) in &servers {
        let shell = shell.as_deref();
        if !paths.is_empty() {
            if shell.is_none() {
                return Err(fail("prerendered pages need an `index.html` to be put in".into()));
            }
            // A folder as deep as the one the module is run from.
            let text = module(renders, &manifest[name], shell, source, &dist.join("assets"));
            let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
            let pages = prerender(&text, dist, &paths, &rendering.api)?;
            for (path, text) in pages {
                // `index.html` is also the shell for the other addresses, which stays at hand.
                if path == "index.html" {
                    if let Some(at) = outputs.iter().position(|(p, _)| p == "index.html") {
                        outputs[at].0 = "app.html".into();
                    }
                }
                outputs.push((path, text.into_bytes()));
            }
            let mut written: Vec<String> = paths.iter().map(|p| page_file(p)).collect();
            if outputs.iter().any(|(p, _)| p == "app.html") {
                written.push("app.html".into());
            }
            written.sort();
            written.dedup();
            manifest[name]["pages"] = json!(written);
        }
        if rendering.module {
            let mut folder = dist.as_os_str().to_owned();
            folder.push("-server");
            let folder = PathBuf::from(folder);
            fs::create_dir_all(&folder).map_err(|e| fail(format!("cannot create `{}`: {e}", folder.display())))?;
            let text = module(renders, &manifest[name], shell, source, &folder);
            modules.push((folder.join(format!("{name}.mjs")), text));
        }
    }
    let manifest = serde_json::to_string_pretty(&Value::Object(manifest)).expect("plain JSON") + "\n";
    outputs.push(("manifest.json".into(), manifest.into_bytes()));

    if from_disk {
        // No server says what the encoding is, and the page may not.
        for (_, text) in outputs.iter_mut().filter(|(path, text)| path.ends_with(".css") && !text.is_ascii()) {
            if !text.starts_with(b"@charset") {
                text.splice(0..0, *b"@charset \"utf-8\";\n");
            }
        }
    }
    let before = fs::read_to_string(dist.join("manifest.json")).unwrap_or_default();
    for (path, text) in &outputs {
        let file = dist.join(path);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(|e| fail(format!("cannot create `{}`: {e}", folder.display())))?;
        }
        fs::write(&file, text).map_err(|e| fail(format!("cannot write `{}`: {e}", file.display())))?;
        println!("  {}  {:.1} kB", dist.join(path).display(), text.len() as f64 / 1000.0);
    }
    for (file, text) in &modules {
        write(file, text)?;
        println!("  {}  {:.1} kB", file.display(), text.len() as f64 / 1000.0);
    }
    for old in listed(&before) {
        if !outputs.iter().any(|(path, _)| *path == old) {
            let _ = fs::remove_file(dist.join(old));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_assets_are_listed() {
        let manifest = r#"{"main": {"js": "assets/a.js", "css": ["assets/../../x", "/etc/x", "assets/", "assets/..", "src/a"], "pages": ["a/index.html", "../x.html", "/x.html", "a/../../x.html", "index.html"]}}"#;
        assert_eq!(listed(manifest).into_iter().collect::<Vec<_>>(), ["a/index.html", "assets/a.js"]);
        assert!(listed("not JSON").is_empty());
    }
}
