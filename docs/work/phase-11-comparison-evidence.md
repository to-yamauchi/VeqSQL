# フェーズ11: SELECT結果の比較エビデンス

## 比較結果の前後交互表示（2026-11-21）
- 状態: 一部完了。比較画面を単一の表に変更し、対応する「変更前」「変更後」を交互に表示する。差分・追加・削除は色分けし、片側が存在しない行は空の相手行を示す。日本語・英語に対応し、大量行は仮想表示する。
- 最上位 ORDER BY の結果順を優先する。指定がない場合や、追加・削除などで前後の相対順を一意に決められない場合は、比較キーとは別に並べ替え列と昇順・降順を選択する。文字列の画面上の順序は DB の照合順序と異なる場合がある。Excel の既存の前後表示は維持する。
- 検証: 比較 UI 自動テスト16件、UI 全体142件成功。専用 SQLite と Windows 実画面で、並べ替え列の選択、前後交互表示、差分色、および ORDER BY id DESC の順序を確認。追加と削除が混在する場合の選択画面は自動テストで確認し、実画面では未確認。
- 未検証・申し送り: 本変更を含むインストーラー経由の動作、別 PC、他 DB での今回の表示は未検証。既存の Access・Oracle 対応等の残件も継続する。追加依存ライブラリなし。
- 変更: `ui/app.js`, `ui/index.html`, `ui/style.css`, `ui/i18n.js`, `ui/tests/evidence.test.cjs`, `docs/specs/12-comparison-evidence.md`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。専用 UI 試験設定 `src-tauri/tauri.sqlite-ui-check-20261121c.conf.json` を使用。
- 試験中にデスクトップの `result.xlsx` を上書きした件はユーザーに報告し、検証用のため復元不要との回答を得た。
- 回帰・配布: `build-worker-preview.ps1` 成功。コア108件成功・4件対象外、UI 142件成功、アプリ34件成功・24件対象外。試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-paired-rows-preview-20261121-setup.exe`、SHA-256 `1C1CC757B7574A14035D5A4CEC8EDB1519B5EE8752792F181DAD5ECE73CE3207`。インストール操作は未実施。

## 比較結果の交互表示開始（2026-11-21）
- 依頼: `docs/specs/12-comparison-evidence.md` の結果画面を1表にまとめ、対応する変更前・変更後を交互に表示し、ソートキーに沿って並べる。
- 完了条件: 通常・変更・追加・削除の行を前後対応で表示し、差分色、日英表示、大量結果の応答性、ソートとユーザー選択を確認する。ExcelとDB操作の既存挙動を維持する。
- 変更予定: `ui/app.js`、`ui/style.css`、必要な日英表示・テスト、仕様書、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## PostgreSQL文字列の解釈差による比較再実行防止開始（2026-11-21）
- 依頼: `docs/specs/12-comparison-evidence.md` の比較再実行で、PostgreSQLのバックスラッシュ解釈差によりSELECT中のシーケンス操作を見逃さない。
- 完了条件: 標準文字列とエスケープ文字列の解釈結果が異なるSQLを比較再実行時に拒否し、曖昧でないSQLを維持する。専用PostgreSQLと回帰試験で確認する。
- 変更予定: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/tests/postgres.rs`、画面翻訳・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。比較前にPostgreSQL文字列のバックスラッシュをエスケープとして扱う場合と扱わない場合の字句解釈を比較し、異なる場合は日英メッセージを出して再実行を拒否する。両方で同じ解釈となる文字列、コメント、通常SQL実行は維持。
- 検証: 単体判定1件と日英翻訳11件成功。専用PostgreSQL 15.15の実DB試験1件で、標準設定の下で文字列直後にある `nextval` が通常実行され、比較再実行は拒否されることを確認。専用コンテナー削除済み。
- 回帰・配布: `build-worker-preview.ps1` のコア・UI・アプリ自動テストとNSISビルド成功（環境依存試験は対象外）。`dist/SafeSQL_0.1.0_x64-comparison-postgres-strings-preview-20261121-setup.exe`、SHA-256 `ADE3B84DA4D5FBB9556EFAF34BAA0B5BE032526E6A1ABDD8FC530984D26BF8B1`。追加依存なし。
- 制限・申し送り: 比較機能の保護であり、副作用を持つ任意の関数の完全な検出はできない。通常実行・読み取り専用接続の字句解釈差への影響は別途調査が必要。実画面・インストール・別PCは未検証。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/tests/postgres.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記試用インストーラー。

