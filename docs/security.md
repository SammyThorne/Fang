# Security review

Phase 8's review (P8.1, 2026-12-01) of what Fang puts in pages. Tests named here are the evidence.

## Where a value can go

| Place | What happens to it | Test |
|---|---|---|
| Text | Escaped in HTML text. In the browser it is the data of a text node | `tests/run/markup.fg`, `tests/dom/static_render.fg` |
| Attribute value | Escaped, with quotes. In the browser, `setAttribute` | `tests/run/markup.fg` |
| Address (`href`, `src`, `action`, `formaction`, `data`, `poster`, `ping`, `cite`, `manifest`, `itemid`, `xlink:href`; `to`, `from` and `by` of SVG animations) | `javascript:`, `vbscript:` and `data:` other than images become `about:blank`, whatever the hole's type and however the name is capitalised. Spaces and control characters are ignored, as browsers do | `tests/run/markup_urls.fg` |
| `class:`, `style:` | `classList`; `style.setProperty`. Neither can leave its attribute. In HTML text both are escaped | `tests/dom/styles.fg` |
| `on:` | A function, never text. Attributes of HTML elements named `on...` do not exist (F0200) | `tests/ui/markup_events.fg` |
| Tag and attribute names | Written in the program; a hole there is a syntax error | `tests/ui/markup_syntax.fg` |
| Inside `<script>`, `<style>`; `srcdoc`; SVG's `on...`; `values` of an SVG animation; `content` of `<meta http-equiv>` | Escaped, which is not enough: W0904 | `tests/ui/unsafe_markup.fg` |
| `unsafe_html` | As it is: W0904 unless it is a literal | `tests/ui/unsafe_markup.fg` |
| The data that a server's page carries | JSON in a data block, with `<` escaped | `crates/fang_cli/tests/dist.rs` |
| `--emit-viper` | The same escaping and the same list of addresses | `crates/fang_cli/tests/emit_viper.rs` |

## Findings

1. **Fixed: addresses were filtered only when the hole was a plain `str`.** An f-string, a `str?` or a type with `Display` in `href` let `javascript:` through, in `StaticHtml` and `Html`. The shared front end decides by type; Fang's code generator now filters every address that is not written in the program.
2. **Fixed: SVG's `to`, `from` and `by`** can set an `href`, and names such as `HREF` on SVG elements were not taken as addresses.
3. **Warned about (W0904): places where escaping is not enough**, listed above.
4. **Fixed: deep nesting aborted the compiler** (stack overflow) from 500 elements. It has a larger stack, and CSS nested more than 100 deep is refused. This is about the compiler's robustness; a program's source is trusted.
5. **Open, not a vulnerability: an f-string that is an attribute's value is escaped twice** (`href={f"/a?b=1&c={x}"}` gives `&amp;amp;`). The shared front end takes it as markup. It needs a change in Viper's repository; see the handoff log.
6. **Accepted: elements made with `fang.dom` structs** (`Iframe(srcdoc=text)`) are filtered and escaped like markup, but are not linted.
7. **Accepted: a Trusted Types policy** (`require-trusted-types-for 'script'`) breaks `unsafe_html`, and nothing else uses `innerHTML` with text.

## Content security policy

Nothing that Fang makes needs `eval`, inline scripts or inline `<style>`. The browser suite runs under

```text
default-src 'none'; script-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; connect-src 'self';
img-src 'self' data:; font-src 'self'; form-action 'self'; base-uri 'none'; object-src 'none'
```

and the five full-stack examples, including the page rendered by Node.js, run in Playwright under the same policy without `style-src-attr`. A violation fails the test. Two things need more:

- **`style="..."` written in markup** needs `style-src-attr 'unsafe-inline'`. `style:property={...}` does not, in the browser.
- **npm packages** may need their own (`canvas-confetti` uses a blob worker).

The development server (`fang dev`) is Vite, which injects styles and scripts: use the policy on what `fang build` makes.

## Fuzzing

`fuzz/` has `cargo-fuzz` targets for the markup parser and the CSS scoper, which CI runs every night. See [building.md](building.md).
