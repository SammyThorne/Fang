//! The language server (P7.4), spoken to over its protocol.

use fang_names::{CLI_NAME, SHARED_EXTENSION, SOURCE_EXTENSION};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};

struct Session {
    server: Child,
    output: BufReader<ChildStdout>,
    dir: PathBuf,
    id: u64,
}

impl Session {
    /// With the files in a folder of their own.
    fn new(name: &str, files: &[(&str, &str)]) -> Session {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        for (file, text) in files {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let compiler = std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler");
        let mut server =
            Command::new(compiler).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let output = BufReader::new(server.stdout.take().unwrap());
        let mut session = Session { server, output, dir, id: 0 };
        let capabilities = session.request("initialize", json!({}))["capabilities"].clone();
        assert_eq!((&capabilities["hoverProvider"], &capabilities["definitionProvider"]), (&json!(true), &json!(true)));
        session
    }

    fn send(&mut self, message: Value) {
        let text = message.to_string();
        let input = self.server.stdin.as_mut().unwrap();
        write!(input, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
        input.flush().unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut header = String::new();
        self.output.read_line(&mut header).unwrap();
        let length: usize = header.trim().strip_prefix("Content-Length: ").unwrap().parse().unwrap();
        self.output.read_line(&mut header).unwrap();
        let mut body = vec![0; length];
        self.output.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }));
        let reply = self.receive();
        assert_eq!(reply["id"], self.id);
        reply["result"].clone()
    }

    fn uri(&self, file: &str) -> String {
        format!("file://{}", self.dir.join(file).display())
    }

    /// The messages of the document's diagnostics, with their lines.
    fn open(&mut self, file: &str, text: &str) -> Vec<(u64, String)> {
        let document = json!({ "uri": self.uri(file), "text": text });
        self.send(
            json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }),
        );
        let message = self.receive();
        assert_eq!(message["method"], "textDocument/publishDiagnostics");
        let all = message["params"]["diagnostics"].as_array().unwrap();
        all.iter()
            .map(|d| (d["range"]["start"]["line"].as_u64().unwrap(), d["message"].as_str().unwrap().to_string()))
            .collect()
    }

    fn at(&mut self, method: &str, file: &str, text: &str, offset: usize) -> Value {
        let before = &text[..offset];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let position =
            json!({ "line": before.matches('\n').count(), "character": before[line_start..].encode_utf16().count() });
        let document = json!({ "uri": self.uri(file) });
        self.request(method, json!({ "textDocument": document, "position": position }))
    }

    /// What completes a document at its `|`.
    fn complete(&mut self, file: &str, text: &str) -> Vec<String> {
        let offset = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        self.open(file, &text);
        let result = self.at("textDocument/completion", file, &text, offset);
        result["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

const CARD: &str = r#"pub def Badge(text: str, size: int = 1) -> Html:
    """A small label."""
    return f"<b>{text}</b>"

@component
pub struct Card:
    title: str
    wide: bool = False
    priv open: bool = False

impl Card:
    def render(self) -> Html:
        return f"<p>{self.title}</p>"
"#;

const MODELS: &str =
    "pub struct Note:\n    text: str\n\npub def first(notes: list[Note]) -> Note?:\n    return notes[0]\n";

const MAIN: &str = r##"from fang import mount
from models import Note, first
from ui.card import Badge, Card

@component
struct App:
    draft: str = "é"
    priv notes: list[Note] = []

impl App:
    def save(self):
        self.notes.append(Note(self.draft))

    def render(self) -> Html:
        return f"""
            <div class="app">
                <input bind:value={self.draft} />
                <button on:click={self.save}>Save</button>
                <Card title={self.draft} />
                <Badge text="x" />
            </div>
            """

def main():
    note = first([])
    mount("#app", App())
"##;

fn session(name: &str) -> (Session, String) {
    let main = format!("src/main.{SOURCE_EXTENSION}");
    let session = Session::new(
        name,
        &[
            (&main, MAIN),
            (&format!("src/ui/card.{SOURCE_EXTENSION}"), CARD),
            (&format!("src/models.{SHARED_EXTENSION}"), MODELS),
        ],
    );
    (session, main)
}

#[test]
fn diagnostics() {
    let (mut s, main) = session("lsp-diagnostics");
    let found = s.open(&main, MAIN);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("variable `note` is assigned but never used"), "{found:?}");
    // Types, markup, and what is checked after the types.
    for (from, to, message) in [
        ("self.notes.append(", "self.notes.push(", "push"),
        ("class=\"app\"", "clas=\"app\"", "has no attribute `clas`"),
        ("<Card title={self.draft} />", "<Card />", "title"),
        ("return f\"\"\"", "self.draft = \"x\"\n        return f\"\"\"", "render"),
    ] {
        let found = s.open(&main, &MAIN.replace(from, to));
        assert!(found.iter().any(|d| d.1.contains(message)), "{to}: {found:?}");
    }
    // A module has no `main`, and finds its imports from the program's folder.
    let module = format!("src/ui/list.{SOURCE_EXTENSION}");
    let text = "from models import Note\nfrom ui.card import Card\n\npub def listed(notes: list[Note]) -> Html:\n    return f\"<Card title='x' />\"\n";
    assert_eq!(s.open(&module, text), []);
    let found = s.open(&module, &text.replace("title=", "titel="));
    assert!(!found.is_empty());
}

#[test]
fn hover_and_definitions() {
    let (mut s, main) = session("lsp-hover");
    s.open(&main, MAIN);
    let hover = |s: &mut Session, needle: &str, add: usize| {
        let at = MAIN.find(needle).unwrap() + add;
        s.at("textDocument/hover", &main, MAIN, at)["contents"]["value"].as_str().unwrap_or("").to_string()
    };
    assert!(hover(&mut s, "first([])", 9).contains("first([]): Note?"), "{}", hover(&mut s, "first([])", 9));
    assert!(hover(&mut s, "value={self.draft}", 13).contains("self.draft: str"));
    let card = hover(&mut s, "<Card", 2);
    assert!(card.contains("struct Card") && card.contains("title: str") && !card.contains("open"), "{card}");
    assert!(hover(&mut s, "<Badge", 2).contains("A small label."));
    let mut definition = |needle: &str, add: usize| {
        let at = MAIN.find(needle).unwrap() + add;
        let found = s.at("textDocument/definition", &main, MAIN, at);
        let file = found["uri"].as_str().unwrap_or("").rsplit('/').next().unwrap().to_string();
        (file, found["range"]["start"]["line"].as_u64().unwrap_or(999))
    };
    let card = format!("card.{SOURCE_EXTENSION}");
    assert_eq!(definition("first([])", 1), (format!("models.{SHARED_EXTENSION}"), 3));
    assert_eq!(definition("<Card", 2), (card.clone(), 5));
    assert_eq!(definition("<Card title", 8), (card.clone(), 6));
    assert_eq!(definition("<Badge", 2), (card, 0));
    assert_eq!(definition("on:click={self.save}", 17), (format!("main.{SOURCE_EXTENSION}"), 10));
    assert_eq!(definition("<button", 2).1, 999);
}

#[test]
fn completion() {
    let (mut s, main) = session("lsp-completion");
    let with = |from: &str, to: &str| {
        assert!(MAIN.contains(from));
        MAIN.replacen(from, to, 1)
    };
    let mut check = |text: &str, has: &[&str], not: &[&str]| {
        let found = s.complete(&main, text);
        for name in has {
            assert!(found.iter().any(|f| f == name), "{name} in {found:?}");
        }
        for name in not {
            assert!(!found.iter().any(|f| f == name), "no {name} in {found:?}");
        }
    };
    // Tags: elements, and the components in scope.
    check(
        &with("<Card title={self.draft} />", "<|"),
        &["div", "svg", "Card", "Badge", "App"],
        &["Note", "if", "first"],
    );
    check(&with("<Card title={self.draft} />", "<Ca|"), &["Card"], &[]);
    check(&with("</div>", "</|"), &["div"], &["p"]);
    // Attributes, events and bindings of elements.
    check(
        &with("<input bind", "<input | bind"),
        &["type", "class", "placeholder", "on:input", "bind:checked", "key", "ref"],
        &["href"],
    );
    check(&with("<button on:click={self.save}>", "<button |>"), &["disabled", "on:click"], &["bind:value"]);
    check(&with("<button on:click={self.save}>", "<button on:|>"), &["click", "keydown"], &["disabled"]);
    check(&with("bind:value", "bind:|"), &["value", "checked", "group", "files"], &[]);
    // Props of components, without those that are state.
    check(&with("<Card title={self.draft} />", "<Card |/>"), &["title", "wide"], &["open", "children", "class"]);
    check(&with("<Badge text=\"x\" />", "<Badge |/>"), &["text", "size", "key"], &["class"]);
    // Code in holes, and outside markup.
    check(&with("bind:value={self.draft}", "bind:value={self.|}"), &["draft", "notes", "save"], &["div"]);
    check(&with("on:click={self.save}", "on:click={self.s|}"), &["save"], &[]);
    check(&with("self.notes.append(Note(self.draft))", "self.notes.|"), &["append"], &[]);
    check(&with("    note = first([])", "    no|"), &["Note", "first", "return"], &["div"]);
    // Text and attribute values complete nothing.
    check(&with("Save<", "Sa|ve<"), &[], &["div", "save"]);
    check(&with("class=\"app\"", "class=\"a|pp\""), &[], &["div", "class"]);
}

#[test]
fn formatting_and_the_end() {
    let (mut s, main) = session("lsp-format");
    let text = "def main():\n    x=f\"é\"\n    print(x)\n";
    s.open(&main, text);
    let document = json!({ "uri": s.uri(&main) });
    let edits = s.request("textDocument/formatting", json!({ "textDocument": document, "options": {} }));
    assert!(edits[0]["newText"].as_str().unwrap().contains("x = f\"é\""), "{edits}");
    s.send(json!({ "jsonrpc": "2.0", "id": 99, "method": "workspace/other", "params": {} }));
    assert_eq!(s.receive()["error"]["code"], -32601);
    s.request("shutdown", json!(null));
    s.send(json!({ "jsonrpc": "2.0", "method": "exit" }));
    assert!(s.server.wait().unwrap().success());
}
