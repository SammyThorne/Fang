//! Tree-shaking the finished program (P3.9): the output keeps only the top-level declarations
//! that the program's entry can reach, so a counter does not ship the whole runtime.
//!
//! The runtime and the generated code are written so that this can work on lines:
//! - a top-level item starts at a line with no indentation (`function f(`, `const X =`,
//!   `class C`, `let a, b;`, or a statement); lines that start with `}`, `]` or `)` close one;
//! - neither has a string or template literal that spans lines.
//!
//! An item that declares a name is kept when a kept item mentions the name. A statement that adds
//! to a declared name (`VT1.push(...)`, `Object.assign(T1, ...)`, `X.y = ...`) is kept with that
//! name. Any other statement is a root: it runs when the program loads, so it is kept, along with
//! everything it mentions. The entries of the extern tables (`const RT_..._EXTERNS = {`) are kept
//! one by one, when a kept item mentions their name (`rt_extern("lrt_h_el", ...)`).
//!
//! Mentions are found by scanning for identifiers, inside strings and comments too, which can
//! only keep more than needed.
//!
//! A release build also gives the kept top-level names short ones (`rename`).

use std::collections::{HashMap, HashSet};

/// One top-level item: its lines, and what it declares or adds to.
struct Item {
    text: String,
    kind: Kind,
}

enum Kind {
    /// `function f`, `class C`, `const X`, `let a, b`: kept when one of these is mentioned.
    Declares(Vec<String>),
    /// `X.push(...)` and the like: kept with `X`.
    AddsTo(String),
    /// An extern table, whose entries are kept one by one.
    Table { head: String, entries: Vec<Entry>, tail: String },
    /// Anything else: always kept.
    Root,
}

struct Entry {
    /// The entry's key (`lrt_h_el`), or None for a spread (`...RT_RE_EXTERNS,`), which is kept.
    key: Option<String>,
    text: String,
}

/// The program with what its entry cannot reach removed; `minify` also drops comments, blank
/// lines and indentation, and shortens the top-level names.
pub fn shake(js: &str, minify: bool) -> String {
    let items = split(js);
    // Which items declare each name, and which extern entries have each key.
    let mut declared: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut added: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut entries: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        match &item.kind {
            Kind::Declares(names) => names.iter().for_each(|n| declared.entry(n).or_default().push(i)),
            Kind::AddsTo(name) => added.entry(name).or_default().push(i),
            Kind::Table { entries: es, .. } => {
                for (j, e) in es.iter().enumerate() {
                    if let Some(key) = &e.key {
                        entries.entry(key).or_default().push((i, j));
                    }
                }
            }
            Kind::Root => {}
        }
    }
    // Every name worth looking up, so that mentions (scanned from temporary text) can be
    // turned into names borrowed from `items`.
    let names: HashMap<&str, &str> =
        declared.keys().chain(added.keys()).chain(entries.keys()).map(|n| (*n, *n)).collect();
    let mut kept_items = vec![false; items.len()];
    let mut kept_entries: HashSet<(usize, usize)> = HashSet::new();
    let mut seen_names: HashSet<&str> = HashSet::new();
    let mut work: Vec<&str> = Vec::new();
    // Roots, and the tables themselves (their spreads and head mention other tables).
    for (i, item) in items.iter().enumerate() {
        match &item.kind {
            Kind::Root => {
                kept_items[i] = true;
                work.push(&item.text);
            }
            Kind::Table { head, entries: es, tail } => {
                kept_items[i] = true;
                work.push(head);
                work.push(tail);
                for (j, e) in es.iter().enumerate() {
                    if e.key.is_none() {
                        kept_entries.insert((i, j));
                        work.push(&e.text);
                    }
                }
            }
            _ => {}
        }
    }
    while let Some(text) = work.pop() {
        let code = without_comments(text);
        for name in identifiers(&code) {
            let Some(name) = names.get(name).copied() else { continue };
            if !seen_names.insert(name) {
                continue;
            }
            for &i in declared.get(name).into_iter().flatten().chain(added.get(name).into_iter().flatten()) {
                if !kept_items[i] {
                    kept_items[i] = true;
                    work.push(&items[i].text);
                }
            }
            for &(i, j) in entries.get(name).into_iter().flatten() {
                if kept_entries.insert((i, j)) {
                    let Kind::Table { entries: es, .. } = &items[i].kind else { unreachable!() };
                    work.push(&es[j].text);
                }
            }
        }
    }
    let mut out = String::with_capacity(js.len() / 2);
    let mut top_level: HashSet<&str> = HashSet::new();
    for (i, item) in items.iter().enumerate() {
        if !kept_items[i] {
            continue;
        }
        match &item.kind {
            Kind::Declares(names) => top_level.extend(names.iter().map(String::as_str)),
            Kind::Table { head, .. } => {
                let code = code_line(head);
                if let Some(name) = identifiers(code).nth(1) {
                    top_level.insert(name);
                }
            }
            _ => {}
        }
        match &item.kind {
            Kind::Table { head, entries: es, tail } => {
                out.push_str(head);
                for (j, e) in es.iter().enumerate() {
                    if kept_entries.contains(&(i, j)) {
                        out.push_str(&e.text);
                    }
                }
                out.push_str(tail);
            }
            _ => out.push_str(&item.text),
        }
    }
    if minify {
        let out = strip_comments(&without_comments(&out));
        rename(&out, &top_level)
    } else {
        out
    }
}

