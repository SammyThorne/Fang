# Fang with Django

The finished app is [examples/fullstack-django](../../examples/fullstack-django/): notes that are listed, written, edited and deleted. CI runs it in a browser. Code below that names a file is from there.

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

[Django Ninja](https://django-ninja.dev) writes the document from the schemas:

```python file=examples/fullstack-django/notes/api.py
@api.get("/notes", response=list[Note], operation_id="listNotes")
@decorate_view(ensure_csrf_cookie)
def list_notes(request):
    return list(notes.values())
```

## 2. A typed client

With the backend running:

```sh
fang api import http://127.0.0.1:8080/api/openapi.json --module api --watch
```

This writes `api.fg`: a struct for each schema and a function for each operation, each of which returns a `Result`. With `--watch` it is written again when the API changes, and the compiler shows what no longer fits. Commit the file, so that a build does not need the backend.

A page calls it like any function:

```fg file=examples/fullstack-django/pages/list.fg
    priv notes: Resource[list[api.Note], http.Error] = Resource(api.list_notes)
```

## 3. Cross-site request forgery

`NinjaAPI(csrf=True)` and Django's `CsrfViewMiddleware` check the token, and `ensure_csrf_cookie` sets the `csrftoken` cookie with the page:

```python file=examples/fullstack-django/project/urls.py
from django.urls import path, re_path
from django.views.decorators.csrf import ensure_csrf_cookie
from django.views.generic import TemplateView
from notes.api import api

urlpatterns = [
    path("api/", api.urls),
    re_path(r"^(?!api/|assets/).*$", ensure_csrf_cookie(TemplateView.as_view(template_name="index.html"))),
]
```

The frontend says where the token is, once, before it mounts:

```fg file=examples/fullstack-django/config.fg
# Django's names.
import http

pub def configure():
    http.configure(csrf_cookie="csrftoken", csrf_header="X-CSRFToken")
```

## 4. Developing

Run the backend (`python manage.py runserver 8080`) and, in the frontend's folder, `fang dev`. Requests for the API go on to the backend, so the browser sees one site and cookies work. In `fang.toml`:

```toml
[dev]
proxy = { "/api" = "http://localhost:8080" }
```

## 5. Serving the build

```sh
fang build main.fg --release --dist dist
```

`dist/` has `index.html`, the hashed files under `assets/`, a page for each route with `prerender=True` (here `about/index.html`) and `manifest.json`.

`dist/index.html` is the template for the page, and `dist/assets/` the static files:

```python file=examples/fullstack-django/project/settings.py
TEMPLATES = [{"BACKEND": "django.template.backends.django.DjangoTemplates", "DIRS": [BASE_DIR / "dist"]}]
# The build's index.html asks for /assets/...
STATIC_URL = "/assets/"
STATICFILES_DIRS = [BASE_DIR / "dist/assets"]
```

In production, run `collectstatic` as usual. For templates of your own, `integrations/django-fang` adds `{% fang_assets "entry" %}`.

