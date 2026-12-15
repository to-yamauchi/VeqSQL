#!/usr/bin/env bash
set -u -o pipefail

usage() {
  cat <<'EOF'
VeqSQL Mac コマンド試験
使い方: bash scripts/test-macos-select.sh [試験番号 ...] [--fast | --slow]
        bash scripts/test-macos-select.sh --list
引数なしは下の全試験。既定は高速モード。番号は複数指定できます。
  1  ロゴの自動試験               2  10言語・翻訳の自動試験
  3  UIの全自動試験                4  Rust Coreの単体試験
  5  Coreの結合試験                6  アプリの自動試験
  7  アプリの通常構成チェック       8  SQLite DDL試験
  9  Excel形式試験                10  WKWebView ロゴ・SQL方向
 11  TLS専用環境試験              12  SQLite長時間負荷試験
 13  Access（同梱サンプルのコピー） 14  SQLiteマクロ・タスク
 15  PostgreSQL コンテナ            16  MySQL コンテナ
 17  MariaDB コンテナ               18  Oracle Free コンテナ
 19  SQL Server（環境確認）
--slow: Node の試験ファイルを一つずつ実行、Rust の試験スレッドを1にし、
        試験ファイル・試験番号の間に2秒待機。--fast: 待機なし・既定の並列度。
        各試験の内部操作やアプリ実画面を遅くする機能ではありません。
専用DBは隔離した仮想マシンとコンテナを必要に応じて作成します。
初回は Lima、Linux イメージ、DB イメージをネットから取得します。
TLS と SQL Server は対応環境がなければ未実行と記録します。
負荷試験は既定600秒。VEQSQL_SOAK_SECONDS=60 などで60〜7200秒に変更可能。
実画面・Keychain・他のMacへのインストールはこのシェルでは検証しません。
EOF
}
[[ "$(uname -s)" == Darwin ]] || { echo 'macOS 上で実行してください。' >&2; exit 1; }
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
work="${VEQSQL_MAC_WORK_DIR:-$HOME/Documents/Codex/2026-11-27/ko/work/veqsql-mac}"
mode=fast; nums=()
while (($#)); do
  case "$1" in
    --help|-h|--list) usage; exit 0;;
    --fast) mode=fast;; --slow) mode=slow;;
    1|01) nums+=(1);; 2|02) nums+=(2);; 3|03) nums+=(3);; 4|04) nums+=(4);;
    5|05) nums+=(5);; 6|06) nums+=(6);; 7|07) nums+=(7);; 8|08) nums+=(8);;
    9|09) nums+=(9);; 10|11|12|13|14|15|16|17|18|19) nums+=("$1");;
    *) echo "不明な引数: $1" >&2; usage; exit 1;;
  esac
  shift
