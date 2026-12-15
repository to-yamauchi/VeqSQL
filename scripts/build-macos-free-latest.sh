#!/usr/bin/env bash
set -euo pipefail

# Run from the shared repository: bash scripts/build-macos-free-latest.sh
# Each build uses a fresh project-local copy and does not delete existing copies.
[[ "$(uname -s)" == Darwin ]] || { echo 'macOS 上で実行してください。' >&2; exit 1; }
shared_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
# Keep build output in the requested workspace. Each run gets a fresh copy.
work_base="${VEQSQL_MAC_WORK_DIR:-$shared_root/test-results/mac/build-work}"
[[ -f "$shared_root/Cargo.toml" && -f "$shared_root/scripts/build-macos.sh" && -f "$shared_root/scripts/check-macos-build-compat.py" ]] || { echo 'Source or Mac compatibility check is missing.' >&2; exit 1; }
# Resolve existing symlinks before creating anything, including missing parents.
work_base="$(python3 -c 'import pathlib,sys; root=pathlib.Path(sys.argv[1]).resolve(); target=pathlib.Path(sys.argv[2]).resolve(); target.relative_to(root); print(target)' "$shared_root" "$work_base")" || { echo 'The build directory must be inside the project.' >&2; exit 1; }
[[ "$work_base" != "$shared_root" ]] || { echo 'Use a dedicated build directory.' >&2; exit 1; }
mkdir -p "$work_base"
work_base="$(cd "$work_base" && pwd -P)"
case "$work_base/" in "$shared_root/"*) ;; *) echo 'The build directory must be inside the project.' >&2; exit 1;; esac
if ! mkdir "$work_base/.free-build-lock" 2>/dev/null; then echo "Another build is running: $work_base/.free-build-lock" >&2; exit 1; fi
trap 'rmdir "$work_base/.free-build-lock"' EXIT
work_dir="$(mktemp -d "$work_base/run-$(date +%Y%m%d-%H%M%S)-XXXXXX")"
original_home="$HOME"
export CARGO_HOME="$work_base/cargo" RUSTUP_HOME="$work_base/rustup"
export HOME="$work_base/home" TMPDIR="$work_dir/tmp" LOCALAPPDATA="$work_dir/cache"
export CARGO_TARGET_DIR="$work_dir/target"
export VEQSQL_TEST_WORKSPACE_ONLY=1
export PATH="$CARGO_HOME/bin:$work_base/tools/bin:$original_home/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/Applications/ChatGPT.app/Contents/Resources:$PATH"
mkdir -p "$work_dir/source" "$TMPDIR" "$LOCALAPPDATA" "$HOME" "$CARGO_HOME" "$RUSTUP_HOME"
for cmd in node cargo rustup git rsync shasum; do command -v "$cmd" >/dev/null || { echo "Required command missing: $cmd" >&2; exit 1; }; done
cargo tauri --version >/dev/null || { echo "Install cargo-tauri in $CARGO_HOME before building." >&2; exit 1; }
xcrun --sdk macosx --show-sdk-path >/dev/null

printf '%s\n' '共有元からソースを同期します。'
rsync -rc --exclude .git --exclude .mac-build-env --exclude target --exclude dist --exclude test-results --exclude 'リリース' --exclude _to_delete --exclude node_modules --exclude '._*' --exclude '*.zip' --exclude 'direct-db/runtime' --exclude 'direct-db/lib' "$shared_root/" "$work_dir/source/"
cd "$work_dir/source"
# The shared source now contains the Mac fixes. Verify their prerequisites
# explicitly rather than applying an old patch that also changes Cargo.lock.
python3 scripts/check-macos-build-compat.py "$work_dir/source"
# The Java runtime contains read-only files; Tauri may copy them repeatedly.
chmod -R u+w src-tauri/direct-db/runtime "$work_dir/target/veqsql-free/debug/direct-db" 2>/dev/null || true
printf '%s\n' 'Free 版の回帰試験とビルドを開始します。'
bash scripts/build-macos.sh "" Free
case "$(uname -m)" in arm64) triple=aarch64-apple-darwin; arch=arm64;; x86_64) triple=x86_64-apple-darwin; arch=x64;; *) echo '未対応の CPU です。' >&2; exit 1;; esac
bundle_dir="$work_dir/target/veqsql-free/$triple/release/bundle/dmg"
version="$(node -p 'require("./src-tauri/tauri.conf.json").version')"
dmg="$bundle_dir/VeqSQL_${version}_${triple%%-*}.dmg"
[[ -f "$dmg" ]] || { echo "DMG が見つかりません: $dmg" >&2; exit 1; }
outdir="$shared_root/test-results/mac/candidates"
mkdir -p "$outdir"
stamp="$(date +%Y%m%d-%H%M%S)"
out="$outdir/VeqSQL_Free_${version}_${arch}_${stamp}.dmg"
[[ ! -e "$out" ]] || { echo "保存先が既に存在します: $out" >&2; exit 1; }
cp "$dmg" "$out"
source_hash="$(shasum -a 256 "$dmg" | awk '{print $1}')"
copy_hash="$(shasum -a 256 "$out" | awk '{print $1}')"
[[ "$source_hash" == "$copy_hash" ]] || { echo "コピーの照合に失敗しました: $out" >&2; exit 1; }
printf '\nFree 版 DMG: %s\nSHA-256: %s\n作業フォルダ: %s\n' "$out" "$copy_hash" "$work_dir"
printf '%s\n' '署名・公証・GitHub 公開・インストールは行っていません。'
