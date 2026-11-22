# フェーズ1〜9の確認状況（2026-11-21）

この表は完了宣言ではなく、仕様と現時点の証拠・残件の整理。ユーザーが停止した画面操作は再開していない。RC5は配布候補であり、正式リリースとは扱わない。

| フェーズ | 確認できた根拠 | 完了を判断するうえで残ること |
|---|---|---|
| 1 SQLite・ツリー | `core/tests/sqlite.rs` の通常39件、別実行の複合主キー生成DDL試験、専用SQLiteの過去のWindows画面確認。詳細: `phase-1-sqlite-tree.md` | RC5インストーラー経由の全操作と別PCを未確認。1万テーブルの過去の測定はコア単体であり画面描画を含まない。 |
| 2 Excel | `core/src/excel.rs` の読み戻しテスト、100万行の過去の専用試験、別識別子の検証アプリでSQLite・Accessの単一SELECTを保存して読み戻し。詳細: `phase-2-excel.md`、`release-0.1.md` | RC5製品版からの一連操作、全DBの画面出力、別PCを未確認。合計100万行を超える出力は上限エラーであり、無制限の出力は提供しない。 |
| 3 補完 | `core/src/complete.rs` の受け入れテスト、5,000表・最大10万列のコア単体測定。MySQL・MariaDBで日本語スキーマを取得。詳細: `phase-3-completion.md`、`phase-5-mysql.md` | 今回の測定では逆順の最大値が10msを超え、常時10ms以内とは確認できない。RC5での全DBの画面操作・通信込みの性能と別PCも未確認。 |
| 4 整形 | `core/src/format.rs` のゴールデン・冪等性、各DBの実行前後の結果比較。単一SELECT項目は同じ行に置くユーザー回答を反映。詳細: `phase-4-format.md` | RC5の画面での一連操作と全SQL構文の意味保存は未確認。 |
| 5 MySQL・MariaDB | MySQL 8.4.13の専用DB対象18件、MariaDB 11.4.13の専用DB20件。型・日本語・DDL・Tx・読み取り専用等を含む。詳細: `phase-5-mysql.md` | MySQLのWindows固有OUTFILE試験は今回対象外（過去の8.4で実施）。RC5画面・TLSの各構成・別PCを未確認。 |
| 6 PostgreSQL | PostgreSQL 15.15の専用DB統合テスト20件成功。詳細: `phase-6-postgres.md` | RC5インストーラー経由の画面、TLSの各構成、他バージョン・別PCは未確認。 |
| 7 SQL Server | 2022 Developer専用DB統合テスト15件成功。MONEYの精度とExcel読み戻しを含む。詳細: `phase-7-sqlserver.md` | RC5画面の精度表示、全認証方式・他バージョン・別PCは未確認。 |
| 8 ODBC・Access | 専用Accessファイルで主キー・インデックス・型・Tx等を確認。RC5同梱ワーカーを抽出して空DB・ビュー0件/1件・停止後ロールバック・高精度小数を確認。詳細: `phase-8-odbc.md` | RC5のAccess実画面と別PC、全Access型・構成は未確認。Oracle・汎用ODBCは安全上RC5で利用制限され、正式対応を満たしていない。 |
| 9 UI・配布 | 分離した検証用アプリでSQLite・Accessの個別操作とExcel出力を確認。RC5のビルド・ハッシュを確認。詳細: `phase-9-ui.md`、`release-0.1.md` | RC5そのもののインストール、指定されたSQLiteの一連操作、10万行の画面応答、別PCインストールを未確認。画面操作の再開はユーザーの回答待ち。 |

RC5では自動比較と複数DB結合も安全上制限している。インストーラーは未署名。仕様書と現状に差がある箇所は、個別の作業記録とリリースノートを参照する。テスト中のパスワードは記録しない。
