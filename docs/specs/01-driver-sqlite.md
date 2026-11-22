# 01. ドライバー: SQLite

最初に作る。他のドライバーの手本になるため、共通処理は `core/src/drivers/common.rs` に切り出す。

## 入り口
- `core/src/drivers/sqlite.rs` を新規作成し、`pub struct SqliteDriver` が `Driver` を実装する。
- `core/src/drivers/mod.rs` の `connect()` の `DbKind::Sqlite` 分岐から `SqliteDriver::connect(cfg)` を呼ぶ。
- 共通ヘルパー（`common.rs` 推奨）: 行数打ち切りループ、`clip`、エラー変換（`From<sqlx::Error> for Error` は `error.rs` に追加）。

## 依存
`sqlx`（`runtime-tokio`, `sqlite`）、`tokio`、`futures-util`。`core/Cargo.toml` のコメント欄を有効化する。
DBごとの feature（`sqlite` / `postgres` / `mysql` / `mssql` / `odbc`）で切れるようにする。

## 接続
- `ConnConfig.database` がファイルパス。`:memory:` も許可（テストで使用）。
- `sqlx::sqlite::SqliteConnectOptions` で接続。ファイルが存在しない場合は**作成しない**（`create_if_missing(false)`）。誤ったパスで空DBが作られるのを防ぐため。
- `read_only = true` の接続は `read_only(true)`（SQLiteのreadonlyモード）でも開く。
- 外部キー制約を有効化する（`foreign_keys(true)`）。
- パスワードは無い（`user` が空）。

## `execute`
- `placeholder_style()` は `Placeholder::Question`。
- `args` が空 → `sqlx::raw_sql(sql)`、あり → `sqlx::query(sql)` に順にバインド（`BindValue::Date/Datetime` は `YYYY-MM-DD` / `YYYY-MM-DD HH:MM:SS` の文字列で保存）。
- 結果は**ストリーム**（`fetch`）で読み、`max_rows` に達したら止めて `truncated = true`。

## 型変換（SQLiteは動的型。値の実際の型で判定する）
| SQLite値 | `Value` |
|---|---|
| NULL | `Null` |
| INTEGER | `Int` |
| REAL | `Float` |
| TEXT | `Text`（`clip` を通す） |
| BLOB | `Bytes(長さ)` |
列の宣言型が `BOOLEAN` でも `Int` のままでよい。

## トランザクション
`begin` → `BEGIN`、`commit` → `COMMIT`、`rollback` → `ROLLBACK`。同じ接続に対して実行する。

## `ping`
`SELECT 1` を実行する。

## `placeholder_style` / `schema` / `list_children`
- `schema()`: `sqlite_master`（type が table/view）と `pragma_table_info` から `Schema.tables` を作る。
- `list_children`: 06 の SQLite 節を参照。

## 受け入れ条件
`core/tests/sqlite.rs` の7テストの `#[ignore]` をすべて外して通すこと。加えて次も確認する。
1. 存在しないパスへの接続は `Error::Connect`（日本語メッセージ）になり、ファイルが作られない。
2. `max_rows = 10` で 100 行 → 10 行・`truncated = true`、かつ**メモリ上に100行を一度保持していない**こと（実装を読んで確認できる形に）。
3. 文字列 100,001 文字のセルが `clip` で切り詰められる。
4. 日本語（UTF-8）の値・列名が文字化けしない。

## 注意
- SQLiteの `PRAGMA` は `is_query` が true を返す。`pragma x = y`（設定変更）は読み取り専用接続で `Session` が拒否する。
- `execute` が `sqlx` の準備済み文を使うと、複数文や一部の `PRAGMA` が通らないことがある。`args` が空のときは `raw_sql` を使う。
