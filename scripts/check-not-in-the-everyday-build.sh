#!/usr/bin/env bash
# check-not-in-the-everyday-build.sh <package> <crate> <feature>
#
# Fails when a build of the whole workspace would hold <package>, which stands behind <feature> of our <crate>.
# Such a package brings many crates of its own and turns features on in others that fwd uses, so only a build
# that asks for the feature may compile it. One dependency that is not optional, or the feature among the
# defaults, lets it into every build, and nothing else would show it but the time a build takes.
#
# `cargo tree -i` names the packages of a build that lead to another. Where that other is not in the build it ends
# with an error, as it does for any other fault, so what the error says is looked at. The package is asked for once
# with the feature as well, or a name that fits nothing would pass here for good.
set -euo pipefail
[ $# -eq 3 ] || {
    echo "usage: $0 <package> <crate> <feature>" >&2
    exit 2
}
package=$1 crate=$2 feature=$3
cd "$(dirname "$0")/.."
tree() { cargo tree --locked --target all "$@" -i "$package" 2>&1; }

with=$(tree -p "$crate" --features "$feature") || {
    printf '%s\n' "$with"
    echo "cargo does not find $package in $crate with its feature $feature, so nothing is shown by its not finding it elsewhere" >&2
    exit 1
}
if without=$(tree --workspace); then
    printf '%s\n' "$without"
    echo "a build of the whole workspace holds $package; a feature or a dependency lets it in" >&2
    exit 1
fi
grep -qF "package ID specification \`$package\` did not match any packages" <<<"$without" || {
    printf '%s\n' "$without"
    echo "cargo could not say whether a build of the whole workspace holds $package" >&2
    exit 1
}
