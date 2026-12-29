#!/usr/bin/env bash
# Build the hosted wallboard: crates/fwd-web with its `cloud` and `wallboard` features, from
# wallboard-cloud.html, into deploy/wallboard-cloud/dist, which the hosted server serves under
# /wallboard/: the page, its WebAssembly and JavaScript modules, the sounds, the presentation settings
# (deploy/wallboard-cloud/wallboard-config.json), LICENSE.txt and NOTICE.txt. The page pairs with the server for its
# project, so the bundle names none, and it names none of its builder's directories
# (scripts/builder_paths.sh). It writes nothing in deploy/wallboard, whose bundle
# scripts/build-wallboard.sh builds for the launcher. Extra arguments go to trunk. Needs git, python3,
# trunk and the wasm32 target.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
bundle="$repo/deploy/wallboard-cloud"
if ! command -v trunk >/dev/null; then
    echo "trunk is not installed: cargo install trunk --version 0.21.14 --locked" >&2
    exit 1
fi
source "$repo/scripts/builder_paths.sh"
remap_builder_paths

# The two modules the runtime imports that a build writes, as scripts/build-wallboard.sh writes them:
# the settings contract as JavaScript, and what this build is.
python3 - "$repo/deploy/wallboard/wallboard-contract.json" "$repo/crates/fwd-web/src/wallboard/wallboard-contract.mjs" <<'PY'
import json
from pathlib import Path
import sys

contract = json.loads(Path(sys.argv[1]).read_text())
Path(sys.argv[2]).write_text('// Generated from deploy/wallboard/wallboard-contract.json by scripts/build-wallboard.sh.\n'
                             f'export const contract = {json.dumps(contract)};\n')
PY
python3 "$repo/scripts/wallboard_identity.py" identify "$repo" >/dev/null

cd "$repo/crates/fwd-web"
# A target directory of its own, emptied of wasm-bindgen's earlier modules, for the reason
# scripts/build-wallboard.sh gives: trunk copies every module it finds there into the page.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/crates/fwd-web/target}/wallboard-cloud"
rm -rf "$CARGO_TARGET_DIR/wasm-bindgen"
# The server lets a browser keep these files, so the name of a file that trunk writes changes with its
# content.
NO_COLOR=true trunk build wallboard-cloud.html --release=true --locked=true --filehash=true --public-url /wallboard/ \
    --dist "$CARGO_TARGET_DIR/dist" "$@"
# The bundle is put together where trunk built the page, and takes the last one's place once it is
# whole: a build that fails leaves the last bundle as it was.
built="$CARGO_TARGET_DIR/dist"
cp -R "$repo/deploy/wallboard/sounds" "$built/"
# wasm-bindgen copies only the modules Rust imports; the modules they import, and SunCalc's license,
# go beside them.
for module in "$built"/snippets/fwd-web-*/src/wallboard/wallboard-runtime.mjs; do
    cp src/wallboard/*.mjs src/wallboard/LICENSE-suncalc.txt src/wallboard/SUNCALC.md "$(dirname "$module")/"
done
cp "$bundle/wallboard-config.json" "$built/wallboard-config.json"
cp "$repo/LICENSE" "$built/LICENSE.txt"
python3 "$repo/scripts/wallboard_notices.py" "$repo" "$built/NOTICE.txt" hosted
refuse_builder_paths "$built"
rm -rf "$bundle/dist"
cp -R "$built" "$bundle/dist"
printf 'built the hosted wallboard bundle in %s\n' "$bundle/dist"
