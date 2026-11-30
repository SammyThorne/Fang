import json
import os
import shutil
import tempfile
import unittest

from fang_flask import Fang
from flask import Flask, render_template_string

DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "testdata")


class Tests(unittest.TestCase):
    def render(self, template, **config):
        app = Flask(__name__)
        app.config.update({"FANG_DIST": DATA, **config})
        Fang(app)
        with app.app_context():
            return render_template_string(template)

    def test_tags(self):
        self.assertEqual(
            self.render("{{ fang_assets('main') }}"),
            '<link rel="stylesheet" href="/assets/main-a07e4411.css">\n'
            '<script type="module" src="/assets/main-3f9a1c02.js"></script>',
        )

    def test_preload_and_base(self):
        html = self.render("{{ fang_assets('main', preload=True) }}", FANG_BASE="/static")
        self.assertIn('<link rel="modulepreload" href="/static/assets/main.notes-5d.js">', html)
        self.assertIn('<link rel="preload" as="style" href="/static/assets/main.notes-6e.css">', html)

    def test_escapes(self):
        self.assertIn('src="/assets/&#34;&lt;&amp;.js"', self.render("{{ fang_assets('odd') }}"))

    def test_unknown(self):
        with self.assertRaisesRegex(LookupError, "'x'.*main, odd"):
            self.render("{{ fang_assets('x') }}")

    def test_reads_a_new_build(self):
        with tempfile.TemporaryDirectory() as work:
            shutil.copy(os.path.join(DATA, "manifest.json"), work)
            app = Flask(__name__)
            app.config["FANG_DIST"] = work
            Fang(app)
            with app.app_context():
                render_template_string("{{ fang_assets('main') }}")
                path = os.path.join(work, "manifest.json")
                with open(path, "w") as file:
                    json.dump({"main": {"js": "assets/new.js", "css": [], "preload": []}}, file)
                os.utime(path, ns=(1, 1))
                self.assertIn("new.js", render_template_string("{{ fang_assets('main') }}"))


if __name__ == "__main__":
    unittest.main()
