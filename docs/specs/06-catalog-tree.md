# 06. オブジェクトツリー（`list_children`）と `schema()`

左ペインのツリー（DB → スキーマ → テーブル / ビュー / プロシージャ / 関数 / インデックス → 列）を返す機能。
**UI（`ui/app.js`）は階層を決め打ちせず、返ってきたノードをそのまま描画する**。階層の違いはドライバー側で吸収する。

## 入り口
- `Driver::list_children(&mut self, path: &[String]) -> Result<Vec<Node>>`（`core/src/drivers/mod.rs`）
- `Driver::schema(&mut self) -> Result<Schema>`（補完用。ツリーとは別）
- Tauriコマンド `list_children(id, path)`（実装済み）

各ドライバーの実装ファイル内に `list_children` を書く。DBごとのSQLが違うので、**ドライバーごとに別の関数**にしてよい。
共通の組み立て（フォルダノードの生成等）は `drivers/common.rs` に置く。

## `path` と `key`
- `path` は祖先ノードの `key` を上から順に並べた配列。空配列は最上位（= DB一覧）。
- `Node.key` は `"<kind>:<名前>"`。`kind` は `db / schema / folder / table / view / proc / func / index / column`。
  - Accessのインデックスは異なる表に同名が存在するため、ユーザー承認により例外として表名とインデックス名の組を内部キーに含める。表示名とエディタに挿入する名前はインデックス名とする。
  - 例: `db:shop` → `schema:public` → `folder:tables` → `table:customers` → `column:id`
  - フォルダの名前は固定: `folder:tables`、`folder:views`、`folder:procs`、`folder:funcs`、`folder:indexes`（ラベルは日本語: 「テーブル」「ビュー」「プロシージャ」「関数」「インデックス」）。
- `Node::new(kind, name, expandable)` で `key` と `label` が作られる。
- **名前に `:` を含むオブジェクトがあっても壊れないこと**（`key` の最初の `:` で kind と名前に分ける。UI も最初の `:` で分割している）。

## ノードの項目
| 項目 | 内容 |
|---|---|
| `label` | 表示名（オブジェクト名そのまま） |
| `kind` | 種別 |
| `expandable` | 子を持つか。`db / schema / folder / table / view` は true、`proc / func / index / column` は false |
| `sub` | 右側に薄く出す補足。**テーブル・ビューはDBのコメント（論理名）**、列は**型名**（例 `varchar(100)`、`decimal(10,2)`） |
| `comment` | ツールチップ。テーブル/ビューはコメント、列は `コメント（型）`（コメントが無ければ型のみ） |
| `count` | フォルダの件数（`folder` のみ）。取得が重い場合は省略してよい |
| `pk` | 主キー列なら true（`column` のみ） |
| `pk_position` | ユーザー承認による追加項目。主キー内の列順（1始まり）。未取得または主キーでない場合は null。`pk` は互換性のため維持する。 |

## 並び順
- フォルダ: テーブル → ビュー → プロシージャ → 関数 → インデックス（**中身が0件のフォルダは出さない**。ただし「テーブル」は0件でも出す）。
- 各オブジェクト: 名前の昇順（大文字小文字を区別しない）。
- 列: テーブル定義の順（ordinal position）。

## DBごとの階層と取得方法

### SQLite
階層: `接続 → db:main → folder:* → table/view → column`（スキーマ層なし）。
- DB一覧: `db:main` の1件のみ（ATTACHされたDBがあれば `PRAGMA database_list` の分も追加）。
- テーブル: `SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'`
- ビュー: 同 `type='view'`
- インデックス: 同 `type='index' AND name NOT LIKE 'sqlite_%'`（自動インデックスは除外）
- 列: `PRAGMA table_info(<引用符処理した表名>)`（`pk > 0` が主キー）。**表名は必ず `"` でクォートし、`"` は `""` にエスケープ**（インジェクション対策）。
- プロシージャ・関数フォルダは出さない。コメント機能が無いので `sub` は空。

### PostgreSQL
階層: `接続 → db:<DB名> → schema:<スキーマ名> → folder:* → table/view → column`。
- DB一覧: 接続中のDBのみを返す（PostgreSQLは1接続1DB。他DBを見るには別接続）。`SELECT current_database()`。
- スキーマ: `SELECT nspname FROM pg_namespace WHERE nspname NOT IN ('pg_catalog','information_schema','pg_toast') AND nspname NOT LIKE 'pg_temp_%' AND nspname NOT LIKE 'pg_toast_temp_%'`
- テーブル/ビュー/マテビュー: `pg_class`（`relkind` = `r`,`p` / `v` / `m`）＋ `obj_description(oid)` でコメント。マテビューは「ビュー」フォルダに含める。
- 関数/プロシージャ: `pg_proc`（`prokind` = `f` は関数、`p` はプロシージャ）。
- インデックス: `pg_indexes`。
- 列: `information_schema.columns` もしくは `pg_attribute` ＋ `format_type()`、`col_description()`、主キーは `pg_index.indisprimary`。
- パラメータにはバインドを使い、スキーマ名・表名を文字列連結しない（`$1` でバインドする）。

