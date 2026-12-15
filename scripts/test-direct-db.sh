#!/usr/bin/env bash
set -euo pipefail
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
node scripts/prepare-direct-db.mjs
export VEQSQL_DIRECT_TEST_ROOT="$root/src-tauri/direct-db"
cargo test -p safesql-core --features direct-worker --locked --test direct_access -- --ignored --test-threads=1
# Optional dedicated Oracle fixture: user VEQSQL_DIRECT_TEST, port 15471, service FREEPDB1.
if [[ -n "${VEQSQL_DIRECT_ORACLE_PASSWORD:-}" ]]; then
    cargo test -p safesql-core --features direct-worker --locked --test direct_oracle -- --ignored --test-threads=1
fi
