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
    assert!(String::from_utf8_lossy(&output.stderr).contains("name the file"));
    fs::remove_dir_all(&folder).unwrap();
}

const PAGES: &str = r##"from fang import Resource, mount
from fang.router import Link, outlet
import http

@route("/", prerender=True)
@component
struct Home:
    pass

impl Home:
    def render(self) -> Html:
        return f"<h1>Tea & coffee</h1>"

@route("/shop/new", prerender=True)
@component
struct Shop:
    priv n: int = 0

impl Shop:
    def add(self):
        self.n += 1

    def render(self) -> Html:
        return f"<button on:click={self.add}>{self.n}</button>"

@route("/data"PRERENDERED)
@component
struct Data:
    priv text: Resource[str, http.ClientError] = Resource(read)

impl Data:
    def render(self) -> Html:
        shown = match self.text.state():
            case Loading: "loading"
            case Ready(text): text
            case Failed(e): e.message()
        return f"<p>{shown}</p>"

def read() -> Result[str, http.ClientError]:
    response = http.get("/api/text")?
    return response.text()

@component
struct App:
    pass

impl App:
    def render(self) -> Html:
        return f"<main><Link to='/shop/new'>shop</Link>{outlet()}</main>"

def main():
    mount("#app", App())
"##;

#[test]
fn prerendered_pages() {
    let folder = project("pages");
    let pages = PAGES.replace("from fang", &format!("from {CLI_NAME}"));
    let read = |name: &str| fs::read_to_string(folder.join("dist").join(name)).unwrap_or_default();
    source(&folder, "main", &pages.replace("PRERENDERED", ""));
    let output = build(&folder, &[]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("need an `index.html`"));

    let shell = "<html><head></head><body><div class=a id=\"app\">Loading</div></body></html>";
    fs::write(folder.join("index.html"), shell).unwrap();
    let output = build(&folder, &[]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    // A page with nothing but links needs no script. The shell for other addresses is kept.
    let body = "<body><div class=a id=\"app\"><main><a href=\"/shop/new\">shop</a><h1>Tea &amp; coffee</h1></main></div></body>";
    assert_eq!(read("index.html"), format!("<html><head></head>{body}</html>"));
    assert!(read("app.html").contains("Loading") && read("app.html").contains("<script type=\"module\""));
    let shop = read("shop/new/index.html");
    assert!(shop.contains("<button>0</button>") && shop.contains("<script type=\"module\""), "{shop}");
    assert!(shop.contains("{\"at\":\"/shop/new\",\"data\":{}}"), "{shop}");
    assert!(!folder.join("dist/data").exists() && !folder.join("dist-server").exists());
    assert_eq!(assets(&folder), listed(&folder));

    // Data that does not come is an error, and a route that is not prerendered any more has no page.
    source(&folder, "main", &pages.replace("PRERENDERED", ", prerender=True"));
    let output = build(&folder, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("cannot prerender `/data`") && stderr.contains("--api <url>"), "{stderr}");
    source(&folder, "main", &pages.replace("PRERENDERED", "").replace(", prerender=True", ""));
    assert!(build(&folder, &[]).status.success());
    assert!(!folder.join("dist/shop/new/index.html").exists() && !folder.join("dist/app.html").exists());
    assert!(read("index.html").contains("Loading"));
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_module_that_renders() {
    let folder = project("render");
    source(&folder, "main", &PAGES.replace("from fang", &format!("from {CLI_NAME}")).replace("PRERENDERED", ""));
    source(&folder, "empty", "def main():\n    pass\n");
    let output = build(&folder, &[&format!("src/main.{SOURCE_EXTENSION}"), "--ssr"]);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("need an `index.html`"), "{stderr}");
    let plain = fs::read_to_string(folder.join(format!("src/main.{SOURCE_EXTENSION}"))).unwrap();
    source(&folder, "main", &plain.replace(", prerender=True", ""));
    let output = build(&folder, &[&format!("src/main.{SOURCE_EXTENSION}"), "--ssr"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let script = folder.join("run.mjs");
    let code = r#"import { createServer } from "node:http";
import { render } from "./dist-server/main.mjs";
const server = createServer((req, res) => res.end(req.url === "/api/text" ? "</script>" : "?"));
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const api = "http://127.0.0.1:" + server.address().port;
const all = await Promise.all(["/", "/data?x=1", "//other.example/data", "/nothing"].map((u) => render(u, api)));
for (const p of all) console.log(p.status, p.html, p.head.replace(/main-\w+/, "main").trim(), p.errors.join());
server.close();
"#;
    fs::write(&script, code).unwrap();
    let node = std::env::var_os(fang_names::env_var("NODE")).unwrap_or_else(|| "node".into());
    let output = Command::new(node).arg(&script).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let data = |at: &str| {
        format!(
            "<script type=\"application/json\" id=\"rt-data\">{{\"at\":\"{at}\",\"data\":{{\"/App0/Data1\":[[1,\"\\u003c/script>\"]]}}}}</script>\n\
             <script type=\"module\" src=\"/assets/main.js\"></script>"
        )
    };
    let link = "<main><a href=\"/shop/new\">shop</a>";
    let expected = [
        format!("200 {link}<h1>Tea &amp; coffee</h1></main>"),
        format!("200 {link}<p>&lt;/script&gt;</p></main> {}", data("/data?x=1")),
        format!("200 {link}<p>&lt;/script&gt;</p></main> {}", data("/data")),
        format!("404 {link}</main>"),
    ];
    let lines = |text: &str| text.lines().map(|l| l.trim_end().to_string()).collect::<Vec<_>>();
    assert_eq!(lines(&text), lines(&expected.join("\n")), "{}", String::from_utf8_lossy(&output.stderr));
    fs::remove_dir_all(&folder).unwrap();
}

/// `--static` (F47). That the pages work is tested in a browser, by `tests/dom/run.mjs` with `STATIC`.
#[test]
fn a_page_that_opens_from_disk() {
    let folder = project("static");
    let stderr = |args: &[&str]| {
        let output = build(&folder, args);
        assert!(!output.status.success());
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    source(&folder, "main", "def main():\n    print(\"hello\")\n");
    assert!(stderr(&["--static"]).contains("`--static` needs an `index.html`"));
    fs::write(folder.join("index.html"), "<html><head></head><body></body></html>").unwrap();

    let mut sizes = Vec::new();
    for args in [&["--static"][..], &["--static", "--release"]] {
        let output = build(&folder, args);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        // One build's files replace the other's.
        let files = assets(&folder);
        let [script] = &files.iter().collect::<Vec<_>>()[..] else { panic!("{files:?}") };
        assert_eq!(files, listed(&folder));
        let tag = format!("<script defer charset=\"utf-8\" src=\"assets/{script}\"></script>\n");
        let shell = fs::read_to_string(folder.join("dist/index.html")).unwrap();
        assert_eq!(shell, format!("<html><head>{tag}</head><body></body></html>"));
        let text = fs::read_to_string(folder.join("dist/assets").join(script)).unwrap();
        assert!(text.starts_with("\"use strict\";\n"));
        sizes.push(text.len());
    }
    assert!(sizes[1] < sizes[0], "a release build is smaller: {sizes:?}");

    // A build without it is as it was. A named file goes to `dist/` too.
    assert!(build(&folder, &[]).status.success());
    let shell = fs::read_to_string(folder.join("dist/index.html")).unwrap();
    assert!(shell.contains("<script type=\"module\" src=\"/assets/main-"), "{shell}");
    assert!(build(&folder, &[&format!("src/main.{SOURCE_EXTENSION}"), "--static"]).status.success());
    assert!(fs::read_to_string(folder.join("dist/index.html")).unwrap().contains("<script defer"));

    // Styles that are not ASCII say so.
    let styled = page_with("\u{2192}");
    source(&folder, "main", &styled);
    assert!(build(&folder, &["--static"]).status.success());
    let css = assets(&folder).into_iter().find(|f| f.ends_with(".css")).expect("the styles");
    let css = fs::read_to_string(folder.join("dist/assets").join(css)).unwrap();
    assert!(css.starts_with("@charset \"utf-8\";\n") && css.contains('\u{2192}'), "{css}");

    // What a server is needed for is refused, and nothing is written.
    let before = fs::read_to_string(folder.join("dist/index.html")).unwrap();
    source(&folder, "main", &page("red"));
    let text = stderr(&["--static"]);
    assert!(text.contains("it has routes, and `/` is an address that a server answers"), "{text}");
    assert_eq!(fs::read_to_string(folder.join("dist/index.html")).unwrap(), before);
    for other in [&["--ssr"][..], &["-o", "x.js"], &["--emit=js"], &["--emit-viper"]] {
        let output = build(&folder, &[&["--static"], other].concat());
        assert_eq!(output.status.code(), Some(2), "{other:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("`--static` cannot be used with"), "{other:?}");
    }
    assert!(!folder.join("x.js").exists());
    fs::remove_dir_all(&folder).unwrap();
}

/// A program without routes, with styles that show this text.
fn page_with(content: &str) -> String {
    format!(
        "from {CLI_NAME} import mount

const STYLES = css\"\"\"
p::before {{ content: \"{content}\"; }}
\"\"\"

@component
struct App:
    pass

impl App:
    def render(self) -> Html:
        return f\"<p>text</p>\"

def main():
    mount(\"#app\", App())
"
    )
}
