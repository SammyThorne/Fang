"""`django_apps.py ninja` or `django_apps.py drf`."""
import json
import sys

from django.conf import settings

settings.configure(
    DEBUG=True,
    SECRET_KEY="only-for-the-document",
    ROOT_URLCONF=__name__,
    INSTALLED_APPS=["django.contrib.contenttypes", "django.contrib.auth", "rest_framework", "drf_spectacular"],
    DATABASES={"default": {"ENGINE": "django.db.backends.sqlite3", "NAME": ":memory:"}},
    REST_FRAMEWORK={"DEFAULT_SCHEMA_CLASS": "drf_spectacular.openapi.AutoSchema"},
    SPECTACULAR_SETTINGS={"TITLE": "Notes", "VERSION": "1.0.0"},
    USE_TZ=True,
)

import django

django.setup()

import datetime
import enum

from django.urls import include, path
from ninja import NinjaAPI, Schema
from rest_framework import routers, serializers, viewsets


class Priority(str, enum.Enum):
    low = "low"
    high = "high"


class NoteIn(Schema):
    title: str
    body: str = ""
    priority: Priority = Priority.low


class NoteOut(NoteIn):
    id: int
    created: datetime.datetime
    parent: int | None = None


api = NinjaAPI(title="Notes", version="1.0.0", urls_namespace="notes")


@api.get("/notes", response=list[NoteOut])
def list_notes(request, q: str = "", priority: Priority | None = None): ...


@api.post("/notes", response={201: NoteOut})
def create_note(request, payload: NoteIn): ...


@api.get("/notes/{note_id}", response=NoteOut)
def get_note(request, note_id: int): ...


@api.delete("/notes/{note_id}", response={204: None})
def delete_note(request, note_id: int): ...


class NoteSerializer(serializers.Serializer):
    id = serializers.IntegerField(read_only=True)
    title = serializers.CharField(max_length=200)
    body = serializers.CharField(required=False, allow_blank=True)
    priority = serializers.ChoiceField(choices=["low", "high"], allow_blank=True, required=False)
    created = serializers.DateTimeField(read_only=True)
    parent = serializers.IntegerField(allow_null=True, required=False)
    tags = serializers.ListField(child=serializers.CharField(), required=False)


class NoteViewSet(viewsets.ViewSet):
    serializer_class = NoteSerializer
    lookup_value_converter = "int"

    def list(self, request): ...
    def create(self, request): ...
    def retrieve(self, request, pk=None): ...
    def update(self, request, pk=None): ...
    def destroy(self, request, pk=None): ...


router = routers.DefaultRouter()
router.register("notes", NoteViewSet, basename="note")
urlpatterns = [path("ninja/", api.urls), path("api/", include(router.urls))]

if sys.argv[1] == "ninja":
    print(json.dumps(api.get_openapi_schema(), indent=2, default=str))
else:
    from drf_spectacular.generators import SchemaGenerator

    print(json.dumps(SchemaGenerator(patterns=urlpatterns[1:]).get_schema(request=None, public=True), indent=2))
