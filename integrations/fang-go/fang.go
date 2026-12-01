// Package fang serves Fang builds: the tags of an entry, for html/template, and single-page apps.
package fang

import (
	"encoding/json"
	"fmt"
	"html/template"
	"io/fs"
	"net/http"
	"path"
	"sort"
	"strings"
)

// Dist is a build. Its functions may be called from several goroutines.
type Dist struct {
	// Base is the URL that the build is served at.
	Base    string
	entries map[string]entry
}

type entry struct {
	JS      string   `json:"js"`
	CSS     []string `json:"css"`
	Preload []string `json:"preload"`
}

// Load reads the manifest of a build: the folder that `fang build` writes, usually embedded.
func Load(dist fs.FS) (*Dist, error) {
	text, err := fs.ReadFile(dist, "manifest.json")
	if err != nil {
		return nil, err
	}
	d := &Dist{Base: "/"}
	if err := json.Unmarshal(text, &d.entries); err != nil {
		return nil, fmt.Errorf("manifest.json: %w", err)
	}
	return d, nil
}

// Assets gives the tags of an entry. Put it in a template.FuncMap:
//
//	template.FuncMap{"fang_assets": dist.Assets}
func (d *Dist) Assets(name string) (template.HTML, error) { return d.tags(name, false) }

// AssetsPreload is Assets with tags that load the files of the entry's routes ahead.
func (d *Dist) AssetsPreload(name string) (template.HTML, error) { return d.tags(name, true) }

func (d *Dist) tags(name string, preload bool) (template.HTML, error) {
	e, ok := d.entries[name]
	if !ok {
		names := make([]string, 0, len(d.entries))
		for n := range d.entries {
			names = append(names, n)
		}
		sort.Strings(names)
		return "", fmt.Errorf("no entry %q in the manifest; it has %s", name, strings.Join(names, ", "))
	}
	var tags []string
	add := func(format, file string) {
		url := strings.TrimRight(d.Base, "/") + "/" + file
		tags = append(tags, fmt.Sprintf(format, template.HTMLEscapeString(url)))
	}
	for _, css := range e.CSS {
		add(`<link rel="stylesheet" href="%s">`, css)
	}
	if preload {
		for _, file := range e.Preload {
			if strings.HasSuffix(file, ".css") {
				add(`<link rel="preload" as="style" href="%s">`, file)
			} else {
				add(`<link rel="modulepreload" href="%s">`, file)
			}
		}
	}
	add(`<script type="module" src="%s"></script>`, e.JS)
	return template.HTML(strings.Join(tags, "\n")), nil
}

// SPA serves a build's files, and index.html for other paths, so that the app's router can handle
// them. A file missing from /assets/ is a 404. Register the API's own paths beside it.
func SPA(dist fs.FS) http.Handler {
	files := http.FileServer(http.FS(dist))
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodGet && r.Method != http.MethodHead {
			w.Header().Set("Allow", "GET, HEAD")
			http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
			return
		}
		name := strings.TrimPrefix(path.Clean("/"+r.URL.Path), "/")
		info, err := fs.Stat(dist, name)
		found := err == nil && !info.IsDir() && name != "index.html"
		if strings.HasPrefix(name, "assets/") {
			if !found {
				http.NotFound(w, r)
				return
			}
			w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
		}
		if page := path.Join(name, "index.html"); !found && name != "" {
			// A prerendered page.
			if info, err := fs.Stat(dist, page); err == nil && !info.IsDir() {
				w.Header().Set("Cache-Control", "no-cache")
				serve(w, r, dist, page)
				return
			}
			// The page for the other addresses, when `/` is prerendered.
			if _, err := fs.Stat(dist, "app.html"); err == nil {
				w.Header().Set("Cache-Control", "no-cache")
				serve(w, r, dist, "app.html")
				return
			}
		}
		if !found {
			// The file server answers `/` with index.html.
			w.Header().Set("Cache-Control", "no-cache")
			r = r.Clone(r.Context())
			r.URL.Path = "/"
		}
		files.ServeHTTP(w, r)
	})
}

// serve answers with a file whatever the address is: http.ServeFileFS refuses some.
func serve(w http.ResponseWriter, r *http.Request, dist fs.FS, name string) {
	r = r.Clone(r.Context())
	r.URL.Path = "/"
	http.ServeFileFS(w, r, dist, name)
}
