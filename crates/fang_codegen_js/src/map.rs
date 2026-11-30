//! Source maps (P7.2): generated statements carry the place they come from in a comment line
//! (`//@@ FILE LINE COLUMN`) until the code is final, when the comments become a map.

use crate::{Gen, lit};
use lang_diag::Span;
use lang_sema::hir::{LoopSource, Stmt};
use std::fmt::Write;

const MARK: &str = "//@@ ";

fn span(stmt: &Stmt) -> Option<Span> {
    match stmt {
        Stmt::Assign { value, .. } => Some(value.span),
        Stmt::Expr(e) | Stmt::Return(Some(e)) => Some(e.span),
        Stmt::If { cond, .. } | Stmt::While { cond, .. } => Some(cond.span),
        Stmt::Match { subject, .. } => Some(subject.span),
        Stmt::For { source: LoopSource::List(e) | LoopSource::Str(e), .. } => Some(e.span),
        _ => None,
    }
}

impl Gen<'_> {
    pub(crate) fn mark(&mut self, stmt: &Stmt) {
        if self.map
            && let Some(span) = span(stmt)
        {
            let (line, col) = self.sources.get(span.file).line_col(span.lo as usize);
            self.line(&format!("{MARK}{} {line} {col}", span.file.0));
        }
    }
}

/// Take the marks out of the code; the source map they make.
pub(crate) fn extract(js: &str, sources: &lang_diag::SourceMap) -> (String, String) {
    let mut code = String::with_capacity(js.len());
    let mut mappings = String::new();
    let mut files: Vec<u32> = Vec::new();
    let mut place: Option<(u32, usize, usize)> = None;
    let mut last = (0i64, 0i64, 0i64);
    for line in js.lines() {
        if let Some(mark) = line.trim_start().strip_prefix(MARK) {
            let mut parts = mark.split(' ').filter_map(|p| p.parse::<usize>().ok());
            if let (Some(file), Some(line), Some(col)) = (parts.next(), parts.next(), parts.next()) {
                // Generated code (`<component>`) and the standard library are no files of the user's.
                let name = &sources.get(lang_diag::FileId(file as u32)).name;
                place = (!name.starts_with('<')).then_some((file as u32, line, col));
            }
            continue;
        }
        if !line.starts_with(' ') {
            place = None;
        }
        if let Some((file, line, col)) = place {
            let index = files.iter().position(|f| *f == file).unwrap_or_else(|| {
                files.push(file);
                files.len() - 1
            });
            let now = (index as i64, line as i64 - 1, col as i64 - 1);
            for n in [0, now.0 - last.0, now.1 - last.1, now.2 - last.2] {
                vlq(n, &mut mappings);
            }
            last = now;
        }
        mappings.push(';');
        code += line;
        code.push('\n');
    }
    let file = |f: &u32| sources.get(lang_diag::FileId(*f));
    let names: Vec<String> = files.iter().map(|f| lit(&file(f).name)).collect();
    let texts: Vec<String> = files.iter().map(|f| lit(&file(f).text)).collect();
    let mut map = String::new();
    let _ = write!(
        map,
        "{{\"version\":3,\"sources\":[{}],\"sourcesContent\":[{}],\"names\":[],\"mappings\":\"{mappings}\"}}",
        names.join(","),
        texts.join(",").replace("\\x", "\\u00")
    );
    (code, map)
}

fn vlq(n: i64, out: &mut String) {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut n = if n < 0 { ((-n) << 1) | 1 } else { n << 1 };
    loop {
        let digit = n & 31;
        n >>= 5;
        out.push(DIGITS[(if n > 0 { digit | 32 } else { digit }) as usize] as char);
        if n == 0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_a_map() {
        let mut sources = lang_diag::SourceMap::default();
        sources.add("a", "x\n\u{1}\"");
        let (code, map) = extract("import a;\nfunction f() {\n  //@@ 0 2 5\n  x;\n  y;\n}\n", &sources);
        assert_eq!(code, "import a;\nfunction f() {\n  x;\n  y;\n}\n");
        assert!(map.contains("\"mappings\":\";;AACI;AAAA;;\""), "{map}");
        assert!(map.contains("\"sourcesContent\":[\"x\\n\\u0001\\\"\"]"), "{map}");
        let mut text = String::new();
        [16, -1, 1000].into_iter().for_each(|n| vlq(n, &mut text));
        assert_eq!(text, "gBDw+B");
    }
}
