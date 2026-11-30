//! Where in markup an offset of a document is, for the language server (P7.4).
//!
//! It reads the text as it is, since what is being typed seldom parses: strings, f-strings and the
//! holes in them first, then tags in the f-string around the offset.

/// A place in an f-string's text that starts with a tag.
#[derive(Debug, PartialEq)]
pub enum Place {
    /// In a tag's name.
    Tag { tag: String, span: (usize, usize) },
    /// After `</`, with the elements that are open, innermost first.
    Close { open: Vec<String> },
    /// In the name of an attribute, or where one can start.
    Attribute { tag: String, name: String, span: (usize, usize) },
    /// In markup, where no name goes.
    Other,
}

/// An f-string, or the hole of one, that is open at an offset.
enum Open {
    String { quote: u8, triple: bool, f: bool, start: usize },
    Hole { depth: usize, start: usize },
}

pub fn is_component(tag: &str) -> bool {
    tag.contains('.') || tag.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The start of the f-string whose text `offset` is in.
fn fstring_at(text: &str, offset: usize) -> Option<usize> {
    match open_at(text, offset) {
        Some(Open::String { f: true, start, .. }) if start <= offset => Some(start),
        _ => None,
    }
}

/// The start of the code of the f-string's hole that `offset` is in, after its `{`.
pub fn hole_at(text: &str, offset: usize) -> Option<usize> {
    match open_at(text, offset) {
        Some(Open::Hole { start, .. }) => Some(start),
        _ => None,
    }
}

/// What is open, innermost, at an offset.
fn open_at(text: &str, offset: usize) -> Option<Open> {
    let bytes = &text.as_bytes()[..offset];
    let mut open: Vec<Open> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match open.last_mut() {
            Some(Open::String { quote, triple, f, .. }) => {
                let (quote, triple, f) = (*quote, *triple, *f);
                let ends = b == quote && (!triple || bytes.get(i..i + 3) == Some(&[quote; 3]));
                if ends {
                    open.pop();
                    i += if triple { 3 } else { 1 };
                } else if b == b'\\' || (f && b == b'{' && bytes.get(i + 1) == Some(&b'{')) {
                    i += 2;
                } else if f && b == b'{' {
                    open.push(Open::Hole { depth: 0, start: i + 1 });
                    i += 1;
                } else {
                    if b == b'\n' && !triple {
                        // It was not closed: what is being typed.
                        open.pop();
                    }
                    i += 1;
                }
            }
            hole => {
                if let Some(Open::Hole { depth, .. }) = hole {
                    match b {
                        b'{' | b'(' | b'[' => *depth += 1,
                        b'}' if *depth == 0 => {
                            open.pop();
                            i += 1;
                            continue;
                        }
                        b'}' | b')' | b']' => *depth = depth.saturating_sub(1),
                        _ => {}
                    }
                } else if b == b'#' {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                if b == b'"' || b == b'\'' {
                    let before = |n: usize| i.checked_sub(n).map_or(b' ', |at| bytes[at]);
                    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
                    let f = matches!(before(1), b'f' | b'F') && !word(before(2));
                    let triple = bytes.get(i..i + 3) == Some(&[b; 3]);
                    i += if triple { 3 } else { 1 };
                    open.push(Open::String { quote: b, triple, f, start: i });
                } else {
                    i += 1;
                }
            }
        }
    }
    open.pop()
}

/// Whether the offset is in the text of an f-string that is markup.
pub fn in_markup(text: &str, offset: usize) -> bool {
    at(text, offset).is_some()
}

/// Where in markup an offset is. `None` outside markup, and in holes, which are code.
pub fn at(text: &str, offset: usize) -> Option<Place> {
    let start = fstring_at(text, offset)?;
    let bytes = text.as_bytes();
    if !text[start..].trim_start().starts_with('<') {
        return None;
    }
    let name_byte = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b':') || b >= 0x80;
    let end_of = |from: usize| from + bytes[from..].iter().take_while(|b| name_byte(**b)).count();
    let mut open: Vec<String> = Vec::new();
    let mut i = start;
    while i < offset {
        if bytes[i] == b'{' {
            i = skip_hole(bytes, i);
            continue;
        }
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes.get(i + 1) == Some(&b'/') {
            let end = end_of(i + 2);
            if offset <= end {
                open.reverse();
                return (offset > i + 1).then_some(Place::Close { open });
            }
            open.pop();
            i = end;
            continue;
        }
        let end = end_of(i + 1);
        if offset <= end {
            return Some(Place::Tag { tag: text[i + 1..end].to_string(), span: (i + 1, end) });
        }
        let tag = text[i + 1..end].to_string();
        i = end;
        // The attributes.
        loop {
            while i < offset && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= offset {
                let spaced = bytes[i - 1].is_ascii_whitespace();
                let end = end_of(i);
                let name = text[i..end].to_string();
                return Some(if spaced { Place::Attribute { tag, name, span: (i, end) } } else { Place::Other });
            }
            match bytes[i] {
                b'>' => {
                    if !matches!(
                        tag.as_str(),
                        "area"
                            | "base"
                            | "br"
                            | "col"
                            | "embed"
                            | "hr"
                            | "img"
                            | "input"
                            | "link"
                            | "meta"
                            | "source"
                            | "track"
                            | "wbr"
                    ) {
                        open.push(tag);
                    }
                    i += 1;
                    break;
                }
                b'/' if bytes.get(i + 1) == Some(&b'>') => {
                    i += 2;
                    break;
                }
                // The tag was not finished.
                b'<' => break,
                b'{' => i = skip_hole(bytes, i),
                q @ (b'"' | b'\'') => {
                    i += 1;
                    while i < offset && bytes[i] != q {
                        i += 1;
                    }
                    if i >= offset {
                        return Some(Place::Other);
                    }
                    i += 1;
                }
                b if name_byte(b) => {
                    let end = end_of(i);
                    if offset <= end {
                        return Some(Place::Attribute { tag, name: text[i..end].to_string(), span: (i, end) });
                    }
                    i = end;
                }
                _ => i += 1,
            }
        }
    }
    Some(Place::Other)
}

