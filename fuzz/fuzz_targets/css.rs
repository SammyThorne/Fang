//! The CSS scoper never panics, and every error it reports is in the text. A `\u{1}` separates the
//! literals of a file.
#![no_main]

use lang_diag::{Diagnostics, FileId};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let mut at = 0;
    let mut literals = Vec::new();
    for literal in text.split('\u{1}') {
        literals.push((literal, at));
        at += literal.len() as u32 + 1;
    }
    let mut diags = Diagnostics::default();
    let css = fang_codegen_js::scoped(&literals, "s-123456", FileId(0), &mut diags);
    for d in diags.sorted() {
        let span = d.primary.span;
        assert!(span.lo <= span.hi && text.get(span.lo as usize..span.hi as usize).is_some());
    }
    // What it makes can be read again.
    if !diags.has_errors() {
        let mut again = Diagnostics::default();
        fang_codegen_js::scoped(&[(&css, 0)], "s-123456", FileId(0), &mut again);
    }
});
