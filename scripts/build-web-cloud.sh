#!/usr/bin/env bash
# Build the web app the cloud server serves at `/` (crates/fwd-web with its `cloud` feature): the page
# a person signs in to, with the pairing page and the form for a new project. It is not the page the
# daemon embeds (scripts/build-web.sh) nor the wallboard (scripts/build-wallboard.sh). The bundle goes
# to the `dist` directory beside its build, which the script prints; the server serves it from the
# directory FWD_WEB_DIST names. It names none of its builder's directories (scripts/builder_paths.sh).
# Extra arguments go to trunk. Needs trunk and the wasm32 target.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
if ! command -v trunk >/dev/null; then
    echo "trunk is not installed: cargo install trunk --version 0.21.14 --locked" >&2
    exit 1
fi
source "$repo/scripts/builder_paths.sh"
remap_builder_paths
cd "$repo/crates/fwd-web"
# A target directory of its own: trunk copies every wasm-bindgen module it finds in the target
# directory into the page it builds, so a shared one would carry another build's modules. They are
# deleted first for the same reason: wasm-bindgen leaves an earlier build's there.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/crates/fwd-web/target}/cloud"
rm -rf "$CARGO_TARGET_DIR/wasm-bindgen"
dist="$CARGO_TARGET_DIR/dist"
# The server lets a browser keep these files, so a file's name changes with its content.
NO_COLOR=true trunk build index.html --release=true --locked=true --filehash=true --features cloud --dist "$dist" "$@"
refuse_builder_paths "$dist"
printf 'built the cloud web app in %s\n' "$dist"
