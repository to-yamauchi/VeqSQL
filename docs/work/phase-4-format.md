# フェーズ4: SQL整形

## Accessの整形前後の実DB検証開始（2026-11-21）
- 依頼: 専用AccessファイルでSQL整形前後の結果と冪等性を確認し、Accessの日付・日本語識別子・関数・コメント・パラメータを扱う。
- 完了条件: 単一・複数項目のSELECTを含む複数ケースで値・列・再整形結果を確認し、失敗や未検証の構文を記録する。
- 変更予定: `core/tests/odbc.rs`、必要な整形修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 専用Access `.accdb` と64bit Access ODBCで、単一・複数SELECT項目、日本語の角括弧付き識別子、IIF、コメント、日付リテラル、パラメータを含む5ケースの整形前後の列・行一致と冪等性を確認した。通常ODBC経路に加え、テスト用フックを含まない製品候補ワーカー経路でも同じ5ケースが成功した。
- 検証: `access_formatting_preserves_query_results` 1件、`access_worker_formatting_preserves_query_results` 1件成功。製品候補ワーカーの既存大量結果1件とTauri境界のAccess接続・複数DB結合・停止3件も成功。専用ファイルと一時ワーカーは後片付け済み。追加依存・製品コード変更なし。
- 未検証: Windows実画面からの整形、インストーラー経由、他Accessドライバー・すべてのAccess構文、別PC。今回インストーラーは未更新。変更: `core/tests/odbc.rs`、`core/tests/odbc_worker_bridge.rs`、`core/tests/odbc_worker_release_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Server実DBでの整形検証開始（2026-11-20）
- 依頼: 単一・複数SELECT項目の整形でSQLの結果が変わらないことをSQL Server実DBでも確認する。
- 完了条件: 専用SQL Serverで単一・複数項目、関数、CASE、サブクエリ、コメント、パラメータの整形前後を比較する。検証用サーバーは停止・削除する。
- 変更予定: `core/tests/mssql.rs`、必要に応じて整形コード、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Server実DBでの整形検証（2026-11-20）
- 状態: 一部完了。ユーザー承認済みの専用SQL Server 2022 Developerコンテナーで、単一・複数項目、関数、CASE、サブクエリ、コメント、パラメータを含む6ケースの整形前後の列・行の一致と冪等性を確認した。実DBの結合テスト1件成功。
- 検証: コア全機能テスト80件成功・46件ignore（SQL Server実DB試験は別途実行）、全ターゲットClippyと `cargo fmt --all --check` 成功。SQLx PostgreSQL同梱依存から上流由来の警告3件あり。
- 終了処理: 専用サービスを停止し登録を削除。停止後にDocker Desktopも停止していたため再起動し、Linuxエンジンが応答することとテスト用コンテナーが残っていないことを確認した。
- 未検証・申し送り: SQL Server画面での整形操作、SQL Serverの他バージョン、配布用インストーラーと別PCは未確認。製品コード・依存追加なし。
- 変更: `core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 整形結果のPostgreSQL・MariaDB検証開始（2026-11-19）
- 依頼内容: `docs/specs/09-sql-format.md` のSQLの意味を保つ要件をSQLiteに加えPostgreSQLとMariaDBの実DBで確認する。
- 完了条件: 一時テーブルを使い、単一・複数項目、関数、CASE、サブクエリ、コメント、パラメータについて整形前後の列・行と冪等性を確認する。
- 変更予定: `core/tests/common/format_cases.rs`、`core/tests/postgres.rs`、`core/tests/mysql.rs`、必要なら整形処理、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## 整形結果のSQLite実行検証開始（2026-11-19）
- 依頼内容: `docs/specs/09-sql-format.md` の「整形でSQLの意味を変えない」要件を、SQLiteの実DBで検証する。
- 完了条件: 単一・複数項目、関数、CASE、サブクエリ、コメント、パラメータを含むSQLについて、整形前後の列と結果が一致することを確認する。
- 変更予定: `core/tests/sqlite.rs`、必要に応じて整形処理とUI、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SELECT項目の仕様確定と修正開始（2026-11-19）
- ユーザー回答: SELECT項目が1つなら `SELECT 項目` と同じ行、2つ以上なら次の行から1項目ずつ配置する。ゴールデンもこの仕様に更新してよい。
- 完了条件: 単一・複数項目、関数やCASE内のカンマ、サブクエリ、コメント、冪等性、既存ゴールデンと性能を確認する。実機確認は別途行い、未確認なら完了としない。
- 変更予定: `core/src/format.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、`docs/specs/09-sql-format.md`、`docs/specs/fixtures/format_cases.json`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 依頼内容・完了条件
仕様09に従いRust版SQL整形を実装し、ゴールデン3件、冪等性、追加条件とClippyを通す。

## 変更予定ファイル
core/src/format.rs、必要に応じて依存関係とui/app.js、HANDOFF.md、docs/work/CHANGELOG.md、本記録。

## 作業ログ・判断
- 2026-11-19: 仕様、ゴールデン、既存JS整形器を確認。実装は未着手。
- 文字コード変換で破損した記録を復元。

## 作業ログ（2026-11-19）
- Rust版の字句解析と整形を実装し、ゴールデン3件、冪等性、コメント、日本語、閉じていない文字列、方言固有構文の保護をテスト。
- Tauriでは `format_sql` コマンドを呼び、ブラウザ単体では既存JS版を使用するよう `ui/app.js` を変更。非同期応答中にエディタやタブが変わった場合は結果を適用しない。
- 未対応の方言固有構文は、意味を変えないよう入力をそのまま返す。

## 状態
一部完了。仕様の矛盾はユーザー回答により解消し、ゴールデンとSQLiteでの実行検証は通過。Tauri画面での実動作確認が必要。

## テスト結果
- `cargo test -p safesql-core format::tests -- --nocapture`: 4 passed、0 failed、0 ignored。104,000文字を約54msで整形（当該環境・デバッグビルドの1回の測定）。
- `cargo test -p safesql-core`: 25 passed、0 failed、7 ignored（SQLiteの既存ignore）。
- `cargo clippy -p safesql-core -- -D warnings`: 成功。
- `node --check ui/app.js`: 成功。Tauri画面・実DBでの確認は未実行。

## 要確認事項・既知の問題
- SELECT項目の矛盾はユーザー回答で解消。単一項目は同じ行、複数項目は次行から1項目ずつとし、仕様とゴールデンを更新した。
- 対応していない方言の構文では整形せず元のSQLを返す。実際に扱うSQLの追加検証が必要。
- SQLite受け入れの残件はフェーズ1記録を参照。

## 変更ファイル・申し送り・依存
`core/src/format.rs`、`ui/app.js`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。追加依存なし。次のフェーズでもSQLの意味を変えないこととUI実機確認に注意する。

## SELECT項目の修正結果（2026-11-19）
- 状態: 一部完了。Rustとブラウザモックの両方で単一項目は同じ行、複数項目は次行から配置。関数・CASE・サブクエリ内のカンマを項目の区切りと誤認しないようにし、仕様書とサブクエリを含むゴールデンを更新した。
- 整形テスト5件、UIテスト9件、全機能コアテスト53件が成功（外部DBテスト25件ignore）。104,000文字の整形は今回のデバッグ環境で50.296ms。Clippy初回は条件分岐の指摘で失敗し、修正後に成功した。
- Windows実機での整形操作は画面入力のアクセス拒否により未確認。リリース版インストーラーはAccess接続の仕様例外の承認待ちにより未更新。追加依存なし。

## 整形結果のSQLite実行検証結果（2026-11-19）
- 状態: 一部完了。SQLiteメモリDBで、文字列・複数項目・関数・CASE・サブクエリ・コメント・名前付きパラメータの6ケースについて、整形前後の列名と行が一致し、再整形しても同じ結果になることを確認した。
- `cargo test -p safesql-core --test sqlite formatting_preserves_sqlite_query_results -- --nocapture`: 1件成功。`cargo test -p safesql-core --all-features`: 54件成功、0件失敗、25件ignore。ClippyとRust整形チェック成功。
- Tauri実機での整形操作、他DBのSQLでの網羅的検証は未実施。変更は `core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## 整形結果のPostgreSQL・MariaDB検証結果（2026-11-19）
- 状態: 一部完了。PostgreSQL 15とMariaDB 11.4の専用DBで、一時テーブルを使用し6ケースの整形前後の列・行の一致と冪等性を確認した。各DBの `formatted_queries_preserve_results` は1件成功・0件失敗。
- 全機能テストは54件成功・0件失敗・27件ignore。ClippyとRust整形チェック成功。追加依存なし。
- 接続終了により一時テーブルは破棄され、両検証サーバーは停止・サービス登録削除済み。一時DBディレクトリは残存。Windows画面での実機操作、SQL Serverでの検証は未実施。
- 変更: `core/tests/common/format_cases.rs`、`core/tests/postgres.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コードの変更なし。
# MySQL整形試験の一時テーブル制約対応（2026-11-19）
- 共通の入れ子SELECT検証で一時テーブルを2回参照していたため、MySQL 8.4では `Can't reopen table` が発生。内側を導出表に変更し、MySQL 8.4、MariaDB 11.4、PostgreSQL 15の専用実DBで整形前後の結果一致を再確認した。SQLiteの関連自動テストも成功。