done
if ((${#nums[@]} == 0)); then nums=(1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19); fi
[[ -f "$root/scripts/build-macos.sh" && -f "$root/scripts/macos-build-compat.patch" && -f "$root/scripts/verify-macos-wk.swift" && -f "$root/scripts/mac-db-lab.sh" && -f "$root/scripts/mac_db_lab.rs" ]] || { echo '共有ソース、Mac用パッチ、またはWK試験が見つかりません。' >&2; exit 1; }
mkdir -p "$work" || exit 1
work="$(cd "$work" && pwd -P)"
[[ "$work" != "$root" && "$work" != "$root/"* ]] || { echo '作業フォルダは共有元と別にしてください。' >&2; exit 1; }
if ! mkdir "$work/.free-build-lock" 2>/dev/null; then echo '別のビルドまたは試験が実行中です。' >&2; exit 1; fi
trap 'rmdir "$work/.free-build-lock"' EXIT
export PATH="$work/tools/bin:$HOME/.cargo/bin:/Applications/ChatGPT.app/Contents/Resources:$PATH"
export CARGO_HOME="$work/app-cargo" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_TARGET_DIR="$work/target/veqsql-free" TMPDIR="$work/tmp" LOCALAPPDATA="$work/cache" VEQSQL_EDITION=Free
mkdir -p "$work/source" "$TMPDIR" "$LOCALAPPDATA" "$work/test-reports" || exit 1
for cmd in node cargo rustup git rsync python3 xcrun; do command -v "$cmd" >/dev/null || { echo "必要なコマンドがありません: $cmd" >&2; exit 1; }; done
if [[ "$mode" == slow ]]; then export RUST_TEST_THREADS=1; fi
soak="${VEQSQL_SOAK_SECONDS:-600}"
case "$soak" in ''|*[!0-9]*) echo 'VEQSQL_SOAK_SECONDS は60〜7200の整数を指定してください。' >&2; exit 1;; esac
if ((10#$soak < 60 || 10#$soak > 7200)); then echo 'VEQSQL_SOAK_SECONDS は60〜7200の整数を指定してください。' >&2; exit 1; fi
report="$(mktemp -d "$work/test-reports/mac-$(date +%Y%m%d-%H%M%S)-XXXXXX")" || exit 1
printf '結果: %s\nモード: %s\n' "$report" "$mode"
printf '番号\t結果\t内容\n' > "$report/summary.tsv"
printf '%s\n' '共有元から試験用ソースを同期します。'
rsync -rc --delete-delay --exclude .git --exclude .mac-build-env --exclude target --exclude dist --exclude _to_delete --exclude node_modules --exclude '._*' --exclude '*.zip' --exclude 'direct-db/runtime' --exclude 'direct-db/lib' "$root/" "$work/source/" || exit 1
cd "$work/source" || exit 1
patch="$root/scripts/macos-build-compat.patch"
if git apply --check "$patch" 2>/dev/null; then git apply "$patch" || exit 1
elif git apply --reverse --check "$patch" 2>/dev/null; then echo 'Mac向け修正は取り込み済みです。'
else echo 'Mac向け修正を安全に適用できません。共有ソースとパッチを確認してください。' >&2; exit 1; fi
python3 - <<'PY' || exit 1
from pathlib import Path
p=Path('src-tauri/Cargo.toml');s=p.read_text();old='[dev-dependencies]\ncalamine = "0.31"\ntempfile = "3"'
if old in s:
    if s.count('serde_json = "1"') != 1: raise SystemExit('依存関係を自動調整できません。')
    s=s.replace('serde_json = "1"','serde_json = "1"\ntempfile = "3"').replace(old,'[dev-dependencies]\ncalamine = "0.31"')
elif 'tempfile = "3"' not in s.split('[dev-dependencies]')[0]: raise SystemExit('tempfile の依存関係を確認してください。')
p.write_text(s)
PY
shasum -a 256 ui/index.html ui/style.css ui/app.js ui/i18n.js ui/locales/catalogs.js ui/locales/{ja,en,zh-CN,ko,es,de,fr,ar,pt-BR,hi}.json ui/tests/i18n.test.cjs ui/tests/locale-files.test.cjs scripts/verify-macos-wk.swift core/src/macro_runner.rs core/tests/cross_platform_workflow.rs src-tauri/src/file_commands.rs > "$report/source-sha256.txt"
failed=0; unrun=0; prepared=0
record() { printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "$report/summary.tsv"; printf '%s %s: %s\n' "$2" "$1" "$3"; }
node_tests() {
  local id="$1"; shift
  local f rc=0
  if [[ "$mode" == slow ]]; then
    for f in "$@"; do printf '\n--- %s ---\n' "$f" >> "$report/$id.log"; node --test --test-concurrency=1 "$f" >> "$report/$id.log" 2>&1 || rc=1; sleep 2; done
  else node --test "$@" > "$report/$id.log" 2>&1 || rc=1
  fi
  return "$rc"
}
prepare_app() {
  ((prepared == 1)) && return 0
  case "$(uname -m)" in arm64) target=aarch64-apple-darwin;; x86_64) target=x86_64-apple-darwin;; *) return 1;; esac
  node scripts/manage-locales.cjs build > "$report/prepare.log" 2>&1 && node scripts/prepare-direct-db.mjs --target="$target" >> "$report/prepare.log" 2>&1 && node scripts/prepare-license-catalog.mjs "$target" >> "$report/prepare.log" 2>&1 || return 1
  chmod -R u+w src-tauri/direct-db/runtime "$CARGO_TARGET_DIR/debug/direct-db" 2>/dev/null || true
  prepared=1
}
run_suite() { local id="$1" suite="$2"; shift 2; node scripts/test.mjs --suite "$suite" --online --report-dir "$report/$id-$suite" "$@"; }
for n in "${nums[@]}"; do
  printf '\n=== 試験 %s ===\n' "$n"
  rc=0; label=""
  case "$n" in
    1) label='ロゴ'; node_tests "$n" ui/tests/logo-theme.test.cjs || rc=$?;;
    2) label='10言語・翻訳'; node_tests "$n" ui/tests/i18n.test.cjs ui/tests/locale-files.test.cjs ui/tests/locale-format.test.cjs || rc=$?;;
    3) label='UI全体'; files=(ui/tests/*.test.cjs); node_tests "$n" "${files[@]}" || rc=$?;;
    4) label='Core単体'; run_suite "$n" core || rc=$?;;
    5) label='Core結合'; run_suite "$n" integration || rc=$?;;
    6) label='アプリ試験'; if prepare_app; then run_suite "$n" app || rc=$?; else rc=1; fi;;
    7) label='通常構成チェック'; if prepare_app; then run_suite "$n" app-standard || rc=$?; else rc=1; fi;;
    8) label='SQLite DDL'; run_suite "$n" portable-ddl || rc=$?;;
    9) label='Excel形式'; run_suite "$n" portable-xlsx || rc=$?;;
    10) label='WKWebView'; mkdir -p "$work/swift-cache"; if node --test --test-name-pattern='generated runtime catalogs match every language file' ui/tests/locale-files.test.cjs > "$report/10.log" 2>&1 && xcrun swiftc -module-cache-path "$work/swift-cache" "$root/scripts/verify-macos-wk.swift" -o "$work/wk-logo-check" >> "$report/10.log" 2>&1 && "$work/wk-logo-check" "$PWD/ui" > "$report/10-wk.json" 2>> "$report/10.log"; then
       python3 - "$report/10-wk.json" <<'PY' >> "$report/10.log" 2>&1 || rc=1
import json,sys
rows=json.load(open(sys.argv[1]));assert len(rows)==4
for r in rows:
 assert r['veq']=='Veq' and r['sql']=='SQL' and r['imageLoaded'] and not r['clippedBy'] and r['badgeVisible']==r['free'] and r['editorDirection']=='ltr',r
 assert r['arabicSelectFont']==r['uiFont'] and r['arabicErrorFont']==r['uiFont'],r
 assert r['diagnosticDirection']=='ltr' and r['diagnosticText']=='database error: <raw> (123)',r
 checks=r['languageChecks']; assert [c['language'] for c in checks]==['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'],r
 for c in checks:
  assert c['label']==c['expected'] and c['sql']=="SELECT '日本語 <raw>';" and c['sqlDirection']=='ltr' and c['rawError']=='vendor diagnostic <raw> مرحبا',c
 print(r['theme'], 'Free='+str(r['free']), 'Veq='+r['veqColor'], 'SQL='+r['sqlColor'], '背景='+r['background'], '文字方向='+r['editorDirection'])
PY
       else rc=1; fi;;
    11) label='TLS専用環境'; if [[ "${VEQSQL_RUN_TLS_LAB:-0}" != 1 ]]; then rc=2; label='専用TLS試験環境と VEQSQL_RUN_TLS_LAB=1 が必要'; else run_suite "$n" tls || rc=$?; fi;;
    12) label="SQLite負荷 ${soak}秒"; run_suite "$n" soak --soak-seconds "$soak" || rc=$?;;
    13) label='Access SQL・結合'; if prepare_app; then VEQSQL_DIRECT_TEST_ROOT="$PWD/src-tauri/direct-db" cargo test -p safesql-core --features direct-worker --locked --test direct_access -- --ignored --test-threads=1 > "$report/13-access.log" 2>&1 || rc=1; else rc=1; fi; if [[ "$rc" == 0 ]]; then unrun=1; record '13M' NOT-RUN 'Access マクロ・タスクは現行コア未対応'; fi;;
    14) label='SQLite マクロ・タスク'; cargo test -p safesql-core --no-default-features --features sqlite,pro-macros --locked --test cross_platform_workflow > "$report/14-sqlite-macro-task.log" 2>&1 || rc=1;;
    15|16|17) case "$n" in 15) engine=postgres;; 16) engine=mysql;; 17) engine=mariadb;; esac; label="$engine 接続・SQL"; if bash "$root/scripts/mac-db-lab.sh" "$engine" > "$report/$n-db-setup.log" 2>&1; then
       cp "$root/scripts/mac_db_lab.rs" core/tests/mac_db_lab.rs || rc=1
       if [[ "$rc" == 0 ]]; then VEQSQL_LAB_ENGINE="$engine" VEQSQL_LAB_PASSWORD="$(cat "$work/db-lab/password")" cargo test -p safesql-core --all-features --locked --test mac_db_lab -- --ignored --exact isolated_server_sql_and_macro_capability --nocapture > "$report/$n-$engine.log" 2>&1 || rc=1; fi
       else rc=1; fi
       if [[ "$rc" == 0 ]]; then unrun=1; record "${n}M" NOT-RUN "$engine マクロ・タスクは現行コア未対応"; fi;;
    18) label='Oracle Free 接続・SQL・結合'; if prepare_app && bash "$root/scripts/mac-db-lab.sh" oracle > "$report/18-db-setup.log" 2>&1; then VEQSQL_DIRECT_TEST_ROOT="$PWD/src-tauri/direct-db" VEQSQL_DIRECT_ORACLE_PASSWORD="$(cat "$work/db-lab/password")" cargo test -p safesql-core --features direct-worker --locked --test direct_oracle -- --ignored --test-threads=1 > "$report/18-oracle.log" 2>&1 || rc=1; else rc=1; fi; if [[ "$rc" == 0 ]]; then unrun=1; record '18M' NOT-RUN 'Oracle マクロ・タスクは現行コア未対応'; fi;;
    19) rc=2; label='SQL Server: Apple Silicon の Linux コンテナは公式サポート外。別の専用環境で確認';;
  esac
  if [[ "$rc" == 0 ]]; then record "$n" PASS "$label"; elif [[ "$rc" == 2 ]]; then unrun=1; record "$n" NOT-RUN "$label"; else failed=1; record "$n" FAIL "$label (詳細は $report)"; fi
  [[ "$mode" == slow ]] && sleep 2
done
printf '\n結果一覧: %s\n' "$report/summary.tsv"
cat "$report/summary.tsv"
shared_reports="$root/test-results"
if mkdir -p "$shared_reports/mac" "$shared_reports/windows" && rsync -r "$report/" "$shared_reports/mac/$(basename "$report")/"; then
  printf '共有先: %s\n' "$shared_reports/mac/$(basename "$report")"
else
  echo '共有先へ結果を保存できませんでした。ローカルの結果を確認してください。' >&2
  failed=1
fi
((failed)) && exit 1
((unrun)) && exit 2
exit 0
