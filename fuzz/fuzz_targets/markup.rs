//! The markup parser never panics. A `\u{1}` in the text is a hole.
#![no_main]

use lang_diag::{FileId, Span};
use lang_syntax::ast::{Expr, ExprKind, FStringPart};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let span = Span { file: FileId(0), lo: 0, hi: 0 };
    let mut parts = Vec::new();
    for (i, piece) in text.split('\u{1}').enumerate() {
        if i > 0 {
            let expr = Expr { kind: ExprKind::None, span };
            parts.push(FStringPart::Expr { expr, spec: None, conversion: None });
        }
        parts.push(FStringPart::Literal(piece.to_string()));
    }
    let _ = lang_syntax::markup::parse(&parts);
});
