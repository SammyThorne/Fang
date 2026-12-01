//! `build --emit-viper` (P5.6): the emitted module renders what the program itself does.

use fang_names::{SOURCE_EXTENSION, env_var};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SHARED: &str = include_str!("../../../tests/emit_viper/shared.vi");
const BODY: &str = include_str!("../../../tests/emit_viper/body.txt");

fn fang(args: &[&str], dialect: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fang")).args(args).env(env_var("DIALECT"), dialect).output().unwrap()
}

fn stdout(output: Output) -> String {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

fn views() -> String {
    let file = format!("../../tests/emit_viper/views.{SOURCE_EXTENSION}");
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("emit-viper-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

#[test]
fn the_same_html() {
    let dir = folder("same");
    let views = path(&dir, &format!("views.{SOURCE_EXTENSION}"));
    let program = path(&dir, &format!("a.{SOURCE_EXTENSION}"));
    let server = path(&dir, "b.vi");
    fs::write(&views, self::views()).unwrap();
    fs::write(dir.join("shared.vi"), SHARED).unwrap();
    let uses = |from: &str| format!("{from}\nfrom shared import Note\n\ndef main():\n{BODY}");
    fs::write(&program, uses("from fang import render\nimport views as V")).unwrap();
    fs::write(&server, uses("from views_html import render\nimport views_html as V")).unwrap();

    stdout(fang(&["build", &views, "--emit-viper"], ""));
    let want = stdout(fang(&["run", &program], ""));
    assert_eq!(want.lines().count(), 10, "{want}");
    // The shared front end checks it as Viper, and Viper itself runs it where there is one.
    assert_eq!(stdout(fang(&["run", &server], "viper")), want);
    if let Ok(viper) = std::env::var("VIPER") {
        assert_eq!(stdout(Command::new(viper).args(["run", &server]).output().unwrap()), want);
    }
    let emitted = fs::read_to_string(dir.join("views_html.vi")).unwrap();
    assert!(!emitted.contains("struct App") && !emitted.contains("STYLES"), "{emitted}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_cannot_be_emitted() {
    let dir = folder("errors");
    let main = path(&dir, &format!("main.{SOURCE_EXTENSION}"));
    fs::write(dir.join(format!("other.{SOURCE_EXTENSION}")), "pub def name() -> str:\n    return \"x\"\n").unwrap();
    let cases = [
        ("def Page(body: Html) -> StaticHtml:\n    return f\"<p></p>\"\n", "`Html` needs the browser"),
        (
            "import other\ndef Page() -> StaticHtml:\n    return f\"<p>{other.name()}</p>\"\n",
            "other modules that end in",
        ),
        (
            "from fang import router\ndef Page() -> StaticHtml:\n    return f\"<p>{router.current().path}</p>\"\n",
            "can only use `render`",
        ),
        ("def Page[T: Display](x: T) -> StaticHtml:\n    return f\"<p>{x}</p>\"\n", "in a generic function"),
        ("def page() -> str:\n    return \"\"\n", "no function that returns `StaticHtml`"),
    ];
    for (code, message) in cases {
        fs::write(&main, format!("{code}\ndef main():\n    pass\n")).unwrap();
        let output = fang(&["build", &main, "--emit-viper"], "");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains(message), "{code}\n{stderr}");
        assert!(!dir.join("main_html.vi").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}