/// Give each top-level name a short one (`$a`, `$b`, ...; the most used get the shortest), as a
/// minifier would. Names are found as `identifiers` does, but skipping strings, template text and
/// regular expressions; a name after `.` is a property and an object key is a key, so neither
/// changes, and a shorthand property `{ name }` becomes `{ name: $a }`. Every local with the same
/// name as a top-level one is renamed with it, which keeps its meaning. Needs code without
/// comments.
fn rename(js: &str, top_level: &HashSet<&str>) -> String {
    let tokens = code_tokens(js);
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for t in tokens.iter().filter(|t| top_level.contains(t.text)) {
        *uses.entry(t.text).or_default() += 1;
    }
    // Short names that appear nowhere in the program, so none shadows or is shadowed.
    let taken: HashSet<&str> = identifiers(js).collect();
    let mut order: Vec<(&str, usize)> = uses.into_iter().collect();
    order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut fresh = (0usize..).map(short_name).filter(|n| !taken.contains(n.as_str()));
    let new_names: HashMap<&str, String> =
        order.into_iter().map(|(n, _)| (n, fresh.next().unwrap_or_default())).collect();
    let mut out = String::with_capacity(js.len());
    let mut copied = 0;
    for t in &tokens {
        let Token { text, at, shorthand } = *t;
        let Some(new) = new_names.get(text) else { continue };
        out.push_str(&js[copied..at]);
        if shorthand {
            out.push_str(text);
            out.push_str(": ");
        }
        out.push_str(new);
        copied = at + text.len();
    }
    out.push_str(&js[copied..]);
    out
}

/// `$a` ... `$Z`, then `$aa`, ...
fn short_name(mut n: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut name = String::from("$");
    loop {
        name.push(CHARS[n % CHARS.len()] as char);
        n /= CHARS.len();
        if n == 0 {
            return name;
        }
        n -= 1;
    }
}

/// A name that could be renamed: not a property (`.x`) or an object key (`{x: 1}`).
#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    at: usize,
    /// `{ name }`, which has to become `{ name: $a }`.
    shorthand: bool,
}

