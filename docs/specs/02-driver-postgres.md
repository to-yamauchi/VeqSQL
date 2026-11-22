# 02. ドライバー: PostgreSQL

SQLite（01）の実装を手本にする。共通処理は `drivers/common.rs` を再利用する。

## 入り口
- `core/src/drivers/postgres.rs`、`pub struct PostgresDriver`。`connect()` の `DbKind::Postgres` から呼ぶ。

## 依存
`sqlx`（`postgres`, `tls-rustls`, `chrono`, `rust_decimal`, `uuid`, `json`）。feature `postgres` で有効化。

## 接続
- `host`（空なら `localhost`）、`port`（空なら 5432）、`database`、`user`、`password`（`ConnConfig.password`、`Session::open` が資格情報から読み込み済み）。
- `PgConnectOptions` で組み立てる（**URL文字列にパスワードを連結しない**。記号を含むパスワードが壊れるため）。
- TLS: `ssl_mode(Prefer)` を既定にする。
- 接続後に `SET application_name = 'SafeSQL'`、`SET client_encoding = 'UTF8'`。
- `read_only = true` なら接続後に `SET default_transaction_read_only = on`（二重防御）。

## `execute`
- `placeholder_style()` は `Placeholder::Dollar`（`$1, $2…`）。
- `args` が空 → `raw_sql`、あり → `sqlx::query` にバインド。型付きでバインドする:
  `Int→i64`、`Float→f64`、`Bool→bool`、`Text→String`、`Date→chrono::NaiveDate`、`Datetime→chrono::NaiveDateTime`、`Null→Option::<String>::None`。
  文字列で日付を渡すと `operator does not exist: date = text` になるため、必ず型付きで渡す。
- 結果はストリームで読み、`max_rows` で打ち切る。

## 型変換（列の型名 `type_info().name()` で判定）
| PostgreSQL型 | `Value` |
|---|---|
| `BOOL` | `Bool` |
| `INT2 / INT4 / INT8` | `Int` |
| `FLOAT4 / FLOAT8` | `Float` |
| `NUMERIC` | `Text`（`rust_decimal::Decimal` の文字列表現。精度を落とさない） |
| `TEXT / VARCHAR / BPCHAR / NAME / CHAR` | `Text` |
| `BYTEA` | `Bytes(長さ)` |
| `DATE / TIMESTAMP / TIMESTAMPTZ / TIME / TIMETZ` | `Text`（ISO 8601 形式。`TIMESTAMPTZ` は UTC オフセット付き） |
| `UUID` | `Text` |
| `JSON / JSONB` | `Text`（JSON文字列） |
| 配列・その他 | 取得できる型は `Text` に変換。できないものは `Text("<型名>")` |
NULL は型に関係なく `Null`。

## トランザクション
`BEGIN` / `COMMIT` / `ROLLBACK`。**Tx中にエラーが起きると Tx が中止状態になる**（PostgreSQL固有）。この場合 `commit` は実質ロールバックになるので、`commit` が `ROLLBACK` 扱いになったら `Error::Transaction("エラーによりトランザクションは取り消されました")` を返す。

## `schema` / `list_children`
06 の PostgreSQL 節を参照。`pg_catalog` / `information_schema` 系のスキーマはツリーに出さない。

## 受け入れ条件
接続先は環境変数 `SAFESQL_TEST_PG_URL`（`postgres://user:pass@host/db`）。`#[ignore]` 付きの結合テストを `core/tests/postgres.rs` に書く。
1. 01 の SQLite 受け入れテストと同等のテスト（型・Tx・打ち切り・エラー停止・読取専用・パラメータ）が通る。
2. `select :d::date` ではなく `where created_at >= :d`（`Date` 型パラメータ）が通る。
3. `NUMERIC(10,2)` の `1234.50` が `Text("1234.50")` で返る（末尾の0が落ちない）。
4. Tx中にエラー → 以降の文もエラー → `rollback` で復帰できる。
