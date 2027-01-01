#!/bin/sh
# Compares the public API of every crate that decision 0031 names with that of
# another commit: scripts/check_api.sh <commit>
set -eu
cd "$(dirname "$0")/.."
before=$1

version() {
    sed -n '/^\[workspace.package\]/,/^version/s/^version = "\(.*\)"$/\1/p'
}

packages=""
for manifest in $(git ls-tree -r --name-only "$before" -- crates plugins | grep '^[^/]*/[^/]*/Cargo.toml$'); do
    name=$(git show "$before:$manifest" | sed -n 's/^name = "\(.*\)"$/\1/p' | head -n 1)
    case "$name" in
        revontulet-engine | revontulet-demux | revontulet-vulkan) continue ;;
    esac
    if [ -f "$manifest" ] && grep -q "^name = \"$name\"$" "$manifest"; then
        packages="$packages --package $name"
    elif [ "$(git show "$before:Cargo.toml" | version)" = "$(version <Cargo.toml)" ]; then
        echo "$name is gone, which needs a new version" >&2
        exit 1
    fi
done
if [ -z "$packages" ]; then
    echo "found no crates in $before" >&2
    exit 1
fi

# The names have no spaces.
# shellcheck disable=SC2086
exec cargo semver-checks $packages --baseline-rev "$before"
