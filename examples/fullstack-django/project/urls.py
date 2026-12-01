from django.urls import path, re_path
from django.views.decorators.csrf import ensure_csrf_cookie
from django.views.generic import TemplateView
from notes.api import api

urlpatterns = [
    path("api/", api.urls),
    re_path(r"^(?!api/|assets/).*$", ensure_csrf_cookie(TemplateView.as_view(template_name="index.html"))),
]
