# Fang with Node.js

The finished app is [examples/fullstack-node](../../examples/fullstack-node/): notes that are listed, written, edited and deleted. CI runs it in a browser. Code below that names a file is from there.

## Layout

Keep the frontend in a folder of its own, or next to the backend as the example does:

```text
fang.toml        package name, dev proxy and npm packages
index.html       the page, with <div id="app">
main.fg          mounts the app
api.fg           generated from the backend's API
```

`fang new web` makes a project to start from.

## 1. An API with an OpenAPI document

Express has no document of its own. The example keeps one in `openapi.json`, written by hand, and serves it:

```js file=examples/fullstack-node/server.js
app.get("/openapi.json", (req, res) => res.json(openapi));
app.get("/api/notes", (req, res) => res.json([...notes.values()]));
```

## 2. A typed client

With the backend running:

```sh
fang api import http://127.0.0.1:8080/openapi.json --module api --watch
```

This writes `api.fg`: a struct for each schema and a function for each operation, each of which returns a `Result`. With `--watch` it is written again when the API changes, and the compiler shows what no longer fits. Commit the file, so that a build does not need the backend.

A page calls it like any function:

```fg file=examples/fullstack-node/pages/list.fg
    priv notes: Resource[list[api.Note], http.Error] = Resource(api.list_notes)
```

## 3. Cross-site request forgery

[csrf-csrf](https://www.npmjs.com/package/csrf-csrf) checks a token that the page reads from a cookie:

```js file=examples/fullstack-node/server.js
const { doubleCsrfProtection, generateCsrfToken } = doubleCsrf({
  getSecret: () => secret,
  getSessionIdentifier: (req) => req.cookies.visitor,
  getCsrfTokenFromRequest: (req) => req.get("X-CSRF-Token"),
  cookieName: "csrf",
  // The page reads the cookie. Set `secure` where the site is served over https.
  cookieOptions: { httpOnly: false, sameSite: "lax", secure: false, path: "/" },
});
```

The frontend says where the token is, once, before it mounts:

```fg file=examples/fullstack-node/config.fg
# The names that `server.js` gives csrf-csrf.
import http

pub def configure():
    http.configure(csrf_cookie="csrf", csrf_header="X-CSRF-Token")
```

## 4. Developing

Run the backend (`npm start`) and, in the frontend's folder, `fang dev`. Requests for the API go on to the backend, so the browser sees one site and cookies work. In `fang.toml`:

```toml
[dev]
proxy = { "/api" = "http://localhost:8080" }
```

## 5. Serving the build

```sh
fang build main.fg --release --dist dist
```

`dist/` has `index.html`, the hashed files under `assets/`, a page for each route with `prerender=True` (here `about/index.html`) and `manifest.json`.

Node.js can also render each page, so that it arrives as HTML with its data, and the app then attaches to it. Build with `--ssr` too:

```sh
fang build main.fg --release --dist dist --ssr
```

`dist-server/main.mjs` exports `page(url, api)`, which gives the whole page, and `render(url, api)`, which gives the markup and what goes in the head. `api` is where the page's requests go:

```js file=examples/fullstack-node/server.js
app.use(express.static("dist", { index: false }));
// The page, rendered here with the data it needs. If that fails, the browser renders it.
app.get(/^(?!\/(api|assets)\/)/, async (req, res) => {
  try {
    const { html, status } = await page(req.originalUrl, `http://127.0.0.1:${port}`);
    res.status(status).type("html").send(html);
  } catch (e) {
    console.error(e);
    res.sendFile("index.html", { root: "dist" });
  }
});
```

Without `--ssr`, serve `dist/` with `integrations/express`'s `spa` handler.