/// The renameable names in some code, with where they are.
fn code_tokens(js: &str) -> Vec<Token<'_>> {
    let b = js.as_bytes();
    let mut tokens = Vec::new();
    // Open brackets; `$` is a template literal's `${`.
    let mut stack: Vec<u8> = Vec::new();
    // The last significant character, and the last word if it was one (to tell a regex's `/`).
    let mut prev: u8 = b';';
    let mut prev_word: &str = "";
    let mut i = 0;
    let next_sig = |mut j: usize| -> u8 {
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        b.get(j).copied().unwrap_or(b';')
    };
    // Skip template text from `i` (just after `` ` `` or a `${...}`'s `}`): to the end of the
    // literal, or into a `${`.
    let template = |mut i: usize, stack: &mut Vec<u8>| -> usize {
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                b'`' => return i + 1,
                b'$' if b.get(i + 1) == Some(&b'{') => {
                    stack.push(b'$');
                    return i + 2;
                }
                _ => i += 1,
            }
        }
        i
    };
    while i < b.len() {
        let c = b[i];
        match c {
            b'"' | b'\'' => {
                i += 1;
                while i < b.len() && b[i] != c && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                prev = b'"';
            }
            b'`' => {
                i = template(i + 1, &mut stack);
                prev = b'"';
            }
            // A comment after code (in code, `//` cannot be a regular expression).
            b'/' if b.get(i + 1) == Some(&b'/') => i = js[i..].find('\n').map_or(b.len(), |n| i + n),
            b'/' if b"(,=:[!&|?{};+-*%<>~^".contains(&prev)
                || (prev == b'a'
                    && matches!(
                        prev_word,
                        "return"
                            | "typeof"
                            | "case"
                            | "do"
                            | "else"
                            | "in"
                            | "of"
                            | "new"
                            | "delete"
                            | "void"
                            | "throw"
                            | "yield"
                            | "await"
                    )) =>
            {
                // A regular expression.
                i += 1;
                let mut class = false;
                while i < b.len() && b[i] != b'\n' {
                    match b[i] {
                        b'\\' => i += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        b'/' if !class => break,
                        _ => {}
                    }
                    i += 1;
                }
                i += 1;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                prev = b'"';
            }
            c if c.is_ascii_alphabetic() || c == b'_' || c == b'$' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                    i += 1;
                }
                let text = &js[start..i];
                let property = prev == b'.' && !(start >= 3 && &js[start - 3..start] == "...");
                let after = next_sig(i);
                let in_object = stack.last() == Some(&b'{') && (prev == b'{' || prev == b',');
                let key = in_object && after == b':';
                if !property && !key {
                    let shorthand = in_object && (after == b',' || after == b'}');
                    tokens.push(Token { text, at: start, shorthand });
                }
                prev = b'a';
                prev_word = text;
            }
            c if c.is_ascii_digit() => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') {
                    i += 1;
                }
                prev = b'0';
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                match c {
                    b'(' | b'[' | b'{' => stack.push(c),
                    b')' | b']' => {
                        stack.pop();
                    }
                    b'}' if stack.pop() == Some(b'$') => {
                        i = template(i + 1, &mut stack);
                        prev = b'"';
                        continue;
                    }
                    _ => {}
                }
                prev = c;
                i += 1;
            }
        }
    }
    tokens
}

/// The code without its comments, so that names in JSDoc types (`@type {RtDict}`) do not keep
/// anything. Strings are skipped over (a `/*` in one is not a comment); a template literal is
/// read as code, which can only find more names.
fn without_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut start = 0;
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                out.push_str(&text[start..i]);
                match text[i + 2..].find("*/") {
                    Some(end) => i += end + 4,
                    None => i = b.len(),
                }
                start = i.min(b.len());
            }
            b'/' if b.get(i + 1) == Some(&b'/')
                && text[..i].rsplit('\n').next().is_some_and(|l| l.trim().is_empty()) =>
            {
                // A whole-line `//` comment (after code, `//` might be in a regex: left).
                out.push_str(&text[start..i]);
                i = text[i..].find('\n').map_or(b.len(), |n| i + n);
                start = i;
            }
            _ => i += 1,
        }
    }
    out.push_str(&text[start.min(b.len())..]);
    out
}

/// The identifiers in some code (and in its strings).
fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    let bytes = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$') {
                    i += 1;
                }
                return Some(&text[start..i]);
            }
            if c.is_ascii_digit() {
                // Skip a number, so `0x1f` does not read as the name `x1f`.
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                continue;
            }
            i += 1;
        }
        None
    })
}

/// Whether a line starts a new top-level item.
fn starts_item(line: &str) -> bool {
    match line.as_bytes().first() {
        None => false,
        Some(b' ' | b'\t' | b'}' | b']' | b')' | b'*') => false,
        Some(_) => true,
    }
}

