//! `api import` (P5.2): for each `tests/openapi/*.json`, the module it writes is the golden next
//! to it, what it warns about is the `.warnings` golden, and the module compiles. `run` there
//! calls the generated clients, with `# expect:` lines as in `tests/run`. Set `FANG_BLESS` to
//! rewrite the goldens.

use fang_names::{CLI_NAME, SOURCE_EXTENSION, env_var};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/openapi").canonicalize().unwrap()
}

fn compiler() -> Command {
    Command::new(std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler"))
}

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

#[test]
fn goldens() {
    let bless = std::env::var_os(env_var("BLESS")).is_some();
    let work = std::env::temp_dir().join(format!("{CLI_NAME}-openapi-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let mut documents: Vec<PathBuf> = fs::read_dir(folder()).unwrap().map(|e| e.unwrap().path()).collect();
    documents.retain(|p| p.extension().is_some_and(|e| e == "json"));
    documents.sort();
    assert!(documents.len() >= 8, "no documents");
    let mut failures = Vec::new();
    for document in &documents {
        let name = document.file_stem().unwrap().to_str().unwrap();
        fs::copy(document, work.join(format!("{name}.json"))).unwrap();
        let output = compiler()
            .args(["api", "import", &format!("{name}.json"), "--module", name])
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(output.status.success(), "{name}: {}", text(&output));
        let module = format!("{name}.{SOURCE_EXTENSION}");
        let actual = fs::read_to_string(work.join(&module)).unwrap();
        for (golden, actual) in [
            (folder().join(&module), actual),
            (folder().join(format!("{name}.warnings")), String::from_utf8_lossy(&output.stderr).into_owned()),
        ] {
            if bless {
                fs::write(&golden, &actual).unwrap();
            } else if fs::read_to_string(&golden).unwrap_or_default() != actual {
                failures.push(format!("{} differs", golden.display()));
            }
        }
        let main = format!("use_{name}.{SOURCE_EXTENSION}");
        fs::write(work.join(&main), format!("import {name}\n\ndef main():\n    pass\n")).unwrap();
        let checked = compiler().args(["check", &main]).current_dir(&work).output().unwrap();
        if !checked.status.success() {
            failures.push(format!("{name} does not compile:\n{}", text(&checked)));
        }
    }
    fs::remove_dir_all(&work).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn calls() {
    let program = folder().join(format!("run.{SOURCE_EXTENSION}"));
    let source = fs::read_to_string(&program).unwrap();
    let expected: String =
        source.lines().filter_map(|l| l.strip_prefix("# expect: ")).map(|l| format!("{l}\n")).collect();
    for release in [false, true] {
        let mut command = compiler();
        command.arg("run").arg(&program);
        if release {
            command.env(env_var("RELEASE"), "1");
        }
        let output = command.output().unwrap();
        assert_eq!(text(&output), expected, "release: {release}");
    }
}

#[test]
fn refused_documents() {
    let file = std::env::temp_dir().join(format!("{CLI_NAME}-openapi-bad-{}.json", std::process::id()));
    for (document, message) in [
        ("{\"swagger\": \"2.0\"}", "Swagger 2.0"),
        ("{\"openapi\": \"4.0.0\"}", "OpenAPI 4.0.0 is not supported"),
        ("openapi: 3.0.0", "not JSON"),
        ("{}", "not an OpenAPI document"),
    ] {
        fs::write(&file, document).unwrap();
        let output = compiler().args(["api", "import"]).arg(&file).output().unwrap();
        assert!(!output.status.success() && text(&output).contains(message), "{document}: {}", text(&output));
    }
    fs::remove_file(&file).unwrap();
}

/// From a URL, and again when the document changes.
#[test]
fn watch() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::{Arc, Mutex};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let document = |name: &str| {
        format!(
            "{{\"openapi\":\"3.1.0\",\"paths\":{{\"/x\":{{\"get\":{{\"operationId\":\"{name}\",\"responses\":{{}}}}}}}}}}"
        )
    };
    let served = Arc::new(Mutex::new(document("before")));
    let serving = served.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.read(&mut [0; 4096]);
            let body = serving.lock().unwrap().clone();
            let _ =
                write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    let work = std::env::temp_dir().join(format!("{CLI_NAME}-openapi-watch-{}", std::process::id()));
    fs::create_dir_all(work.join("src")).unwrap();
    let mut child = compiler()
        .args(["api", "import", &format!("http://{address}/openapi.json"), "--module", "a.client", "--watch"])
        .current_dir(&work)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(|l| l.unwrap());
    let module = work.join("src/a").join(format!("client.{SOURCE_EXTENSION}"));
    assert!(lines.next().unwrap().contains("1 function"));
    assert!(lines.next().unwrap().contains("watch"));
    assert!(fs::read_to_string(&module).unwrap().contains("def before("));
    *served.lock().unwrap() = document("after");
    assert!(lines.next().unwrap().contains("wrote"));
    let text = fs::read_to_string(&module).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_dir_all(&work).unwrap();
    assert!(text.contains("def after("), "{text}");
}
