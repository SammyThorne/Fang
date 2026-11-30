//! `build` without `-o`: `dist/`, with hashed files and a manifest that backends read (P5.3,
//! decision F34).

use crate::{EXIT_COMPILE_ERROR, Failure, compile};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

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
                }
            }
            _ => {}
        }
    }
    found
}

/// Put an entry's tags in the page shell, at the end of its head.
fn page(shell: &str, entry: &Value) -> Result<String, String> {
    let at = shell.to_ascii_lowercase().find("</head>").ok_or("`index.html` has no `</head>`")?;
    let mut tags = String::new();
    for css in entry["css"].as_array().into_iter().flatten() {
        tags += &format!("<link rel=\"stylesheet\" href=\"/{}\">\n", css.as_str().unwrap_or(""));
    }
    tags += &format!("<script type=\"module\" src=\"/{}\"></script>\n", entry["js"].as_str().unwrap_or(""));
    Ok(format!("{}{tags}{}", &shell[..at], &shell[at..]))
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

pub fn build(files: &[PathBuf], dist: &Path, release: bool) -> Result<(), Failure> {
    let mut manifest = Map::new();
    let mut outputs: Vec<(String, Vec<u8>)> = Vec::new();
    for file in files {
        let name = file.file_stem().map_or("main".into(), |s| s.to_string_lossy().into_owned());
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(fail(format!("`{name}` cannot name an entry; use letters, digits, `_` and `-`")));
        }
        if manifest.contains_key(&name) {
            return Err(fail(format!("two entries are named `{name}`")));
        }
        let Some(built) = compile(file, Some(name.clone()), release)? else { continue };
        if !built.modules.is_empty() {
            let css = (!built.css.is_empty()).then(|| format!("assets/{}", hashed(&format!("{name}.css"), &built.css)));
            let files = crate::npm::bundle(file, &name, &built, release)?;
            manifest.insert(name, bundled(css.as_deref(), &files));
            outputs.extend(css.map(|path| (path, built.css.into_bytes())));
            outputs.extend(files.into_iter().map(|f| (f.path, f.bytes)));
            continue;
        }
        let mut js = built.js;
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
    // The page shell gets the first entry.
    if let Ok(shell) = fs::read_to_string("index.html")
        && let Some((_, entry)) = manifest.iter().next()
    {
        outputs.insert(0, ("index.html".into(), page(&shell, entry).map_err(fail)?.into_bytes()));
    }
    let manifest = serde_json::to_string_pretty(&Value::Object(manifest)).expect("plain JSON") + "\n";
    outputs.push(("manifest.json".into(), manifest.into_bytes()));

    fs::create_dir_all(dist.join("assets"))
        .map_err(|e| fail(format!("cannot create `{}`: {e}", dist.join("assets").display())))?;
    let before = fs::read_to_string(dist.join("manifest.json")).unwrap_or_default();
    for (path, text) in &outputs {
        let file = dist.join(path);
        fs::write(&file, text).map_err(|e| fail(format!("cannot write `{}`: {e}", file.display())))?;
        println!("  {}  {:.1} kB", dist.join(path).display(), text.len() as f64 / 1000.0);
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
        let manifest =
            r#"{"main": {"js": "assets/a.js", "css": ["assets/../../x", "/etc/x", "assets/", "assets/..", "src/a"]}}"#;
        assert_eq!(listed(manifest).into_iter().collect::<Vec<_>>(), ["assets/a.js"]);
        assert!(listed("not JSON").is_empty());
    }
}