fn split(js: &str) -> Vec<Item> {
    let mut items = Vec::new();
    // Comments and blank lines before an item belong to it.
    let mut pending = String::new();
    let mut current: Option<String> = None;
    let mut in_comment = false;
    for line in js.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if in_comment {
            pending.push_str(line);
            if trimmed.contains("*/") {
                in_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if let Some(text) = current.take() {
                items.push(classify(text));
            }
            // A section header (`/* ---- program */`) stays, on its own.
            if trimmed.starts_with("/* ---") && !pending.is_empty() {
                items.push(Item { text: std::mem::take(&mut pending), kind: Kind::Root });
            }
            if trimmed.starts_with("/* ---") && trimmed.ends_with("*/") {
                items.push(Item { text: line.to_string(), kind: Kind::Root });
                continue;
            }
            pending.push_str(line);
            in_comment = !trimmed.contains("*/");
            continue;
        }
        if trimmed.starts_with("//") || trimmed.is_empty() {
            if let Some(text) = current.take() {
                items.push(classify(text));
            }
            pending.push_str(line);
            continue;
        }
        if starts_item(trimmed) {
            if let Some(text) = current.take() {
                items.push(classify(text));
            }
            current = Some(std::mem::take(&mut pending));
        }
        match &mut current {
            Some(text) => text.push_str(line),
            // Code before any item (cannot happen in practice): keep it as a root.
            None => {
                pending.push_str(line);
                current = Some(std::mem::take(&mut pending));
            }
        }
    }
    if let Some(text) = current.take() {
        items.push(classify(text));
    }
    if !pending.is_empty() {
        items.push(Item { text: pending, kind: Kind::Root });
    }
    items
}

