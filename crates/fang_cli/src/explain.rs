//! `explain`: an entry of the error reference (P7.8).

use crate::{EXIT_USAGE, Failure};
use fang_names::{CLI_NAME, LANGUAGE_NAME};

const ERRORS: &str = include_str!("../../../docs/errors.md");

/// The entry for a code, without its heading's `## `.
fn entry(code: &str) -> Option<&'static str> {
    let heading = format!("\n## {code}: ");
    let start = ERRORS.find(&heading)? + "\n## ".len();
    let rest = &ERRORS[start..];
    Some(rest[..rest.find("\n## ").unwrap_or(rest.len())].trim_end())
}

pub fn explain(code: &str) -> Result<(), Failure> {
    let code = code.to_ascii_uppercase();
    if let Some(text) = entry(&code) {
        println!("{text}");
        return Ok(());
    }
    let shared = code.len() == 5
        && code.starts_with(['E', 'W'])
        && code[1..].chars().all(|c| c.is_ascii_digit())
        && !code.starts_with("W09");
    if shared {
        eprintln!(
            "error: `{code}` is one of the codes {LANGUAGE_NAME} shares with Viper, whose reference explains it: https://github.com/SammyThorne/new_language/blob/main/docs/errors.md"
        );
    } else {
        eprintln!(
            "error: there is no code `{code}`; write one as the compiler does, for example `{CLI_NAME} explain F0303`"
        );
    }
    Err(Failure(EXIT_USAGE))
}
