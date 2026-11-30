import json
import os
import shutil
import tempfile
import unittest

import django
from django.conf import settings
from django.template import Context, Template
from django.test.utils import override_settings

DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "testdata")
settings.configure(
    INSTALLED_APPS=["django_fang"],
    STATIC_URL="/static/",
    FANG_DIST=DATA,
    TEMPLATES=[{"BACKEND": "django.template.backends.django.DjangoTemplates"}],
)
django.setup()


def render(tag):
    return Template("{% load fang %}" + tag).render(Context())


class Tests(unittest.TestCase):
    def test_tags(self):
        self.assertEqual(
            render('{% fang_assets "main" %}'),
            '<link rel="stylesheet" href="/static/assets/main-a07e4411.css">\n'
            '<script type="module" src="/static/assets/main-3f9a1c02.js"></script>',
        )

    def test_preload_and_base(self):
        with override_settings(FANG_BASE="/"):
            html = render('{% fang_assets "main" preload=True %}')
        self.assertIn('<link rel="modulepreload" href="/assets/main.notes-5d.js">', html)
        self.assertIn('<link rel="preload" as="style" href="/assets/main.notes-6e.css">', html)

    def test_escapes(self):
        self.assertIn('src="/static/assets/&quot;&lt;&amp;.js"', render('{% fang_assets "odd" %}'))

    def test_unknown(self):
        with self.assertRaisesRegex(LookupError, "'x'.*main, odd"):
            render('{% fang_assets "x" %}')

    def test_reads_a_new_build(self):
        with tempfile.TemporaryDirectory() as work:
            path = os.path.join(work, "manifest.json")
            shutil.copy(os.path.join(DATA, "manifest.json"), path)
            with override_settings(FANG_DIST=work):
                render('{% fang_assets "main" %}')
                with open(path, "w") as file:
                    json.dump({"main": {"js": "assets/new.js", "css": [], "preload": []}}, file)
                os.utime(path, ns=(1, 1))
                self.assertIn("new.js", render('{% fang_assets "main" %}'))


if __name__ == "__main__":
    unittest.main()
