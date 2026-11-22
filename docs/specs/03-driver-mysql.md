# 03. ドライバー: MySQL / MariaDB

SQLite（01）の実装を手本にする。WordPress等の運用DBに多く使われるため、文字コードと誤更新防止を特に重視する。

## 入り口
- `core/src/drivers/mysql.rs`、`pub struct MysqlDriver`。`connect()` の `DbKind::Mysql` から呼ぶ。

## 依存
`sqlx`（`mysql`, `tls-rustls`, `chrono`, `rust_decimal`, `json`）。feature `mysql` で有効化。

## 接続
- `host`（空なら `localhost`）、`port`（空なら 3306）、`database`（空でも可。その場合はDB未選択）、`user`、`password`。
- `MySqlConnectOptions` で組み立てる（URL連結しない）。
- `charset("utf8mb4")` を指定する。
- TLS: `ssl_mode(Preferred)`。
- 接続後に `SET SESSION sql_mode = CONCAT(@@sql_mode, ',STRICT_TRANS_TABLES')`（厳格モードで不正データの黙った切り捨てを防ぐ）。
- **`read_only = true` なら接続後に `SET SESSION TRANSACTION READ ONLY`**（二重防御）。
- MariaDB と MySQL は同じドライバーで扱う（`SELECT VERSION()` に MariaDB を含むかで差異を吸収）。

## `execute`
- `placeholder_style()` は `Placeholder::Question`。
- `args` が空 → `raw_sql`（`SHOW`、`USE db`、`SET` 等が通る）、あり → `sqlx::query` にバインド。`Date/Datetime` は `chrono` 型で渡す。
- 結果はストリームで読み、`max_rows` で打ち切る。
- `USE <db>` を実行したら、以降の `list_children` の既定DBが変わる点に注意（ツリーは `information_schema` 基準なので影響しない）。

## 型変換
| MySQL型 | `Value` |
|---|---|
| `TINYINT(1)` / `BOOLEAN` | `Bool` |
| `TINYINT / SMALLINT / MEDIUMINT / INT / BIGINT`（符号あり） | `Int` |
| `... UNSIGNED` | `Int`（`BIGINT UNSIGNED` が `i64` を超える場合は `Text`） |
| `FLOAT / DOUBLE` | `Float` |
| `DECIMAL / NUMERIC` | `Text`（精度を保つ） |
| `CHAR / VARCHAR / TEXT系 / ENUM / SET` | `Text` |
| `BINARY / VARBINARY / BLOB系` | `Bytes(長さ)` |
| `DATE / DATETIME / TIMESTAMP / TIME / YEAR` | `Text`（`0000-00-00` 等の不正日付もエラーにせず文字列で返す） |
| `JSON` | `Text` |
| `BIT`, `GEOMETRY` | `Bytes(長さ)` |

## トランザクション
`START TRANSACTION` / `COMMIT` / `ROLLBACK`。MyISAM 等の非トランザクション表では巻き戻らない。`begin` 時に警告として扱えるなら `QueryResult.warnings` ではなく `Error` にせず、ログ用の情報として返せるようにしておく（任意）。
**DDL（`CREATE/ALTER/DROP`）は暗黙コミットされる**ため、Tx中にDDLを実行しようとしたら `Session` 側で警告を出せるよう、`sqlutil::analyze` を拡張してよい（任意）。

## `schema` / `list_children`
06 の MySQL 節を参照。`information_schema` / `mysql` / `performance_schema` / `sys` はツリーに出さない（設定で表示切替できる余地を残す）。

## 受け入れ条件
接続先は環境変数 `SAFESQL_TEST_MYSQL_URL`。`core/tests/mysql.rs`（`#[ignore]`）に、01 と同等のテストを書く。加えて:
1. 日本語・絵文字（`utf8mb4`）の値が往復できる。
2. 読み取り専用接続で `DELETE` が `Session` で拒否され、さらにDB側でも拒否される（`Session` を迂回して直接 `execute` してもエラー）。
3. `0000-00-00 00:00:00` を含む行を SELECT してもエラーにならず文字列で返る。
4. `BIGINT UNSIGNED` の最大値が文字列で返る。
