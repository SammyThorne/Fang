# Fang's error codes

The compiler names the rule that code breaks with a code such as `F0303`. `fang explain F0303` prints an entry of this page. Fang's own codes are here; the others (`E0317`, `W0004`) are Viper's, and mean the same in Viper. The examples are the output for `tests/ui` (a test compares them).

## F0100: markup syntax

Markup in an f-string that Fang reads as HTML is not well formed: an element that is not closed, an end tag that closes the wrong element, or a `<` in text.

From `tests/ui/markup_syntax.fg`:

```text
error[F0100]: `</div>` closes `<span>`; close `<span>` first
 --> tests/ui/markup_syntax.fg:2:12
  |
2 |     return f"<div><span></div>"
  |            ^^^^^^^^^^^^^^^^^^^^ in this markup
```

**What to do.** Close every element, either with its end tag or with `/>` (`<br />`). Fang's markup is strict: HTML's optional end tags are not used. Write a `<` in text as `&lt;`.

## F0101: markup attribute

An attribute in markup is not well formed: an unquoted value, a value in braces inside quotes, or an attribute given twice.

From `tests/ui/markup_attribute.fg`:

```text
error[F0101]: a value inside quotes in `href="..."`: put the whole value in braces, `href={...}`, using an f-string for mixed text
 --> tests/ui/markup_attribute.fg:2:12
  |
2 |     return f"<a href=\"/u/{id}\">x</a>"
  |            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^ in this markup
```

**What to do.** Write a value as quoted text, `class="price"`, or as one whole value in braces, `href={url}`. For text mixed with values, build it with an f-string: `href={f"/u/{id}"}`.

## F0102: CSS syntax

A `css` literal, or a stylesheet that the program imports, is not valid CSS.

From `tests/ui/css_syntax.fg`:

```text
error[F0102]: the CSS is not valid: unexpected `red`
 --> tests/ui/css_syntax.fg:4:17
  |
4 | .card h2 { color red; }
  |                 ^ here
```

**What to do.** Correct the CSS at the place shown. Load another stylesheet with `import "./name.css"` rather than `@import`.

## F0200: unknown element

Markup names an element that HTML (or SVG) does not have, an attribute the element does not have, or an event the DOM does not have.

From `tests/ui/markup_unknown_element.fg`:

```text
error[F0200]: unknown element `<blink>`
 --> tests/ui/markup_unknown_element.fg:2:12
  |
2 |     return f"<blink>old</blink>"
  |            ^^^^^^^^^^^^^^^^^^^^^ not an HTML element
  |
  = help: did you mean `<link>`? Custom elements have a `-` in their name; components start with a capital letter
```

An unknown attribute gets the same code, with the closest attribute the element has. An attribute such as `onclick` is pointed to `on:click`, since handlers are functions, not JavaScript text.

**What to do.** Use an HTML element, a custom element (its name has a `-`, such as `my-widget`), or a component (its name starts with a capital letter, such as `<Card>`).

## F0201: route field

A component's `@route` path has a `{name}` that is not one of its public fields, so there is nowhere to put that part of the address.

From `tests/ui/route_field.fg`:

```text
error[F0201]: the path has `{ident}`, but `NotePage` has no field `ident` to put it in
 --> tests/ui/route_field.fg:2:1
  |
2 | @route("/notes/{ident}")
  | ^^^^^^^^^^^^^^^^^^^^^^^^ `{ident}` is not used
  |
  = help: add the field, for example `ident: str`
```

**What to do.** Add a public field with that name, or correct the name in the path. The types a field can have are `int`, `float`, `bool`, `str` and types with a string form, such as `uuid.Uuid`.

## F0300: value not allowed in markup

A value in markup that is neither text nor markup: for example a function, or a struct without `Display`.

From `tests/ui/markup_value.fg`:

```text
error[F0300]: a `def()` cannot be put in markup
 --> tests/ui/markup_value.fg:2:18
  |
2 |     return f"<p>{main}</p>"
  |                  ^^^^ not text or markup
  |
  = help: markup takes text (anything with `Display`), `StaticHtml`, `Html`, or a list or option of those
```

**What to do.** Put in text (anything with `Display`), a `StaticHtml` or `Html`, or a list or option of those. Call a function rather than putting the function itself.

## F0301: private state set from markup

Markup sets a `priv` field of a component. `priv` fields are the component's own state; only fields without `priv` are props.

From `tests/ui/component_props.fg`:

```text
error[F0301]: `count` is `priv` state of `Counter`, so markup cannot set it
  --> tests/ui/component_props.fg:14:35
   |
14 |         <Counter label="a" count={3} />
   |                                   ^ a `priv` field
   |
   = help: the props of `Counter` are `label`, `step`
```

**What to do.** Pass one of the props listed in the help line, or remove `priv` from the field if a parent should be able to set it.

## F0302: not static

A function returning `StaticHtml` would contain something that may change: an event handler or binding, or a value or component of type `Html`.

From `tests/ui/markup_static_contains_html.fg`:

