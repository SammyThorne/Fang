"""The Jinja global `fang_assets(entry)`: the tags of a built entry.

    from fang_flask import Fang

    Fang(app)    # or Fang().init_app(app)

`FANG_DIST` is the build folder (default `dist`, next to the app), and `FANG_BASE` the URL that it
is served at (default `/`).
"""

import json
import os

from flask import current_app
from markupsafe import Markup

__version__ = "0.1.0"
__all__ = ["Fang", "fang_assets"]


class Fang:
    def __init__(self, app=None):
        if app is not None:
            self.init_app(app)

    def init_app(self, app):
        app.config.setdefault("FANG_DIST", "dist")
        app.config.setdefault("FANG_BASE", "/")
        app.extensions["fang"] = {}
        app.jinja_env.globals["fang_assets"] = fang_assets


def _manifest():
    path = os.path.join(current_app.root_path, current_app.config["FANG_DIST"], "manifest.json")
    cache = current_app.extensions["fang"]
    stamp = os.stat(path).st_mtime_ns
    # One assignment, so that a thread never sees half of it.
    found = cache.get("manifest")
    if found is None or found[0] != stamp:
        with open(path, encoding="utf-8") as file:
            found = (stamp, json.load(file))
        cache["manifest"] = found
    return found[1]


def fang_assets(entry, preload=False):
    manifest = _manifest()
    if entry not in manifest:
        raise LookupError(f"no entry {entry!r} in the manifest; it has {', '.join(sorted(manifest))}")
    base = current_app.config["FANG_BASE"].rstrip("/") + "/"
    built = manifest[entry]
    tags = [Markup('<link rel="stylesheet" href="{}">').format(base + css) for css in built["css"]]
    if preload:
        for file in built["preload"]:
            tag = '<link rel="modulepreload" href="{}">'
            if file.endswith(".css"):
                tag = '<link rel="preload" as="style" href="{}">'
            tags.append(Markup(tag).format(base + file))
    tags.append(Markup('<script type="module" src="{}"></script>').format(base + built["js"]))
    return Markup("\n").join(tags)
