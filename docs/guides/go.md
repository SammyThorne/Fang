# Fang with Go

The finished app is [examples/fullstack-go](../../examples/fullstack-go/): notes that are listed, written, edited and deleted. CI runs it in a browser. Code below that names a file is from there.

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

[Huma](https://huma.rocks) writes the document from Go's types. Give each operation an id:

```go file=examples/fullstack-go/main.go
	huma.Register(api, op("listNotes", "GET", "/api/notes", 200), a.list)
	huma.Register(api, op("createNote", "POST", "/api/notes", 201), a.create)
	huma.Register(api, op("getNote", "GET", "/api/notes/{id}", 200), a.get)
	huma.Register(api, op("updateNote", "PUT", "/api/notes/{id}", 200), a.update)
	huma.Register(api, op("deleteNote", "DELETE", "/api/notes/{id}", 204), a.delete)
```

## 2. A typed client

With the backend running:

```sh
fang api import http://127.0.0.1:8080/openapi.json --module api --watch
```

This writes `api.fg`: a struct for each schema and a function for each operation, each of which returns a `Result`. With `--watch` it is written again when the API changes, and the compiler shows what no longer fits. Commit the file, so that a build does not need the backend.

A page calls it like any function:

```fg file=examples/fullstack-go/pages/list.fg
    priv notes: Resource[list[api.Note], http.Error] = Resource(api.list_notes)
```

## 3. Cross-site request forgery

Go's `http.CrossOriginProtection` goes by headers that every browser sends, `Sec-Fetch-Site` and `Origin`, so there is no token, and `configure` does nothing.

The frontend says where the token is, once, before it mounts:

```fg file=examples/fullstack-go/config.fg
# Go's `http.CrossOriginProtection` goes by headers that the browser sets, so there is no token to
# send.

pub def configure():
    pass
```

## 4. Developing

Run the backend (`go run .`) and, in the frontend's folder, `fang dev`. Requests for the API go on to the backend, so the browser sees one site and cookies work. In `fang.toml`:

```toml
[dev]
proxy = { "/api" = "http://localhost:8080" }
```

## 5. Serving the build

```sh
fang build main.fg --release --dist dist
```

`dist/` has `index.html`, the hashed files under `assets/`, a page for each route with `prerender=True` (here `about/index.html`) and `manifest.json`.

`integrations/fang-go` serves `dist/`: files, prerendered pages, and `index.html` for the other addresses. Files under `/assets/` are cached for good, as their names have a hash.

```go file=examples/fullstack-go/main.go
	mux.Handle("/", fang.SPA(os.DirFS("dist")))

	address := "127.0.0.1:" + cmp.Or(os.Getenv("PORT"), "8080")
	log.Println("http://" + address)
	log.Fatal(http.ListenAndServe(address, http.NewCrossOriginProtection().Handler(mux)))
```

