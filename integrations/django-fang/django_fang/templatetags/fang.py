import json
import os

from django import template
from django.conf import settings
from django.utils.html import format_html
from django.utils.safestring import mark_safe

register = template.Library()
_cache = {}


def _manifest():
    dist = getattr(settings, "FANG_DIST", None)
    if dist is None:
        dist = os.path.join(settings.BASE_DIR, "dist")
    path = os.path.join(dist, "manifest.json")
    stamp = os.stat(path).st_mtime_ns
    # One assignment, so that a thread never sees half of it.
    found = _cache.get(path)
    if found is None or found[0] != stamp:
        with open(path, encoding="utf-8") as file:
            found = (stamp, json.load(file))
        _cache[path] = found
    return found[1]


@register.simple_tag
def fang_assets(entry, preload=False):
    manifest = _manifest()
    if entry not in manifest:
        raise LookupError(f"no entry {entry!r} in the manifest; it has {', '.join(sorted(manifest))}")
    base = (getattr(settings, "FANG_BASE", None) or settings.STATIC_URL or "/").rstrip("/") + "/"
    built = manifest[entry]
    tags = [format_html('<link rel="stylesheet" href="{}">', base + css) for css in built["css"]]
    if preload:
        for file in built["preload"]:
            tag = '<link rel="modulepreload" href="{}">'
            if file.endswith(".css"):
                tag = '<link rel="preload" as="style" href="{}">'
            tags.append(format_html(tag, base + file))
    tags.append(format_html('<script type="module" src="{}"></script>', base + built["js"]))
    return mark_safe("\n".join(tags))
