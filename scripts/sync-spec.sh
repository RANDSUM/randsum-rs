#!/usr/bin/env bash
# Copies the RDN spec, its conformance vectors, claim suite and lexicon from
# the published @randsum/notation-spec package into spec/.
#
#   scripts/sync-spec.sh            # the version pinned below
#   scripts/sync-spec.sh 0.6.0      # another package version
set -euo pipefail

package="${1:-0.10.0}"
version="0.15.0"
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

(cd "$work" && npm pack --silent "@randsum/notation-spec@$package" > /dev/null && tar xzf ./*.tgz)
from="$work/package"

rm -rf "$root/spec"
mkdir -p "$root/spec/vectors" "$root/spec/claims" "$root/spec/lexicon"
cp "$from/spec/v$version.md" "$from/spec/LICENSE.md" "$root/spec/"
cp "$from/vectors/v$version.json" "$root/spec/vectors/"
cp "$from/claims/v$version.json" "$root/spec/claims/"
cp "$from/lexicon/v$version.json" "$root/spec/lexicon/"
echo "@randsum/notation-spec@$package (RDN $version)" > "$root/spec/SOURCE"
echo "spec/ now matches $(cat "$root/spec/SOURCE"); run cargo test"
