# 05. ドライバー: ODBC（Access / Oracle ほか）

AccessのSQL実行では、エディタ内の `--` 行コメントと `/* ... */` コメントをドライバーに渡す前に空白へ置き換える。引用文字列・引用識別子・`#日時#` の中身は変更せず、日時リテラル内の記号をコメントやパラメータとして扱わない。実行結果の元SQL表示には入力したコメントを残す。

A5:SQL Mk-2 で使われる **Microsoft Access** と、ネイティブ実装を持たないDBを ODBC 経由でつなぐ。
**Windows 専用**。Linux 開発環境ではビルド・テストしない（feature `odbc` を既定で無効にする）。

## 入り口
- `core/src/drivers/odbc.rs`、`pub struct OdbcDriver`。`#[cfg(all(feature = "odbc", windows))]` で囲み、無効時は `connect()` が `Error::Unsupported("ODBCはWindows版でのみ利用できます")` を返す。
- `connect()` の `DbKind::Odbc` 分岐から呼ぶ。

## 依存
`odbc-api`（Windowsでは ODBC マネージャーが標準で入っているため追加インストール不要）。

## 接続
- `ConnConfig.odbc_conn_str` に接続文字列（例: `Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\data\sample.accdb;`）。
- パスワードは接続文字列に保存しない。`ConnConfig.password` がある場合は、**実行時のみ** `PWD={パスワード}` を末尾に補う（値中の `}` は `}}` にエスケープ）。`user` がある場合は `UID=` も補う（接続文字列に既に `UID=`/`PWD=` があれば補わない）。
- 接続文字列の検証: `Driver=` が含まれない場合は、利用可能なドライバー名の一覧（`environment.drivers()`）を添えたエラーにする。
- Access の64bit版/32bit版ドライバー不一致は典型的な失敗原因。エラー文に「アプリは64bit版です。32bit版Accessドライバーは使えません」と案内する。
- `read_only` は ODBC 属性 `SQL_ATTR_ACCESS_MODE = SQL_MODE_READ_ONLY` を設定できるなら設定する（二重防御）。

## `execute`
- `placeholder_style()` は `Placeholder::Question`。
- `args` が空 → `connection.execute(sql, ())`、あり → バインドパラメータ（`odbc_api::parameter::InputParameter`）。`Int→i64`、`Float→f64`、`Bool→Bit`、`Text→&str`（UTF-16 変換は odbc-api に任せる）、`Date/Datetime→` 文字列（`YYYY-MM-DD` / `YYYY-MM-DD HH:MM:SS`。Accessは `#` 記法より文字列バインドの方が安全）、`Null→Option::None`。
- 結果は**バッチ取得**（`BufferDesc` で列ごとに `TextRowSet` 等）で読み、`max_rows` で打ち切る。1行ずつ `SQLFetch` するより速い。**全列を文字列で受け取る方式でよい**（型は列のメタデータから判定して `Value` に変換する）。
- 巨大な `LONGTEXT/MEMO/OLE` 列は `types::clip` / `Bytes(長さ)` で保護する（取得時に最大長を制限する）。

## 型変換（`SQL_*` の列型から）
| ODBC型 | `Value` |
|---|---|
| `SQL_BIT` | `Bool` |
| `SQL_TINYINT / SMALLINT / INTEGER / BIGINT` | `Int` |
| `SQL_REAL / FLOAT / DOUBLE` | `Float` |
| `SQL_DECIMAL / NUMERIC` | `Text`（精度を保つ） |
| `SQL_CHAR / VARCHAR / LONGVARCHAR / WCHAR / WVARCHAR / WLONGVARCHAR` | `Text` |
| `SQL_BINARY / VARBINARY / LONGVARBINARY`（AccessのOLEオブジェクト含む） | `Bytes(長さ)` |
| `SQL_DATE / TIME / TIMESTAMP` | `Text`（ISO 8601） |
| その他 | `Text` |

## トランザクション
ODBC の自動コミット属性を使う。`begin` で `set_autocommit(false)`、`commit` / `rollback` の後に `set_autocommit(true)` へ戻す。
**Access は DDL（`CREATE/ALTER/DROP`）がトランザクションに入らない**ことがある。警告として `Error::Transaction` ではなく、仕様書 06 の「注意」に書く程度でよい。

## `schema` / `list_children`
06 の ODBC 節を参照（カタログ関数 `SQLTables` / `SQLColumns` を使う）。

## 受け入れ条件
Windows 上で、`.accdb` のサンプルファイル（テーブル2つ・クエリ1つ）を用意して `core/tests/odbc.rs`（`#[ignore]`、`#[cfg(windows)]`）で確認する。
1. 接続文字列だけで接続でき、パスワード付き `.accdb` はパスワードを別項目で渡せる。
2. テーブル一覧・列一覧がツリーに出る。
3. 日本語のテーブル名・列名・値が文字化けしない。
4. SELECT / INSERT / UPDATE / DELETE とトランザクション（commit / rollback）が動く。
5. `Driver` が見つからない場合のエラー文が、インストール済みドライバー一覧を含む。
