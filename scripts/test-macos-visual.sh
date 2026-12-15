#!/usr/bin/env bash
set -euo pipefail
usage() { cat <<'USAGE'
VeqSQL Free Mac 実画面試験
bash scripts/test-macos-visual.sh [試験番号 ...] [--slow|--fast]
番号なしは全試験、既定は --slow。操作前後に黄色い枠と待機があります。
  1 設定画面を開閉  2 テーマを切替・復元
  3 言語を英語に切替・復元  4 接続追加画面を開閉
  5 10言語切替・SQLと未知の診断原文・表示方向
  6 アラビア語の実行計画で混在文字の方向と原文保持（模擬データ）
  7 アラビア語の結果表で負数の方向と値を確認（模擬データ）
  8 バイナリサイズ表示と値の保持を10言語で確認（模擬データ）
  9 マクロ検証・ヘルプ・履歴フォントと言語切替・原文保持（登録・実行なし）
  10 名前変更画面の10言語切替（試験用クエリを登録し、終了時に削除）
  11 結果列の設定画面で10言語切替、列名・表示状態の保持（模擬データ）
  12 タスク登録画面の入力エラーを10言語で確認（登録・実行なし）
  13 SQL履歴画面の10言語切替とSQL原文・選択状態の保持（試験履歴を記録）
  14 営業日カレンダーの10言語切替と未保存の入力状態の保持
  15 ライセンス分類の10言語切替と本文原文の保持
  16 接続・コミット・ロールバック・停止の同一行と右端配置（日英）
--slow は操作前後に各3秒、--fast は各0.3秒。
試験用Freeアプリを最新の共有ソースからビルドし、専用SQLiteと専用設定で起動します。
画面内のボタンを試験用コードが押して確認します。マウスポインタは移動しません。
SQL実行、DB別接続、マクロの登録・実行、タスク、ファイル選択はこの画面試験には含まれません。ケース10は試験用プロファイルにクエリを一時登録します。
USAGE
}
[[ $(uname -s) == Darwin ]] || { echo 'macOS で実行してください' >&2; exit 1; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
work="${VEQSQL_MAC_WORK_DIR:-$HOME/Documents/Codex/2026-11-27/ko/work/veqsql-mac}"
mode=slow; nums=()
for arg in "$@"; do case "$arg" in --help|--list|-h) usage; exit 0;; --slow) mode=slow;; --fast) mode=fast;; 1|2|3|4|5|6|7|8|9|10|11|12|13|14|15|16) nums+=("$arg");; *) echo "不明な引数: $arg" >&2; usage; exit 1;; esac; done
((${#nums[@]})) || nums=(1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16)
[[ -f "$root/scripts/macos-visual-test.js" && -f "$root/scripts/macos-build-compat.patch" ]] || { echo '試験ファイルが不足しています。' >&2; exit 1; }
mkdir -p "$work"; work="$(cd "$work" && pwd -P)"
[[ "$work" != "$root" && "$work" != "$root/"* ]] || { echo '作業フォルダは共有元と別にしてください。' >&2; exit 1; }
mkdir "$work/.visual-build-lock" 2>/dev/null || { echo '別のビルドまたは試験が実行中です。' >&2; exit 1; }
trap 'rmdir "$work/.visual-build-lock"' EXIT
export PATH="$work/tools/bin:$HOME/.cargo/bin:/Applications/ChatGPT.app/Contents/Resources:$PATH"
export CARGO_HOME="$work/app-cargo" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_TARGET_DIR="$work/target/visual-test" TMPDIR="$work/tmp" LOCALAPPDATA="$work/cache" VEQSQL_EDITION=Free
mkdir -p "$TMPDIR" "$LOCALAPPDATA" "$work/visual-source" "$work/test-reports" "$work/visual-profile" "$work/visual-db"
report="$(mktemp -d "$work/test-reports/mac-visual-$(date +%Y%m%d-%H%M%S)-XXXXXX")"
share="$root/test-results/mac/$(basename "$report")"
finish() { if mkdir -p "$share" && rsync -r "$report/" "$share/"; then printf '試験記録: %s\n' "$share"; else echo "共有フォルダへ保存できません。ローカルの結果: $report" >&2; return 1; fi; }
trap 'rc=$?; finish || rc=1; rmdir "$work/.visual-build-lock" || rc=1; exit "$rc"' EXIT
printf '最新ソースから試験専用アプリを準備します。時間がかかる場合があります。\n'
rsync -rc --delete-delay --exclude .git --exclude .mac-build-env --exclude target --exclude dist --exclude test-results --exclude _to_delete --exclude node_modules --exclude '._*' --exclude '*.zip' --exclude 'direct-db/runtime' --exclude 'direct-db/lib' "$root/" "$work/visual-source/"
cd "$work/visual-source"
if git apply --check "$root/scripts/macos-build-compat.patch" 2>/dev/null; then git apply "$root/scripts/macos-build-compat.patch"; elif git apply --reverse --check "$root/scripts/macos-build-compat.patch" 2>/dev/null; then :; else echo 'Mac向けパッチが適用できません。' >&2; exit 1; fi
node --test --test-name-pattern='generated runtime catalogs match every language file' ui/tests/locale-files.test.cjs > "$report/catalog-check.log" 2>&1 || { echo '翻訳ファイルと生成辞書が一致しません。' >&2; exit 1; }
node scripts/generate-export-locales.cjs --check >> "$report/catalog-check.log" 2>&1 || { echo '出力用の翻訳生成物が一致しません。' >&2; exit 1; }
node scripts/generate-profile-locales.cjs --check >> "$report/catalog-check.log" 2>&1 || { echo '起動時メッセージの翻訳生成物が一致しません。' >&2; exit 1; }
python3 scripts/test_mac_visual_summary.py > "$report/summary-check.log" 2>&1 || { echo '試験結果の集計チェックに失敗しました。' >&2; exit 1; }
shasum -a 256 ui/index.html ui/style.css ui/app.js ui/i18n.js ui/about.js ui/execution-plan.js ui/query-history.js ui/result-columns.js ui/business-calendar.js ui/macro-tab.js ui/macro-tasks.js ui/macro-query-sidebar.js ui/locales/catalogs.js ui/locales/{ja,en,zh-CN,ko,es,de,fr,ar,pt-BR,hi}.json core/src/export_locales.rs src-tauri/src/profile_locales.rs scripts/macos-visual-test.js scripts/mac_visual_summary.py > "$report/source-sha256.txt"
cp "$root/scripts/macos-visual-test.js" ui/visual-test.js
python3 - "$work" <<'PY'
from pathlib import Path
import sys,sqlite3,json
p=Path('src-tauri/src/main.rs');s=p.read_text(); old='let demo_requested = cfg!(windows) && std::env::args_os().any(|argument| argument == demo_profile::FLAG);'; assert s.count(old)==1;s=s.replace(old,'let demo_requested = std::env::args_os().any(|argument| argument == demo_profile::FLAG);')
old='let mut dir = app.path().app_config_dir()?;'; assert s.count(old)==1;s=s.replace(old,'let mut dir = if st.demo.is_some() { std::path::PathBuf::from(std::env::var_os("VEQSQL_VISUAL_PROFILE").expect("visual profile")) } else { app.path().app_config_dir()? };')
marker='fn main() {'; assert s.count(marker)==1;s=s.replace(marker,'''#[tauri::command]
fn visual_test_config() -> serde_json::Value { serde_json::from_str(&std::env::var("VEQSQL_VISUAL_CONFIG").unwrap()).unwrap() }
#[tauri::command]
fn visual_test_event(app: tauri::AppHandle, message: String) { demo_profile::signal(&message); if message.starts_with("VEQSQL_VISUAL_PASS") || message.starts_with("VEQSQL_VISUAL_FAIL") { app.exit(0); } }
fn main() {''')
marker='            demo_autoconnect_ids,';assert s.count(marker)==1;s=s.replace(marker,'            visual_test_config,\n            visual_test_event,\n'+marker);p.write_text(s)
p=Path('src-tauri/Cargo.toml');s=p.read_text();old='[dev-dependencies]\ncalamine = "0.31"\ntempfile = "3"'
if old in s:s=s.replace('serde_json = "1"','serde_json = "1"\ntempfile = "3"').replace(old,'[dev-dependencies]\ncalamine = "0.31"')
p.write_text(s)
p=Path('ui/index.html');s=p.read_text();assert s.count('</body>')==1;p.write_text(s.replace('</body>','<script src="visual-test.js"></script>\n</body>'))
db=Path(sys.argv[1])/'visual-db'/'LabSQLite.sqlite';sqlite3.connect(db).close()
PY
case "$(uname -m)" in arm64) target=aarch64-apple-darwin;; x86_64) target=x86_64-apple-darwin;; *) echo '未対応のCPUです。' >&2; exit 1;; esac
node scripts/manage-locales.cjs build > "$report/build.log" 2>&1
node scripts/prepare-direct-db.mjs --target="$target" >> "$report/build.log" 2>&1
node scripts/prepare-license-catalog.mjs "$target" >> "$report/build.log" 2>&1
chmod -R u+w src-tauri/direct-db/runtime "$CARGO_TARGET_DIR/$target/release/direct-db" "$CARGO_TARGET_DIR/$target/release/bundle/macos/VeqSQL.app" 2>/dev/null || true
cargo tauri build --target "$target" --bundles app --features release-safe -- --locked >> "$report/build.log" 2>&1 || { echo "ビルド失敗: $report/build.log" >&2; exit 1; }
app="$CARGO_TARGET_DIR/$target/release/bundle/macos/VeqSQL.app/Contents/MacOS/VeqSQL"
[[ -x "$app" ]] || { echo '試験アプリが見つかりません。' >&2; exit 1; }
export VEQSQL_VISUAL_PROFILE="$work/visual-profile"
python3 - "$app" "$work/visual-db" "$mode" "$report" "${nums[@]}" <<'PY'
import json,os,subprocess,sys
from scripts.mac_visual_summary import summarize
app,db,mode,report,*numbers=sys.argv[1:]
config={'numbers':[int(n) for n in numbers], 'delay':3000 if mode=='slow' else 300}
os.environ['VEQSQL_VISUAL_CONFIG']=json.dumps(config)
payload={'project':'veqsql-lab-0123456789ab','directory':db,'engines':['sqlite'],'servers':{},'tray':False}
print('試験専用アプリを起動します。画面を見てください。',flush=True)
try:
 p=subprocess.run([app,'--veqsql-connect-demo-v1'],input=json.dumps(payload),text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=300)
except subprocess.TimeoutExpired as e:
 open(os.path.join(report,'visual.log'),'w').write(str(e.stdout or '')+'\nTIMEOUT\n'); print('試験が時間切れになりました。');sys.exit(1)
open(os.path.join(report,'visual.log'),'w').write(p.stdout)
print(p.stdout)
print(f'アプリ終了コード: {p.returncode}')
results,ok=summarize(p.stdout,numbers,p.returncode)
with open(os.path.join(report,'summary.tsv'),'w') as f:
 f.write('番号\t結果\t内容\n')
 for n in numbers:f.write(f'{n}\t{"PASS" if results[n] else "NOT-RUN"}\t実画面試験\n')
if not ok:print('実画面試験が完了しませんでした。visual.log を確認してください。',file=sys.stderr)
sys.exit(0 if ok else 1)
PY
