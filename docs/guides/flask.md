# Fang with Flask

The finished app is [examples/fullstack-flask](../../examples/fullstack-flask/): notes that are listed, written, edited and deleted. CI runs it in a browser. Code below that names a file is from there.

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

[APIFlask](https://apiflask.com) writes the document from the schemas. Give each operation an id, which becomes the client's function name:

```python file=examples/fullstack-flask/server.py
@app.get("/api/notes")
@app.output(Note(many=True))
@app.doc(operation_id="listNotes")
def list_notes():
    return list(notes.values())
```

## 2. A typed client

With the backend running:

```sh
fang api import http://127.0.0.1:8080/openapi.json --module api --watch
```

This writes `api.fg`: a struct for each schema and a function for each operation, each of which returns a `Result`. With `--watch` it is written again when the API changes, and the compiler shows what no longer fits. Commit the file, so that a build does not need the backend.

A page calls it like any function:

```fg file=examples/fullstack-flask/pages/list.fg
    priv notes: Resource[list[api.Note], http.Error] = Resource(api.list_notes)
```

## 3. Cross-site request forgery

Flask-WTF checks the token. The page reads it from a cookie that the server sets:

```python file=examples/fullstack-flask/server.py
@app.after_request
def csrf_cookie(response):
    if request.method == "GET" and not request.path.startswith("/assets/"):
        response.set_cookie("csrf_token", generate_csrf(), samesite="Lax")
    return response
```

The frontend says where the token is, once, before it mounts:

```fg file=examples/fullstack-flask/config.fg
# Flask-WTF. `server.py` sets the cookie.
import http

pub def configure():
    http.configure(csrf_cookie="csrf_token", csrf_header="X-CSRFToken")
```

## 4. Developing

Run the backend (`python server.py`) and, in the frontend's folder, `fang dev`. Requests for the API go on to the backend, so the browser sees one site and cookies work. In `fang.toml`:

```toml
[dev]
proxy = { "/api" = "http://localhost:8080" }
```

## 5. Serving the build

```sh
fang build main.fg --release --dist dist
```

`dist/` has `index.html`, the hashed files under `assets/`, a page for each route with `prerender=True` (here `about/index.html`) and `manifest.json`.

Flask serves `dist/` as its static folder. Addresses that are not files get a prerendered page or `index.html`:

```python file=examples/fullstack-flask/server.py
@app.errorhandler(404)
def page(error):
    if request.path.startswith(("/api/", "/assets/")):
        return {"message": str(error)}, 404
    # A page that the build wrote, or the page that the app makes the others in.
    try:
        return app.send_static_file(f"{request.path.strip('/')}/index.html".lstrip("/"))
    except NotFound:
        return app.send_static_file("index.html")
```

For pages that Jinja renders, `integrations/fang-flask` adds `fang_assets(entry)`, which prints the tags of an entry from the manifest.

