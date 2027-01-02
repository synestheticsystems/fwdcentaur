#!/usr/bin/env bash
# Fails when a build of the whole workspace would hold the vector database, which stands behind the feature
# `edge` of crates/fwd-search-edge: it brings more than 150 crates, and turns features on in others that fwd uses.
#
# `cargo tree -i` names the packages of a build that lead to another. Where that other is not in the build it ends
# with an error, as it does for any other fault, so what the error says is looked at. The database's name is asked
# for once with the feature as well, or a name that fits nothing would pass here for good.
set -euo pipefail
cd "$(dirname "$0")/.."
database=qdrant-edge
tree() { cargo tree --locked --target all "$@" -i "$database" 2>&1; }

with=$(tree -p fwd-search-edge --features edge) || {
    printf '%s\n' "$with"
    echo "cargo does not find $database in crates/fwd-search-edge with its feature, so nothing is shown by its not finding it elsewhere" >&2
    exit 1
}
if without=$(tree --workspace); then
    printf '%s\n' "$without"
    echo "a build of the whole workspace holds the vector database; a feature or a dependency lets it in" >&2
    exit 1
fi
grep -qF "package ID specification \`$database\` did not match any packages" <<<"$without" || {
    printf '%s\n' "$without"
    echo "cargo could not say whether a build of the whole workspace holds $database" >&2
    exit 1
}
