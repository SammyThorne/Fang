# Editor support

Both extensions open `.fg` files, highlight the HTML in markup f-strings and the CSS in `css"""`, and start `fang lsp`.

## VS Code

```bash
cd editors/vscode
npm ci
ln -s "$PWD" ~/.vscode/extensions/fang-language
```

Then reload VS Code. The extension runs `fang` from `PATH`, or the command in the setting `fang.path`.

`syntaxes/fang.tmLanguage.json` starts from Viper's grammar. Markup is an f-string that starts with a tag; a triple-quoted one may start it on the next line.

![VS Code on the notes example: CSS, HTML, components and holes are highlighted, an unfinished tag is reported, and an attribute of `button` is completed](vscode.png)

## Zed

Run `editors/zed/install-local.sh [path to Viper's checkout]`, then in Zed run *zed: install dev extension* and choose the directory it printed. Building the extension needs Rust from `rustup`. Zed uses `fang` from `PATH`, or the one in its settings:

```json
{ "lsp": { "fang": { "binary": { "path": "/path/to/fang" } } } }
```

The Tree-sitter grammar is Viper's, unchanged, and `languages/fang/injections.scm` adds HTML and CSS. The grammar does not know the `css` prefix, `import "x.css"` and methods without a body. It skips those as errors, and the rest of the file is highlighted.

## Other editors

Any editor with a client for the Language Server Protocol can run `fang lsp`. For Neovim 0.11:

```lua
vim.filetype.add({ extension = { fg = "fang" } })
vim.lsp.config("fang", { cmd = { "fang", "lsp" }, filetypes = { "fang" }, root_markers = { "fang.toml", ".git" } })
vim.lsp.enable("fang")
```
