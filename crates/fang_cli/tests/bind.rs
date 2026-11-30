//! `bind` (P6.4): drafts for two packages, compiled without an edit, and one of them run. Needs
//! npm, and a network or a warm npm cache.

use fang_names::{CLI_NAME, MANIFEST_FILE, SOURCE_EXTENSION};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn compiler(folder: &Path, args: &[&str]) -> Output {
    let compiler = std::env::var_os(format!("CARGO_BIN_EXE_{CLI_NAME}")).expect("the compiler");
    Command::new(compiler).args(args).current_dir(folder).output().unwrap()
}

#[test]
fn drafts_compile() {
    let folder = std::env::temp_dir().join(format!("{CLI_NAME}-bind-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(MANIFEST_FILE), "[npm]\ncanvas-confetti = \"1.9.4\"\ndayjs = \"1.11.18\"\n").unwrap();
    let main = format!("main.{SOURCE_EXTENSION}");
    fs::write(
        folder.join(&main),
        "from canvas_confetti import Options, confetti
import dayjs

def main():
    day = dayjs.dayjs(\"2024-02-28T12:00:00\").add(2.0, \"day\")
    print(day.format(\"YYYY-MM-DD\"), day.days_in_month(), day.is_valid())
    if not day.is_valid():
        confetti(Options(particle_count=10.0))
",
    )
    .unwrap();
    for package in ["canvas-confetti", "dayjs"] {
        let output = compiler(&folder, &["bind", package]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    let output = compiler(&folder, &["run", &main]);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2024-03-01 31.0 True\n");

    let draft = fs::read_to_string(folder.join(format!("canvas_confetti.{SOURCE_EXTENSION}"))).unwrap();
    assert!(draft.contains("    particle_count: float? = None\n"), "{draft}");
    assert!(draft.contains("# TODO: `default.create` is left out: "), "{draft}");
    // A draft is for editing, so it is not written over.
    let output = compiler(&folder, &["bind", "dayjs"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("exists"));
    let output = compiler(&folder, &["bind", "chart.js"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("`chart.js` is not in `[npm]`"));
    fs::remove_dir_all(&folder).unwrap();
}
