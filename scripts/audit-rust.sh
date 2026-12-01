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

# RUSTSEC-2026-0620 explicitly excludes X25519's x-only multiplication.
# Verify the exact reviewed version and sole caller across all targets.
if grep -qx 'curve25519-dalek v4.1.3' <<< "$packages"; then
  callers="$("${tree[@]}" --depth 1 --invert curve25519-dalek)"
  if [[ "$callers" != $'curve25519-dalek v4.1.3\nx25519-dalek v2.0.1' ]]; then
    echo "error: curve25519-dalek dependency graph changed; re-evaluate RUSTSEC-2026-0620" >&2
    exit 1
  fi
  exceptions+=(--ignore RUSTSEC-2026-0620)
fi

cargo audit --file "$lockfile" "${exceptions[@]}"
