#!/bin/sh
# Make the documents in this folder again, from the apps in apps/. The versions are pinned there.
#   tests/openapi/refresh.sh <work folder> [viper]
# The work folder gets a Python environment, Node packages and a Go module. Needs python3 with
# venv, npm and go; without one of them, its documents stay as they are.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=${1:?usage: refresh.sh <work folder> [viper]}
viper=${2:-viper}
mkdir -p "$work" && cd "$work"
write() { cat > "$here/$1.json.new" && mv "$here/$1.json.new" "$here/$1.json"; echo "wrote $1.json"; }
make() { name=$1; shift; "$@" > "$work/$name.json" && write "$name" < "$work/$name.json"; }

command -v "$viper" > /dev/null && make viper "$viper" run "$here/apps/notes.vi"
[ -x py/bin/python ] || { python3 -m venv py && py/bin/pip install -q -r "$here/apps/requirements.txt"; }
make fastapi py/bin/python "$here/apps/fastapi_app.py"
make ninja py/bin/python "$here/apps/django_apps.py" ninja
make drf py/bin/python "$here/apps/django_apps.py" drf
make apiflask py/bin/python "$here/apps/apiflask_app.py"
mkdir -p node && cp "$here/apps/package.json" "$here/apps/fastify_app.mjs" node/
(cd node && npm install -s --ignore-scripts)
make fastify node node/fastify_app.mjs
if command -v go > /dev/null; then
  mkdir -p go && cp "$here/apps/huma_app.go" go/main.go && cp "$here/apps/go.mod.txt" go/go.mod
  (cd go && go mod tidy 2> /dev/null && go build -o huma_app .)
  make huma go/huma_app
fi
