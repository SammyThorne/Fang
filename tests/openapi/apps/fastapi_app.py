import datetime
import enum
import json
import uuid
from typing import Annotated, Literal, Union

from fastapi import FastAPI, Header, Query
from pydantic import BaseModel, Field


class Priority(str, enum.Enum):
    low = "low"
    very_high = "very-high"


class Link(BaseModel):
    kind: Literal["link"]
    url: str


class Picture(BaseModel):
    kind: Literal["picture"]
    url: str
    width: int = 100


class NoteDraft(BaseModel):
    title: str
    body: str = ""
    priority: Priority = Priority.low
    tags: list[str] = []


class Note(NoteDraft):
    """A saved note."""

    id: int
    created: datetime.datetime
    due: datetime.date | None = None
    owner: uuid.UUID | None = None
    attachment: Annotated[Union[Link, Picture], Field(discriminator="kind")] | None = None
    mixed: int | str = 0
    children: list["Note"] = []
    scores: dict[str, float] = {}


app = FastAPI(title="Notes", version="1.0.0")


@app.get("/api/notes")
def list_notes(
    tag: Annotated[list[str], Query()] = [],
    priority: Priority | None = None,
    limit: int = 50,
    done: bool | None = None,
    x_trace: Annotated[str | None, Header()] = None,
) -> list[Note]:
    """All notes."""


@app.post("/api/notes", status_code=201)
def create_note(draft: NoteDraft) -> Note: ...


@app.get("/api/notes/{note_id}")
def get_note(note_id: int) -> Note: ...


@app.put("/api/notes/{note_id}")
def update_note(note_id: int, draft: NoteDraft) -> Note: ...


@app.delete("/api/notes/{note_id}", status_code=204)
def delete_note(note_id: int) -> None: ...


print(json.dumps(app.openapi(), indent=2))