/// The first line of an item that is code, not comment.
fn code_line(text: &str) -> &str {
    let mut in_comment = false;
    for line in text.lines() {
        let t = line.trim();
        if in_comment {
            in_comment = !t.contains("*/");
            continue;
        }
        if t.starts_with("/*") {
            in_comment = !t.contains("*/");
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        return line;
    }
    ""
}

fn classify(text: String) -> Item {
    let kind = kind_of(code_line(&text));
    match kind {
        None => table(text),
        Some(kind) => Item { text, kind },
    }
}

/// What an item starting with this line is; None for an extern table.
fn kind_of(line: &str) -> Option<Kind> {
    let word =
        |s: &str| -> String { s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').collect() };
    let rest = line.strip_prefix("async ").unwrap_or(line);
    if let Some(r) = rest.strip_prefix("function") {
        let name = word(r.trim_start_matches('*').trim_start());
        return Some(Kind::Declares(vec![name]));
    }
    if let Some(r) = line.strip_prefix("class ") {
        return Some(Kind::Declares(vec![word(r)]));
    }
    for keyword in ["const ", "let ", "var "] {
        if let Some(r) = line.strip_prefix(keyword) {
            let first = word(r);
            if first.contains("EXTERNS") && line.trim_end().ends_with('{') {
                return None;
            }
            // `let a, b;` or `let a = 1, b = 2;` on one line declares each name.
            let names: Vec<String> = if line.trim_end().ends_with(';') && !line.contains('(') && !line.contains('{') {
                r.trim_end()
                    .trim_end_matches(';')
                    .split(',')
                    .map(|part| word(part.trim()))
                    .filter(|n| !n.is_empty())
                    .collect()
            } else {
                vec![first]
            };
            return Some(Kind::Declares(names));
        }
    }
    // `Object.assign(X, ...)`, `X.push(...)`, `X.y = ...`: adds to X.
    if let Some(r) = line.strip_prefix("Object.assign(") {
        let target = word(r);
        if !target.is_empty() && !target.starts_with("RT_EXTERNS") {
            return Some(Kind::AddsTo(target));
        }
    }
    let first = word(line);
    if !first.is_empty() && line[first.len()..].starts_with('.') && first != "Object" && first != "process" {
        let after = &line[first.len() + 1..];
        let member = word(after);
        let rest = after[member.len()..].trim_start();
        if member == "push" || (rest.starts_with('=') && !rest.starts_with("==")) {
            return Some(Kind::AddsTo(first));
        }
    }
    Some(Kind::Root)
}

/// An extern table `const RT_X_EXTERNS = { ... };`: its entries start at two spaces of indent.
fn table(text: String) -> Item {
    let mut head = String::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut tail = String::new();
    let mut pending = String::new();
    let mut opened = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if !opened {
            head.push_str(line);
            if trimmed.ends_with('{')
                && !trimmed.trim_start().starts_with("/*")
                && !trimmed.trim_start().starts_with('*')
            {
                opened = true;
            }
            continue;
        }
        if trimmed.starts_with('}') {
            tail.push_str(&pending);
            pending.clear();
            tail.push_str(line);
            continue;
        }
        if !tail.is_empty() {
            tail.push_str(line);
            continue;
        }
        // An entry starts with its key or a spread; `},` and the like continue the last one.
        let body = trimmed.strip_prefix("  ").filter(|b| {
            b.starts_with("...")
                || b.starts_with("/")
                || b.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
        });
        let is_comment = body.is_some_and(|b| b.starts_with("/*") || b.starts_with("//") || b.starts_with('*'));
        if let Some(b) = body.filter(|_| !is_comment) {
            let key = if b.starts_with("...") {
                None
            } else {
                Some(b.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').collect::<String>())
            };
            let mut text = std::mem::take(&mut pending);
            text.push_str(line);
            entries.push(Entry { key, text });
            continue;
        }
        if is_comment || entries.is_empty() {
            pending.push_str(line);
        } else if let Some(last) = entries.last_mut() {
            // A continuation of the last entry (more deeply indented).
            if pending.is_empty() {
                last.text.push_str(line);
            } else {
                pending.push_str(line);
            }
        }
    }
    Item { text: String::new(), kind: Kind::Table { head, entries, tail } }
}

/// Drop whole-line comments, blank lines and indentation. Safe because no string or template
/// literal spans lines (see the module docs); comments after code on a line are left.
fn strip_comments(js: &str) -> String {
    let mut out = String::with_capacity(js.len());
    let mut in_comment = false;
    for line in js.lines() {
        let t = line.trim_start();
        if in_comment {
            if let Some(at) = t.find("*/") {
                in_comment = false;
                let after = t[at + 2..].trim();
                if !after.is_empty() {
                    out.push_str(after);
                    out.push('\n');
                }
            }
            continue;
        }
        if t.starts_with("/*") {
            match t.find("*/") {
                Some(at) => {
                    let after = t[at + 2..].trim();
                    if !after.is_empty() {
                        out.push_str(after);
                        out.push('\n');
                    }
                }
                None => in_comment = true,
            }
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        out.push_str(t);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::shake;

    #[test]
    fn keeps_what_the_entry_reaches() {
        let js = "\
/** used */
function used() {
  return helper();
}

function helper() {
  return 1;
}

// unused
function unused() {
  return gone();
}

const T1 = {};
const T2 = {};
Object.assign(T1, { f: used });
Object.assign(T2, { f: unused });
const RT_X_EXTERNS = {
  /** kept */
  lrt_a: () => helper(),
  lrt_b: (x) => {
    return unused();
  },
  lrt_c: (x) => {
    return helper();
  },
};
rt_main(main);
function main() {
  rt_extern(\"lrt_a\", [T1]);
  rt_extern(\"lrt_c\", []);
}
";
        let out = shake(js, false);
        assert!(out.contains("function used()"), "{out}");
        assert!(out.contains("function helper()"), "{out}");
        assert!(out.contains("Object.assign(T1"), "{out}");
        assert!(out.contains("lrt_a:"), "{out}");
        assert!(!out.contains("function unused()"), "{out}");
        assert!(!out.contains("Object.assign(T2"), "{out}");
        assert!(!out.contains("lrt_b"), "{out}");
        assert!(out.contains("lrt_c: (x) => {\n    return helper();\n  },\n};"), "{out}");
        // Names in comments keep nothing; names in strings do.
        let js2 = "\
class RtDict {}
function f() {}
/** @type {RtDict} */
const x = \"/* f */\";
rt_main(x);
";
        let out2 = shake(js2, false);
        assert!(!out2.contains("class RtDict") && out2.contains("function f()"), "{out2}");
        let min = shake(js, true);
        assert!(!min.contains("/**") && !min.contains("// unused") && !min.contains("helper"), "{min}");
    }

    #[test]
    fn renames_top_level_names() {
        let js = "\
const RT_X_EXTERNS = {
  lrt_a: (x) => helper(x),
};
function helper(helper) {
  const o = { helper, other: helper, helper: 1 };
  return o.helper + `helper ${helper + `${{ helper }.helper}`}` + \"helper\" + /helper\\/\"/.source + [...helper];
}
rt_main(() => rt_extern(\"lrt_a\", [RT_X_EXTERNS])); // it's done.
helper();
";
        let out = super::rename(js, &["helper", "RT_X_EXTERNS"].into_iter().collect());
        // `helper` is used most, so it is `$a`.
        assert_eq!(
            out,
            "\
const $b = {
  lrt_a: (x) => $a(x),
};
function $a($a) {
  const o = { helper: $a, other: $a, helper: 1 };
  return o.helper + `helper ${$a + `${{ helper: $a }.helper}`}` + \"helper\" + /helper\\/\"/.source + [...$a];
}
rt_main(() => rt_extern(\"lrt_a\", [$b])); // it's done.
$a();
"
        );
    }
}