## PostgreSQL Unicode引用識別子の比較再実行防止開始（2026-11-21）
- 依頼: `docs/specs/12-comparison-evidence.md` の比較再実行で、PostgreSQLのUnicodeエスケープ付き引用識別子によるシーケンス操作を見逃さない。
- 完了条件: Unicode引用形式による実際のシーケンス関数を専用DBで通常実行でき、比較再実行は拒否する。通常のSELECTと文字列・コメントを維持する。制限と検証結果を記録する。
- 変更予定: `core/src/conn.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。PostgreSQLの `U&"..."` Unicodeエスケープ付き引用識別子を含むSQLは、比較用SELECTとして再実行しない。文字列・コメント内の同じ表記と通常SQLの実行は維持する。
- 判断・制限: 識別子が安全な列名の場合も比較再実行を拒否する。任意の関数・SQL構文の副作用を完全に判別するものではない。
- 検証: `cargo test -p safesql-core --all-features --locked --offline --lib comparison_only_accepts_a_single_read_only_select` 1件成功。`core/tests/postgres_comparison_cte_probe.ps1` の専用PostgreSQL 15.15でUnicode表記の `nextval` が通常実行で動き、比較再実行を拒否し、シーケンスが余分に進まないことを確認。実DB対象1件成功、専用コンテナー削除済み。
- 回帰・配布: `build-worker-preview.ps1` でコア106件成功・4件対象外、UI全件成功、アプリ34件成功・24件環境依存で対象外、NSISビルド成功。試用版 `dist/SafeSQL_0.1.0_x64-comparison-unicode-identifier-preview-20261121-setup.exe`、SHA-256 `2C07C21FE757E2863BD027A056FB6573407E639190BCB715692871DE3EC34FE4`。実画面、インストール・別PCは未検証。追加依存なし。
- 変更: `core/src/conn.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記試用インストーラー。

