//! Every user-visible name of the language lives in this file (decision F1).
//!
//! No other Rust source file may spell the name or the file extension; the test at the bottom
//! of this file enforces that.

/// The language's display name, used in prose such as `--help` output.
pub const LANGUAGE_NAME: &str = "Fang";

/// The name of the compiler executable.
pub const CLI_NAME: &str = "fang";

/// Source file extension, without the leading dot.
pub const SOURCE_EXTENSION: &str = "fg";

/// Viper source files, which Fang can import (decision F3).
pub const SHARED_EXTENSION: &str = "vi";

/// Prefix of every environment variable the compiler or runtime reads.
pub const ENV_PREFIX: &str = "FANG_";

/// The project manifest.
pub const MANIFEST_FILE: &str = "fang.toml";

/// The full name of an environment variable, for example `env_var("BLESS")`.
pub fn env_var(suffix: &str) -> String {
    format!("{ENV_PREFIX}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Outside this crate, Rust sources read the name and the extension from the constants
    /// above and never spell them out.
    #[test]
    fn name_is_only_spelled_in_this_crate() {
        let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = Vec::new();
        rust_files(crates_dir, &mut files);
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let ext = format!(".{SOURCE_EXTENSION}\"");
        let mut offenders = Vec::new();
        for file in files.iter().filter(|f| !f.starts_with(here)) {
            // `Dialect::Fang` is the shared front end's name for the dialect, not ours to rename.
            let text = fs::read_to_string(file).unwrap().replace("Dialect::Fang", "");
            if text.contains(LANGUAGE_NAME) || text.contains(&ext) {
                offenders.push(file.display().to_string());
            }
        }
        assert!(offenders.is_empty(), "spell the name through fang_names: {offenders:?}");
    }
}
