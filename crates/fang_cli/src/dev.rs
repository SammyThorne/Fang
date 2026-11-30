//! `dev`: a server that updates the page as files change (P7.2, P5.4, decision F40). It is Vite
//! with `vite-plugin-fang`, both put in the compiler's cache, so projects have no Vite settings.

use crate::{EXIT_COMPILE_ERROR, EXIT_USAGE, Failure, main_file, node, npm, tools, usage, write};
use fang_names::{MANIFEST_FILE, env_var};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PLUGIN: &str = include_str!("../../../vite-plugin-fang/index.js");
const SERVER: &str = include_str!("dev.mjs");
const PORT: u16 = 5173;

fn fail(message: String) -> Failure {
    eprintln!("error: {message}");
    Failure(EXIT_COMPILE_ERROR)
}

/// `[dev]` of a project file: the port, and where requests whose path starts with a key go.
fn settings(text: &str) -> Result<(u16, BTreeMap<String, String>), String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string().trim_end().to_string())?;
    let mut port = PORT;
    let mut proxy = BTreeMap::new();
    let Some(dev) = table.get("dev") else { return Ok((port, proxy)) };
    for (key, value) in dev.as_table().ok_or("`dev` is not a table")? {
        match (key.as_str(), value) {
            ("port", toml::Value::Integer(n)) if (1..=65535).contains(n) => port = *n as u16,
            ("port", _) => return Err("`port` in `[dev]` is not a number from 1 to 65535".into()),
            ("proxy", toml::Value::Table(entries)) => {
                for (path, to) in entries {
                    let schemes = ["http://", "https://", "ws://", "wss://"];
                    let to = to.as_str().filter(|to| schemes.iter().any(|s| to.starts_with(s) && to.len() > s.len()));
                    let to = to.filter(|_| path.starts_with('/')).ok_or_else(|| {
                        format!("`{path}` in `proxy` is not a path with an address, like \"/api\" = \"http://localhost:8000\"")
                    })?;
                    proxy.insert(path.clone(), to.to_string());
                }
            }
            ("proxy", _) => return Err("`proxy` in `[dev]` is not a table".into()),
            (other, _) => return Err(format!("`{other}` is not a setting of `[dev]`; it has `port` and `proxy`")),
        }
    }
    Ok((port, proxy))
}

fn absolute(path: &Path) -> Result<PathBuf, Failure> {
    let full = path.canonicalize().map_err(|e| fail(format!("cannot read `{}`: {e}", path.display())))?;
    // Node.js does not know the prefix that Windows's answer has.
    let text = full.to_string_lossy();
    Ok(text.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or_else(|| full.to_path_buf()))
}

pub fn dev(args: &[String]) -> Result<ExitCode, Failure> {
    let mut file = None;
    let mut port = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--port" => port = rest.next().and_then(|p| p.parse::<u16>().ok()).map(Some).ok_or_else(wrong)?,
            path if !path.starts_with('-') && file.is_none() => file = Some(PathBuf::from(path)),
            _ => return Err(wrong()),
        }
    }
    let file = file.map_or_else(main_file, Ok)?;
    let entry = absolute(&file)?;
    let project = npm::project(&file)?;
    let root = match &project {
        Some(project) => absolute(&project.root)?,
        None => entry.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    if !root.join("index.html").is_file() {
        return Err(fail(format!("there is no `{}`, the page to serve", root.join("index.html").display())));
    }
    let manifest = root.join(MANIFEST_FILE);
    let text = fs::read_to_string(&manifest).unwrap_or_default();
    let (own_port, proxy) = settings(&text).map_err(|e| fail(format!("`{}`: {e}", manifest.display())))?;
    if let Some(project) = project.as_ref().filter(|p| p.has_packages()) {
        project.install(&[])?;
    }
    let vite = tools::package(&format!("vite@{}", npm::VITE))?;
    // In a folder named after what is in it: other versions of the compiler have their own.
    let stage = vite.join(format!("dev-{:016x}", fnv(&[PLUGIN, SERVER])));
    fs::create_dir_all(&stage).map_err(|e| fail(format!("cannot create `{}`: {e}", stage.display())))?;
    let (plugin, server) = (stage.join("plugin.mjs"), stage.join("dev.mjs"));
    for (path, text) in [(&plugin, PLUGIN), (&server, SERVER)] {
        if fs::read_to_string(path).is_ok_and(|old| old == text) {
            continue;
        }
        // Another server may be starting: it sees a whole file or none.
        let new = path.with_extension(format!("new-{}", std::process::id()));
        write(&new, text)?;
        fs::rename(&new, path).map_err(|e| fail(format!("cannot write `{}`: {e}", path.display())))?;
    }
    let modules = root.join("node_modules");
    let cache = match modules.is_dir() {
        true => modules.join(".vite"),
        false => stage.join(format!("vite-{:016x}", fnv(&[&root.to_string_lossy()]))),
    };
    let compiler = std::env::current_exe().map_err(|e| fail(format!("cannot find the compiler: {e}")))?;
    let options = json!({
        "root": root,
        "entry": entry,
        "port": port.unwrap_or(own_port),
        "proxy": proxy,
        "cache": cache,
        "compiler": compiler,
        "plugin": npm::file_url(&plugin),
    });
    let mut command = Command::new(node());
    command.arg(&server).arg(options.to_string()).current_dir(&root);
    // The server takes this process's place where it can, so that what stops one stops the other.
    #[cfg(unix)]
    let result = Err::<std::process::ExitStatus, _>(std::os::unix::process::CommandExt::exec(&mut command));
    #[cfg(not(unix))]
    let result = command.status();
    let status =
        result.map_err(|e| fail(format!("cannot start Node.js (set {} to its path): {e}", env_var("NODE"))))?;
    Ok(ExitCode::from(status.code().unwrap_or(0).clamp(0, 255) as u8))
}

fn fnv(texts: &[&str]) -> u64 {
    let bytes = texts.iter().flat_map(|t| t.bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn wrong() -> Failure {
    eprintln!("{}", usage());
    Failure(EXIT_USAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_settings() {
        assert_eq!(settings("[package]\nname = \"x\"\n").unwrap(), (PORT, BTreeMap::new()));
        let (port, proxy) = settings("[dev]\nport = 3000\nproxy = { \"/ws\" = \"ws://localhost:8000\" }\n").unwrap();
        assert_eq!((port, proxy["/ws"].as_str()), (3000, "ws://localhost:8000"));
        for bad in [
            "dev = 1",
            "[dev]\nport = 0",
            "[dev]\nport = \"80\"",
            "[dev]\nhost = \"x\"",
            "[dev]\nproxy = \"http://x\"",
            "[dev]\nproxy = { api = \"http://x\" }",
            "[dev]\nproxy = { \"/api\" = \"localhost:80\" }",
        ] {
            assert!(settings(bad).is_err(), "{bad}");
        }
    }
}
