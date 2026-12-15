#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    printf '%s\n' 'Run this build on macOS with Xcode command-line tools.' >&2
    exit 1
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-}"
edition="${2:-${VEQSQL_EDITION:-Standard}}"
case "$edition" in
    Standard|Free) ;;
    *) printf 'Unsupported edition: %s (use Standard or Free)\n' "$edition" >&2; exit 1 ;;
esac
export VEQSQL_EDITION="$edition"
if [[ "$edition" == Free ]]; then
    # Keep Free build products separate from the established Standard output.
    # This is a preview until the macOS runtime and signing have been tested.
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/src-tauri/target}/veqsql-free"
    printf '%s\n' 'Building the Free preview; macOS runtime verification is required.'
fi
printf 'Edition: %s\n' "$edition"
if [[ -z "$target" ]]; then
    case "$(uname -m)" in
        arm64) target=aarch64-apple-darwin ;;
        x86_64) target=x86_64-apple-darwin ;;
        *) printf '%s\n' 'Unsupported macOS host architecture.' >&2; exit 1 ;;
    esac
fi
case "$target" in
    aarch64-apple-darwin|x86_64-apple-darwin) required_targets=("$target") ;;
    universal-apple-darwin) required_targets=(aarch64-apple-darwin x86_64-apple-darwin) ;;
    *) printf 'Unsupported macOS target: %s\n' "$target" >&2; exit 1 ;;
esac

xcrun --sdk macosx --show-sdk-path >/dev/null
installed_targets="$(rustup target list --installed)"
for required in "${required_targets[@]}"; do
    if ! grep -Fxq "$required" <<< "$installed_targets"; then
        printf 'Install the Rust target with: rustup target add %s\n' "$required" >&2
        exit 1
    fi
done

cd "$root"
node scripts/manage-locales.cjs build
node scripts/prepare-direct-db.mjs --target="$target"
node scripts/prepare-license-catalog.mjs "$target"
test_options=()
if [[ "${VEQSQL_TEST_WORKSPACE_ONLY:-0}" == 1 ]]; then
    test_options+=(--workspace-only)
fi
node scripts/test.mjs --preset regression --online "${test_options[@]}"
cd src-tauri
cargo tauri build --target "$target" --bundles app,dmg --features release-safe -- --locked
