# 04. ドライバー: SQL Server

## 入り口
- `core/src/drivers/mssql.rs`、`pub struct MssqlDriver`。`connect()` の `DbKind::Mssql` から呼ぶ。

## 依存
`tiberius`（`tds73`, `rustls`, `chrono`, `rust_decimal`）、`tokio`（`net`）、`tokio-util`（`compat`）。feature `mssql` で有効化。

## 接続
- `tiberius::Config` を組み立てる（接続文字列にパスワードを連結しない）。
  `host`（空なら `localhost`）、`port`（空なら 1433。**名前付きインスタンス**は `host\\instance` 形式を受け付け、SQL Server Browser(UDP 1434) でポート解決する。難しければ「ポートを指定してください」と案内するエラーにしてよい）、`database`、SQL認証（`AuthMethod::sql_server(user, password)`）。
- 可能なら Windows統合認証にも対応する（`user` が空のとき、Windows上では `AuthMethod::Integrated`）。
- 暗号化: 既定 `EncryptionLevel::Required`。社内サーバーで自己署名証明書の場合に備え、`trust_cert()` を**設定項目で明示的に許可したときだけ**呼ぶ（既定では呼ばない）。現状 `ConnConfig` に項目が無いので、追加が必要なら `config.rs` に `trust_server_certificate: bool`（`#[serde(default)]`）を追加し、接続ダイアログに項目を足す提案を出す。
- `TcpStream` に `set_nodelay(true)`、`compat_write()` で `Client::connect`。
- `read_only = true` の場合、可能なら `ApplicationIntent=ReadOnly` を指定する。

## `execute`
- `placeholder_style()` は `Placeholder::AtP`（`@p1, @p2…`）。
- `tiberius` は `client.query(sql, &[&dyn ToSql])` でバインドできる。`args` が空でも同じ関数を使う。
  バインド: `Int→i64`、`Float→f64`、`Bool→bool`、`Text→&str`、`Date→chrono::NaiveDate`、`Datetime→chrono::NaiveDateTime`、`Null→Option::<&str>::None`。
- 結果は `QueryStream` を**逐次**読み（`into_row_stream`）、`max_rows` で打ち切る。全行を `into_first_result` で一括取得しない。
- 更新系は `client.execute(sql, params)` の `rows_affected()` の合計を `affected` に入れる。
- 複数の結果セットを返す文（ストアドプロシージャ等）は、**最初の結果セットのみ**を返す（残りは読み捨てる）。

## 型変換（`tiberius::ColumnData`）
| ColumnData | `Value` |
|---|---|
| `Bit` | `Bool` |
| `U8 / I16 / I32 / I64` | `Int` |
| `F32 / F64` | `Float` |
| `Numeric`（DECIMAL/MONEY系含む） | `Text`（`rust_decimal` の文字列。精度を保つ） |
| `String`（nvarchar等） | `Text` |
| `Guid` | `Text` |
| `Binary` | `Bytes(長さ)` |
| `Xml` | `Text` |
| `Date / DateTime / SmallDateTime / DateTime2 / DateTimeOffset / Time` | `Text`（ISO 8601） |
各バリアントの `None` は `Null`。

## トランザクション
`BEGIN TRANSACTION` / `COMMIT TRANSACTION` / `ROLLBACK TRANSACTION` を同じ `Client` で実行する。
SQL Server は `SET XACT_ABORT` の設定次第でエラー時の挙動が変わる。接続時に `SET XACT_ABORT ON` を実行し、エラー時はTx全体が破棄される挙動に統一する。

## `schema` / `list_children`
06 の SQL Server 節を参照。

## 受け入れ条件
接続先は環境変数 `SAFESQL_TEST_MSSQL`（ADO形式 `server=tcp:host,1433;user=...;password=...;database=...`）。`core/tests/mssql.rs`（`#[ignore]`）に 01 と同等のテストを書く。加えて:
1. `nvarchar` の日本語が往復できる。
2. `DECIMAL(10,2)` が文字列で返り、`MONEY` も精度を落とさない。
3. `Date` 型パラメータ（`where d >= :d`）が通る。
4. `TOP 100` 付きSELECTが通り、`max_rows` を超える結果は打ち切られる。
5. 証明書検証に失敗した場合のエラー文が、原因（自己署名証明書）と対処（接続設定で証明書を信頼）を示している。
