# 10. UI側の仕上げと配布

画面（`ui/`）はモックで完成済み。コア実装後に、実機（Tauri）で動かすための仕上げ項目。

## A. 実機での配線確認（最優先）
`ui/app.js` は `window.__TAURI__` があれば実コマンドを、無ければモックを呼ぶ。以下のコマンドが Tauri 上で動くことを一つずつ確認する。
引数名は JS では camelCase（Rust の `snake_case` 引数が自動変換される）。

| コマンド | 引数 | 戻り値 |
|---|---|---|
| `list_connections` | なし | `ConnConfig[]` |
| `save_connection` | `config, password` | なし |
| `delete_connection` | `id` | なし |
| `connect` / `disconnect` | `id` | なし |
| `list_children` | `id, path[]` | `Node[]` |
| `get_schema` | `id` | `Schema` |
| `run_sql` | `id, sql, params[]` | `({status:"ok",result} \| {status:"err",message})[]` |
| `tx_begin` / `tx_commit` / `tx_rollback` | `id` | なし |
| `complete_sql` | `sql, cursor, schema` | `Candidate[]` |
| `format_sql` | `sql` | `string` |
| `export_xlsx` | `sheets, path` | なし |

- `Value` は `{t:"Int",v:1}` / `{t:"Null"}` 形式（`serde(tag="t", content="v")`）。UI の `cell()` と一致している。
- 初回の `cargo tauri dev` でコンパイルエラーが出る可能性がある（`src-tauri/src/main.rs` の `with()` ヘルパーのクロージャ型）。難しければ `tx_begin / tx_commit / tx_rollback` を直書きにする。

## B. 機能追加・改善
1. **`format_sql` への切替**: `formatAction()` を `invoke("format_sql", { sql })` に変更（09完成後）。ブラウザ単体のモックでは JS版を残す。
2. **結果グリッドの仮想スクロール**: 現状は先頭 2,000 行のみ描画（`renderResults`）。10万行を滑らかに表示できるよう、可視範囲の行だけを描画する。列幅の自動調整・ヘッダー固定・行番号固定・セル選択は現状の見た目を保つ。
3. **ツリーの大量ノード対策**: 1フォルダ 1,000 件超は先頭 1,000 件＋「さらに N 件…」行（クリックで続きを読む）にする。`list_children` にページング引数が必要なら追加を提案する。
4. **全タブExcel出力**: ツールバーに「全タブ」の導線を追加し、`ok` の結果すべてを `export_xlsx` に渡す。
5. **接続テスト**: 接続ダイアログに「接続テスト」ボタンを追加（新コマンド `test_connection(config, password)` → 成功/失敗メッセージ。接続後すぐ切断する）。
6. **未コミット確認**: ウィンドウを閉じるとき、トランザクション中の接続があれば確認する（Tauri の `on_window_event` / `onCloseRequested`）。
7. **SQL履歴**（任意）: 実行したSQLを最大1,000件まで保存（アプリのデータフォルダのJSON。**パラメータの値は保存しない**）。
8. **エラー表示**: SQLエラーは行番号・位置がDBから取れるなら、エディタの該当行をハイライトする（任意）。
9. **パラメータ**: 値の型が `date/datetime` のとき、日付ピッカー（`<input type="date">`）を使う（任意）。

## C. セキュリティ（Tauri）
- `src-tauri/capabilities/default.json` の権限は最小にする（`dialog:default` を `dialog:allow-save` のみに絞る）。ファイルシステム権限は与えない（保存はRust側コマンドが行う）。
- `tauri.conf.json` の CSP は現状 `default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'`。外部への通信を許可しない。
- `window.__TAURI__` 経由で呼べるコマンドは、`generate_handler!` に登録したものだけ。`list_children` / `run_sql` のパラメータは必ず型付きの値で受け取る（`serde` が不正な形を拒否する）。

## D. 配布（Windows）
1. アイコン: 正方形PNG（1024x1024推奨）→ `cargo tauri icon app.png` で `src-tauri/icons/` を生成。
2. 開発起動: `cd src-tauri && cargo tauri dev`。
3. 配布物: `cargo tauri build`（NSISインストーラ）。WebView2 が無い環境のため `webviewInstallMode` を `downloadBootstrapper` にする（`tauri.conf.json` の `bundle.windows`）。
4. バージョン番号は `src-tauri/Cargo.toml` と `tauri.conf.json` を揃える。
5. コード署名は未対応（導入する場合は別途）。

## 受け入れ条件
- Windows 実機で、SQLite 接続 → ツリー展開 → テーブルをダブルクリックで SELECT → 結果表示 → Excel出力 → トランザクション（開始/ロールバック）→ 整形 → パラメータ実行が一通り動く。
- 10万行の SELECT で画面が固まらない（スクロールが滑らか）。
- インストーラを作って別のWindows PCにインストールして起動できる。
