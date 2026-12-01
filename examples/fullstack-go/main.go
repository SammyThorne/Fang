// The notes API and the built web app.
package main

import (
	"cmp"
	"context"
	"log"
	"net/http"
	"os"
	"slices"
	"strings"
	"sync"

	fang "github.com/SammyThorne/Fang/integrations/fang-go"
	"github.com/danielgtaylor/huma/v2"
	"github.com/danielgtaylor/huma/v2/adapters/humago"
)

type Note struct {
	ID    int    `json:"id"`
	Title string `json:"title"`
	Body  string `json:"body"`
}

type NoteDraft struct {
	Title string `json:"title" minLength:"1" maxLength:"60"`
	Body  string `json:"body" maxLength:"10000"`
}

type notesOutput struct {
	Body []Note `nullable:"false"`
}
type noteOutput struct{ Body Note }
type byID struct {
	ID int `path:"id"`
}
type create struct{ Body NoteDraft }
type update struct {
	ID   int `path:"id"`
	Body NoteDraft
}

type app struct {
	mu    sync.Mutex
	notes map[int]Note
	last  int
}

func (d NoteDraft) note(id int) (Note, error) {
	title := strings.TrimSpace(d.Title)
	if title == "" {
		return Note{}, huma.Error422UnprocessableEntity("give the note a title")
	}
	return Note{id, title, strings.TrimSpace(d.Body)}, nil
}

var errMissing = huma.Error404NotFound("no such note")

func (a *app) list(context.Context, *struct{}) (*notesOutput, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	all := []Note{}
	for _, note := range a.notes {
		all = append(all, note)
	}
	slices.SortFunc(all, func(x, y Note) int { return cmp.Compare(x.ID, y.ID) })
	return &notesOutput{all}, nil
}

func (a *app) create(_ context.Context, in *create) (*noteOutput, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	note, err := in.Body.note(a.last + 1)
	if err != nil {
		return nil, err
	}
	a.last = note.ID
	a.notes[note.ID] = note
	return &noteOutput{note}, nil
}

func (a *app) get(_ context.Context, in *byID) (*noteOutput, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	note, ok := a.notes[in.ID]
	if !ok {
		return nil, errMissing
	}
	return &noteOutput{note}, nil
}

func (a *app) update(_ context.Context, in *update) (*noteOutput, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if _, ok := a.notes[in.ID]; !ok {
		return nil, errMissing
	}
	note, err := in.Body.note(in.ID)
	if err != nil {
		return nil, err
	}
	a.notes[in.ID] = note
	return &noteOutput{note}, nil
}

func (a *app) delete(_ context.Context, in *byID) (*struct{}, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if _, ok := a.notes[in.ID]; !ok {
		return nil, errMissing
	}
	delete(a.notes, in.ID)
	return nil, nil
}

func main() {
	a := &app{last: 2, notes: map[int]Note{
		1: {1, "Shopping", "Bread, tea, oranges"},
		2: {2, "Ideas", "A language for the browser"},
	}}
	mux := http.NewServeMux()
	config := huma.DefaultConfig("Notes", "1.0.0")
	config.CreateHooks = nil // no "$schema" in what the API gives
	api := humago.New(mux, config)
	op := func(id, method, path string, status int) huma.Operation {
		return huma.Operation{OperationID: id, Method: method, Path: path, DefaultStatus: status}
	}
	huma.Register(api, op("listNotes", "GET", "/api/notes", 200), a.list)
	huma.Register(api, op("createNote", "POST", "/api/notes", 201), a.create)
	huma.Register(api, op("getNote", "GET", "/api/notes/{id}", 200), a.get)
	huma.Register(api, op("updateNote", "PUT", "/api/notes/{id}", 200), a.update)
	huma.Register(api, op("deleteNote", "DELETE", "/api/notes/{id}", 204), a.delete)
	mux.Handle("/", fang.SPA(os.DirFS("dist")))

	address := "127.0.0.1:" + cmp.Or(os.Getenv("PORT"), "8080")
	log.Println("http://" + address)
	log.Fatal(http.ListenAndServe(address, http.NewCrossOriginProtection().Handler(mux)))
}
