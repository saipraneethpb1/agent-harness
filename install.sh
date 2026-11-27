#!/usr/bin/env sh
set -eu

INSTALL_DIR="${OPGYRE_INSTALL_DIR:-$HOME/.local/bin}"
BIN_NAME="opgyre"
REPO_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"

info() { printf '\033[1;36m[opgyre]\033[0m %s\n' "$1"; }
err() { printf '\033[1;31m[opgyre]\033[0m %s\n' "$1" >&2; exit 1; }

mkdir -p "$INSTALL_DIR"

if [ -f "$REPO_DIR/Cargo.toml" ]; then
    command -v cargo >/dev/null 2>&1 || err "cargo is required to build from source (https://rustup.rs)"
    info "Building opgyre (release)..."
    (cd "$REPO_DIR" && cargo build --release --quiet)
    cp "$REPO_DIR/target/release/$BIN_NAME" "$INSTALL_DIR/.$BIN_NAME.tmp"
    chmod +x "$INSTALL_DIR/.$BIN_NAME.tmp"
    mv -f "$INSTALL_DIR/.$BIN_NAME.tmp" "$INSTALL_DIR/$BIN_NAME"
else
    REPO_URL="${OPGYRE_REPO_URL:-https://github.com/saipraneethpb1/opgyre.git}"
    command -v cargo >/dev/null 2>&1 || err "cargo is required (https://rustup.rs)"
    info "Installing opgyre via cargo from $REPO_URL..."
    cargo install --git "$REPO_URL" --root "${INSTALL_DIR%/bin}" --force
fi

info "Installed $BIN_NAME to $INSTALL_DIR/$BIN_NAME"

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
        printf '\nAdd %s to your PATH:\n  export PATH="%s:$PATH"\n\n' "$INSTALL_DIR" "$INSTALL_DIR"
        ;;
esac

info "Detecting local agents..."
"$INSTALL_DIR/$BIN_NAME" agents || true
