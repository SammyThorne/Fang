//! Names in an OpenAPI document, as names in a program.

/// The words of a name in any convention: `noteId`, `note-id`, `NoteID` and `note_id` are `note`
/// and `id`. Non-ASCII letters are dropped, since names in programs are ASCII.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        let before = i.checked_sub(1).map(|i| chars[i]);
        let after = chars.get(i + 1);
        let starts = c.is_ascii_uppercase()
            && before.is_some_and(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || b.is_ascii_uppercase() && after.is_some_and(|a| a.is_ascii_lowercase())
            });
        if starts && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Names that a field, parameter or function cannot have, or that would hide what generated code
/// uses.
const RESERVED: &[&str] = &[
    "and",
    "as",
    "assert",
    "async",
    "await",
    "break",
    "case",
    "class",
    "const",
    "continue",
    "def",
    "del",
    "elif",
    "else",
    "enum",
    "except",
    "false",
    "finally",
    "for",
    "from",
    "global",
    "if",
    "impl",
    "import",
    "in",
    "is",
    "lambda",
    "match",
    "none",
    "nonlocal",
    "not",
    "or",
    "pass",
    "priv",
    "pub",
    "raise",
    "return",
    "self",
    "spawn",
    "struct",
    "trait",
    "true",
    "try",
    "type",
    "while",
    "with",
    "yield",
    "int",
    "float",
    "bool",
    "str",
    "bytes",
    "list",
    "dict",
    "set",
    "tuple",
    "print",
    "len",
    "range",
    "str",
    "panic",
    "min",
    "max",
    "sum",
    "abs",
    "any",
    "all",
    "sorted",
    "reversed",
    "enumerate",
    "zip",
    "map",
    "filter",
    "open",
    "round",
    "input",
    "http",
    "json",
    "datetime",
    "uuid",
    "client",
    "main",
    "i8",
    "i16",
    "i32",
    "i64",
    "u8",
    "u16",
    "u32",
    "u64",
    "f32",
    "f64",
];

/// `snake_case`, for functions, parameters and fields.
pub fn snake(name: &str) -> String {
    let mut out = words(name).join("_");
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'n');
    }
    if RESERVED.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

/// Types every program has.
const TYPES: &[&str] = &[
    "Option",
    "Result",
    "Error",
    "Some",
    "None",
    "Ok",
    "Err",
    "Html",
    "StaticHtml",
    "Css",
    "Component",
    "Display",
    "Eq",
    "Hash",
    "Copy",
    "Ord",
    "Number",
    "Shareable",
    "Channel",
    "Task",
    "Mutex",
    "Atomic",
    "ToJson",
    "FromJson",
    "JsonString",
    "ParseError",
    "Json",
    "Iterator",
    "Iterable",
    "True",
    "False",
    "Self",
    "AddNumber",
    "SubNumber",
    "MulNumber",
];

/// `PascalCase`, for types and variants.
pub fn pascal(name: &str) -> String {
    let mut out: String = words(name)
        .iter()
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(chars).collect::<String>()
        })
        .collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'N');
    }
    if TYPES.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

/// A string literal.
pub fn literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventions() {
        for name in ["noteId", "note-id", "NoteID", "note_id", "Note Id"] {
            assert_eq!(snake(name), "note_id", "{name}");
            assert_eq!(pascal(name), "NoteId", "{name}");
        }
        assert_eq!(snake("HTTPServer"), "http_server");
        assert_eq!(snake("type"), "type_");
        assert_eq!(snake("2fa"), "n2fa");
        assert_eq!(pascal("error"), "Error_");
        assert_eq!(literal("a\"\\\n"), "\"a\\\"\\\\\\n\"");
    }
}
