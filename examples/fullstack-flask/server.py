"""The notes API and the built web app."""
import itertools
import os
import secrets
import threading

from apiflask import APIFlask, Schema, abort
from apiflask.fields import Integer, String
from apiflask.validators import Length
from flask import request
from flask_wtf.csrf import CSRFProtect, generate_csrf
from marshmallow import pre_load
from werkzeug.exceptions import NotFound

app = APIFlask(__name__, title="Notes", version="1.0.0", static_folder="dist", static_url_path="")
app.config["SECRET_KEY"] = os.environ.get("SECRET_KEY") or secrets.token_hex()
CSRFProtect(app)


class NoteDraft(Schema):
    title = String(required=True, validate=Length(1, 60))
    body = String(required=True, validate=Length(max=10000))

    @pre_load
    def strip(self, data, **_):
        return {k: v.strip() if isinstance(v, str) else v for k, v in data.items()}


class Note(Schema):
    id = Integer(required=True)
    title = String(required=True)
    body = String(required=True)


lock = threading.Lock()
ids = itertools.count(3)
notes = {
    1: {"id": 1, "title": "Shopping", "body": "Bread, tea, oranges"},
    2: {"id": 2, "title": "Ideas", "body": "A language for the browser"},
}


def found(note_id):
    if note_id not in notes:
        abort(404, "no such note")
    return notes[note_id]


@app.get("/api/notes")
@app.output(Note(many=True))
@app.doc(operation_id="listNotes")
def list_notes():
    return list(notes.values())


@app.post("/api/notes")
@app.input(NoteDraft)
@app.output(Note, status_code=201)
@app.doc(operation_id="createNote")
def create_note(json_data):
    note = {"id": next(ids), **json_data}
    notes[note["id"]] = note
    return note


@app.get("/api/notes/<int:id>")
@app.output(Note)
@app.doc(operation_id="getNote")
def get_note(id):
    return found(id)


@app.put("/api/notes/<int:id>")
@app.input(NoteDraft)
@app.output(Note)
@app.doc(operation_id="updateNote")
def update_note(id, json_data):
    with lock:
        found(id).update(json_data)
        return notes[id]


@app.delete("/api/notes/<int:id>")
@app.output({}, status_code=204)
@app.doc(operation_id="deleteNote")
def delete_note(id):
    with lock:
        found(id)
        del notes[id]
    return ""


@app.after_request
def csrf_cookie(response):
    if request.method == "GET" and not request.path.startswith("/assets/"):
        response.set_cookie("csrf_token", generate_csrf(), samesite="Lax")
    return response


@app.errorhandler(404)
def page(error):
    if request.path.startswith(("/api/", "/assets/")):
        return {"message": str(error)}, 404
    # A page that the build wrote, or the page that the app makes the others in.
    try:
        return app.send_static_file(f"{request.path.strip('/')}/index.html".lstrip("/"))
    except NotFound:
        return app.send_static_file("index.html")


if __name__ == "__main__":
    app.run("127.0.0.1", int(os.environ.get("PORT", "8080")))
