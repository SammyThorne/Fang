# Fang with Viper

The finished app is [examples/fullstack-viper](../../examples/fullstack-viper/): notes that are listed, written, edited and deleted. CI runs it in a browser. Code below that names a file is from there.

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

Viper writes the document from the routes' types. Each method of `App` is an operation:

```vi file=examples/fullstack-viper/server.vi
    @http.get("/notes")
    def list_notes(self) -> list[Note]:
        with self.notes.lock() as notes:
            return notes.values()
```

```vi file=examples/fullstack-viper/server.vi
    server.mount(app, "/api")
    server.use(lambda req, next: Ok(print_page(app)) if req.path == "/print" else next(req))
    server.docs("/docs", title="Notes", version="1.0.0")
```

Viper and Fang can share a module: `shared/models.vi` holds the checks that both sides run.

## 2. A typed client

With the backend running:

```sh
fang api import http://127.0.0.1:8080/docs/openapi.json --module api --watch
```

This writes `api.fg`: a struct for each schema and a function for each operation, each of which returns a `Result`. With `--watch` it is written again when the API changes, and the compiler shows what no longer fits. Commit the file, so that a build does not need the backend.

A page calls it like any function:

```fg file=examples/fullstack-viper/pages/list.fg
    priv notes: Resource[list[api.Note], http.Error] = Resource(api.list_notes)
```

## 3. Cross-site request forgery

`http.csrf(tokens=True)` checks a token on every request that changes something. Its cookie is HttpOnly, so the server also gives the page's script the token in a cookie of its own:

```vi file=examples/fullstack-viper/server.vi
def script_token(req: http.Request, next: http.Handler) -> Result[http.Response]:
    """The token in a cookie that the page's script can read: the one of `http.csrf` is HttpOnly."""
    response = next(req)?
    if req.method == "GET":
        response.set_cookie("csrf_token", http.csrf_token(req), http_only=False)
    return Ok(response)
```

The frontend says where the token is, once, before it mounts:

```fg file=examples/fullstack-viper/config.fg
# Viper's `http.csrf(tokens=True)`. `server.vi` sets the cookie.
import http

pub def configure():
    http.configure(csrf_cookie="csrf_token", csrf_header="X-CSRF-Token")
```

## 4. Developing

Run the backend (`viper run server.vi`) and, in the frontend's folder, `fang dev`. Requests for the API go on to the backend, so the browser sees one site and cookies work. In `fang.toml`:

```toml
[dev]
proxy = { "/api" = "http://localhost:8080" }
```

## 5. Serving the build

```sh
fang build main.fg --release --dist dist
```

`dist/` has `index.html`, the hashed files under `assets/`, a page for each route with `prerender=True` (here `about/index.html`) and `manifest.json`.

Viper serves it, and answers other addresses with `index.html`:

```vi file=examples/fullstack-viper/server.vi
    server.static("/", "dist", fallback="index.html")
```

## 6. Rendering in Viper

`fang build views.fg --emit-viper` writes `views_html.vi`: the file's `StaticHtml` functions as Viper code, escaped as Fang escapes them. The server calls it:

```vi file=examples/fullstack-viper/server.vi
def print_page(app: App) -> http.Response:
    """Every note on a page of plain HTML, which `views.fg` describes. It is not part of the API, so
    it is not a route, which the API's document would list."""
    with app.notes.lock() as notes:
        rows = [(n.title, n.body) for n in notes.values()]
    return http.html("<!doctype html>" + render(PrintPage(rows)))
```

