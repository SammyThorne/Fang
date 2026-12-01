# Context for the spec page's code

`crates/fang_cli/tests/docs.rs` checks every Fang block on `docs/spec/index.html`. A block with `data-in="NAME"` is put at the `#HERE` of `NAME.fg` here, at that line's depth, so that it can use what the page has shown before it. The other files are modules that blocks import.
