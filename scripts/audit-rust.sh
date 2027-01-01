#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
manifest="$repo_root/src-tauri/Cargo.toml"
lockfile="$repo_root/src-tauri/Cargo.lock"

tree=(cargo tree --manifest-path "$manifest" --locked --all-features --target all
  --edges normal,build,dev --prefix none --format '{p}')
packages="$("${tree[@]}")"

# The lockfile includes rust_decimal's optional rkyv dependency. Only exempt
# it if it is absent from the resolved dependency graph on every target.
if grep -q '^rkyv ' <<< "$packages"; then
  echo "error: rkyv is active; re-evaluate RUSTSEC-2026-0235" >&2
  exit 1
fi

exceptions=(--ignore RUSTSEC-2026-0235)

cargo audit --file "$lockfile" "${exceptions[@]}"
