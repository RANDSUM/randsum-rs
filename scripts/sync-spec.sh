#!/usr/bin/env bash
# Copies the RDN spec, its conformance vectors, claim suite and lexicon from
# the published @randsum/notation-spec package into spec/.
#
#   scripts/sync-spec.sh            # the package CI pins (NOTATION_SPEC in .github/workflows/ci.yml)
#   scripts/sync-spec.sh 0.6.0      # another package version
#
# The spec version is the crate's (spec_version! in src/lib.rs).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pin="$(sed -n 's/^  NOTATION_SPEC: *"\{0,1\}\([0-9][^"]*\)"\{0,1\}$/\1/p' "$root/.github/workflows/ci.yml")"
version="$(sed -n '/^macro_rules! spec_version/,/^}/s/^ *"\([0-9][^"]*\)"$/\1/p' "$root/src/lib.rs")"
package="${1:-$pin}"
if [[ -z "$package" || -z "$version" ]]; then
  echo "could not read the package pin from ci.yml or the spec version from src/lib.rs" >&2
  exit 1
fi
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
# From RDN 1.0.0 the claims span the core and RDN Conformance, and the
# Implementer's Guide stands beside them.
for doc in conformance guide; do
  if [[ -f "$from/spec/$doc/v$version.md" ]]; then
    mkdir -p "$root/spec/$doc"
    cp "$from/spec/$doc/v$version.md" "$root/spec/$doc/"
  fi
done
echo "@randsum/notation-spec@$package (RDN $version)" > "$root/spec/SOURCE"
echo "spec/ now matches $(cat "$root/spec/SOURCE"); run cargo test"
