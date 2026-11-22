# 00. 全体仕様と共通ルール

## 目的
A5:SQL Mk-2 の「DB接続」機能だけを、メモリセーフな Rust（Tauri v2）で作り直す。
外観（`ui/`）とインターフェース（`core` の trait / `src-tauri` のコマンド）は**完成済み**。
実装担当は、各仕様書の「入り口」に書かれたスタブの**中身だけ**を実装する。

## リポジトリ構成
```
core/                 Rustコア（UI非依存。cargo test だけで検証できる）
  src/types.rs        実装済  Value / BindValue / Param / Node / QueryResult / Schema
  src/config.rs       実装済  接続設定・パスワードの資格情報ストア保存
  src/sqlutil.rs      実装済  文分割・SELECT判定・読取専用判定・危険SQL警告・:name→プレースホルダ変換
  src/conn.rs         実装済  Session（スクリプト実行・Tx状態・パラメータ解決）
  src/drivers/mod.rs  ★入り口  Driver trait と connect()
  src/complete.rs     ★入り口  SQL補完
  src/excel.rs        ★入り口  xlsx出力
  src/format.rs       ★入り口  SQL整形
  tests/sqlite.rs     ★受け入れテスト（#[ignore] を外して通す）
src-tauri/            Tauri。UIとコアの橋渡し（原則 変更不要）
ui/                   画面（素のHTML/CSS/JS。ビルド不要）。ブラウザで開くとモックで動く
docs/specs/           この仕様書
```

## 仕様書の一覧（推奨の実装順）
| # | ファイル | 内容 |
|---|---|---|
| 01 | 01-driver-sqlite.md | SQLite（最初に作る。全ドライバーの手本になる） |
| 06 | 06-catalog-tree.md | オブジェクトツリー（`list_children`）と `schema()` |
| 08 | 08-excel.md | Excel出力 |
| 07 | 07-completion.md | SQL補完 |
| 09 | 09-sql-format.md | SQL整形（JS版をRustへ） |
| 03 | 03-driver-mysql.md | MySQL / MariaDB |
| 02 | 02-driver-postgres.md | PostgreSQL |
| 04 | 04-driver-mssql.md | SQL Server |
| 05 | 05-driver-odbc.md | Access / Oracle 等（ODBC、Windows） |
| 10 | 10-ui-wiring.md | UI側の仕上げ（仮想スクロール等） |

## 絶対に守るルール（安全設計）
1. `core` は `#![forbid(unsafe_code)]`。**`unsafe` を書かない。** 依存クレートの内部は対象外。
2. `panic!` / `unwrap()` / `expect()` / `[i]` での範囲外アクセスを実運用コードに書かない。常に `Result` で返す（テストコードは可）。
3. **巨大結果でメモリを使い切らない。**
   - 行は `max_rows`（既定 100,000）で読み取りを**打ち切り**、`truncated = true` にする。全件を一度メモリに載せてから切るのは不可（ストリームで読み、上限で止める）。
   - 文字列セルは `types::clip()` を必ず通す。BLOB/バイナリは中身を保持せず `Value::Bytes(サイズ)` のみ。
4. **SQLインジェクション対策**: パラメータは必ずバインドで渡す。SQL文字列に値を連結しない。識別子（テーブル名等）を組み立てる必要がある場合は、DBごとのクォート関数で必ず引用符処理する。
5. パスワードを設定JSON・ログ・エラーメッセージに出さない。
6. 読み取り専用接続の判定は `Session` 側で済んでいる。ドライバーで緩めない（ただし、DB側の読取専用機能が使えるなら二重に有効化してよい）。
7. エラーは日本語のメッセージで `Error::*` にする。DBのエラーメッセージは末尾に原文を付ける。
8. 接続ごとに**1本の物理接続**を保持する。トランザクションはその接続上で行う（プールを使わない）。
   - ユーザー承認による例外: Access の主キー・インデックス情報を取得する間だけ、ACE OLE DB の一時的な追加接続を使用してよい。SQL実行とトランザクションは従来のODBC接続で行う。ACE未導入や排他ロック等で取得できない場合は未取得を表示する。

## 共通の型（`core/src/types.rs`）
- `Value`: 結果のセル値。`Null / Bool / Int(i64) / Float(f64) / Text(String) / Bytes(usize)`。
  日時・Decimal・UUID・JSON・文字列は `Text`。**Decimal は精度を保つため必ず文字列**で返す。
- `BindValue`: パラメータ値。`Null / Bool / Int / Float / Text / Date / Datetime`。
- `Node` / `NodeKind`: ツリーのノード（06参照）。

## ドライバー共通の `execute` 規則
`Driver::execute(sql, args, max_rows)` には**1文だけ**が渡る（複数文は `Session::run_script` が分割済み）。
`sql` 内の `:name` は `placeholder_style()` の書式に書き換え済みで、`args` はその順に渡される。

1. `sqlutil::is_query(sql)` が true → 結果セットを返す文。列名と行を読み、`max_rows` で打ち切る。`affected` には取得行数を入れる。
2. false → 更新系。`affected` に影響行数、`columns` と `rows` は空。
3. `args` が空でも空でも、同じ関数で実行できること（バインド有無で挙動を変えない）。
4. `Session` が `elapsed_ms` と `warnings` を設定するので、ドライバーは設定しなくてよい。

## トランザクション共通規則
- `begin/commit/rollback` は同じ接続上で実行する。`Session` が二重 begin / Tx外 commit を弾く。
- Tx外のSQLは**自動コミット**（DBの既定どおり）。
- 切断（`Session` の drop）時に未コミットの変更は破棄される。

## 作業の進め方（推奨）
- 1機能ずつ実装し、その都度 `cargo test -p safesql-core` を通す。
- 実接続が必要なテスト（MySQL等）は `#[ignore]` を付け、環境変数（例 `SAFESQL_TEST_MYSQL_URL`）で接続先を指定する形にする。
- `Cargo.toml` の依存は `core/Cargo.toml` のコメント欄にある推奨を使う。DBごとに feature で切れるようにする（ビルド時間対策）。
- `ui/` と `src-tauri/` の公開インターフェース（コマンド名・引数・戻り値）は**変更しない**。必要な場合は理由を書いて提案する。

## 完了の定義
- 該当仕様書の「受け入れ条件」がすべて満たされ、`cargo test -p safesql-core` が通る。
- `cargo clippy -p safesql-core -- -D warnings` が通る。
- 追加した公開関数にドキュメントコメント（日本語）がある。

## 既知の未検証事項
- `src-tauri` は Linux 開発環境に WebKit が無く、**まだコンパイルしていない**。Windows で最初に `cargo tauri dev` を実行し、コンパイルエラーが出たら修正する（特に `main.rs` の `with()` ヘルパーのクロージャ型。難しければ `tx_*` コマンドを直書きに変えてよい）。
- アイコン未作成。`cargo tauri icon <正方形PNG>` で `src-tauri/icons/` を作る。
