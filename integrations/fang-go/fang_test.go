package fang

import (
	"html/template"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
)

var data = os.DirFS("../testdata")

func load(t *testing.T) *Dist {
	t.Helper()
	d, err := Load(data)
	if err != nil {
		t.Fatal(err)
	}
	return d
}

func TestAssets(t *testing.T) {
	d := load(t)
	page := template.Must(template.New("").Funcs(template.FuncMap{"fang_assets": d.Assets}).Parse(`{{ fang_assets "main" }}`))
	var out strings.Builder
	if err := page.Execute(&out, nil); err != nil {
		t.Fatal(err)
	}
	want := "<link rel=\"stylesheet\" href=\"/assets/main-a07e4411.css\">\n" +
		"<script type=\"module\" src=\"/assets/main-3f9a1c02.js\"></script>"
	if out.String() != want {
		t.Fatalf("got %s", out.String())
	}
}

func TestPreloadBaseAndEscapes(t *testing.T) {
	d := load(t)
	d.Base = "/static"
	tags, _ := d.AssetsPreload("main")
	for _, want := range []string{
		`<link rel="modulepreload" href="/static/assets/main.notes-5d.js">`,
		`<link rel="preload" as="style" href="/static/assets/main.notes-6e.css">`,
	} {
		if !strings.Contains(string(tags), want) {
			t.Errorf("no %s in %s", want, tags)
		}
	}
	odd, _ := d.Assets("odd")
	if !strings.Contains(string(odd), `src="/static/assets/&#34;&lt;&amp;.js"`) {
		t.Errorf("not escaped: %s", odd)
	}
}

func TestUnknown(t *testing.T) {
	_, err := load(t).Assets("x")
	if err == nil || !strings.Contains(err.Error(), "main, odd") {
		t.Fatal(err)
	}
}

func TestSPA(t *testing.T) {
	handler := SPA(data)
	for _, c := range []struct {
		method, path string
		status       int
		body, cache  string
	}{
		{"GET", "/", 200, "shell", "no-cache"},
		{"GET", "/index.html", 200, "shell", "no-cache"},
		{"GET", "/notes/7", 200, "shell", "no-cache"},
		{"GET", "/assets", 200, "shell", "no-cache"},
		{"GET", "/assets/main-3f9a1c02.js", 200, "main();", "public, max-age=31536000, immutable"},
		{"GET", "/assets/main-old.js", 404, "not found", ""},
		{"GET", "/../../etc/passwd", 200, "shell", "no-cache"},
		{"POST", "/", 405, "", ""},
	} {
		w := httptest.NewRecorder()
		r := httptest.NewRequest(c.method, "http://x/", nil)
		r.URL.Path = c.path
		handler.ServeHTTP(w, r)
		if w.Code != c.status || !strings.Contains(w.Body.String(), c.body) || w.Header().Get("Cache-Control") != c.cache {
			t.Errorf("%s %s: %d %q %q", c.method, c.path, w.Code, w.Body, w.Header().Get("Cache-Control"))
		}
	}
}
