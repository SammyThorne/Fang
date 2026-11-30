package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"time"

	"github.com/danielgtaylor/huma/v2"
	"github.com/danielgtaylor/huma/v2/adapters/humago"
)

type Note struct {
	ID       int       `json:"id"`
	Title    string    `json:"title"`
	Priority string    `json:"priority" enum:"low,high"`
	Created  time.Time `json:"created"`
	Parent   *int      `json:"parent,omitempty"`
	Tags     []string  `json:"tags,omitempty"`
}

type Draft struct {
	Title string `json:"title" maxLength:"200"`
	Body  string `json:"body,omitempty"`
}

type NotesOutput struct{ Body []Note }
type NoteOutput struct{ Body Note }
type Search struct {
	Q     string `query:"q"`
	Limit int    `query:"limit" default:"50"`
}
type ByID struct {
	ID int `path:"id"`
}
type Create struct{ Body Draft }

func main() {
	api := humago.New(http.NewServeMux(), huma.DefaultConfig("Notes", "1.0.0"))
	huma.Get(api, "/api/notes", func(context.Context, *Search) (*NotesOutput, error) { return nil, nil })
	huma.Post(api, "/api/notes", func(context.Context, *Create) (*NoteOutput, error) { return nil, nil })
	huma.Get(api, "/api/notes/{id}", func(context.Context, *ByID) (*NoteOutput, error) { return nil, nil })
	huma.Delete(api, "/api/notes/{id}", func(context.Context, *ByID) (*struct{}, error) { return nil, nil })
	out, _ := json.MarshalIndent(api.OpenAPI(), "", "  ")
	fmt.Println(string(out))
}
