import json

from apiflask import APIFlask, Schema
from apiflask.fields import Boolean, DateTime, Dict, Float, Integer, List, Nested, String
from apiflask.validators import OneOf

app = APIFlask(__name__, title="Notes", version="1.0.0")


class Author(Schema):
    name = String(required=True)


class NoteIn(Schema):
    title = String(required=True)
    body = String(load_default="")
    priority = String(validate=OneOf(["low", "high"]))


class NoteOut(Schema):
    id = Integer(required=True)
    title = String(required=True)
    created = DateTime(required=True)
    author = Nested(Author, allow_none=True)
    tags = List(String())
    scores = Dict(keys=String(), values=Float())


class Search(Schema):
    q = String()
    done = Boolean(load_default=False)


@app.get("/api/notes")
@app.input(Search, location="query")
@app.output(NoteOut(many=True))
def list_notes(query_data):
    """All notes"""


@app.post("/api/notes")
@app.input(NoteIn)
@app.output(NoteOut, status_code=201)
def create_note(json_data): ...


@app.get("/api/notes/<int:note_id>")
@app.output(NoteOut)
def get_note(note_id): ...


@app.delete("/api/notes/<int:note_id>")
@app.output({}, status_code=204)
def delete_note(note_id): ...


with app.app_context():
    print(json.dumps(app.spec, indent=2, default=str))
