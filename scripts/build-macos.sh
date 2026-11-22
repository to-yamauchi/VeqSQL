#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    printf '%s\n' 'Run this build on macOS with Xcode command-line tools.' >&2
    exit 1
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-}"
bundles="${2:-app,dmg}"
case "$bundles" in
    app|app,dmg) ;;
    *) printf 'Unsupported bundle selection: %s\n' "$bundles" >&2; exit 1 ;;
esac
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
cargo test -p safesql-core --features mysql,postgres,mssql --locked --lib
node --test ui/tests/*.test.cjs
cargo test --manifest-path src-tauri/Cargo.toml --features release-safe --locked
cd src-tauri
cargo tauri build --target "$target" --bundles "$bundles" --features release-safe -- --locked