```text
error[F0302]: `StaticHtml` cannot contain `<Live>`, which gives `Html`
 --> tests/ui/markup_static_contains_html.fg:5:12
  |
5 |     return f"<div><Live /></div>"
  |            ^^^^^^^^^^^^^^^^^^^^^^ not static
  |
  = help: change the return type to `Html`
```

**What to do.** Return `Html` instead of `StaticHtml`. `StaticHtml` is the type for markup that can be rendered on a server and needs no JavaScript, so it holds only text and other `StaticHtml`.

## F0303: `render` waits

`render`, a hole or attribute value in its markup, or a function one of them calls, waits (for `http`, `time.sleep`, a task, a channel or a lock). `render` builds the page at once and its holes run again whenever what they read changes, so none of them may pause.

From `tests/ui/render_waits.fg`:

```text
error[F0303]: `render` cannot wait: it calls `Clock.label`, which waits
  --> tests/ui/render_waits.fg:13:22
   |
13 |         return f"<p>{self.label()}</p>"
   |                      ^^^^^^^^^^^^ waits here
   |
   = help: load data with a `Resource`, or wait in a handler or in `mount`
```

**What to do.** Load data with a `Resource`, which shows a loading state while it waits, or do the waiting in an event handler or in `mount` and store the result in a field.

## F0304: `render` changes state

`render`, a hole or attribute value in its markup, or a function one of them calls, writes a field, item or collection reachable from `self`. Holes run again whenever what they read changes, so a write there could change the page while it is being drawn, or loop. Event handlers and the setters of `bind:` and `ref=` are not part of `render` and may write. The check follows values: writing a local list made in `render` is fine, writing one taken from a field is not.

From `tests/ui/render_writes.fg`:

```text
error[F0304]: `render` cannot change state: it calls `Counter.bump`, which changes the state it is given
  --> tests/ui/render_writes.fg:11:9
   |
11 |         self.bump()
   |         ^^^^^^^^^^^ writes state
   |
   = help: make the change in a handler or in `mount`; `render` only describes the page
```

**What to do.** Move the change into an event handler or `mount`. To compute a value from state, return it from a method that only reads.

## F0305: server-only module

Browser code imports, directly or through other modules, a standard library module that only servers have, such as `sqlite`. The error shows the chain of imports.

From `tests/ui/server_only.fg`:

```text
error[F0305]: `sqlite` is only available on the server: server_only -> sqlite
 --> tests/ui/server_only.fg:2:8
  |
2 | import sqlite
  |        ^^^^^^ not in the browser
  |
  = help: keep what the browser and the server share in modules that do not import it
```

**What to do.** Keep what the browser and the server share in a module that imports neither's own modules, and reach the rest through the server's API.

## F0306: bad binding

A `bind:` or `ref=` whose target does not fit: a value that is not a field or item that can be set, a field of the wrong type for the binding, or an element that does not have the property.

From `tests/ui/markup_bindings.fg`:

```text
error[F0306]: `bind:value` to a `int` needs `<input type="number">` or `type="range"`
  --> tests/ui/markup_bindings.fg:16:32
   |
16 |             <input bind:value={self.age} />
   |                                ^^^^^^^^ cannot bind this
```

**What to do.** Bind `value` to a `str` field (or an `int` or `float` field on `type="number"` or `type="range"`), `checked` to a `bool` field on a checkbox, `group` to a `str` field on radio buttons, and `files` to a `list[dom.File]` field. `ref=` takes a field of type `dom.X?` for the element.

## F0307: bad JavaScript declaration

An `@extern(module=..., name=...)` that cannot stand for a JavaScript function or class: a missing or wrong argument, a body, a type parameter, a field in an `@extern` struct, or a type that cannot cross. Also creating an `@extern` struct's value in Fang code.

From `tests/ui/extern_js.fg`:

```text
error[F0307]: `@extern` needs a `module` and a `name`
 --> tests/ui/extern_js.fg:9:1
  |
9 | @extern(module="confetti")
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^ for example `@extern(module="chart.js", name="Chart")`
```

**What to do.** Declare the function without a body and with types that can cross: numbers, `bool`, `str`, `list`, `tuple`, `dict[str, T]`, `T?`, functions, `json.Value`, `@extern` structs, and structs of these. A class's constructor is a `def` with `new=True` that returns its struct.

## W0901: markup written as a string

An f-string that starts like an HTML element is used as a `str`, because nothing gives it a markup type. Its holes are then not escaped as markup, and it cannot hold events or components.

From `tests/ui/markup_as_str.fg`:

```text
warning[W0901]: this f-string looks like markup, but it is a `str`
 --> tests/ui/markup_as_str.fg:3:12
  |
3 |     page = f"<p>Hello, {name}</p>"
  |            ^^^^^^^^^^^^^^^^^^^^^^^ a `str`, so its holes are not escaped as markup
  |
  = help: give it a type to make it markup: `row: Html = f"..."`
```

