"""The notes API. It keeps the notes in memory."""
import itertools
import threading
from typing import Annotated

from django.views.decorators.csrf import ensure_csrf_cookie
from ninja import NinjaAPI, Schema
from ninja.decorators import decorate_view
from ninja.errors import HttpError
from pydantic import StringConstraints

api = NinjaAPI(title="Notes", version="1.0.0", csrf=True)


class NoteDraft(Schema):
    title: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=60)]
    body: Annotated[str, StringConstraints(strip_whitespace=True, max_length=10000)]


class Note(Schema):
    id: int
    title: str
    body: str


lock = threading.Lock()
ids = itertools.count(3)
notes = {
    1: Note(id=1, title="Shopping", body="Bread, tea, oranges"),
    2: Note(id=2, title="Ideas", body="A language for the browser"),
}


def found(id: int) -> Note:
    if id not in notes:
        raise HttpError(404, "no such note")
    return notes[id]


# The cookie comes with the list too, for `fang dev`, which serves the page itself.
@api.get("/notes", response=list[Note], operation_id="listNotes")
@decorate_view(ensure_csrf_cookie)
def list_notes(request):
    return list(notes.values())


@api.post("/notes", response={201: Note}, operation_id="createNote")
def create_note(request, draft: NoteDraft):
    note = Note(id=next(ids), **draft.dict())
    notes[note.id] = note
    return 201, note


@api.get("/notes/{int:id}", response=Note, operation_id="getNote")
def get_note(request, id: int):
    return found(id)


@api.put("/notes/{int:id}", response=Note, operation_id="updateNote")
def update_note(request, id: int, draft: NoteDraft):
    with lock:
        found(id)
        notes[id] = Note(id=id, **draft.dict())
        return notes[id]


@api.delete("/notes/{int:id}", response={204: None}, operation_id="deleteNote")
def delete_note(request, id: int):
    with lock:
        found(id)
        del notes[id]
    return 204, None
