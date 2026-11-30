#!/bin/sh
# Prepare the Zed extension for "install dev extension" from this checkout. Zed builds the grammar
# by cloning Viper's repository at a fixed commit; that repository is private, so this copies the
# extension to a directory of its own (the second argument, or ~/.local/share/fang-zed) with the
# grammar pointed at a local checkout of Viper (the first argument, or ../new_language).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
viper=$(cd "${1:-$here/../../../new_language}" && pwd)
dest=${2:-"$HOME/.local/share/fang-zed"}

mkdir -p "$dest"
cp -R "$here/languages" "$here/src" "$here/Cargo.toml" "$here/Cargo.lock" "$dest/"
sed -e '/^\[grammars/,/^$/s|^repository = .*|repository = "file://'"$viper"'"|' "$here/extension.toml" > "$dest/extension.toml"
echo "Prepared $dest."
echo "In Zed: run \"zed: install dev extension\", and choose that directory."
