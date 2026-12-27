#!/usr/bin/env bash
# Moves the versions a new user gets from the CLI to the newest published ones:
#   - the engine `orcher dev start` and `orcher server start` run by default
#   - the SDKs the `orcher new` projects depend on
#
# Edits the files in place and prints one line per version it moved, so no
# output means that everything is current. It only ever moves a version
# forward. Needs curl, jq and GNU sort; run it from the repository's root.

set -euo pipefail

engine_file=src/local_engine.rs
python_file=src/templates/python/requirements.txt
typescript_file=src/templates/typescript/package.json
rust_file=src/templates/rust/Cargo.toml.tmpl

get() { curl -fsS --retry 3 -A "orcher-cli-ci" "$@"; }

# The newest X.Y.Z on stdin: pre-releases are left out.
newest() { { grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' || true; } | sort -V | tail -1; }

# move NAME CURRENT LATEST: whether LATEST is newer; fails when either is missing.
move() {
  if [ -z "$2" ] || [ -z "$3" ]; then
    echo "::error::could not read the $1 versions (current '$2', latest '$3')" >&2
    exit 1
  fi
  [ "$2" != "$3" ] && [ "$(printf '%s\n%s\n' "$2" "$3" | sort -V | tail -1)" = "$3" ]
}

# The projects' requirements take a new patch by themselves, so only a new minor
# needs a change here.
minor() { cut -d. -f1,2 <<<"$1"; }

token=$(get "https://ghcr.io/token?scope=repository:orcher-io/orcher:pull" | jq -r .token)
engine=$(get -H "Authorization: Bearer $token" \
  "https://ghcr.io/v2/orcher-io/orcher/tags/list?n=10000" | jq -r '.tags[]' | newest)
python=$(get https://pypi.org/pypi/orcher-sdk/json |
  jq -r '.releases | to_entries[] | select(any(.value[]; .yanked | not)) | .key' | newest)
typescript=$(get https://registry.npmjs.org/@orcher%2fsdk | jq -r '."dist-tags".latest' | newest)
rust=$(get https://crates.io/api/v1/crates/orcher-sdk |
  jq -r '.versions[] | select(.yanked | not) | .num' | newest)

current=$(sed -n 's/^pub const DEFAULT_ENGINE_VERSION: &str = "\(.*\)";/\1/p' "$engine_file")
if move engine "$current" "$engine"; then
  sed -i "s/^\(pub const DEFAULT_ENGINE_VERSION: &str = \"\).*\";/\1$engine\";/" "$engine_file"
  echo "engine $current -> $engine"
fi
# On its own, so a README that fell behind is put right too.
default=$(sed -n 's/^pub const DEFAULT_ENGINE_VERSION: &str = "\(.*\)";/\1/p' "$engine_file")
sed -i "s/\`--engine-version\` (default \`[0-9.]*\`)/\`--engine-version\` (default \`$default\`)/" README.md

current=$(sed -n 's/^orcher-sdk>=\([0-9.]*\),.*/\1/p' "$python_file")
if move "Python SDK" "$(minor "$current")" "$(minor "$python")"; then
  IFS=. read -r major min _ <<<"$python"
  below="$major.$((min + 1))"
  [ "$major" = 0 ] || below=$((major + 1))
  sed -i "s/^orcher-sdk>=.*/orcher-sdk>=$python,<$below/" "$python_file"
  echo "Python SDK $current -> $python"
fi

current=$(jq -r '.dependencies["@orcher/sdk"]' "$typescript_file" | tr -d '^')
if move "TypeScript SDK" "$(minor "$current")" "$(minor "$typescript")"; then
  sed -i "s#\(\"@orcher/sdk\": \"^\)[^\"]*#\1$typescript#" "$typescript_file"
  echo "TypeScript SDK $current -> $typescript"
fi

current=$(sed -n 's/^orcher-sdk = "\(.*\)"/\1/p' "$rust_file")
if move "Rust SDK" "$current" "$(minor "$rust")"; then
  sed -i "s/^orcher-sdk = .*/orcher-sdk = \"$(minor "$rust")\"/" "$rust_file"
  echo "Rust SDK $current -> $(minor "$rust")"
fi
