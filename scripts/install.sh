#!/bin/sh
# Installs the Fang compiler:
#
#   curl -fsSL https://github.com/SammyThorne/Fang/releases/latest/download/install.sh | sh
#
# FANG_VERSION   a version, such as 1.0.0 (the newest if not set)
# FANG_BIN       the folder for the `fang` command (default ~/.local/bin)
# FANG_RELEASES  where the releases are
set -eu

main() {
    releases=${FANG_RELEASES:-https://github.com/SammyThorne/Fang/releases}
    bin=${FANG_BIN:-$HOME/.local/bin}
    case "$(uname -s)-$(uname -m)" in
        Linux-x86_64) archive=fang-x86_64-linux.tar.gz ;;
        *) fail "there is no binary for $(uname -s) on $(uname -m) yet. docs/building.md says how to build Fang" ;;
    esac
    if [ -n "${FANG_VERSION:-}" ]; then
        from=$releases/download/v${FANG_VERSION#v}
    else
        from=$releases/latest/download
    fi
    for tool in curl tar sha256sum; do
        command -v "$tool" >/dev/null || fail "$tool is needed"
    done

    temp=$(mktemp -d)
    trap 'rm -rf "$temp"' EXIT
    curl -fsSL "$from/$archive" -o "$temp/$archive" || fail "could not download $from/$archive"
    curl -fsSL "$from/$archive.sha256" -o "$temp/$archive.sha256" || fail "could not download $from/$archive.sha256"
    (cd "$temp" && sha256sum -c "$archive.sha256" >/dev/null 2>&1) || fail "the download is damaged: its checksum differs"
    tar -xzf "$temp/$archive" -C "$temp"
    mkdir -p "$bin"
    # Moved into place, so that a running `fang` is not written over.
    cp "$temp/fang" "$bin/.fang.new"
    chmod 755 "$bin/.fang.new"
    mv "$bin/.fang.new" "$bin/fang"
    echo "installed $("$bin/fang" --version) as $bin/fang"
    case ":$PATH:" in
        *":$bin:"*) ;;
        *) echo "add $bin to your PATH to run it as \`fang\`" ;;
    esac
    node=$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)
    [ "$node" -ge 20 ] || echo "Node.js 20 or newer is needed to run, test and build programs"
}

fail() {
    echo "install: $1" >&2
    exit 1
}

# At the end, so that a script that arrives in part does nothing.
main
