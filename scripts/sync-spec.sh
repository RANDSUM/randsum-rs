#!/usr/bin/env bash
# Copies the RDN spec, its conformance vectors and its claim suite from the
# specification repository into spec/, and records the commit they came from.
#
#   scripts/sync-spec.sh            # from main
#   scripts/sync-spec.sh <ref>      # from a branch, tag or commit
set -euo pipefail

repo="${RDN_SPEC_REPO:-RANDSUM/notation-spec}"
ref="${1:-main}"
version="0.10.0"
root="$(cd "$(dirname "$0")/.." && pwd)"

fetch() { # <path in the spec repo> <path here>
  gh api -H "Accept: application/vnd.github.raw" "repos/$repo/contents/$1?ref=$ref" > "$root/$2.tmp"
  mv "$root/$2.tmp" "$root/$2"
}

mkdir -p "$root/spec/vectors" "$root/spec/claims"
fetch "spec/v$version.md" "spec/v$version.md"
fetch "spec/LICENSE.md" "spec/LICENSE.md"
fetch "vectors/v$version.json" "spec/vectors/v$version.json"
fetch "claims/v$version.json" "spec/claims/v$version.json"
gh api "repos/$repo/commits/$ref" --jq '.sha' | sed "s|^|$repo@|" > "$root/spec/SOURCE"
echo "spec/ now matches $(cat "$root/spec/SOURCE"); run cargo test"