/// The end of the hole that starts at `i`.
fn skip_hole(bytes: &[u8], mut i: usize) -> usize {
    if bytes.get(i + 1) == Some(&b'{') {
        return i + 2;
    }
    let mut depth = 0;
    let mut quote = None;
    while i < bytes.len() {
        match (quote, bytes[i]) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, q @ (b'"' | b'\'')) => quote = Some(q),
            (None, b'{') => depth += 1,
            (None, b'}') => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    i
}

/// The parameters in a function's signature as it is shown: names with their types.
pub fn params(signature: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 1;
    for (i, c) in signature.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        if (c == ',' && depth == 1) || (c == ')' && depth == 0) {
            if let Some((name, ty)) = signature[start..i].split_once(':') {
                out.push((name.trim(), ty.trim()));
            }
            if c == ')' {
                break;
            }
            start = i + 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place of the `|` in a text.
    fn place(text: &str) -> Option<Place> {
        let offset = text.find('|').unwrap();
        at(&text.replacen('|', "", 1), offset)
    }

    #[test]
    fn places_in_markup() {
        let tag = |tag: &str, lo, hi| Some(Place::Tag { tag: tag.into(), span: (lo, hi) });
        let attr = |tag: &str, name: &str, lo, hi| {
            Some(Place::Attribute { tag: tag.into(), name: name.into(), span: (lo, hi) })
        };
        assert_eq!(place("x = f\"<d|\""), tag("d", 7, 8));
        assert_eq!(place("x = f\"<|\""), tag("", 7, 7));
        assert_eq!(place("x = f\"\"\"\n  <p>{a}<Ca|rd />\"\"\""), tag("Card", 18, 22));
        assert_eq!(place("f'<input |'"), attr("input", "", 9, 9));
        assert_eq!(place("f'<input ty| />'"), attr("input", "ty", 9, 11));
        assert_eq!(place("f'<input value={f(\"}\")} on:cl|>'"), attr("input", "on:cl", 24, 29));
        assert_eq!(place("f'<a href=\"|\">'"), Some(Place::Other));
        assert_eq!(place("f'<ul><li>x<br></|'"), Some(Place::Close { open: vec!["li".into(), "ul".into()] }));
        assert_eq!(place("f'<p>tex|t</p>'"), Some(Place::Other));
        // In holes, in other strings, in comments and in code.
        for code in [
            "f'<p>{self.|}</p>'",
            "f'<p a={|}'",
            "'<p |'",
            "f'a <p |'",
            "# f'<p |",
            "x = 'f' + |y",
            "f'<p>{[f(\"\")|]}'",
        ] {
            assert_eq!(place(code), None, "{code}");
        }
        // A string in a hole, with markup of its own.
        assert_eq!(place("f'''<p>{[f\"<li |\" for x in y]}'''"), attr("li", "", 15, 15));
    }

    #[test]
    fn parameters_of_a_signature() {
        assert_eq!(params("(a: int, b: dict[str, int]) -> Html"), [("a", "int"), ("b", "dict[str, int]")]);
        assert!(params("() -> Html").is_empty());
    }
}