**What to do.** Give the value a type, `row: Html = f"..."`, or return it from a function declared `-> Html` or `-> StaticHtml`. If it really is text, ignore the warning or start the string differently.

## W0902: unkeyed list from filtered or sorted state

A comprehension in markup filters (`if`) or reorders (`sorted`, `reversed`) its items, and the items' top element has no `key=`. Without keys, items are matched by position, so when the list changes, the state of one item (an open editor, focus, a component's fields) can end up on another.

From `tests/ui/markup_unkeyed.fg`:

```text
warning[W0902]: this list is filtered or reordered, but its items have no `key=`
  --> tests/ui/markup_unkeyed.fg:13:14
   |
13 |         <ul>{[f"<li>{i.name}</li>" for i in self.items if i.shown]}</ul>
   |              ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ items are matched by position
   |
   = help: add `key={...}` with a unique id to the item's top element, so items keep their state when the list changes
```

**What to do.** Add `key={...}` with a unique, stable id to the top element of each item: `f"<li key={t.id}>..."`.

## W0903: dead link

A `<Link to="...">` gives an address on this site that no `@route` matches, so it would show the `*` page or nothing.

From `tests/ui/route_dead_link.fg`:

```text
warning[W0903]: no route matches the link to `/notes/abc`
  --> tests/ui/route_dead_link.fg:13:16
   |
13 |         return f"""
   |                ^^^^ this link shows no page
   |
   = help: add a `@route` for it, or change the address
```

**What to do.** Correct the address, or add a route for it.

## W0904: text the browser runs

Escaping keeps text from adding elements, but it cannot make text safe in these places, because the browser runs or parses what it finds there: `unsafe_html`, the inside of `<script>` and `<style>`, `srcdoc`, the `on...` attributes of SVG elements, `values` of an SVG animation, and `content` of `<meta http-equiv>`. Literals are fine.

From `tests/ui/unsafe_markup.fg`:

```text
warning[W0904]: `unsafe_html` puts this text in the page as HTML, without escaping it
 --> tests/ui/unsafe_markup.fg:8:18
  |
8 |     return f"<p>{unsafe_html(text)}{unsafe_html('<b>written here</b>')}</p>"
  |                  ^^^^^^^^^^^^^^^^^ is this text trusted?
  |
  = help: put markup or plain text in the hole instead; if the text must be HTML, sanitise it first
```

**What to do.** Use markup or plain text in a hole. Where HTML is needed, pass only text that your code has sanitised; the warning stays, to mark the place for whoever reviews the code.

## W0905: image without `alt`

A screen reader has nothing to say for an image without `alt`, and may read the file's name.

From `tests/ui/a11y_image.fg`:

```text
warning[W0905]: `<img>` has no `alt`
 --> tests/ui/a11y_image.fg:9:12
  |
9 |     return f"<img src={src} />"
  |            ^^^^^^^^^^^^^^^^^^^^ people who cannot see the image get nothing
  |
  = help: describe the image in `alt="..."`, or write `alt=""` for one that is only decoration
```

**What to do.** Describe the image in `alt`, or write `alt=""` when it is only decoration.

## W0906: form control without a label

Nothing says what the control is for. A `placeholder` is not a label: it goes away once something is typed.

From `tests/ui/a11y_label.fg`:

```text
warning[W0906]: `<input>` has no label
  --> tests/ui/a11y_label.fg:39:16
   |
39 |         return f"""
   |                ^^^^ a screen reader cannot say what this is for
   |
   = help: put it in a `<label>`, name its `id` in a `<label for="...">`, or add `aria-label="..."`
```

**What to do.** Put the control in a `<label>`, name its `id` in a `<label for="...">`, or add `aria-label="..."`.

## W0907: button in a form without `type`

A `<button>` in a form sends the form unless its `type` says otherwise, which is rarely meant for a Cancel button.

From `tests/ui/a11y_button.fg`:

```text
warning[W0907]: `<button>` in a form has no `type`
  --> tests/ui/a11y_button.fg:20:25
   |
20 |                     <p>{f"<button on:click={self.save}>Cancel</button>" if self.on else None}</p>
   |                         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ this button sends the form
   |
   = help: write `type="submit"` if that is what it is for, or `type="button"`
```

**What to do.** Write `type="submit"` or `type="button"`.

## W0908: handler that needs a mouse

An element that is not a control cannot get the keyboard's focus, so people who use a keyboard or a screen reader cannot do what it does.

From `tests/ui/a11y_mouse.fg`:

```text
warning[W0908]: `on:click` on `<div>` cannot be used without a mouse
  --> tests/ui/a11y_mouse.fg:19:16
   |
19 |         return f"""
   |                ^^^^ this element is not a control
   |
   = help: use a `<button>`, or add a `role`, `tabindex="0"` and an `on:keydown` handler; if the handler only adds to the controls inside, add `role="presentation"`
```

**What to do.** Use a `<button>`. Otherwise add a `role`, `tabindex="0"` and an `on:keydown` handler. If the handler only listens for the controls inside the element, add `role="presentation"`.