### MySQL / MariaDB
階層: `接続 → db:<DB名> → folder:* → table/view → column`（スキーマ層なし。MySQLでは database = schema）。
- DB一覧: `SELECT schema_name FROM information_schema.schemata WHERE schema_name NOT IN ('information_schema','mysql','performance_schema','sys')`。接続設定の `database` があればそのDBを先頭にする。
- テーブル/ビュー: `information_schema.tables`（`table_type` = `BASE TABLE` / `VIEW`、`table_comment` がコメント）。
- プロシージャ/関数: `information_schema.routines`（`routine_type`）。
- インデックス: `information_schema.statistics`（重複を除く）。
- 列: `information_schema.columns`（`column_type`、`column_comment`、`column_key = 'PRI'` が主キー）。
- すべて `?` でバインドする。

### SQL Server
階層: `接続 → db:<DB名> → schema:<スキーマ> → folder:* → table/view → column`。
- DB一覧: `SELECT name FROM sys.databases WHERE state = 0 AND name NOT IN ('master','tempdb','model','msdb') ORDER BY name`（権限が無いDBは出さない）。他のDBの中身を見るため、`USE` ではなく**3部名**（`[db].sys.tables` 等）で問い合わせる（接続のカレントDBを変えない）。
- スキーマ: `sys.schemas`（`sys`, `INFORMATION_SCHEMA`, `guest`, `db_*` ロールは除外）。
- テーブル/ビュー: `sys.tables` / `sys.views`、コメントは拡張プロパティ `MS_Description`（`sys.extended_properties`）。
- プロシージャ/関数: `sys.procedures` / `sys.objects`（`type` が `FN`,`IF`,`TF`）。
- 列: `sys.columns` ＋ 型名（`TYPE_NAME` + 長さ/精度）、主キーは `sys.indexes.is_primary_key`。
- 識別子は `QUOTENAME()` ではなく、Rust側で `[` `]` を使い `]` を `]]` にエスケープして組み立てる。値は `@p1` でバインド。

### ODBC（Access 等）
階層: `接続 → db:<接続名やカタログ名> → folder:tables / folder:views → table/view → column`。
- `SQLTables`（`TABLE`, `VIEW`。Access の `MSys*` は除外）、`SQLColumns`、`SQLPrimaryKeys` を使う。
- AccessのODBCドライバーで主キー・インデックスを取得できない場合、ユーザー承認によりACE OLE DBの一時的な追加接続を使用してよい。ACEが利用できない場合や排他ロック中は、取得できなかった旨を表示する。
- Access の「クエリ」は `VIEW` として出る。
- コメントは取得できないことが多い（`sub` は空でよい）。

## `schema()`（補完用）
ツリーとは別に、**接続中DBの全テーブル（とビュー）と、その列名**を一括で返す（`Schema.tables = Vec<(テーブル名, Vec<列名>)>`）。
- 1回のSQLで取得できるようにする（テーブルごとに問い合わせない）。
- **上限**: テーブル 5,000 件、列 100,000 件で打ち切る（巨大DBでメモリを使い切らない）。
- スキーマ付きDBでは、現在のスキーマ（PostgreSQLは `current_schema()`、SQL Serverは `SCHEMA_NAME()`）以外のテーブルは `スキーマ名.テーブル名` で入れる。

## エラー
- 権限が無い・DBが存在しない場合は `Error::Sql` で日本語メッセージ（「このDBを開く権限がありません」等）にする。UIはエラーをステータスバーに表示するだけで、ツリーは壊れない。
- 子が0件の場合は空配列を返す（UIは「（なし）」と表示する）。

## 受け入れ条件
- `core/tests/sqlite.rs::catalog_tree_sqlite` が通る（`#[ignore]` を外す）。
- 各DBの結合テスト（`#[ignore]`）で、**テーブル・ビュー・主キー列・コメント**が取れること。
- **識別子に `"` `'` `]` `;` を含むテーブル名**（例 `we"ird`）でも `list_children` が壊れず、SQLインジェクションにならないこと（SQLiteのテストで必ず確認する）。
- 1万テーブルのDBでもツリーのフォルダ展開が3秒以内（`count` は省略してよい）。