## シーケンス操作を含むSELECTの比較再実行防止開始（2026-11-21）
- 依頼: `docs/specs/12-comparison-evidence.md` のSELECTのみ再実行で、SELECT中のシーケンス操作を繰り返さない。
- 完了条件: PostgreSQLの `nextval` / `setval` とSQL Serverの `NEXT VALUE FOR` を比較再実行時に拒否し、通常SELECTや文字列・コメントを維持する。テストし、対応範囲と残る制約を記録する。
- 変更予定: `core/src/conn.rs`、関連テスト・必要な翻訳、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。PostgreSQLの `nextval`・`setval` とSQL Serverの `NEXT VALUE FOR` を含む可能性があるSELECTは比較再実行時に拒否し、日本語・英語で理由を表示する。通常のSQL実行は変更しない。
- 判断: PostgreSQLの同名の未引用識別子、および原文中の引用付き関数名に見える文字列も安全側で拒否する場合がある。任意のユーザー定義関数等の副作用を網羅的に検出する仕組みではない。Oracle CLOBの既存警告・比較拒否も継続。[PostgreSQLのシーケンス関数](https://www.postgresql.org/docs/current/functions-sequence.html)、[SQL ServerのNEXT VALUE FOR](https://learn.microsoft.com/en-us/sql/t-sql/functions/next-value-for-transact-sql)を参照。
- 検証: 専用PostgreSQL 15.15とSQL Server 2022 Developerで各対象実DB試験1件成功。通常実行時のシーケンス進行、比較拒否、次の値が余分に進まないことを確認。両専用コンテナー削除済み。単体判定1件、全体コア106件成功・4件対象外、UI136件成功、アプリ34件成功・24件環境依存で対象外。依存SQLxに既存警告あり。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-comparison-sequence-preview-20261121-setup.exe` を生成。SHA-256 `1F9F24190F66A94CD4F5ECFB6D67C3C49FE9124CD761F0316DD4DAB9D688CA9E`。実インストール・実画面・別PCは未検証。追加依存なし。
- 変更: `core/src/conn.rs`、`core/tests/postgres.rs`、`core/tests/mssql.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記試用インストーラー。

## Access比較Excelの実アプリ検証（2026-11-21）
- 状態: 検証した構成で成功。専用Access `.accdb`、64bit ODBC、テストフックなしの製品候補ワーカーと Microsoft Excel 16.0.20527.20196 を使用。
- 結果: 同一トランザクションでの更新前後を比較して出力し、Excel COMで変更前後の日本語の値、変更セルの黄色、未変更キーセル、日時・接続先ヘッダーを読み取り確認。ロールバック後の元の値も確認した。
- テスト: `core/tests/odbc_worker_release_probe.ps1 -VerifyExcel` 成功。Tauri側4件とワーカー側2件が成功。専用ファイルとExcelインスタンスは終了・後片付け済み。
- 変更: 試験専用のxlsxコピー出力とExcel読み取り検証を追加。製品コード・依存ライブラリ・インストーラーの変更なし。
- 未検証: SafeSQLの実画面操作、Excel画面の目視、インストーラー経由・別PC、他のAccess構成。Oracleの既知のCLOB問題は継続。
- 依頼: 専用Accessと製品候補ワーカーから生成した比較xlsxをMicrosoft Excel自身で開き、前後の値・差分色・ヘッダーを確認する。
- 完了条件: 専用データのみを使い、Excelで変更セルと未変更セルの色を区別し、日時・接続先を確認する。Excelインスタンスと一時ファイルを終了・削除する。
- 変更予定: `src-tauri/src/main.rs` の専用テスト、`core/tests/odbc_worker_release_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access製品候補の比較エビデンス検証開始（2026-11-21）
- 依頼: 専用Accessファイルと配布候補ワーカーで、同じ接続・未コミット更新の前後をSELECTし、比較とExcel出力を確認する。
- 完了条件: Tauri実行境界で更新前SELECT→更新→SELECTのみ再実行、差分・Excel読み戻し・ロールバック後の元値を検証する。専用データを後片付けする。
- 変更予定: `src-tauri/src/main.rs` の実DB試験、既存の製品候補ワーカー検証スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 専用Access `.accdb`・64bit ODBC・テストフックなし製品候補ワーカーを使い、Tauri実行境界で同一トランザクションの更新前SELECT→UPDATE→SELECTのみ再実行を確認。日本語の変更前後の差分と比較xlsxの値を読み戻し、ロールバック後に元の値へ戻ることを確認した。
- 検証: `core/tests/odbc_worker_release_probe.ps1` は対象の比較試験1件を含むTauri境界4件と、ワーカーの大量結果・整形2件が成功。専用Accessファイルと一時ワーカーは後片付け済み。追加依存なし。
- 未検証: SafeSQL実画面の操作、Microsoft Excel上の色、実インストーラー配置・別PC、他Access構成。Oracle CLOB問題は継続。製品コード・インストーラー変更なし。変更: `src-tauri/src/main.rs` の試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Serverのロックヒントと比較開始（2026-11-21）
- 依頼: SQL Serverの明示的な強いロックヒントを含むSELECTを、比較の自動再実行から除外する。通常実行は変更しない。
- 完了条件: WITHあり・なしの代表的なロックヒントの通常実行と再実行拒否、通常SELECT・引用識別子・コメントを専用SQL Serverと単体試験で確認する。
- 判断: [Microsoftのテーブルヒント](https://learn.microsoft.com/en-us/sql/t-sql/queries/hints-transact-sql-table)では更新・排他ロック等がトランザクション中に保持され得る。ヒントの判定があいまいな場合は比較再実行を安全側で拒否する。
- 変更予定: `core/src/conn.rs`、`core/src/sqlutil.rs`、`core/tests/mssql.rs`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。比較再実行ではSQL Serverの `UPDLOCK`、`XLOCK`、`TABLOCKX`、`HOLDLOCK`、`REPEATABLEREAD`、`SERIALIZABLE` が括弧内にあるSQLを安全側で拒否する。通常SQL実行は変更しない。括弧内の同名の未引用識別子も拒否される場合があり、識別子なら `[]` で囲むよう日英で案内する。
- 検証: 修正前の単体試験で `WITH (UPDLOCK)` が再実行可能と判定され失敗。修正後、専用SQL Server 2022 DeveloperでWITHあり・なしの6種のヒントを通常実行し比較時は拒否。引用識別子・文字列・通常コメント・NOLOCKは維持。専用実DB試験1件、単体検査1件、UI136件、コアClippy成功。専用コンテナー削除済み。追加依存なし。
- 未検証: SQL Serverのすべてのヒントと構文、他バージョン、実画面・インストール操作・別PC。変更: `core/src/conn.rs`、`core/src/sqlutil.rs`、`core/tests/mssql.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-comparison-lock-safety-preview-20261121-setup.exe` を生成。SHA-256 `27324C907A03CD57221E15F0247D72334328C328CC5C35FB1FA9B0F122C53720`。コア・UI136件・Tauri34件の自動テストとNSISビルド成功。インストール操作・別PCは未検証。

## ロック付きSELECTの比較再実行防止開始（2026-11-21）
- 依頼: 比較のためのSELECT再実行で、PostgreSQLおよびMySQL・MariaDBの明示的なロック取得を伴う構文を拒否する。
- 完了条件: 通常SELECT・文字列・コメントを維持し、各ロック句を単体試験と専用DBで検証する。SQLを初回実行する動作は変更しない。
- 根拠: [PostgreSQL SELECTのロック句](https://www.postgresql.org/docs/current/sql-select.html)。変更予定: `core/src/conn.rs`、専用DB試験、翻訳・UIテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。比較再実行ではPostgreSQLの `FOR SHARE`、`FOR KEY SHARE`、`FOR NO KEY UPDATE` とMySQL・MariaDBの `FOR SHARE`、`LOCK IN SHARE MODE` を拒否する。既存の `FOR UPDATE` 拒否を維持し、文字列・コメント内は判定対象にしない。通常SQLの実行は変更せず、拒否理由は日英対応。
- 検証: 修正前は `FOR SHARE` の拒否試験が失敗、修正後は成功。専用PostgreSQL 15.15では4種類のロック付きSELECTの通常実行と比較拒否を確認。専用MySQL 8.4.0・MariaDB 11.4.13では `LOCK IN SHARE MODE` の通常実行と比較拒否を各1件確認し、`FOR SHARE` の判定も確認。UI136件とコアClippy成功。専用コンテナーとサービスは停止・削除済み。既存の専用データ領域は保持。追加依存なし。
- 未検証: SQL Serverのロックヒント、他バージョン、実画面、インストール操作・別PC。今回インストーラーは未更新。変更: `core/src/conn.rs`、`core/tests/postgres.rs`、`core/tests/mysql.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MySQL実行可能コメントの比較再実行防止開始（2026-11-21）
- 依頼: 比較のSELECT再実行時にMySQL・MariaDBの実行可能コメントを通常コメントとして扱い、隠れた副作用を再実行しないようにする。
- 完了条件: `/*! ... */` と `/*M! ... */` を比較前に拒否し、通常コメントや文字列は維持する。専用MySQL・MariaDBと自動試験で再実行拒否を確認する。
- 変更予定: `core/src/conn.rs`、`core/tests/mysql.rs`、`ui/i18n.js`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。MySQL・MariaDBの比較再実行では実行可能コメントを含むSQLを事前に拒否し、通常コメントや文字列内の同じ文字列は許可する。初回の通常SQL実行の仕様は変更していない。拒否理由の日英表示を追加した。
- 検証: 修正前の単体試験で `/*! ... */` が再実行可能と判定される失敗を再現し、修正後は成功。専用MySQL 8.4.0・MariaDB 11.4.13で通常のWITH比較と危険候補の再実行拒否を各1件確認。危険SQL自体は実行していない。両専用サービスは停止・登録削除済み。
- 回帰と試用版: コア106件成功・4件対象外、UI136件成功、Tauri34件成功・23件対象外。NSISビルド成功。`dist/SafeSQL_0.1.0_x64-comparison-comment-safety-preview-20261121-setup.exe`、SHA-256 `0BE64444C45E8C14AC22392B4BC8DBED0E10AFFF8B3DC4B4A563134BD4EE9E24`。追加依存なし。
- 失敗と改善: 専用MySQLの起動要求は待機時間を超えたが、後から同じプロセスのリスナーが起動しサービス管理へ接続されたことを確認し、再起動せず試験した。既存の専用データ領域は保持。
- 未検証: Windows実画面、危険SQL実行の再現、他バージョン・インストール操作・別PC。変更: 変更予定と試用インストーラー。

## MySQLのWITH比較実DB検証開始（2026-11-21）
- 依頼: 既存の専用MySQL 8.4検証用データ領域を使い、WITH SELECTの比較・更新拒否・ロールバック・Excel読み戻しを確認する。業務DBは使わない。
- 完了条件: 専用サービスをローカル専用で一時起動して対象試験を通し、終了後に停止・登録削除する。既存の専用検証データは削除しない。
- 変更予定: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、必要なテスト修正。
- 結果: 既存の専用MySQL 8.4.0 x64で、同一接続の未コミット更新をWITH SELECTで再取得し変更セルを比較。WITH UPDATE・複数文の再実行を拒否し、ロールバック後に元値を確認。比較xlsxの更新前10・更新後11を読み戻した。
- 検証: `comparison_with_select_preserves_transaction_and_refuses_updates` 実DB試験1件成功。専用サービスは停止・登録削除済み。既存の専用データ領域は保持。通信はループバックに限定し、TLSは未検証。追加依存なし。
- 失敗と改善: 接続元の名前解決を無効にして起動した初回は専用アカウントが接続拒否された。サービスを停止して名前解決を許可し、再起動後の試験は成功した。
- 未検証: Windows実画面、Microsoft Excel上の色、他MySQLバージョン・インストーラー経由・別PC。製品コード・インストーラー変更なし。変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MariaDBのWITH比較実DB検証開始（2026-11-21）
- 依頼: WITH SELECTの再実行と更新文の拒否を専用MariaDBで検証する。
- 完了条件: 専用DBの未コミット更新を比較し、更新文の再実行拒否、ロールバックとExcel読み戻しを確認する。専用サービスを停止し、他のDBに影響させない。
- 変更予定: `core/tests/mysql.rs`、専用データディレクトリ、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 専用MariaDB 11.4.13 x64で、同じ接続の未コミット更新をWITH SELECTで再取得し変更セルを比較。WITH UPDATE・複数文の再実行を拒否し、ロールバック後の元値を確認した。比較xlsxの更新前10・更新後11を読み戻した。
- 検証: `comparison_with_select_preserves_transaction_and_refuses_updates` 実DB試験1件成功。専用サービスは停止・登録削除済み。通信は同一PCのループバックに限定し、TLSは未検証。追加依存なし。
- 失敗と後片付け: 最初のサービス起動はコマンドの引用方法が合わずリスナーが起動せず失敗。失敗の確定後に引用を修正し再試験した。専用データディレクトリ `D:\SafeSQL-mariadb-cte-20261121` の再帰削除は自動実行審査により「ポリシーによりブロック」と拒否され、再試行せず残存。
- 未検証: Windows実画面、Microsoft Excel上の色、MySQL実DB・他MariaDBバージョン・インストーラー経由・別PC。製品コード・インストーラー変更なし。変更: `core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL ServerのWITH比較実DB検証開始（2026-11-21）
- 依頼: WITH SELECTの再実行と更新文の拒否を専用SQL Server 2022で検証する。
- 完了条件: 同一接続の未コミット更新を比較し、更新CTEとセミコロンなしの後続更新を拒否、ロールバックとExcel読み戻しを確認する。専用コンテナーを終了・削除する。
- 変更予定: `core/tests/mssql.rs`、専用検証スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 専用SQL Server 2022 Developerで、同じ接続の未コミット更新をWITH SELECTで再取得し、変更セルを比較。WITH UPDATEとセミコロンなし後続UPDATEを拒否し、ロールバック後に元値を確認した。比較xlsxの更新前10・更新後11を読み戻した。
- 検証: `core/tests/mssql_comparison_cte_probe.ps1` の実DB対象試験1件成功。アプリ接続は試験用CAで証明書を検証し、専用コンテナーは停止・削除済み。追加依存なし。
- 未検証: Windows実画面、Microsoft Excel上の色、他SQL Serverバージョン・インストーラー経由・別PC。製品コード・インストーラー変更なし。変更: 変更予定のとおり。

## PostgreSQLのWITH比較実DB検証開始（2026-11-21）
- 依頼: WITHで始まるSELECTを専用PostgreSQLで再実行し、更新を含むWITHは再実行前に拒否することを確認する。
- 完了条件: 専用DBの未コミット更新、SELECT再取得、変更比較、更新CTEの拒否とロールバックを検証する。業務DBを使わず、終了後に専用コンテナーを削除する。
- 変更予定: `core/tests/postgres.rs`、専用検証スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 専用PostgreSQL 15.15で、同一接続の未コミット更新をWITH SELECTで再取得し、変更箇所を比較した。更新を含むCTEを再実行前に拒否し、ロールバック後の元値を確認。生成した比較xlsxを読み戻して変更前10・変更後11を確認した。
- 検証: `core/tests/postgres_comparison_cte_probe.ps1` の実DB対象試験1件成功。Excel読み戻し追加前後で各1件成功。専用コンテナーを停止・削除済み。追加依存なし。
- 未検証: Windows実画面、Microsoft Excel上の色、他DB・インストーラー経由・別PC。変更: 変更予定のとおり。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-comparison-cte-preview-20261121-setup.exe` を生成。SHA-256 `C43D40984B6C64FA3C37F286B5DA49903576E80DB0DA7DA7B1442AC849A52B15`。コア106件・UI136件・Tauri自動テストとNSISビルド成功。インストール操作・別PCは未検証。

## WITHで始まるSELECTの比較開始（2026-11-21）
- 依頼: 共通テーブル式を使う読み取りSELECTも自動比較対象にする。更新文や更新を含むWITH文は自動再実行しない。
- 完了条件: UIとバックエンドの対象判定、単一文・読み取り専用検査、専用SQLiteでSELECT→UPDATE→再SELECTと更新再実行の防止を検証する。
- 変更予定: `core/src/conn.rs`、`core/src/sqlutil.rs`、`core/tests/sqlite.rs`、`ui/app.js`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部実装。WITHで始まりCTEの外側にSELECTを持つ結果を自動比較の候補とする。バックエンドで単一文と読み取り用SQLを再確認し、更新を含むWITH文、複数文、SQL Serverのセミコロンなし更新を拒否する。SELECT内の関数が再び実行される既存の注意は変わらない。
- 検証: UI136件成功。バックエンドのSELECT検査1件、専用SQLiteでWITH SELECT→UPDATE→SELECTと更新再実行防止1件、Tauri境界でWITH SELECTの再実行とWITH UPDATEの拒否1件成功。コア全機能Clippy成功（依存SQLxに警告）。追加依存なし。
- 未検証: Windows実画面、SQLite以外のWITH実DB、Excelアプリ・インストーラー・別PC。インストーラーは今回未更新。変更: 変更予定に加え `src-tauri/src/main.rs` の境界テスト。

## 浮動小数点ゼロの比較キー開始（2026-11-21）
- 依頼: 比較キーの `-0.0` と `0.0` が数値として等しい場合、前後で別行と誤判定しない。一意性検査でも同じ扱いにする。
- 完了条件: 前後一致・同一結果内の重複拒否・非ゼロや別型の区別を自動検証し、既存比較とExcel出力を回帰する。
- 変更予定: `core/src/comparison.rs`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。比較キーのシリアライズ時に浮動小数点の符号付きゼロを同じ値へ正規化し、行対応と重複検査の両方で同じキーとする。整数や文字列、非ゼロの浮動小数点との区別は保持する。
- 検証: 修正前の新規試験では、前後の `-0.0` / `0.0` が別行になり失敗。修正後はコア単体106件成功・4件対象外。SQLite実DBの `SELECT -0.0` と `SELECT 0.0` を用い、符号保持、同一行の照合、変更列とExcel生成を確認した試験1件成功。
- 未検証: Excelアプリでのセル色、SafeSQL実画面、他DB・インストーラー・別PC。依存追加・インストーラー更新なし。変更: `core/src/comparison.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 比較結果の画面表示開始（2026-11-20）
- 依頼: 比較前後を結果エリアに上下表示して差分を色分けし、Excel出力を結果側のアイコンへ移す。結果背景はライトで白、ダークで黒とする。
- 完了条件: 比較結果を画面に表示し、変更・追加・削除を区別する。既存の通常結果表示と出力を維持し、テーマと多数行の表示を検証する。実画面未確認の場合は記録する。
- 変更予定: `ui/index.html`、`ui/style.css`、`ui/app.js`、`src-tauri/src/main.rs`、`core/src/comparison.rs`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。比較タブに変更前後を上下表示し、変更・追加・削除をテーマ別の色で区別する。各表は仮想スクロールとし、Excel出力3種類は結果エリアのアイコンに移動。背景をライト白・ダーク黒に設定。
- 検証: UI自動テスト71件成功。10万行の表示範囲制限と差分クラスを検証。デバッグビルド成功。Windows実画面とExcelアプリ、別PCの見た目は未確認。追加依存なし。

## 背景色の実ファイル検証開始（2026-11-20）
- 依頼: `docs/specs/12-comparison-evidence.md` の色分けを生成したxlsxのセル書式で検証する。
- 完了条件: 並び替え・変更・追加・削除を含む結果から生成したxlsxのセルと背景色を照合し、失敗や未検証事項を記録する。
- 変更予定: `core/src/excel.rs` のテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 生成xlsxのセル書式をPython標準ライブラリで読み、変更2セル・削除行・追加行の色と、未変更セルに色が付かないことを確認。`cargo test -p safesql-core --all-features --locked --offline --lib evidence_file_marks_changed_added_and_deleted_cells -- --ignored` は1件成功。Excelアプリでの表示は未確認。

## 開始（2026-11-20）
- 依頼: `docs/specs/12-comparison-evidence.md` に従い、変更前後のSELECT結果をキー列で対応付け、上下に並べて変化を色分けしたExcelを出力する。SELECT単位でシートを分けるか、1シートにまとめるか選べるようにする。
- 完了条件: 更新前のSELECT、更新、SELECT再実行から比較・Excel出力までを確認し、変更・追加・削除、比較キーの重複、複数SELECTの両シート構成を検証する。未確認の実画面等を明記する。
- 変更予定: `core/src/excel.rs` または比較用モジュール、`src-tauri/src/main.rs`、`ui/app.js`、`ui/index.html`、`ui/style.css`、関連テスト、仕様書、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 判断: 比較キー列はユーザーが選択する。更新SQLは自動実行せず、明示的な操作で取得した結果を比較する。

## 作業ログ（2026-11-20）
- 状態: 一部実装。比較キーで並べ替えを考慮して行を照合し、変更セル・追加行・削除行を判定する処理を追加。キー重複、列構成不一致、行数打ち切り、バイナリなど比較できない値を拒否する。
- 前後の表を上下に配置し、変更・追加・削除を色分けするExcel生成処理を追加。SELECTごとのシート分割と1シートへの縦配置の両方を用意したが、画面・Tauriコマンドにはまだ接続していない。
- 検証: `cargo test -p safesql-core --all-features --locked --offline comparison::tests` 2件成功・0件失敗。`cargo check -p safesql-core --all-features --locked --offline` 成功。Excel生成の読み戻し、UI、Windows実画面、SELECT→UPDATE→SELECTの実DB通し試験は未実行。通常全件テストは今回未実行。
- 変更: `core/src/comparison.rs`、`core/src/lib.rs`、`core/src/excel.rs`、`docs/specs/12-comparison-evidence.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。
- 申し送り: 比較前後の保存と比較キー選択、複数SELECTの管理、出力オプションとTauri接続、生成Excelの値・色・行数・例外の検証が必要。現状は利用者が画面から使えない。

## 画面連携と検証用インストーラー（2026-11-20）
- 状態: 一部完了。表示中の結果を比較前・比較後として記録し、複合キーを選んで複数の比較を蓄積する画面とTauriコマンドを追加。出力時に個別シートまたは1シートの縦配置を選べる。比較前後の接続先・列構成が異なる場合は中止する。記録はアプリのメモリ上に保持し、画面から消去できる。
- 検証: `cargo test -p safesql-core --all-features --locked --offline evidence_exports_both_layouts_with_safe_values` 1件成功。SQLite専用 `select_update_select_creates_comparison_evidence` 1件成功（実DBでSELECT→UPDATE→SELECT→Excel値の読み戻し）。UI既存68件と `node --test --test-reporter=dot ui/tests/evidence.test.cjs` 1件成功。コア全ターゲットClippyとデバッグビルド成功。Excelの背景色の実ファイル検証、Windows画面操作、Excelアプリ、別PC、その他DBでの通し検証、通常全件テストは未実施。
- インストーラー: `cargo tauri build --bundles nsis -- --locked --offline` 成功。既存候補を残し、`dist/SafeSQL_0.1.0_x64-evidence-preview-20261120-setup.exe` に別名保存。SHA-256 `2E15BF7572F8739238AC73D876FDA0F24349CDB89ED5C516532412721C1973DB`。インストール・起動・画面・別PCは未確認の検証用候補。
- 制限・申し送り: 比較する2つの結果が同じSELECTであるかは使用者が確認する必要がある。キーの重複やバイナリなどは出力時に拒否する。色の実ファイル検証と実画面操作が残る。追加依存なし。
- 変更: `core/src/comparison.rs`、`core/src/lib.rs`、`core/src/excel.rs`、`core/tests/sqlite.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/index.html`、`ui/tests/evidence.test.cjs`、仕様書、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記インストーラー。

- 作業開始: 既存の比較記録ボタンを廃止し、SQL実行横のチェックで成功済みSELECTのみを再実行して前後比較する。比較キー選択、結果画面、右上Excel出力（シート方式選択）を維持する。失敗・停止・不明状態・取得切断時は再実行しない。変更予定: core/src/conn.rs、src-tauri/src/main.rs、ui/index.html、ui/app.js、ui/i18n.js、関連テスト、作業記録。

## 比較結果の途中取消と回帰確認（2026-11-20）
- 状態: 一部完了。複数SELECTのキー選択を途中で取り消した場合に比較結果の一部だけが残る問題を修正し、すべて選択できた後にまとめて追加する。非同期処理中に元の結果や接続が変わった場合も追加しない。
- 変更: `ui/app.js`、`ui/tests/evidence.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。
- テスト: `node --test ui/tests/*.test.cjs` 106件成功。`cargo test -p safesql-core --all-features --locked --offline` は121件成功・78件対象外・失敗0件。Tauri通常テストは24件成功・7件対象外。対象外には専用DB等が必要なテストを含む。
- 未検証: Windows実画面での複数SELECT比較、実DBでの比較、Excelアプリでの表示。インストーラーの別PC確認。実環境での確認が残るため完了にしない。
- 検証用インストーラー: `dist/SafeSQL_0.1.0_x64-comparison-atomic-preview-20261120-setup.exe`。NSISビルド成功、SHA-256 `169B48B59A8CA14137408B4FC4FB32C93F85466080ABEC5EFC480F4863EFAC5A`。インストール操作は未実施。

- Windows実画面の追加確認（2026-11-20）: 分離アプリ・専用SQLiteでSELECT→UPDATE→比較を実行し、キー選択、変更前後の上下表示と変更セルの色分けを確認。画面から出力したxlsxを読み戻し、日時・接続名・DB、前後の値と差分セルの書式を確認。複数SELECT、他DB、Excelアプリ・別PCは未確認。出力ダイアログのラジオボタンの表示崩れを修正し、同じ画面で再確認した。
作業開始（2026-11-21）: Oracle の文字置換警告がある結果で、比較用 SELECT を余計に再実行せず比較を中止する。再実行後に警告が付いた場合もキー選択や部分結果の保存をしない。日本語・英語の案内と回帰を確認する。変更予定: `ui/app.js`, `ui/i18n.js`, UIテスト、作業記録。

## Oracle 文字置換警告時の比較中止（2026-11-21）
- 状態: 実装・自動試験済み、実画面未検証。比較前の SELECT 結果に Oracle の文字置換警告がある場合、比較用 SELECT を再実行せず理由を通知する。再実行後に警告が判明した場合は全結果をキー選択前に確認し、部分的な比較を保存しない。日本語・英語で案内する。バックエンドの比較拒否も維持する。
- 検証: UI 全体129件成功。警告が比較前にあれば再実行しないこと、比較後の後続結果に警告があれば先行結果もキー選択・保存しないこと、日英メッセージを確認。Oracle 実画面・この変更を含むインストーラーは未検証・未更新。Oracle の文字置換そのものは未解決、比較エビデンスは暫定利用不可。追加依存なし。
- 変更: `ui/app.js`, `ui/i18n.js`, `ui/tests/evidence.test.cjs`, `ui/tests/i18n.test.cjs`, 本記録と引継ぎ。

作業開始（2026-11-21）: 最新 UI の Oracle 比較警告を Windows 実画面で確認するため、独立したアプリ識別子と専用 Oracle DB を使う検証用アプリを準備する。既存の接続やタブは使用しない。検証できた範囲と未確認事項を記録する。変更予定: 専用検証用設定・成果物、作業記録。

## Oracle 比較警告の実画面確認の準備（2026-11-21）
- 状態: 未検証。専用アプリ識別子 `jp.local.safesql-evidence-ui-check-20261121` で最新ソースの Windows デバッグアプリをビルドし、専用 Oracle 26ai Free Lite と試験用接続を用意した。専用データと資格情報の作成・削除試験は成功。アプリ起動と専用接続名の表示は観察したが、別アプリの Windows セキュリティ確認が画面上に重なったため、確認には触れず比較操作を中断した。警告表示・SELECT再実行の抑止は実画面未確認。
- 初回は待機用標準入力が閉じており、画面操作前に後片付けされた。資格情報とコンテナー削除を確認後、端末入力を保持する方式で再準備した。再試行後も専用資格情報、DBコンテナー、アプリ本体と専用設定ファイル・作業DBを削除済み。専用 WebView キャッシュ `C:\Users\t-yam\AppData\Local\jp.local.safesql-evidence-ui-check-20261121` の再帰削除は自動実行審査で拒否されたため残置。表示理由は「ポリシーによりブロック」のみ。
- 変更: `core/tests/oracle_evidence_ui_fixture.rs`, `core/tests/oracle_worker_probe.ps1`, `src-tauri/tauri.evidence-ui-check.conf.json`, 本記録と引継ぎ。追加依存なし。実インストーラー・別PC未検証、インストーラー未更新。比較動作は前回 UI 自動試験129件成功にとどまる。

