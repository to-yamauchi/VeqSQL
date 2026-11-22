> **要約（2026-11-22整理時点）**
>
> - SQL停止・復旧の実装とDBごとの試験履歴。停止要求、完了、結果不明、強制切断は区別する。
> - ワーカー隔離・後続SQL中止・Tx復旧等の記録を含む。過去の未達・失敗も証拠として保持。
> - 現行の全DB確認は [oracle-managed-and-all-db.md](oracle-managed-and-all-db.md)、長時間・RDP残件は [rdp-stability-acceptance.md](rdp-stability-acceptance.md) を参照。
> - 以下の詳細本文は変更せず保持しています。

# フェーズ12: SQL実行の停止と復旧

## SQL実行中の旧結果の誤認防止開始（2026-11-21）
- 依頼: `docs/specs/13-sql-cancellation.md` の実行状態明示に従い、実機で見つかった、SQL実行中に旧結果が現行結果に見える問題を解消する。
- 完了条件: 既存結果があるタブの実行中は結果領域に旧結果の可能性を日英で明示し、完了・中止後や他のタブで不要な表示を残さない。実画面と回帰で確認する。
- 変更予定: `ui/index.html`, `ui/style.css`, `ui/app.js`, `ui/i18n.js`, UIテスト、本記録、引継ぎ・変更履歴。
- 状態: 一部完了。実行中に既存結果がある場合、結果領域に前回の結果を含む可能性を日英で表示する。実行中のタブのコピー・表示中Excel出力と、いずれかのタブが実行中の全タブExcel出力を無効にする。実行完了後は元に戻す。
- 検証: UI自動テスト146件成功。分離Windowsアプリと専用PostgreSQL 15.15で、先に `42` を表示し、長時間SQL実行中に注意表示とコピー・Excelボタンの無効化を確認した。停止後の結果ログと状態不明表示、注意表示の解除を確認。専用DBは削除済み。
- 制限: Accessでの本変更の実画面、英語実画面、インストーラー経由と別PCは未確認。追加依存なし。
- 変更: `ui/index.html`, `ui/style.css`, `ui/app.js`, `ui/i18n.js`, `ui/tests/ui.test.cjs`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。

## Access停止のWindows実画面確認開始（2026-11-21）
- 依頼: `docs/specs/13-sql-cancellation.md` とAccess正式対応方針に沿い、専用Accessファイルで重いSQLの停止と復旧をWindows実アプリから確認する。
- 完了条件: 製品候補ワーカーで実行中の状態、停止要求への反応、後続SQLの扱い、明示的な復旧と再実行を観測し、停止しない場合の限界も記録する。
- 変更予定: 分離アプリ設定、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。業務ファイルは使用しない。
- 状態: 一部検証。Windows x64の分離デバッグアプリと製品候補ODBCワーカー、専用 `.accdb`（35行）で接続テスト・接続を確認した。初回の5テーブル直積集計は約2.2秒で終了し停止操作が間に合わなかったため、6テーブル直積にして再試行した。
- 実画面結果: 2文実行中の1文目で停止を要求し、画面には処理段階と経過秒数、「停止要求中」、強制終了ボタンが表示された。要求後も80秒以上はSQL終了を待ち、終了後は「SQLの結果を確認できません」「接続状態不明」「後続のSQLを中止」と表示。専用接続を確認のうえ切断・再接続し、短い `SELECT COUNT(*)` が35を返した。後続文の不実行は画面表示での確認であり、更新などの副作用による確認ではない。
- 判断・制約: 今回のAccessドライバーは長時間集計に対し即時停止を実現できなかった。強制終了の確認画面と結果不明・未コミット変更への注意は表示を確認したが、強制終了は実行していない。実行中には直前の試験結果が画面に残ったため、新しい結果と混同しない見せ方の検討が必要。応答時間は画面の秒数による観測で厳密な計測ではない。
- 未検証・申し送り: 更新中、トランザクション、ロック待ち、強制終了後の復旧、インストーラー経由・別PCは今回未検証。専用DB・専用ワーカーは削除しアプリ終了済み。分離アプリの設定・WebViewデータは残存。製品コード・インストーラー変更なし、追加依存なし。
- 変更: `src-tauri/tauri.access-ui-stop-20261121.conf.json`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## PostgreSQL停止のWindows実画面確認開始（2026-11-21）
- 依頼: `docs/specs/13-sql-cancellation.md` に従い、長時間SQLをWindows実アプリから停止し、結果と後続操作を確認する。
- 完了条件: 分離アプリと専用PostgreSQLで実行中の画面応答、停止要求、後続SQLの中止、停止後の接続状態と再接続後の再実行を確認する。
- 変更予定: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。専用DBは終了後に識別して削除する。
- 状態: 一部検証。分離したWindowsデバッグアプリとループバック限定の一時PostgreSQL 15.15（試験用trust認証）を使用。
- 実画面結果: `SELECT pg_sleep(90); SELECT 42 AS should_not_run;` を実行し、「1文目: SELECT / SQL実行・結果待ち」と経過秒数、押せる停止ボタンを確認。約5秒時点で停止を押すとDBからキャンセルエラーが返り、後続SELECTの結果は表示されず、「接続状態不明」と切断・再接続の案内が表示された。切断時の未コミット変更喪失の確認後、専用接続を切断・再接続し、2文目だけを手動実行して `42` を確認した。
- 制限: 後続SELECTの不実行は結果画面の観察であり、DB側の副作用を伴う検証ではない。停止要求連打、停止と完了の競合、更新やコミット、ロック待ち、通信断、TLS、他DB、インストーラー・別PCは今回の実画面では未検証。時間の厳密な測定は未実施。専用コンテナーは識別して停止・削除、アプリ終了済み。追加依存・製品コード・インストーラー変更なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。分離アプリ設定 `src-tauri/tauri.postgres-ui-escape-20261121.conf.json` を再利用。

2026-11-21 調査: MySQLの `KILL QUERY` は接続IDを使い、同じユーザーの文を別接続から止められるが、[公式の接続ID再利用に関する検討](https://dev.mysql.com/worklog/task/?id=7293)は競合を指摘している。[MariaDB MaxScaleの制約](https://mariadb.com/docs/maxscale/maxscale-management/mariadb-maxscale-limitations-guide)ではKILLの中継・再試行に注意が必要。異なる接続のSQLを停止しないことを保証できる方法・対象構成を引き続き検討する。今回、停止機能への製品変更や実DB試験は行っていない。

## 開始（2026-11-20）
- 依頼: `docs/specs/13-sql-cancellation.md` に基づき、SQL実行中に停止要求を送信し、実際の完了と接続・Tx状態を区別する。大量結果の容量と画面応答性も改善する。
- 完了条件: DBごとの停止、重いSQL・ロック待ち・通信断と復旧、停止要求中の画面応答、大量結果の取り扱いを実DB・実画面で検証する。未対応DB・未検証ケースを明記する。
- 変更予定: `core/src/drivers/`、`core/src/conn.rs`、`core/src/types.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/index.html`、`ui/style.css`、関連テスト、仕様書、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 調査: 現在は接続ごとのミューテックスをSQLの完了まで保持する。停止要求を同じミューテックス経由にすると完了まで待たされる。SQLiteは依存ライブラリが安全な進捗コールバックを公開するため、別経路の共有停止フラグで中断できる可能性がある。ロック待ちに即応する保証はない。PostgreSQL、MySQL/MariaDB、SQL Server、ODBCは別々に調査する。
- 追加要望: 実行中の処理段階と経過時間を表示する。DB内部の進捗率を推測しない。

## PostgreSQL停止プロトコル基盤の実装開始（2026-11-21）

作業開始（2026-11-21）: 専用PostgreSQL 15.15でTLSを有効化し、通常接続が暗号化されていることを確認したうえで、別接続の停止要求とTauri境界を検証する。自己署名証明書は検証用コンテナー内だけに生成し、製品の証明書検証済み構成とは区別する。予定: `src-tauri/src/main.rs` の試験、本記録と引継ぎ。

作業結果（2026-11-21）: 一部検証。TLSを有効にした専用PostgreSQL 15.15で、`pg_stat_ssl` により実行中の接続が暗号化されていることを確認し、Tauri境界の停止・後続SQL中止・状態不明・再接続を検証した。別途SQLxの `sslmode=require` で停止応答と同一接続の再利用も確認した。
- テスト: `postgres_cancel_through_tauri_stops_script_and_requires_reconnect` と `independent_cancel_request_interrupts_long_query_and_connection_recovers` が各1件成功・失敗0。Tauri全機能Clippy成功。自己署名証明書と専用DBはコンテナー削除とともに削除済み。
- 制限: 自己署名証明書を検証しない接続設定での暗号化確認であり、CA・ホスト名の検証や実運用の信頼性を証明しない。停止用ソケットの暗号化通信をパケット単位で検証していない。通信断、実画面、別PC・インストーラーは未検証。製品コード・インストーラー変更なし、追加依存なし。
- 変更: `src-tauri/src/main.rs`（試験のみ）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 専用PostgreSQLへの停止用ソケットのみを試験用プロキシで応答させず、要求タイムアウト・連打・別接続の応答性・状態不明をTauri境界で検証する。専用DBを使用し、試験後にコンテナーを削除する。予定: `src-tauri/src/main.rs` の試験、本記録と引継ぎ。

作業結果（2026-11-21）: 一部検証。専用PostgreSQL 15.15と試験用プロキシを使い、通常SQLの接続は通し、停止用接続のみ7秒間応答させない条件を再現した。停止要求2回はいずれも5秒の制限後に失敗を返し、待機中の別SQLite接続のSELECTは2秒以内に成功した。停止失敗後も元SQLは実行中だったため、試験側の別接続から専用バックエンドを終了し、SQL結果・接続が不明で後続DDLが未実行であることを確認した。
- テスト: `cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline postgres_cancel_timeout_does_not_block_other_connection -- --ignored --test-threads=1` は1件成功・失敗0。Tauri全機能Clippy成功。専用コンテナーは削除済み。
- 制限: 停止用接続の応答遅延を模擬した試験であり、一般の通信断・TLSや実画面の操作を検証したものではない。停止要求が失敗して元SQLが終わらない場合、現状は終了を待つ必要がある。インストーラー・別PCは未検証。製品コード・インストーラー変更なし、追加依存なし。
- 変更: `src-tauri/src/main.rs`（試験のみ）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: PostgreSQL停止要求の送信待ち中に他接続の進捗・停止まで待たされる問題を修正する。対象SQLの登録は送信終了まで保持し、遅延要求が次のSQLへ作用しないこと、他接続の操作と連打時の失敗状態を検証する。予定: `src-tauri/src/main.rs`、同試験、本記録と引継ぎ。

作業結果（2026-11-21）: 一部実装。停止通信中は共有の実行管理ロックを解放し、対象SQLの完了だけを要求終了まで待つ。停止要求の連打は同じ結果を待ち、要求処理が途中終了した場合は失敗として待機側を解放する。
- 発見と改善: 停止直後にUPDATEが正常終了した競合では、接続が不明でも実行ログに成功が残り得た。該当する最後の結果を不明に変更し、後続SQLを実行しないことを自動試験で確認した。
- 検証: 別接続の進捗・停止が待たされないこと、要求中断時の待機解除、成功応答と停止の競合を自動試験。Tauri通常34件成功・19件環境依存で対象外、Tauri全機能Clippy成功。専用PostgreSQL 15.15で長時間SQL・ロック待ちUPDATE・複数DB結合取込の停止3件成功。専用コンテナー削除済み。
- 未検証: 実ネットワーク遅延中の複数接続画面操作、通信断・TLS、実画面、別PC・インストーラー。PostgreSQL停止後は引き続き接続を状態不明として切断・再接続が必要。インストーラー未更新、追加依存なし。
- 変更: `src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 複数DB結合でPostgreSQLの取込がロック待ち中、取込中の実接続だけに停止要求を送る。停止対象セッションは結合終了まで保持し、遅延要求が次のSQLに届かないよう状態不明とする。専用PostgreSQL・SQLiteでロック待ち停止と他接続への非影響を検証する。予定: `src-tauri/src/main.rs`、専用試験、本記録と引継ぎ。

作業結果（2026-11-21）: 一部実装。複数DB結合で取込中のPostgreSQLへ独立した停止要求を送り、要求完了まで全取込先のセッションロックを保持する。対象PostgreSQLは状態不明とし、他の接続は変更しない。要求失敗と完了後に停止したケースを区別する。画面はPostgreSQL対象の再接続を案内する。
- 検証: 専用PostgreSQL 15.15とSQLiteで、SQLiteを主接続とした結合中にPostgreSQLがロック待ちとなる状況を再現。Tauri境界からDB側停止を送り、ロックを解除する前に処理が終了し、PostgreSQLのみ状態不明、SQLiteは再利用可能、PostgreSQLは再接続後に利用可能と確認。1件成功・失敗0、専用コンテナー削除済み。
- 回帰: Tauri通常31件成功・19件環境依存で対象外、Access製品候補ワーカー4件成功、UI126件成功、通常構成のTauriコンパイル成功。追加依存なし。
- 制限: 停止後のPostgreSQLは必ず切断・再接続が必要。通信断や要求失敗の実DB再現、停止完了と接続切替の厳密な競合、TLS、Windows実画面・別PC・インストーラーは未検証。インストーラー未更新。
- 変更: `src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、`vendor/sqlx-postgres/SAFESQL_PATCH.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: PostgreSQLの未コミット接続で更新がロック待ちになった際、Tauri停止コマンドが後続SQLを止め、結果不明と再接続を要求することを専用DBで検証する。予定: `src-tauri/src/main.rs` の試験、必要な修正、本記録と引継ぎ。

作業結果（2026-11-21）: 一部検証。専用PostgreSQL 15.15で別接続が行をロックし、未コミット変更のある接続から同じ行のUPDATEを待機させた。Tauri停止要求により10秒以内に処理が戻り、結果・接続を不明として後続DDLを中止、状態不明の接続でのロールバックを拒否した。試験では接続を破棄し、ロック保持側もロールバック後、再接続して両行の元値と後続DDLが未実行であることを確認した。これはあらゆる更新が必ず取り消される保証ではない。
- テスト: `cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline postgres_cancel_locked_update_keeps_outcome_unknown -- --ignored --test-threads=1` は1件成功・失敗0。未コミットの別行変更を含む最終試験で検証。専用コンテナー削除済み。
- 未検証: 実画面、COMMITの停止競合、通信断・停止要求失敗の実DB再現、TLS、複数DB結合、別PC・インストーラー。今回、製品コード・インストーラー変更なし、依存追加なし。
- 変更: `src-tauri/src/main.rs`（試験のみ）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。申し送り: 状態不明の未コミット接続を切断すると変更を失う可能性があることを引き続き明示する。

作業開始（2026-11-21）: 単一接続のPostgreSQL SQL実行を停止ボタンへ接続する。停止要求と完了競合時の次SQLへの誤作用を防ぐため、要求後の接続は保守的に状態不明とし、明示的な切断・再接続まで再利用しない。専用DBで長時間SQL、後続SQL中止、停止要求の連打・実行ID競合を検証する。複数DB結合への適用は別途扱う。予定: core PostgreSQLドライバー・Tauri境界・専用試験、本記録と引継ぎ。

作業結果（2026-11-21）: 一部実装。単一PostgreSQL接続のSQL・実行計画について、接続ロックを待たない独立経路でCancelRequestを送る。停止要求と完了の競合では実行登録を要求終了まで保持し、遅延要求から次のSQLを保護する。停止後は一律に接続・Txを不明とし、明示切断・再接続までSQLやTx操作を拒否する。停止要求が失敗した場合は失敗表示に切り替え、実行中SQLの終了を待つ。後続SQLは実行しない。
- 検証: 専用PostgreSQL 15.15でTauri境界の長時間SQL中断、異なる実行IDの拒否、後続DDL未実行、元接続の再利用拒否と再接続後SELECTを確認。PostgreSQL実DB回帰19件成功。Tauri通常31件成功・17件環境依存で対象外、UI125件成功、コア全機能Clippy成功。要求失敗の連打と表示は自動テストで確認。試験用コンテナー削除済み。
- 制限: 停止後は成功と断定せず、未コミット変更の喪失に注意して切断する必要がある。複数DB結合中のPostgreSQL停止は未対応。実画面、TLS、通信断・要求失敗の実DB再現、更新・コミットの停止競合、別PC・インストーラーは未検証。要求送信は最大5秒待つ。インストーラー未更新。
- 変更: `core/Cargo.toml`、`core/src/drivers/mod.rs`、`core/src/drivers/postgres.rs`、`core/src/conn.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/i18n.js`、`ui/tests/cancellation.test.cjs`、`ui/tests/ui.test.cjs`、`vendor/sqlx-postgres/SAFESQL_PATCH.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存: 既存Tokioの `time` 機能をPostgreSQLで有効化。新規クレートなし。
- 依頼: 同梱SQLxが保持する接続情報を使い、通常の接続とは別経路からPostgreSQLのCancelRequestを送れる安全な基盤を作る。
- 完了条件: 通信先とTLS設定を元接続から取得し、パスワードや停止用キーを記録しない。専用DBの長時間SQLで停止応答と同じ接続の再利用を確認する。画面統合・競合対策・通信断等を別途未完了として扱う。
- 変更予定: `vendor/sqlx-postgres/src/connection/`、`vendor/sqlx-postgres/src/lib.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。既存同梱SQLxのライセンスは維持する。

### 結果（2026-11-21）
- 状態: 一部実装。同梱SQLxに元接続の接続先・TLS設定を使う一回限りのCancelRequest送信ハンドルを追加。停止用設定にパスワードを複製せず、送信の完了を停止成功と扱わない。既存SQL実行経路・画面の停止ボタンには未接続。
- 検証: 専用PostgreSQL 15.15で30秒のSQLを別接続から停止し、元接続でSQLSTATE 57014を受信後、同じ接続でSELECTが成功。ハンドルの二重送信も拒否。実DB試験1件成功、コア単体101件成功・4件対象外、全機能Clippy成功。試験用コンテナー削除済み。
- 未検証・申し送り: TLS、接続障害、ロック待ち、停止とSQL完了の競合、次のSQLへの遅延停止防止、画面・インストーラーは未検証。画面から停止できるとは扱わない。後続作業で停止要求と元SQLの完了を同期し、失敗・不明状態を区別してから統合する。追加依存・インストーラー更新なし。
- 変更: `vendor/sqlx-postgres/src/connection/mod.rs`、`vendor/sqlx-postgres/src/connection/establish.rs`、`vendor/sqlx-postgres/src/lib.rs`、`vendor/sqlx-postgres/SAFESQL_PATCH.md`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。同梱SQLxのMIT/Apache-2.0ライセンスを維持。

## PostgreSQL結合取込のロック待ち検証開始（2026-11-21）
- 依頼: `docs/specs/13-sql-cancellation.md` に従い、PostgreSQLを取込元とする複数DB結合の停止要求を専用DBのロック待ちで確認する。
- 完了条件: 現在の実装で即時停止を保証しないこと、ロック解除後の結果・接続状態・後続SQLを確認し、正式な停止対応とは区別して記録する。予定: `core/tests/postgres.rs`、必要な修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 調査: PostgreSQL公式のプロトコル説明（https://www.postgresql.org/docs/15/protocol-flow.html）では別接続からCancelRequestを送るが、要求への直接応答はなく、元の接続でSQLの結果を確認する必要がある。現行SQLx同梱版は接続キーを保持するが、安全に停止する公開APIは見当たらない。遅れて届いた停止が次のSQLを止めない設計も必要。

### 検証結果（2026-11-21）
- 状態: 一部検証。専用PostgreSQL 15.15で別接続が表を排他ロックし、複数DB結合の取込がロック待ちの間に停止要求を設定。250ms以内に処理が完了しないことを確認し、ロック解除後は部分結果を破棄して停止を返し、元の未コミット接続でSELECTとロールバックができた。
- テスト: `cargo test -p safesql-core --all-features --locked --offline --test postgres federation_lock_wait_stop_discards_result_and_keeps_transaction -- --ignored --test-threads=1` は1件成功・失敗0。全機能Clippy成功（依存SQLxの警告3件あり）。試験用コンテナーは削除済み。
- 制限: DB側のCancelRequestは未実装で、ロック解除前に即時停止できるとは言えない。停止応答時間・画面操作・通信断・インストーラーは未検証。製品コード・インストーラー変更なし、追加依存なし。
- 変更: `core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。申し送り: 別経路の停止要求、遅延競合、停止結果と接続状態の確認を実装する。

## 製品候補ワーカーのAccessロック待ち検証開始（2026-11-21）
- 依頼: `docs/specs/13-sql-cancellation.md` に従い、試験フックを含まない製品候補ワーカーでロック待ち中の停止・強制終了・状態不明・後続SQL中止を専用Accessで検証する。
- 完了条件: 強制終了の成否とDBの観測結果を区別して記録し、実画面やインストーラーで未検証の範囲を残す。変更予定: `core/tests/odbc_worker_force_lock_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 記録の修正: 前回の復元時に3つの文書をBOM付きUTF-8で書いたため、進捗記録ルールに合わせてBOMを除去した。内容の文字化けを避けるためASCII経由の変換を使用する。

### 検証結果（2026-11-21）
- 状態: 一部完了。専用Accessの別接続が更新行をロックしている間、試験フックなしの製品候補ワーカーに停止と強制終了を要求し、RustとTauriの境界で更新結果・接続状態を不明とし、後続SQLを実行しないことを確認した。強制終了後、ロック保持側のロールバック後に元の値を観測したが、一般の更新が必ず取り消されることは保証しない。
- 実行: `core/tests/odbc_worker_force_lock_probe.ps1 -ReleaseWorker -TauriBoundary -RequireTauriForce` と、これに `-Transactional` を加えた2回はいずれも成功。各回Rust境界1件・Tauri境界1件成功、失敗0。停止後1.2秒待つ従来条件もTxあり・なしで成功したが、いずれも待機中に処理が戻ったため、その条件でのTauri強制終了は未実施。
- 未検証: 実画面の確認ダイアログ、結合取込中の製品候補ワーカーの強制終了、Oracle、通信断、インストーラー経由と別PC。正式対応完了とはしない。インストーラー更新なし。
- 変更: `core/tests/odbc_worker_force_lock_probe.ps1`、`src-tauri/src/main.rs`（試験のみ）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、BOM修正の `docs/work/phase-16-federated-query.md`。追加依存なし。
- 作業: SQLiteの進捗コールバックと別経路の停止フラグ、停止ボタン、実行段階の表示を追加。SQLiteの長時間SQLを停止し、同じ接続でSELECTを実行する試験1件とUI72件が成功。Access・Oracleを含むODBCの停止は未対応。Windows画面、ロック待ち、通信断は未検証。既存インストーラーは未更新。
- ODBC調査: 既存 `odbc-api` 30.1には安全なSQLCancelの公開APIが見つからず、実行用接続はブロッキング処理内のロックで保護されている。停止できたと偽らず、ドライバー側キャンセルの実現方法を引き続き調査する。
- テスト: SQLiteの `long_query_can_be_interrupted_and_connection_reused` 1件、Tauriの接続ロックと独立した停止要求・連打・対象なしの試験1件、UI自動テスト73件成功。Tauri通常16件成功・5件対象外。SQL停止と実機の総合確認は未完了。
- 制限: SQLiteの進捗コールバックはロック待ち中の即時停止を保証しない。停止要求が成功したという応答とSQLiteが停止を返した結果は区別し、結果不明時は確認を促す。Access・OracleなどODBCのSQLCancel、他DB停止、接続失敗のタイムアウト、通信断と復旧、画面上の実操作は未実装または未検証。
- 追加検証: SQLiteの長時間UPDATEを停止し、後続INSERTが実行されず、停止後のSELECTで元の値が残ることを専用メモリDBで確認（`interrupting_update_stops_following_statement_and_preserves_database` 1件成功）。これをAccessやOracleの停止挙動に一般化しない。
- 追加改善: SQLite停止要求が文の実行前または文の切れ目に届いた場合、後続文を開始しない。停止対象には実行IDを付け、別のSQLへの誤った停止要求を拒否する。同一接続の複数タブでの同時実行も拒否する。表示は先頭SQL種別・処理段階・経過秒を示し、接続の空き待ちを含むことを明記する。
- 追加試験: 実行前の停止でCREATEと後続INSERTが走らないSQLite試験1件、別実行IDへの停止拒否・停止連打のTauri試験1件、UI73件が成功。実画面とロック待ちは未確認。
- Accessの別プロセス検証開始: Windows標準の `System.Data.Odbc.OdbcCommand.Cancel` は別スレッドから停止を試みるAPIだが、戻り値だけでは停止の成否を保証しない（[Microsoft公式](https://learn.microsoft.com/en-us/dotnet/api/system.data.odbc.odbccommand.cancel)）。専用ファイルで実測し、停止完了・再利用を区別する。変更予定: `core/tests/access_cancel_probe.ps1`、`core/tests/access_cancel_worker.cs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 実測: Access ODBC 16.0.20527.20196 x64・専用 `.accdb` の5重結合で、別スレッドから `OdbcCommand.Cancel` を呼んでも3秒以内に戻らなかった（`cancel_call_pending`）。完了・接続再利用は確認できていない。画面を待たせない別プロセス方式の必要性を示す一例であり、すべてのクエリや環境への一般化はできない。製品のODBC停止は未実装。
- 後片付け: 専用DB本体は削除されたが、`C:\Users\t-yam\AppData\Local\Temp\safesql-cancel-e0c755d5d06c470aa1b037d1449fdf41\probe.laccdb` が残った。削除操作は自動承認審査で拒否された（詳細理由は提示されなかった）ため、そのまま残した。今後の試験では残存ファイルを検出し `cleanup_pending` と表示する。
- 複数結果の容量制限開始: 1回のスクリプトで保持した結果の概算容量を各文の終了後に確認し、64MiBに到達したら後続SQLを自動実行しない。停止理由を実行結果に明示する。変更予定: `core/src/types.rs`、`core/src/conn.rs`、SQLite試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。SQLiteとAccessの専用DBで、テスト用に低く設定した上限に達した後のUPDATEが実行されず、理由が返ることを各1件確認。Access専用試験は14件成功・0件失敗・1件対象外。Tauri通常16件成功・5件対象外、コアClippy成功。
- 制限: 各文の完了後の概算であり、単一の巨大な結果が一時的に64MiBを超える可能性がある。ODBCの単一結果は別途概算32MiBで打ち切るが、プロセス全体の厳密なメモリ上限や結果の分割転送ではない。Oracle・実画面・ロック待ち・通信断は未確認。追加依存なし。
- Access大量結果の実DB試験: 90,000文字の値を512行含む専用表を作り、ODBC取得が概算32MiB上限で打ち切られて警告を返すことを確認した。Access全15件成功・0件失敗・1件対象外。実画面の応答性・Oracleは未確認。
- 検証用インストーラー: `cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-result-limit-preview-20261120-setup.exe`、SHA-256 `56E2B990B0BFEB898446967746C6DF9CF9AD95AB300A403493B147072738689D`。インストール・別PCは未確認。
`n- 作業開始: UIには実行中のTx操作防止があるが、バックエンドも接続使用中のTx操作を即時拒否し、待機後にコミット等が実行されることを防ぐ。変更予定: src-tauri/src/main.rs、テスト、作業記録、HANDOFF、CHANGELOG。

## トランザクション操作の待機防止（2026-11-20）
- 接続使用中の開始・コミット・ロールバックをバックエンドで即時拒否し、処理終了後に待機中の操作が実行されることを防止。画面側には同様の防止策が既存。SQLiteで接続ロック中のコミットが拒否され、元のトランザクションが残り、その後ロールバックできることを自動確認。
- Tauriテスト17件成功、5件対象外。Oracle実DB・Accessでの競合と実画面は未確認。ODBCのDB側キャンセルは未実装。インストーラー未反映。追加依存なし。

- 作業開始: 結果の比較エラー表現とトランザクション待機防止を含む検証用インストーラーを別名で作成し、ビルド結果とハッシュを記録する。実インストールと別PCの検証は別途必要。

## 検証用インストーラー更新（2026-11-20）
- 最新コードで `cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-tx-guard-preview-20261120-setup.exe`、SHA-256 `9BB23BA77C976D864A548AE70A2674390404E335805743253E73B3B6AF290517`。トランザクション待機防止と比較エラーの表現を反映。Oracleドライバーは同梱しない。
- 既存のインストール版が起動中のため、既存環境を変更するインストール操作は行っていない。インストーラー経由・新ビルドの実画面・別PCは未検証。Docker Engineに接続できずOracle実DBの再検証も未実施。正式対応は未完了。追加依存なし。

- 作業開始: 対応DBの実行計画表示を通常実行と同じ実行ID・停止フラグ管理に接続し、停止対象の誤認を防ぐ。変更予定: src-tauri/src/main.rs、テスト、作業記録、HANDOFF、CHANGELOG。ODBC停止の実装とは別の改善。

## 実行計画の停止対象管理（2026-11-20）
- 実行計画も通常SQLと同じ実行ID・停止フラグの登録と終了処理を使うよう修正。ID不一致の拒否、要求の記録、終了後の解除、古いフラグを引き継がないことをTauriテストで確認。18件成功、5件対象外。実際の長時間実行計画と画面での停止は未検証。
- MicrosoftのSQLCancel仕様では要求の成功は処理自体の停止を保証せず、SQLが同時に成功する場合もある（https://learn.microsoft.com/en-us/sql/odbc/reference/syntax/sqlcancel-function）。Access・OracleのDB側停止は未実装。Oracle実DBはDocker Engineに接続できず未検証。インストーラー未反映。追加依存なし。

- 作業開始: DB側停止が未対応でも、実行中のSQLを停止したと偽らず、その完了後の後続SQLを開始しない停止要求を実装する。DB側停止は引き続き別途必要。変更予定: core/src/conn.rs、src-tauri/src/main.rs、ui/app.js、ui/i18n.js、テスト、作業記録。

## 文の切れ目での停止要求（2026-11-20）
- DB側停止が未対応の接続では、現在のSQLは停止できないと画面に明記した上で、要求を受けた後の文を開始しない。結果ログにも未実行を表示し、DB側の停止完了と区別する。SQLite等の対応済みドライバーは従来どおりDB側への停止要求も行う。
- 専用Access実DBで4表結合SELECT中に要求し、SELECT完了・後続UPDATE未実行・同じ接続での確認SELECT成功を確認。個別試験1件、コア境界テスト1件、Tauri18件、UI83件成功。実画面とOracleは未検証。ODBCの実行中SQL自体のキャンセルは未実装。
- Access全体回帰は大量結果テストが通常より長くCPUを使用し続けたため中断し、今回の全体回帰は未完了。終了処理で一時ロックファイルの削除に失敗し、`C:\Users\t-yam\AppData\Local\Temp\safesql-regression-0a92cb5f7e7e48459b71461f649f0dac\regular.laccdb` が残存。自動削除を再試行していない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-deferred-stop-preview-20261120-setup.exe` を作成。SHA-256 `F9435D945A50B02E9E3F10111B2615FA3F57C989FE6B15CABA8A01D22DCE3F0C`。実インストール・別PC未検証。追加依存なし。

## 停止要求の回帰確認（2026-11-20）
- 文の切れ目で停止する変更後、コア全機能の通常テスト106件成功・70件対象外、Tauri18件成功・5件対象外。対象外には実DBを必要とする試験を含む。追加で、最初のSQL開始前に停止要求が届いた場合に更新文を実行しないテスト1件成功。
- 専用Accessの後続UPDATE防止は個別実DB試験で確認済みだが、Access全体回帰の再完了とOracle・実画面・DB側停止は未完了。大量結果試験の長時間化と残存した一時ロックファイルは前項を参照。追加依存なし。

- 作業開始: Accessロック待ち中のSystem.Data.Odbc.OdbcCommand.Cancelを専用ファイルと別プロセスで実測し、要求の戻り・更新結果・接続再利用を区別する。失敗時も記録する。変更予定: core/tests/access_lock_cancel_probe.ps1、core/tests/access_lock_cancel_worker.cs、作業記録。製品機能への導入判断にはしない。

## Accessロック待ち中のキャンセル調査（2026-11-20）
- 専用Accessファイル・別プロセス・System.Data.Odbcで、1接続が未コミット更新中、別接続の更新に対して別スレッドからCancelを呼んだ。約2.2秒後にCancelは戻り、SQLは `01S05` エラー、値は元の1で接続を再利用できた。
- 停止要求を送らない対照試験も、約2.2秒で `HY000` エラーとなり、値1を再取得できた。結果が異なっても停止要求がSQLを中断したとは証明できず、SQLSTATE HY008も得ていない。DB側キャンセルは未実装・未確認のまま。今回の実測だけを全クエリやOracleに一般化しない。
- 診断のみの追加: `core/tests/access_lock_cancel_probe.ps1`、`core/tests/access_lock_cancel_worker.cs`。製品コードとインストーラーの変更なし。追加依存なし。実画面・Oracle・通信断は未検証。

- 作業開始: Accessドライバーのクエリタイムアウトを、有限の重いSQLとタイムアウト未指定の対照試験で専用ファイル・別プロセスから確認する。失敗やタイムアウト無視も記録し、停止機能の完成とは扱わない。変更予定: core/tests/access_timeout_probe.ps1、core/tests/access_timeout_worker.cs、作業記録。

## Accessクエリタイムアウトの対照試験（2026-11-20）
- 専用Accessファイルの35行を5重結合した有限のCOUNT（52,521,875件）をSystem.Data.Odbcで実行。CommandTimeout=1秒の試験は約1.9秒で正常完了し、その後のSELECTも成功。タイムアウト無指定の対照も約1.9秒で同じ結果だった。
- 今回の環境・クエリでは1秒設定で中断されず、DB側停止や厳密なタイムアウトを保証できない。実アプリのRust ODBC API、別バージョン、ロック待ち、Oracleでは未検証。停止機能は引き続き未完了。
- 診断スクリプト `core/tests/access_timeout_probe.ps1`、`core/tests/access_timeout_worker.cs` と記録のみ追加。製品・インストーラーの変更なし。追加依存なし。

- 作業開始: 大量結果のTSVコピーで行を分割して処理し、処理中に画面へ制御を返す。値・行順・数値精度警告を維持する。変更予定: ui/app.js、ui/tests/ui.test.cjs、作業記録。結果転送の分割とは区別する。

## 大量結果コピーの分割（2026-11-20）
- TSVコピーの行変換を256行ずつに分割し、塊の間でイベントループに制御を返すよう変更。処理中メッセージを追加し、値・行順・数値精度警告は維持。600行の試験で制御の返却2回と全文一致を確認、UIテスト84件成功。
- 最終的な文字列結合・クリップボードへの書き込み、結果データの転送自体は分割しておらず、大量データでの実画面応答性は未検証。Access/OracleのDB側停止も未完了。今回の変更は既存インストーラー未反映。追加依存なし。

- 作業開始: 数値精度警告の全セル走査を分割し、表示・比較・Excel・コピーで警告を見落とさないよう非同期化する。表示切替中の古い結果への警告混入を防ぐ。変更予定: ui/app.js、UIテスト、作業記録。

## 数値精度チェックの分割（2026-11-20）
- 結果の数値精度チェックを4096セルごとに分割し、表示を妨げずに走査する。比較は検査完了を待ち、途中で結果が変わった場合は中止する。別結果に切り替えた後に古い警告を表示しない。コピーとExcel出力でも検査結果を待って警告を保持する。
- 9000セルの末尾にある精度警告、分割中の制御返却、結果変更時の安全性を含めUIテスト87件成功。実画面の応答性、データ転送分割、Access/OracleのDB側キャンセルは未検証または未実装。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-responsive-copy-preview-20261120-setup.exe` 作成。SHA-256 `5A3E8B296636E8D8DE3EBACAE344D0C06689AA6E1FB46CB407EFB3B38CA170F4`。インストール・別PC・実画面は未検証。

- 作業開始: Accessの専用ファイルで重いSELECT実行中に別接続のSELECTと文の切れ目での停止要求が進むか確認する。実行中SQLのDB側キャンセル・画面操作の証拠とは区別する。変更予定: core/tests/odbc.rs、作業記録。

## Access重いSELECT中の別接続（2026-11-20）
- 専用Access DBの35行を5重結合するSELECTを開始後、別経路のスクリプト停止フラグを設定。現在のSELECTが完了し、後続UPDATEは実行されず、別接続で値が変化していないことを確認。
- 同時に同じファイルの別接続で短いSELECTを実施したところ、個別試験2回で約1809ms・1799msかかった。2回目は短いSELECTが戻った時点で重いSELECTも終了しており、別接続が即時に応答するとは確認できない。ドライバー側の直列化等は原因候補であり未確定。これは画面操作やDB側キャンセルの実証ではない。
- 個別試験成功、専用Access実DB回帰19件成功・1件対象外。Oracle実DB、実画面、DB側キャンセルは未完了。変更は `core/tests/odbc.rs` と記録のみ、製品・インストーラー変更なし、追加依存なし。

- 作業開始: 接続時の補完スキーマ全件取得を要求時に遅延し、SQLから自動接続する場合はツリー読込をSQL終了後に行う。遅いメタデータ取得が実行開始を先取りしないこと、補完が最初の要求で読み込まれることを検証する。変更予定: ui/app.js、UIテスト、作業記録。

## 接続後のメタデータ待ち改善（2026-11-20）
- 接続時に補完用スキーマ全件を取得せず、最初の補完要求時に読み込む。SQL実行から自動接続した場合、ツリーの取得はSQL終了後に開始する。これにより、初回SQLの前にメタデータ取得が接続を占有する経路を減らす。補完取得失敗は従来どおり通知し、同時要求は共有する。
- UIテスト90件成功。未取得スキーマの初回取得と同時要求共有、接続がスキーマ取得を待たないこと、SQLからの自動接続でSQLがツリー取得より先に実行されることを確認。実DB・実画面の性能検証は未実施。ODBC側の実行中SQLキャンセルは未実装。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-lazy-schema-preview-20261120-setup.exe` 作成。SHA-256 `FE13AD38BCB2DF83513327094A8B0F0C8DE82E8DD53DDB860BB0C24C08D026F2`。インストール・別PC・実画面は未検証。

- 作業開始: 大きなSQL結果を複数のIPC応答で転送する。順序・型・複数結果・Tx状態を保持し、受信途中の失敗をSQL実行失敗と誤認させない。変更予定: src-tauri/src/main.rs、ui/app.js、UI/Tauriテスト、作業記録。単一巨大行・DB側キャンセル・実画面は別途評価。

## 大量結果の分割転送（2026-11-20）
- SQL結果の概算が約1MiB以上の場合、行を複数回のIPC応答で画面へ送る。1回は最大256行・概算256KiBを目標とし、1行だけで超える場合はその行を分割しない。SQL結果の順番・型・Tx状態を保持し、受信失敗はSQLが実行済みである旨を明示、古い結果を表示しない。停止要求の応答が遅れても受信中の状態に戻さない。
- 同時に保持できる転送は4件。混雑時は結果を失わないため警告付きで一括転送に戻す。未使用転送の120秒期限は次の転送操作時に回収する。DBからの取得自体は分割ストリーミングではなく、単一巨大行・SQLite等の単一結果ピーク容量・実画面の応答性は未解決。
- 初回はTauriコマンドの戻り値の制約でコンパイル失敗し、Resultを返すよう修正して再試験成功。Tauri通常22件成功・6件対象外、UI96件成功。SQLite実DBの複数結果・更新後の値とExcel読み戻し、専用Access実DBの長い日本語結果の分割復元・Excel読み戻し成功。Oracle・実画面・別PC・DB側キャンセルは未検証または未実装。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-result-chunks-preview-20261120-setup.exe` を作成。SHA-256 `ACEC76A442FD165479C3561C2E6570AF5412A8E7475DF5DF17E42AC4ED22A294`。インストール・別PC・実画面は未検証。

- 作業開始: 接続がメタデータ等で使用中の場合、SQL・実行計画の要求を待機させず即時拒否し、停止要求後に待機中のSQLが実行される危険を防ぐ。変更予定: src-tauri/src/main.rs、ui/app.js、ui/i18n.js、テスト、作業記録。

## 接続使用中のSQL待機防止（2026-11-20）
- ツリー・補完などが接続を占有中の場合、SQL実行と実行計画を即時拒否し、自動待機・後続実行しない。実行中表示と英語メッセージも実際の挙動に合わせた。SQLiteのTauri試験で拒否後にUPDATEが行われず、明示的な再実行では実行できることを確認。専用Access DBでも拒否後に元の値が残ることを確認。
- Tauri通常23件、UI97件、専用Access個別試験1件成功。初回のAccess個別試験スクリプトはWindows PowerShellによるUTF-8解釈でテスト名が無視され、対象外のネットワーク依存試験4件が必要環境未設定で失敗した。先頭コメントをASCIIに修正し、対象試験のみで再実行成功。調査のための環境変数未設定での直接試験も失敗した。いずれも対象外試験の成功を意味しない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-busy-guard-preview-20261120-setup.exe` を作成。SHA-256 `6C37AF0D032EFA4A49AB3F88B0AA02555623C5278A1522566726F9C71CD5A4BB`。インストール、実画面、Oracle実DB、Access/OracleのDB側停止は未検証または未実装。追加依存なし。

## ODBC安全キャンセルAPI候補の調査（2026-11-20）
- Apache-2.0の `rs-odbc`（https://github.com/mversic/rs-odbc、調査時コミット `676297bebabbc14705e501a40b667130abdc00ea`）にSQLCancelHandleの公開APIがあることを確認。ただし既存odbc-apiのステートメントを同ライブラリへ安全に移せるAPIは確認できず、公開版の生ハンドル変換はunsafeを要求する。既存Access実装を置換する場合はバインド・結果型・Tx・カタログを再実装し、実DBで検証する必要がある。
- 別ディレクトリで現行ソースのビルドを試したが、Rust 1.96環境では依存co3 0.7.4が未安定APIでコンパイル失敗。宣言下限co3 0.7.0でも同じ失敗。公開済みrs-odbc 0.2.0は現行ソースと依存構成が異なるため、同じ挙動と判断しない。実DBキャンセル試験は未実施。
- 候補は製品に追加していない。製品の追加依存なし、製品コード・インストーラー変更なし。Access/OracleのDB側停止と実画面・Oracle実DBは未完了。

- 作業開始: SQLiteの単一結果に概算32MiB上限を適用し、容量打ち切りを明示する。SELECTと更新RETURNINGについて接続再利用・Tx・ロールバックを専用SQLite DBで確認する。変更予定: core/src/drivers/sqlite.rs、core/tests/sqlite.rs、作業記録。

## SQLite単一結果の容量制限（2026-11-20）
- SQLiteの単一結果にもODBCと同じ概算32MiB上限を適用し、容量超過時は行を追加せず警告と打ち切り状態を返す。バインド付きSELECTと未バインドSQLの両経路に適用。
- 専用SQLite DBで大量SELECTの打ち切り後に同じ接続を再利用できること、UPDATE RETURNINGの打ち切り後に512行の更新をTx内で確認しロールバックできることを検証。新規2件成功、コア全機能通常109件成功・73件対象外。実画面・SQLite以外の新たな単一結果上限は未確認または未実装。1行の変換中のピークや巨大バイナリを含むプロセス全体の厳密なメモリ上限ではない。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-sqlite-result-limit-preview-20261120-setup.exe` を作成。SHA-256 `B8980A704668FDD8C8E1F8EA202A70CB136B77C5E423DE8CC7417FBBDF2AD36A`。実インストール・別PCは未検証。Access/OracleのDB側停止とOracle実DBは未完了。

- 作業開始: MySQL/MariaDBの単一結果に概算32MiB上限を適用し、取得中断時は既存どおりTx状態不明としてロールバックを要求する。専用MariaDBでバインドあり・なしと復旧を確認する。変更予定: core/src/drivers/mysql.rs、core/tests/mysql.rs、作業記録。

## MariaDB/MySQL単一結果の容量制限（2026-11-20）
- MySQL/MariaDBの単一結果に概算32MiB上限を適用。バインドあり・なしで取得を打ち切り、警告を返し、トランザクション状態を不明として明示的なロールバックを要求する。1行の変換やDBからの受信中のピークを厳密に制限するものではない。
- 専用MariaDB 11.4.13 x64で容量上限、Tx状態不明、ロールバック後の再実行を確認。実DB回帰19件成功。初回回帰は認証用の試験設定が不足し1件失敗したため設定を補って全件再実行した。コア通常109件成功、対象外74件。MySQL実DB・Oracle・実画面は今回未検証。追加依存なし。
- 専用MariaDBサーバーは停止・サービス登録解除済み。試験用 `D:\SafeSQL-mariadb-limit-test-20261120` の削除は自動承認審査により「ポリシーによりブロック」と拒否され、データディレクトリが残存。再試行していない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-mariadb-result-limit-preview-20261120-setup.exe` を作成。SHA-256 `A54C7130CEA1CE05A3B6986AB9009174D2D05AC1354FBADC7DD4C68E275AE3B3`。実インストール・別PCは未検証。Access/OracleのDB側停止は未完了。

## MySQL容量制限の実DB検証（2026-11-20）
- 専用MySQL 8.4.0 x64で概算32MiBの単一結果制限を、バインドあり・なし、Tx状態不明、明示的ロールバック後の再実行まで確認。MySQL実DB回帰18件成功・MariaDB専用1件対象外。
- 初回の全体回帰は専用ファイル出力テストのサーバー設定不足で1件失敗。サーバーの出力先を専用ディレクトリに限定し、試験プロセスのTEMPとTMPも同ディレクトリに設定して再実行し成功。試験サーバーは停止・登録解除済み。既存の専用MySQLデータは削除していない。
- 製品コード・インストーラーへの追加変更なし。先行の `dist/SafeSQL_0.1.0_x64-mariadb-result-limit-preview-20261120-setup.exe` に対象変更を収録済み。Oracle実DB・実画面・Access/OracleのDB側キャンセルは未完了。追加依存なし。

- 作業開始: PostgreSQLの単一結果に概算32MiB上限を適用し、行数上限と同様にTx状態不明とする。専用PostgreSQLでバインドあり・なし、ロールバックと再利用を確認する。変更予定: core/src/drivers/postgres.rs、core/tests/postgres.rs、作業記録。

### 2026-11-20 PostgreSQL の大量結果制限
- 状態: 一部完了。PostgreSQL 単一結果に概算 32 MiB の上限を適用し、上限到達時に警告する。中断後のトランザクション状態は不明として扱い、明示的なロールバックを要求する。
- 変更: core/src/drivers/postgres.rs、core/tests/postgres.rs。依存ライブラリ追加なし。
- 検証: 専用 PostgreSQL 15 実DBでパラメータあり・なしの上限、警告、ロールバック後の再実行を含む16件成功。専用DBを削除し専用サーバーを停止・登録解除。core 全機能の通常回帰109件成功（実DB等を要するテストは除外）。NSIS ビルド成功。
- 制約・申し送り: 取得容量は概算であり、単一巨大行の変換や受信時の最大メモリを保証しない。実画面・インストーラー経由の確認は未実施。Access／Oracle の DB 側キャンセルと Oracle 実DB検証は引き続き未完了。
- 試用インストーラー: dist/SafeSQL_0.1.0_x64-postgres-result-limit-preview-20261120-setup.exe。SHA-256: 479B1F35C83F4E2401969CBDB86381212E3777AFC50FA15138C3764F6ED7CDD0。

- 作業開始: 専用Accessファイルの重いSELECTに対して、System.Data.Odbcの別スレッドCancelと停止なしの対照を比較し、SQLの終了状態と接続再利用を確認する。完了条件: 両ケースの結果と時間・制約を記録する。変更予定: core/tests/access_heavy_cancel_probe.ps1、core/tests/access_heavy_cancel_worker.cs、作業記録。製品への適用は実証後に判断する。

## Access の重い SELECT に対する Cancel 対照試験（2026-11-20）
- 状態: 一部完了（代替経路の診断のみ）。System.Data.Odbc の専用プロセスから別スレッドで Cancel を呼び、専用 Access ファイルの35行を5重結合する COUNT と停止要求なしを3回ずつ比較した。
- 結果: 停止要求ありは3回とも Cancel が戻り、SQL はエラーではなく success:0 を返した（約1918〜1936ms）。停止要求なしは3回とも正しい 52521875 を返した（約1916〜1932ms）。どちらも同じ接続で後続 SELECT が35行を数えられた。要求直後の停止や高速化は確認できず、成功結果の値が異なるため、途中終了した可能性はあるが処理状態を断定できない。
- 影響: キャンセル要求後の成功応答をそのまま完全な結果と扱うことは危険。結果と停止要求の競合、更新・コミットの成否、ロック待ち、通信断はこの試験では判定できない。安全な状態機械と実DB確認が必要であり、製品のDB側キャンセルは未実装のまま。
- 変更: core/tests/access_heavy_cancel_probe.ps1、core/tests/access_heavy_cancel_worker.cs、作業記録。専用ファイルは試験終了後に削除。追加依存なし。実画面・Oracle・インストーラーの検証は未実施。製品コードの変更なし。

- 作業開始: 公開済み rs-odbc 0.2.0 のSQLCancel APIが、unsafeを使用せず実行と別スレッドで共有可能か、隔離した型検査で確認する。完了条件: ビルド可否と制約を記録する。製品への依存追加は行わない。変更予定: 作業記録（型検査は専用一時ディレクトリ）。

## 公開版 rs-odbc のスレッド共有確認（2026-11-20）
- 状態: 一部完了（代替ライブラリの評価）。公開版 rs-odbc 0.2.0 と依存は隔離プロジェクトで安定版 Rust によりコンパイルできた。初回のオフライン実行は未取得の rs-odbc_derive 0.1.0 により失敗し、オンラインで取得して再確認した。
- `SQLHSTMT` の Sync 制約を型検査したところ E0277 で失敗した。SQLCancel は公開されているが、同一文ハンドルを安全な Rust で別スレッドに共有できないため、このAPIだけでは実行中の文へ並行して要求を送れない。Mutexで共有すると実行完了を待つ問題が残る。実DBでのキャンセル挙動は未検証。
- 調査用ディレクトリ: D:/SafeSQL-rs-odbc-sync-probe-20261120。製品の変更・依存追加・インストーラー更新なし。Access／OracleのDB側停止、Oracle実DBと実画面は未完了。

- 作業開始: Access専用ファイルで、ODBCトランザクション中に未コミット更新、重いSELECTへの別スレッドCancel、更新値確認とロールバックを行い、停止要求なしの対照と比較する。完了条件: 3回の結果と接続再利用の可否を記録する。変更予定: core/tests/access_tx_cancel_probe.ps1、core/tests/access_tx_cancel_worker.cs、作業記録。

## Access 未コミット更新中の重い SELECT と Cancel（2026-11-20）
- 状態: 一部完了（専用実DBの代替経路診断）。System.Data.Odbcで同じ接続・同じトランザクションの未コミット更新後に5重結合のSELECTを実行し、別スレッドでCancelを要求するケースと要求しないケースを各3回比較した。
- 結果: Cancelありは3回とも要求が戻り、SQLは success:0（1907〜1932ms）。なしは success:52521875（1896〜4005ms）。両ケースとも接続上で未コミット更新を確認し、ロールバック後に元の値が戻った。今回の条件に限る実測であり、SQL側の処理が即時停止した証拠や、他のSQL・バージョン・通信断・Oracleへの保証ではない。
- 製品での停止は未実装。成功扱いの不完全なSELECT結果を破棄し、停止状態と接続・Tx状態を保守的に扱う設計が必要。実画面・Oracle・インストーラー経由は未実施。
- 変更: core/tests/access_tx_cancel_worker.cs、core/tests/access_tx_cancel_probe.ps1、作業記録。追加依存・製品コード変更なし。初回スクリプト作成はPowerShellプロバイダーパスが.NETのパス形式と異なり失敗したため、実パスを使って作成し直した。専用試験ファイルは削除済み。

- 作業開始: odbc-api の非同期ポーリングを専用Accessファイル上で試し、重いSQL中に制御が返るかと未対応の場合の診断を確認する。完了条件: 診断と所要時間を記録する。変更予定: core/examples/access_polling_probe.rs、core/tests/access_polling_probe.ps1、作業記録。実DB側キャンセルの検証とは区別する。

## Access ODBC 非同期ポーリングの確認（2026-11-20）
- 状態: 一部完了（代替経路の診断）。odbc-api 30.1.0 の安全な execute_polling を専用Accessファイルで実行したところ、非同期設定時に SQLSTATE HYC00（未対応）を返し、1ms・ポーリング待機0回で終了した。SQL自体の実行開始やキャンセルは確認していない。
- MicrosoftのODBC仕様では非同期処理やキャンセルの対応はドライバー依存であり、Cancelの成功応答も中断完了を保証しない: https://learn.microsoft.com/en-us/sql/odbc/reference/develop-app/asynchronous-execution-polling-method 。今回のAccess環境でポーリング方式を採用できず、Oracleや別バージョンでの対応は未検証。
- 変更: core/examples/access_polling_probe.rs、core/tests/access_polling_probe.ps1、作業記録。診断プログラムのコンパイルと専用Access実DBでの実行、cargo fmt --check 成功。製品コード・インストーラー変更なし、依存追加なし。DB側キャンセルは未実装。

- 作業開始: DB側キャンセル対応ドライバーで停止フラグとSQL成功応答が競合した場合、結果を確定扱いしない共通処理を追加する。完了条件: 成功応答の破棄、後続SQLの停止、非対応ドライバーの既存挙動を自動試験する。変更予定: core/src/conn.rs、core/src/error.rs、テスト、作業記録。Access／OracleドライバーのDB側キャンセル実装とは別。

## 停止要求と成功応答が競合した場合の共通処理（2026-11-20）
- 状態: 一部完了。DB側キャンセル用のフラグがあるドライバーで、SQLが成功を返した時点で停止要求がある場合は、成功結果を返さず実行結果不明のエラーを返し、後続文を開始しない。ODBCで将来このフラグを提供する場合は、接続・Tx状態も不明として扱う。文の切れ目のみで停止する現行ODBCでは、実行中の文が完了すれば従来どおり結果を保持する。
- 検証: 成功応答と停止の競合、結果破棄、後続文停止、ODBC状態不明を模擬ドライバーの単体テストで確認。core全機能の通常回帰111件成功（実DB等の対象外テストあり）、SQLite実DBの既存停止・再利用テストを含む。専用Accessで既存の文の切れ目の停止と後続UPDATE防止の個別試験1件成功。NSISビルド成功。
- 制約: 現行Access／OracleはDB側停止フラグを提供しておらず、今回の共通処理はそれらのDB側キャンセルを実装しない。Oracle実DB、実画面、インストーラーからの動作は未検証。実DB側の停止と成功応答の競合を再現した試験は未実施。
- 変更: core/src/conn.rs、core/src/error.rs、作業記録。追加依存なし。
- 試用インストーラー: dist/SafeSQL_0.1.0_x64-cancel-race-preview-20261120-setup.exe。SHA-256: C8147CC646906703F78D3B84A95F0F1FF698FA3B98F7B992447481B8887C2D1F。

- 作業開始: ODBC専用ワーカーの試作品を作成し、同一接続のトランザクション、別スレッドCancel、結果不明時の後続SQL拒否とロールバックを専用Accessで確認する。完了条件: 競合・連打・隔離状態を試験し制約を記録する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品には未接続。

## ODBC 専用ワーカー試作（2026-11-20）
- 状態: 一部完了（製品未接続の試作）。System.Data.Odbcの同一接続を別プロセスで保持し、SQL実行中も標準入力で停止要求を受ける。Cancelは別タスクで呼び、完了までは接続と文を占有して後続SQLを拒否する。停止要求とSQL完了の順序を排他制御し、要求を受理したSQLの値は破棄して結果不明とする。結果不明後は新規SQLを拒否し、Txがあれば明示ロールバック、なければ再接続を要求する。資格情報はコマンドラインではなく標準入力で受け、診断に出力しない。
- 専用Accessファイルで、未コミットUPDATE、重いSELECT、停止要求連打、実行中の後続SQL拒否、結果不明後のSQL拒否、ロールバック後の元値の再取得、終了後の古い停止要求拒否を3回確認。試作のコンパイルと試験は各回成功、試験ファイルは削除済み。
- 制約: 試作は単一スカラー値のみで、製品のSQL実行・バインド・型・複数行取得・メタデータ・Excel・言語切替には未統合。停止要求がドライバー側で実際に処理を中断したこと、Cancelが無期限に戻らない場合、更新／コミット中の停止、通信断、Oracle実DB、実画面は未検証。現行製品のAccess／Oracle DB側停止は未実装。安全性・配布方法・ライフサイクル等の検証が必要。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品依存の追加・製品コード変更・インストーラー更新なし。

- 作業開始: ODBCワーカー試作に位置パラメータと複数列・複数行の型付き転送を追加し、専用Accessで日本語・NULL・高精度小数を検証する。完了条件: 値の保持、パラメータ分離、停止動作の回帰を確認する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBC ワーカー試作の複数行・バインド（2026-11-20）
- 状態: 一部完了（製品未接続）。試作ワーカーに位置パラメータと、列名・型情報・複数行をJSONで返す経路を追加。整数・文字列・NULL・小数の入力形式を用意し、出力はNULL・文字列・整数・小数・浮動小数・日時・バイナリ長を区別する。試作の取得上限は1000行／文字列概算1MiBで、超過を明示する。
- 専用Accessで整数・日本語文字列の位置バインド、複数行、日本語、NULL、DECIMAL(28,4)の12345678901234567890.1234、1000行での打ち切りと警告、複数行取得経路での停止要求・連打・後続SQL拒否・ロールバックを確認。対象試験2回成功。最初のテスト追加操作はツール呼び出しの変数名間違いで失敗し、修正して実行した。
- 制約: 小数・NULL入力、全データ型、巨大セル、メモリピーク、Oracle NUMBER 38桁、Oracle実DB、実画面、Excel、製品統合、インストーラー経由は未検証。DB側の実際の中断やCancelが無期限に戻らないケースも未確認。C#試作はWindowsの.NET Framework標準 System.Data と System.Web.Extensions を使用し、製品依存への追加や同梱は行っていない。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。試作専用ファイルは削除済み。製品のAccess／Oracle DB側停止は未実装。

- 作業開始: ODBCワーカー試作に影響行数付き更新とコミットを追加し、専用AccessでNULL・小数の位置バインド、コミットとロールバックを同一接続で確認する。完了条件: 更新値と永続化、既存停止動作を確認する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBC ワーカー試作の更新とコミット（2026-11-20）
- 状態: 一部完了（製品未接続）。試作に更新系SQLの実行・影響行数取得と明示コミットを追加。ドライバーが行数不明を返した場合はUNKNOWNとする。結果不明状態のコミットは拒否し、明示ロールバックまたは再接続を要求する。
- 専用Accessファイルの試験2回成功。整数位置バインド付きUPDATEの影響1行、未コミット更新と停止要求後のロールバック、NULL・DECIMAL(28,4)の位置バインド更新、コミット後の切断・再接続と全桁値保持を確認。既存の複数行、日本語、NULL、容量制限、停止要求連打も回帰確認した。
- 制約: コミット自体は試作ワーカーの入力処理上で同期実行するため、ブロック時の停止や応答性は未対処。INSERT／DELETE、Oracle実DB、全データ型、巨大セルや厳密なメモリ制限、接続断、実画面、製品統合、インストーラー経由は未検証。Access／Oracleの現行製品DB側停止は未実装。試作品は System.Data と System.Web.Extensions を使用し、製品依存や同梱は変更していない。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。試験ファイルは削除済み。製品コード・インストーラー変更なし。

- 作業開始: ODBCワーカー試作のBEGIN／COMMIT／ROLLBACKを入力受付とは別タスクで行い、処理中も状態要求に応答しつつ接続を占有する。完了条件: 擬似遅延による操作受付、後続SQL拒否、完了後の結果を専用Accessで確認する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作のトランザクション操作中の応答（2026-11-20）
- 状態: 一部完了（製品未接続）。BEGIN／COMMIT／ROLLBACKを入力受付とは別タスクで実行し、完了まで接続を予約する。処理中のSQL・切断を拒否し、停止要求にはトランザクション操作中であることを返す。コミット等の結果は応答が戻るまで確定しない。SQL実行が終了してもCancel処理が未終了の場合、繰り返しの停止要求には処理待ちを返す。
- 専用Access試験2回成功。試作用にCOMMIT直前を1秒遅延させ、ワーカーが別SQL・停止要求・切断に応答し、別SQLと切断を拒否すること、コミット後の再接続で値が残ることを確認。実際のDBロック中のコミットは未再現。既存のSQL停止要求連打、結果不明時の後続拒否、ロールバックも回帰確認。
- 制約: 処理中のBEGIN／COMMIT／ROLLBACK自体にはDB側停止を送れない。SQLが終わってもCancelが無期限に戻らないケース、実ロック待ち・通信断、Oracle実DB、実画面、製品統合は未検証。現行製品のAccess／Oracle DB側停止は未実装。依存追加・製品コード・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。試験ファイルは削除済み。

- 作業開始: ODBCワーカー試作のCancel呼び出しに診断用遅延を入れ、SQL終了後もCancel待ち中は接続を再利用せず状態要求に応答するか専用Accessで確認する。完了条件: 停止待ち表示・後続SQL拒否・復旧を試験する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の遅い停止処理（2026-11-20）
- 状態: 一部完了（製品未接続）。診断用にCancel呼び出し前へ8秒の遅延を注入し、SQLが先に終了した後も停止処理が待機中であることを通知し、別SQL・切断を拒否する。Cancelが戻ってからのみ結果不明を返し、ロールバック後に接続を再利用する。
- 専用Accessで遅延あり1回・遅延なし1回成功。遅延ありではSQL終了後のPENDING、接続占有、後続SQL拒否、Cancel完了後の状態不明とロールバックを確認。遅延なしでは実際のCancel呼び出しと既存の更新・コミット・ロールバックを回帰確認した。
- 初回はWindows PowerShell 5.1がUTF-8 BOMなしの日本語コメントを正しく解釈せずスクリプト先頭のparamが無視され、遅延試験が実行されていなかった。引数値を出力して検出し、先頭コメントをASCIIに変更した後、遅延あり／なしを再実行して確認した。
- 制約: 実際のドライバーがCancelで無期限にブロックする状態、実ロック待ち、通信断、Oracle、実画面、製品統合は未検証。遅延はCancelの前に挿入したもので、DB側の中断成功を示さない。製品のAccess／Oracle DB側停止は未実装。製品依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。専用ファイルは削除済み。

- 作業開始: ODBCワーカー試作で長文・バイナリの取得を分割し、セル上限と元のバイナリ長を専用Accessで確認する。完了条件: 10万文字超の切り詰め・バイナリ長・既存停止回帰を試験する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の長文・バイナリ取得（2026-11-20）
- 状態: 一部完了（製品未接続）。試作の文字列取得をSequentialAccessと分割読み込みに変更し、Unicodeスカラー10万文字を超える値に切り詰め表示を付ける。バイナリは値全体を取得せず、取得可能な場合に元の長さを返す。バイナリ長が不明な場合は失敗として扱う。結果容量の概算に行・列の領域も加えた。
- 専用Accessで日本語100001文字の長文バインド・保存・取得、10万文字での切り詰め、12345バイトのバイナリ長、通常停止とCancel人工遅延中の既存回帰を確認。対象スクリプト通常1回・遅延あり1回成功。
- 制約: 対象は試作の取得経路のみ。ドライバー内部や入力バインド、JSONシリアライズを含む厳密なプロセスメモリ上限は保証できない。補助平面文字・非常に大きいバイナリ、Oracle、実画面、Excel、製品統合、配布条件は未検証。現行製品のAccess／Oracle DB側停止は未実装。製品依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。試験ファイルは削除済み。

- 作業開始: RustからODBCワーカー試作を起動し、標準入力で接続情報を渡し、SQL実行中に別スレッドで停止要求を送る結合試験を追加する。完了条件: 専用Accessで停止・結果不明・ロールバック・接続再利用を確認する。変更予定: core/tests/odbc_worker_bridge.rs、core/tests/odbc_worker_prototype_probe.ps1、core/Cargo.toml、Cargo.lock、作業記録。製品経路は未変更。

## Rust と ODBC ワーカー試作の結合（2026-11-20）
- 状態: 一部完了（製品未接続）。Rustの診断試験から独立ワーカープロセスを起動し、接続文字列をコマンドラインではなく標準入力で渡す。SQLを待つ読み取り経路と別スレッドから停止要求を送る。
- 専用Access実DBで、Tx開始、更新、重いSELECT中の停止要求、結果不明、後続SQL拒否、ロールバックと同じ接続での再実行を確認。ワーカーから受けたDECIMAL(28,4)をRustで文字列としてExcelに出力し、読み戻した値の全桁も確認。結合試験1件成功、core全機能通常回帰111件成功（専用実DB試験は通常回帰では対象外）。
- 初回コンパイルはRustのパターンガード内でStringを移動できず失敗。値の送信を通常のmatch分岐内へ移して再実行し成功。
- 制約: Rust側はテスト専用の通信実装で製品接続には未統合。実際のDB側中断の確認、Oracle実DB、実画面、通信断、全データ型や大量データの実運用、プロセスの配布と終了処理は未検証。現行Access／Oracle DB側停止は未実装。
- 変更: core/tests/odbc_worker_bridge.rs、core/tests/odbc_worker_prototype_probe.ps1、core/Cargo.toml、Cargo.lock、作業記録。テスト専用依存として base64 0.22.1 を追加（プロトコルの既定エンコード用、既存lock内のバージョン）。製品ランタイム依存・インストーラー変更なし。専用試験ファイルは削除済み。

- 作業開始: ODBCワーカー試作で未コミットまたは状態不明の接続を通常のCLOSE／QUITで暗黙に破棄しない。完了条件: 終了拒否、接続継続、明示ロールバック後の終了を専用Accessで確認する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の未コミット保護（2026-11-20）
- 状態: 一部完了（製品未接続）。通常のCLOSE／QUITは未コミットTx中または接続状態不明の場合に拒否し、接続を保持する。明示DISCARDは接続を閉じるが、DB側の更新成否は不明のままと通知する。実行・Tx操作中は従来どおり拒否する。
- 専用Accessで2回成功。未コミット更新中にCLOSE／QUITを拒否し、同じ接続から変更が残ることを確認。明示DISCARD後の再接続では専用DBの更新がロールバックされていることを確認。Tx外のSQLエラーで状態不明になった場合も通常終了を拒否し、明示DISCARD後に再接続できた。Rust結合の停止・ロールバック・Excel試験も各回成功。
- 制約: DISCARDは呼び出し側の明示判断が必要で、DB側の状態・接続断・コミット成否を保証しない。親プロセス強制終了時の挙動、終了処理のブロック、Oracle実DB、実画面、製品統合は未検証。現行製品のAccess／Oracle DB側キャンセルは未実装。依存追加・製品コード・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。専用試験ファイルは削除済み。

- 作業開始: 試作ワーカーの小数入力で.NET Decimal.Parseの丸めを検出し、精度を失うバインドはSQL実行前に拒否する。完了条件: 精度超過値の拒否・対象データ不変、正確に表現可能な小数の受理を専用Accessで確認する。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の小数丸め防止（2026-11-20）
- 状態: 一部完了（製品未接続）。.NET Decimal.Parseは桁数超過の小数を丸め得るため、文字列正規化による往復比較を行い、入力値が変わる場合はバインド・SQL実行前に拒否する。取得側はDecimal列の宣言精度が不明または28桁超の場合は失敗とし、桁落ちした値を成功として返さない。単一値取得と複数行取得の両方で確認する。
- 専用Accessで、丸められる29桁超の小数パラメータが拒否されて元データが不変であること、DECIMAL(28,4)の正確な入力・取得・Excel読み戻し、既存停止・Tx回帰を確認。対象スクリプト2回、Rust結合試験各1件成功。丸めの仕様: https://learn.microsoft.com/en-us/dotnet/api/system.decimal.parse?view=netframework-4.8.1 。
- 制約: Oracle NUMBER 38桁の正確な取得・バインドはまだ実装していない。精度超過・メタデータ不明で取得を拒否する経路の実Oracle検証は未実施。ドライバーが数値列を浮動小数として報告する場合の精度も未検証。製品未統合で現行製品のAccess／Oracle DB側停止は未実装。実画面・配布も未検証。製品依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。専用試験ファイルは削除済み。

- 作業開始: ODBCワーカー試作でDecimal列を.NET Decimalに変換せず文字列として取得する方法を専用Accessで試す。完了条件: DECIMAL(28,4)の全桁とExcel読み戻し、従来テストを確認する。Oracle 38桁は環境がないため未検証のままとする。変更予定: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。

## ODBCワーカー試作の数値文字列取得（2026-11-20）
- 状態: 一部完了（製品未接続）。ODBCの数値列を.NET Decimalへ変換する前にGetCharsで文字列取得し、整数部の0が省かれる形式を正規化、予期しない形式はエラーとする。NULLは例外後に確認し、入力の丸め防止も維持する。
- 専用AccessでDECIMAL(28,4)の全桁、0.1250、NULL、Rust経由のExcel読み戻し、停止とTxの既存回帰を確認。最初の試験は先行するIsDBNullがDecimal値をキャッシュして型変換エラーとなり失敗。取得順序を修正した次の試験はAccessの `.1250` を検証側が拒否し失敗したため、先頭0を補って再試験し成功。Microsoftの参照実装: https://github.com/microsoft/referencesource/blob/main/System.Data/System/Data/Odbc/OdbcDataReader.cs 。
- 失敗試験5回分で専用一時フォルダに `probe.laccdb`（各64バイト）が残存。対象はC:/Users/t-yam/AppData/Local/Temp/safesql-worker-prototype-{14a78e2166bd4c1eba36b508430edd40,a4fa3031efe541e8869e6fb402516771,2409833972f0486496b4f27f3a946c69,41667585afb141e587f4de9e526144e7,3eaf184e3f8e4d3f84a4ac0ee785c80a}。テストスクリプトは残存時の削除確認で本来の試験エラーを隠さず場所を表示するよう修正した。
- 制約: Oracle NUMBER 38桁の出力は実Oracleで未検証。38桁の入力バインドは未実装。ドライバーが数値を浮動小数型で返す場合、指数表記・ロケール、変換の正確性は未検証。製品統合・実画面・配布は未検証で、現行製品のAccess／Oracle DB側停止は未実装。製品依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。

- 作業開始: 専用Accessファイルの別接続で行をロックし、ODBCワーカー試作のUPDATE待機中に停止要求を送る。停止なし対照と比較し、更新値・接続再利用・停止応答を記録する。変更予定: core/tests/odbc_worker_lock_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の実ロック待ちと更新結果（2026-11-20）
- 状態: 一部完了（専用Access実DB試験、製品未接続）。別接続で対象行を未コミット更新してロックし、試作ワーカーから競合UPDATEを開始。停止要求あり／なしの対照で、ロック解除までの完了、接続別の値とワーカー切断後の値、再接続を確認した。
- 詳細観測を追加した試験3回すべてで、停止要求は受理されたが解除前には完了せず、解除後に結果UNKNOWNを返した。ロック所有側と新規接続はその時点で元値1を返したが、ワーカー切断後の新規接続では更新値3を確認した。停止なしの対照も1行影響と応答し、ワーカー内と切断後の新規接続は3だった。ロック所有側の接続は古い1を返した。停止要求を出しても更新が取り消されたとは断定できず、再接続後のDB値確認が必要。
- 初期版試験は所有側と新規接続の値だけで確認したため更新成否を判断できなかった。ワーカー内・切断後の新規接続の観測を追加して再試験した。実行ごとに結果をリセットし、専用ファイルとワーカーを終了・削除済み。
- 制約: これは特定のAccessドライバーとロック競合の実測であり、すべての更新や停止処理に一般化しない。DB側でCancelが処理を中断したことは確認できていない。実Oracle・通信断・実画面・製品統合は未検証。現行製品のAccess／Oracle DB側停止は未実装。製品コード・依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_lock_probe.ps1、作業記録。

- 作業開始: 専用Accessのロック競合で、試作ワーカー側も明示トランザクションを開始し、停止要求後のロールバックと停止なしのコミットを対照比較する。完了条件: 処理後・再接続後の値と結果を記録する。変更予定: core/tests/odbc_worker_lock_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の明示Tx中のロック待ち（2026-11-20）
- 状態: 一部完了（専用Access実DB試験、製品未接続）。ロック所有者とは別の試作ワーカーで明示Txを開始し、同じ行のUPDATE待機中に停止要求。ロック解除後の結果不明を受け、明示ロールバックした。停止なし対照は明示コミットした。
- 3回とも両モードはロック解除前に完了せず、停止要求ありはUNKNOWN、ロールバック後にワーカーを閉じて新規接続した値は元の1だった。停止なしは影響1行で、コミット後の新規接続では3だった。コミット前、別接続が元の1を返すことも確認。専用ファイル・ワーカーは各回終了・削除済み。
- 制約: このAccess環境での明示ロールバック後の結果であり、Cancel自体の中断成功や通信断時のTx成否は証明しない。Oracle実DB、実画面、製品統合は未検証。現行製品のAccess／Oracle DB側停止は未実装。依存追加・製品コード・インストーラー変更なし。
- 変更: core/tests/odbc_worker_lock_probe.ps1、作業記録。

- 作業開始: RustのODBCワーカー通信を実験用feature付きコアモジュールへ切り出し、接続情報を標準入力で送り、停止要求を別経路で送る処理を専用Accessで検証する。完了条件: 既存結合試験と通常回帰成功、標準ビルドの動作維持。変更予定: core/src/experimental_odbc_worker.rs、core/src/lib.rs、core/Cargo.toml、core/tests/odbc_worker_bridge.rs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。接続ドライバーへの統合は未実施。

## 実験用 Rust ワーカー通信モジュール（2026-11-20）
- 状態: 一部完了。Rust側のワーカー起動・標準入出力・別スレッドからの送信を `odbc-worker-experimental` feature付きのコアモジュールへ切り出した。コンソールを表示せず起動し、受信行の上限と不正な改行の拒否、タイムアウト・切断の区別を設ける。通常featureでは無効で、現行ODBCドライバーからは使用しない。
- 専用Accessで、切り出したモジュールを通じて接続・更新・実行中停止要求・結果不明・ロールバック・再実行・高精度小数のExcel読み戻しを確認。通信タイムアウトと不正行拒否も確認。対象結合試験1件成功、core全feature通常回帰111件成功、通常featureのcargo check成功。
- 制約: 通信層のみで、試作ワーカーの配布、Session／UI統合、プロセス異常終了後の状態管理、全データ型、Oracle実DB・実画面・実インストールは未完了。明示的な強制終了APIは未コミット変更を失う可能性があり呼び出し側の判断が必要。接続情報とSQLの秘匿・チャンク転送の製品レベルの監査は未実施。現行製品のAccess／Oracle DB側停止は未実装。
- 変更: core/src/experimental_odbc_worker.rs、core/src/lib.rs、core/Cargo.toml、core/tests/odbc_worker_bridge.rs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。追加ライブラリなし。標準のアプリ動作・インストーラー変更なし。専用試験ファイルは削除済み。

- 作業開始: 実験用ODBCワーカーの型付き応答をRustのQueryResultに検証付きで変換し、高精度小数を文字列で保持する。不正応答・不明型を拒否する。完了条件: 単体試験と専用Access→Rust→Excel結合試験に成功する。変更予定: core/src/experimental_odbc_worker.rs、core/Cargo.toml、core/tests/odbc_worker_bridge.rs、作業記録。製品ドライバーは未接続。

## 実験用ODBCワーカーの型付き結果変換（2026-11-20）
- 状態: 一部完了。実験用Rustモジュールで、ワーカー応答の実行ID・JSON・行列数・型を検証し、SafeSQLのQueryResultへ変換する。大きな整数と小数は文字列として保持し、未知の型・不正な数値・非有限浮動小数を拒否する。取得上限に達した結果には警告を付ける。
- 検証: 模擬38桁小数、大きな整数、NULL、切り詰め警告、誤ID・不正応答の単体試験2件成功。専用Access→試作ワーカー→Rust変換→Excel読み戻しの実DB結合1件成功。core全feature通常回帰113件成功（実DB等を要するものは通常対象外）。
- 制約: 模擬38桁値はOracle実DBの取得・バインド成功を示さない。パラメータ送信・Session／UI・ワーカーの製品配布は未統合。Oracle実DB、通信断、実画面とインストーラー経由は未検証。現行製品のAccess／Oracle DB側停止は未実装。
- 変更: core/src/experimental_odbc_worker.rs、core/Cargo.toml、core/tests/odbc_worker_bridge.rs、作業記録。base64 0.22.1を既存テスト専用依存に加え実験用featureの任意ランタイム依存として使用（標準ビルドでは有効化しない）。製品インストーラー変更なし。専用試験ファイルは削除済み。

- 作業開始: 実験用ODBCワーカーへの接続・SQL・型付きバインド要求をRustで構築し、SQLと値を分離する。完了条件: 不正ID・非有限値・Access整数範囲外の拒否と専用Access結合試験を確認する。変更予定: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_bridge.rs、作業記録。製品ドライバー未接続。

## 実験用ODBCワーカーのバインド要求（2026-11-20）
- 状態: 一部完了。Rust実験モジュールでSQLと型付きパラメータを別々にエンコードし、位置バインド要求を組み立てる。実行IDの区切り文字、非有限浮動小数、Accessの32bit範囲外整数を実行前に拒否。日付時刻の文字列化は小数秒を保持する。ワーカー試作に整数・浮動小数・真偽値の追加入力形式を用意した。
- 検証: 不正ID・整数範囲・非有限値・SQLと値の分離・小数秒を含む実験モジュール単体試験3件成功。専用AccessでRustから位置バインドUPDATE、SQL構文を含む値の検索、停止・ロールバック・Excel読み戻しを含む結合試験1件成功。小数秒の追加前にcore全feature通常回帰114件成功、追加後の該当単体試験も成功。
- 制約: 真偽値・浮動小数・日時・Oracle用64bit入力は実DBでは今回未検証。Oracle 38桁の小数入力、WorkerTransportとSession／UIの統合、ワーカー配布、Oracle実DBと実画面は未完了。現行製品のAccess／Oracle DB側停止は未実装。追加ライブラリなし。標準アプリ・インストーラー変更なし。
- 変更: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_bridge.rs、作業記録。専用試験ファイルは削除済み。

- 作業開始: 実験用ワーカーの停止要求失敗を別イベントで通知し、Rust側で要求中・要求失敗・結果不明を区別する。完了条件: 失敗注入、結果競合、専用Access試験で後続SQL・ロールバックを確認する。変更予定: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、作業記録。製品未接続。

## ODBCワーカー試作の停止要求失敗と状態追跡（2026-11-20）
- 状態: 一部完了。試作ワーカーはCancel呼び出しの例外を停止要求失敗として別通知し、その後のSQL結果は不明扱いとする。Rust実験モジュールに実行開始・停止要求中・停止要求失敗・完了応答・結果不明・拒否の追跡を追加。停止を要求した後に成功応答が競合しても確定結果とせず、別IDや不正な順序を拒否する。
- 検証: 停止要求前後の成功競合・失敗状態を含む実験モジュール単体4件成功。専用AccessでCancel失敗を人工注入し、失敗通知、後続SQL拒否、ロールバックと再利用を確認。注入なしのRust状態追跡を通す実DB結合1件も成功。既存のパラメータ・Excel試験を含む。
- 制約: 実際のドライバーがCancelで例外を返すケース、Oracle実DB・通信断・実画面・UIへの停止失敗表示は未検証。試作ワーカーと状態追跡は製品に未統合であり、現行製品のAccess／Oracle DB側停止は未実装。製品依存・インストーラー変更なし。
- 変更: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_prototype.cs、core/tests/odbc_worker_prototype_probe.ps1、core/tests/odbc_worker_bridge.rs、作業記録。専用試験ファイルは削除済み。

- 作業開始: 実験用Rust通信にSQL実行オブジェクトを追加し、受信タイムアウト時も進行状態を維持しながら別経路で停止を要求できるようにする。完了条件: 専用Accessで停止要求・結果不明・ロールバックと再実行を結合検証する。変更予定: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_bridge.rs、作業記録。製品Session／UI未接続。

## 実験用ODBCワーカーの実行調停（2026-11-20）
- 状態: 一部完了。Rust実験モジュールに単一SQLの開始、別ハンドルからの停止要求、短時間の結果待ち、型付き結果・影響行数・結果不明・要求拒否を扱う実行オブジェクトを追加。受信タイムアウトは失敗とせず待機状態を維持し、停止要求後の成功応答も結果不明として扱う。パイプ障害は成否不明として呼び出し側が扱う必要がある。
- 検証: 専用Access結合試験で位置バインドUPDATEの1行、重いSELECT中の受信タイムアウト後も実行状態が維持されること、別スレッド停止、結果不明、明示ロールバック、再実行、型付き小数とExcel読み戻しを確認。実DB結合1件成功、core全feature通常回帰115件成功（実DB等は通常対象外）。
- 制約: 呼び出し側が同一ワーカーの操作直列化・異常時のTx保護を担う実験APIで、現行Session／UI／ODBCドライバーには未統合。停止要求の通信失敗、プロセス断、同時操作、Oracle実DB、実画面、製品配布は未検証。Cancel送信成功はDB側停止完了の証拠ではない。現行製品のAccess／Oracle DB側停止は未実装。追加依存・標準アプリ・インストーラー変更なし。
- 変更: core/src/experimental_odbc_worker.rs、core/tests/odbc_worker_bridge.rs、作業記録。専用試験ファイルは削除済み。

- 作業開始: 試作ワーカーの人工Cancel失敗をRust実行オブジェクトまで伝達し、停止失敗と結果不明を同時に保持できるか専用Accessで確認する。完了条件: 失敗注入あり・なしで結合試験とロールバックが成功する。変更予定: core/tests/odbc_worker_prototype_probe.ps1、core/tests/odbc_worker_bridge.rs、必要な実験モジュール、作業記録。製品未接続。

## Rust実行オブジェクトへの停止失敗伝達（2026-11-20）
- 状態: 一部完了。試作ワーカーで停止要求失敗を人工注入する設定をRust結合試験の子プロセスにも渡し、ActiveExecutionの最終結果が「結果不明」かつ停止失敗フラグありになることを検証。失敗なしの対照は結果不明かつ停止失敗フラグなしとなる。
- 検証: 専用Accessで失敗注入あり1件、なし1件のRust結合試験成功。いずれも停止後の明示ロールバック・同一接続の再利用・高精度小数のExcel読み戻しを確認。ワーカー自身のパラメータ・停止試験も両条件で成功。
- 制約: 意図的な例外注入であり、実際のODBCドライバーが停止要求に失敗する事象の実測ではない。Oracle実DB・通信断・実画面・製品Session統合・配布は未検証。現行製品のAccess／Oracle DB側停止は未実装。製品コード・依存・インストーラー変更なし。
- 変更: core/tests/odbc_worker_prototype_probe.ps1、core/tests/odbc_worker_bridge.rs、作業記録。試験専用ファイルは削除済み。

- 作業開始: 実験用ODBCワーカーに接続単位のセッション管理を追加し、SQL・Tx操作の直列化、結果不明時の新規SQL・コミット拒否、明示ロールバック後の再利用を実装する。完了条件: 専用Accessで停止と競合、Tx復旧を結合検証する。変更予定: core/src/experimental_odbc_session.rs、core/src/lib.rs、core/tests/odbc_worker_bridge.rs、作業記録。既存製品Session／UI未接続。

- 作業開始（2026-11-20）: 停止要求と結果完了の競合で、遅れた停止応答が次の操作に混入する可能性を修正する。停止応答の受信まで現操作を保持し、連打と要求送信失敗も状態不明として扱う。完了条件: 順序逆転と専用Accessの停止・ロールバックを検証する。変更予定: `core/src/experimental_odbc_worker.rs`、`core/tests/odbc_worker_bridge.rs`、試作ワーカー・試験スクリプト、作業記録。製品への統合は対象外で未完了。

## 試作ワーカーの停止応答と完了の競合（2026-11-20）
- 状態: 一部完了（実験用featureのみ）。停止の送信と完了判定を同期し、結果が先に届いても停止応答を受信するまでは同じ操作を保持する。停止後の成否は不明として扱う。停止要求の連打は重複送信せず、完了後の要求は拒否する。
- 検証: 専用Accessの試作ワーカーで実行結果を停止応答より先に届かせ、その後の明示切断に旧応答が混入しないことを確認。`core/tests/odbc_worker_prototype_probe.ps1` で結合3件成功、`-FailCancel` でも3件成功。通常コア単体77件成功・4件対象外。`cargo clippy -p safesql-core --all-features --all-targets --locked --offline -- -D warnings` 成功（依存側の警告あり）。
- 制限: 実DBでこの順序を再現するため試作ワーカーに診断用遅延を入れた。停止を要求できてもDB側の処理が止まったことを保証しない。Oracle実DB、通信断、実画面、製品Sessionへの統合は未検証。製品のODBC停止は引き続き未実装。追加依存なし、インストーラー変更なし。
- 変更: `core/src/experimental_odbc_worker.rs`、`core/tests/odbc_worker_prototype.cs`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 作業開始（2026-11-20）: ドライバーが停止から戻らない場合に、利用者の明示操作によるワーカー強制終了と接続放棄を試作する。SQLやコミットの成否は不明のままとし、終了後に同じ接続を再利用しない。専用Accessで接続し直した場合の状態を検証する。変更予定: `core/src/experimental_odbc_session.rs`、`core/tests/odbc_worker_bridge.rs`、作業記録。製品未統合。

## 試作ワーカーの強制終了と接続放棄（2026-11-20）
- 状態: 一部完了（実験用featureのみ）。明示的な強制終了で状態を不明にし、既存セッション・実行・停止ハンドルを再利用できないようにした。失敗した強制終了もDB状態は不明とする。呼び出し元が利用者の判断を得ることをAPIの前提とする。
- 検証: 専用Accessファイルで明示Tx中に更新して重いSELECTを開始し、停止要求と強制終了を実施。古い接続・操作・停止ハンドルが再利用できないこと、新しい接続で元の値が見えることを確認した。`core/tests/odbc_worker_prototype_probe.ps1` の結合4件成功、Clippy全ターゲット成功。テスト用ファイル・ワーカーを削除済み。
- 制限: 新規接続後の値は今回の専用Access試験の観測であり、強制終了によるロールバックや停止を一般に保証しない。処理やコミットの成否は不明。操作中のUI連携、通信断・ロック待ち・Oracle実DB、別PCは未検証。製品SessionとUIには未統合で、インストーラーに反映されない。依存ライブラリ追加なし。
- 変更: `core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_worker.rs`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 作業開始（2026-11-20）: 専用Accessの別接続で行をロックし、試作ワーカーのUPDATE待機中に停止と強制終了を行う。自動コミットと明示Txのそれぞれについて、ロック解除・別接続からの値を観測し、更新結果は不明として扱う。変更予定: `core/tests/odbc_worker_force_lock_probe.ps1`、作業記録。製品未統合。

## Accessロック待ち中の試作ワーカー強制終了（2026-11-20）
- 状態: 一部完了（試作のみ）。専用Accessファイルを別接続で未コミット更新し、試作ワーカーの競合UPDATEに停止を要求。1.2秒経っても戻らないことを確認してからワーカーを強制終了し、ロック解除後の値を別接続で観測した。
- 検証: `core/tests/odbc_worker_force_lock_probe.ps1` を自動コミットと `-Transactional` の各1回実行し、いずれも強制終了前には完了せず、終了後の別接続で値1を観測。各試験ではさらにRustの実験セッション経由でも同じロック待ち、停止、強制終了、結果不明、旧セッションと停止ハンドルの再利用拒否を確認（各1件成功）。一時ファイル・ワーカーは削除済み。
- 制約: この環境の観測であり、更新の取消や未コミット変更の破棄を一般に保証しない。強制終了操作は利用者の判断が必要。製品への統合、Oracle、通信断、実画面は未検証。追加依存・インストーラー変更なし。
- 変更: `core/tests/odbc_worker_force_lock_probe.ps1`、`core/tests/odbc_worker_lock_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: ODBC試作ワーカーを既存Driver接口から利用する実験アダプターを追加し、実行中の独立停止フラグと結果不明・ロールバック・再実行を専用Accessファイルで確認する。接続ツリーや製品画面・ワーカー配布は未接続とする。予定: `core/src/experimental_odbc_driver.rs`、`core/src/lib.rs`、`core/tests/odbc_worker_bridge.rs`、作業記録。

## ODBC試作ワーカーのDriverアダプター（2026-11-20）
- 状態: 実験feature限定でDriverアダプターを追加。別スレッドへODBC操作を渡し、実行中の停止フラグから試作ワーカーへ停止要求を送る。停止と完了の競合や通信異常は結果不明にし、停止要求の失敗は別のエラーとして区別する。ワーカー側が不明状態なら次の更新を拒否し、明示Txはロールバックできる。
- 専用Access実DB検証: 明示Tx中に更新、重いSELECTへ停止要求、結果不明・更新拒否・ロールバック・元の値を再取得する試験を実行。停止要求が失敗する注入試験も実施。`odbc_worker_prototype_probe.ps1` の通常版と `-FailCancel` はそれぞれ試作ワーカー結合5件成功。単一文以外の拒否も確認。試験用ワーカーとAccessファイルはスクリプトが削除。
- 回帰: コア全featureテスト137件成功、86件対象外、失敗0。通常製品側のTauri `cargo check --locked --offline` 成功。新規ライブラリなし。作業記録の最初のパッチは位置指定の誤りで失敗し、正しい位置で再適用した。
- 制約: 試作アダプターは通常ビルド・Session・画面・インストーラーに未接続。ツリー・補完・実DBのOracle・通信断・ワーカー強制終了操作・各種データ型の実機検証は未完了。停止失敗後、SQLが戻るまで待つため即時停止は保証しない。実アプリでの停止状態表示とインストール操作は未検証。
- 変更: `core/src/experimental_odbc_driver.rs`、`core/src/experimental_odbc_session.rs`、`core/src/error.rs`、`core/src/lib.rs`、`core/tests/odbc_worker_bridge.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: 実験feature限定で、既存の接続設定からODBC試作ワーカーを使うSessionを作成し、同じスクリプト内の停止後の更新中止とロールバック後の再実行を専用Access DBで検証する。通常の接続・画面・インストーラーへの切替は行わない。予定: `core/src/conn.rs`、`core/src/drivers/{mod.rs,odbc.rs}`、`core/tests/odbc_worker_bridge.rs`、進捗記録。

## 試作ODBCワーカーのSession接続（2026-11-20）
- 状態: 実験feature限定で既存のODBC接続設定・資格情報処理を使い試作ワーカーのSessionを作れるようにした。通常の接続先選択や製品画面には接続していない。
- 専用Access実DB検証: 明示Tx内の更新後、重いSELECTと後続UPDATEを含むスクリプトを開始して停止を要求。後続UPDATEは実行されず、接続状態不明を記録し、ロールバック後に元の値を確認。停止要求失敗を注入した場合も確認した。試作ワーカーの通常・失敗注入の各結合テスト6件成功。
- 回帰: コア全featureテスト137件成功、87件対象外、失敗0。通常製品側のTauri `cargo check --locked --offline` 成功。初回の全体テストは依存ライブラリのrlib形式に関するビルドエラーで失敗したが、再ビルド後の同じコマンドは成功した。原因は未特定。追加依存なし。
- 制約: 接続ツリー・補完・画面・インストーラーへの統合と実アプリ検証、Oracle実DB、通信断、ワーカーの異常終了・接続破棄時の製品動作は未完了。製品のODBC停止が実装済みという意味ではない。
- 変更: `core/src/conn.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/odbc.rs`、`core/tests/odbc_worker_bridge.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: 試作ワーカーの接続開始で入力書込みまたは接続応答が止まった場合、指定時間で接続失敗とし、SQL実行前の子プロセスを終了・回収する。入力を読まない場合とOPEN応答を返さない場合の両方を専用テストで再現する。接続成立後の未コミット操作はこの終了処理の対象にしない。予定: `core/src/experimental_odbc_session.rs`、試験用ワーカー・スクリプト・テスト、進捗記録。

## 試作ワーカー接続開始時のタイムアウト（2026-11-20）
- 状態: 実験feature限定。OPEN要求の書込みと応答の双方に同じ時間制限を設け、接続未成立で失敗した場合はSQL未実行の子プロセスを終了して回収する。接続成立後のSQLや未コミットTxは自動終了しない。終了自体が失敗した場合の完全な後始末は未保証。
- 検証: OPEN入力を読まない試験ワーカーと、読んだ後に応答しない試験ワーカーを使い、タイムアウト後に処理が続かないことを確認。専用Accessの試作ワーカーテストは通常・停止失敗注入とも各7件成功。コア全featureテスト137件成功、88件対象外、失敗0。最初に開始した全体回帰のツール呼出しは中断され結果を取得できなかったため、プロセスが残っていないことを確認してから再実行した。
- 制約: 実際のOracle接続停滞・通信断、プロセス終了失敗、通常製品・画面・インストーラーへの統合は未検証。接続確立後のDB側停止や結果不明の扱いは引き続き試作段階。追加依存なし。
- 変更: `core/src/experimental_odbc_session.rs`、`core/tests/odbc_worker_hang_open.cs`、`core/tests/odbc_worker_bridge.rs`、`core/tests/odbc_worker_prototype_probe.ps1`、本記録と引継ぎ。

作業開始（2026-11-20）: 試作ワーカーの同一ODBC接続からAccessのテーブル・ビュー・列の情報を取得し、Driverのツリーと補完へつなぐ。主キーとインデックスが未取得の場合はその旨を示す。専用Accessファイルで検証し、製品統合はしない。事前調査では `.NET OdbcConnection.GetSchema` のTables・Views・Columnsが利用でき、Indexesは利用できなかった。予定: `core/tests/odbc_worker_prototype.cs`、`core/src/experimental_odbc_{worker,session,driver}.rs`、試験、進捗記録。

## 試作ワーカーのAccessツリー・補完（2026-11-20）
- 状態: 実験feature限定。試作ワーカーの同一ODBC接続でAccessのテーブル・ビュー・列を取得し、ツリーと補完用スキーマに渡す。主キーとインデックスは未取得と明示する。カタログ取得が失敗・停止した場合は成功や空一覧にせず結果不明として扱う。
- 実DB検証: 専用Accessファイルでテーブル・ビュー・列、主キー・インデックス未取得表示、補完用情報、接続確認を検証。明示Tx内の更新後にもスキーマを取得でき、その後の停止・ロールバックを確認。通常と停止失敗注入の試作ワーカー結合テスト各7件成功。
- 失敗と修正: 初回は `GetSchema("Tables")` にビューが含まれると想定してテストが失敗。実DBで `GetSchema("Views")` を別に取得する必要があることを確認し、修正後に再試験成功。
- 回帰・制約: コア全featureテスト137件成功、88件対象外、失敗0。通常製品のTauri `cargo check --locked --offline` 成功。GetSchemaは結果全体をメモリに作るため、大規模カタログでのメモリ上限は未保証。主キー・インデックス取得、Oracle実DB、カタログ処理中の実際の停止、通信断、製品画面・インストーラーへの統合は未完成。追加依存なし。
- 変更: `core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/conn.rs`、`core/tests/odbc_worker_prototype.cs`、`core/tests/odbc_worker_prototype_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: ユーザーが許可した既存のACE OLE DB補助接続を試作ワーカー側のツリーにも適用し、Accessの主キー列順と同名インデックスを取得する。補助接続が利用できない場合は未取得を示し、未コミット接続の再接続はしない。専用Accessファイルで検証する。予定: `core/src/drivers/odbc/{access_metadata.rs}`、`core/src/drivers/{mod.rs,odbc.rs}`、`core/src/experimental_odbc_driver.rs`、`core/src/conn.rs`、試験、進捗記録。

## 試作ワーカーのAccess主キー・インデックス（2026-11-20）
- 状態: 実験feature限定。既存のACE OLE DB補助接続を再利用し、Accessの主キーと列順、表ごとに同名となるインデックスを取得する。補助接続の設定または取得結果がない場合は、取得できないことを表示する。SQL実行・Txの接続は再接続しない。追加依存なし。
- 実DB検証: 専用Accessファイルで複合主キー `(b, a)` の列順と、2表の同名インデックスの別キーを確認。補助接続の設定がない試作ドライバーでは未取得を表示。停止・ロールバックを含む試作ワーカー結合テストは通常・停止失敗注入とも各7件成功。
- 回帰・制約: コア全featureテスト137件成功、88件対象外、失敗0。通常製品のTauri `cargo check --locked --offline` 成功。補助接続の実際のACE未導入・排他ロック・別接続のスキーマ変更反映遅延は今回未検証。Oracle実DB、通信断、製品画面・インストーラー統合も未完了。別接続のスキーマ情報はSQL接続の未コミット変更と一致する保証がない。
- 変更: `core/src/drivers/odbc/access_metadata.rs`、`core/src/drivers/odbc.rs`、`core/src/drivers/mod.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/conn.rs`、`core/tests/odbc_worker_prototype_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: 実験featureを指定した検証用アプリに限り、明示した試作ワーカーをAccess接続の接続テスト・通常接続で使用できるようにする。標準ビルド・Oracle・他DBの経路は維持し、Tauriの実行・停止境界を専用Accessファイルで検証する。試作ワーカーは製品に同梱しない。予定: `core/src/drivers/mod.rs`、`src-tauri/Cargo.toml`、`src-tauri/src/main.rs`、試験スクリプト、進捗記録。

途中経過（2026-11-20）: Tauri境界のAccess停止テスト自体は成功したが、テスト後に試作ワーカーの終了を待たず実行ファイルを削除しようとして使用中エラーになった。クリーンな試作Sessionの明示的終了とプロセス終了待ちを追加して再検証する。

## 検証用アプリのAccess停止経路（2026-11-20）
- 状態: 実験featureと明示的なワーカーパスを指定したビルドに限り、Accessの接続テスト・通常接続を試作ワーカーへ振り分ける。標準ビルドとOracle・他DBは従来経路。クリーンな試作Sessionは終了応答とプロセス終了を待つ。未コミット・状態不明をクリーン終了扱いしない。ワーカーは製品インストーラーに同梱していない。
- 専用Access検証: TauriのSQL実行・停止境界を通して重いSELECTを停止要求し、後続UPDATEを実行せず状態不明を返し、ロールバック後に元の値を確認。終了処理後に専用ワーカー・DBファイルを削除できた。これはTauriコマンド層の自動試験であり、Windows実画面の操作確認ではない。
- 失敗と修正: 最初は実験featureの依存がロックファイルに未反映で `--locked` ビルドが失敗し、オフラインでロックファイルを更新した。初回のTauri境界試験自体は成功したが、プロセス終了前の一時ワーカーファイル削除が失敗。未コミット中の終了拒否と終了待ちを追加し、後片付けを含めて再試験成功。残った専用一時ファイルは対象プロセス不在を確認して削除した。全体回帰の初回ビルドは失敗し、原因未特定のまま再ビルド・同一試験で成功した。
- 検証: 専用Accessの試作テスト7件とTauri境界テスト1件成功。標準Tauriテスト24件成功・7件対象外、実験feature付きTauriテスト24件成功・8件対象外、画面自動テスト106件成功。コア全featureテスト137件成功・88件対象外。追加ライブラリなし。
- 未完了: Windows実アプリの画面操作、停止中の応答、カタログ大容量、ワーカーの異常終了・強制終了の画面操作、Oracle実DB、通信断、別PC・インストーラー検証。標準製品のAccess／Oracle DB側停止は未対応で、正式対応とはしない。
- 変更: `core/src/drivers/mod.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/experimental_odbc_session.rs`、`core/src/conn.rs`、`core/tests/odbc_worker_bridge.rs`、`core/tests/odbc_worker_prototype_probe.ps1`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`src-tauri/src/main.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: 分離した識別子・専用Accessファイル・試作ワーカーを使う検証用アプリをビルドし、Windows実画面で重いSQLの停止要求と状態表示、ロールバック後の再実行を確認する。検証用ワーカーパスのビルド時指定は実験feature限定とし、標準版には含めない。予定: `src-tauri/build.rs`、`src-tauri/src/main.rs`、一時検証環境、本記録と引継ぎ。

## 分離したWindows実画面でのAccess停止確認（2026-11-20）
- 状態: 一部完了。分離した検証用アプリと専用Accessファイルで接続テスト・接続に成功し、専用ワーカーの起動を確認した。
- 60行の表を5重結合するSELECTの後にUPDATEを置き、停止要求中の画面応答を確認。30秒以上後に結果と接続状態が不明で後続SQLを中止したと表示された。別接続でUPDATE対象の値が元のままであることを確認した。即時キャンセルは確認できていない。
- 停止後の確認SQLは実行できず、ロールバックもトランザクションエラーとなった。安全な復旧経路は未完成。専用アプリ終了時の未コミット警告を確認して終了し、アプリとワーカーの終了を確認した。
- C#ビルドはUNCパスの解決に失敗し、専用ローカルディレクトリにソースをコピーして成功。最初の起動はインストール済みアプリを選んだため操作せず、完全パスを指定して専用アプリを起動。最大化中の操作座標取得が失敗し、元のサイズに戻した。
- 分離された実験アプリのオフラインビルドと標準Tauri `cargo check --locked --offline` は成功。追加依存なし。変更: `src-tauri/build.rs`、`src-tauri/src/main.rs`、本記録、引継ぎ、変更履歴。製品インストーラー変更なし。
- ロック待ち、通信断、停止連打、実トランザクション中の実画面復旧、Oracle実DB、別PC、インストーラーは未検証。専用検証成果物は `D:\SafeSQL-stop-ui-ea30115c2fc843c4aa891f27e5e80868` に残した。

作業開始（2026-11-20）: 停止後の状態不明とロールバック失敗の原因を調査し、未コミット状態を失わない復旧操作と分かりやすい表示を検討する。専用Accessおよび回帰テストで確認する。変更予定: 試作ODBCワーカー、セッション、必要な画面、テスト、本記録と引継ぎ。

## 停止後の復旧案内（2026-11-20）
- 状態: 一部完了。明示トランザクションがない試作接続でも、停止後の不明状態は安全側に未コミットの可能性として扱う。ロールバック対象が確認できない場合、開始エラーという誤解を招く表示をやめ、DB側の結果確認と必要時の手動切断・再接続を案内する。英訳も追加。自動再接続や結果確定は行わない。
- 実機・実DB: 分離した実験アプリと専用Accessで5重結合SELECTを停止し、不明状態からロールバックを試みて新しい案内を確認。画面から手動切断・再接続後、SELECTで元の値を確認。即時停止は確認できていない。検証用アプリとワーカーの終了を確認。
- 自動試験: `cargo test -p safesql-core --features odbc-worker-experimental --offline --test odbc_worker_bridge stopped_autocommit_explains_reconnect_without_claiming_rollback -- --ignored --exact` は1件成功、7件フィルター。`node --test ui/tests/i18n.test.cjs ui/tests/cancellation.test.cjs` は10件成功。英訳の追加検査後 `node --test ui/tests/i18n.test.cjs` は6件成功。実験アプリ `cargo tauri build --no-bundle --debug --features experimental-odbc-worker ... -- --locked --offline` 成功。追加依存なし。
- 未完了: 状態不明時に画面が未コミットと表示される点、停止要求中にドライバーが応答しない場合の復旧、実トランザクション・ロック待ち・通信断の実画面、Oracle実DB、標準製品とインストーラー。正式対応とはしない。
- 変更: `core/src/experimental_odbc_driver.rs`、`core/tests/odbc_worker_bridge.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。パッケージやインストーラーへの反映なし。

作業開始（2026-11-20）: 実行後の接続・トランザクション状態不明を、確認済みの未コミット状態と画面で区別する。コミット・切断・終了時の案内も状態に合わせ、明示的なロールバックで復旧できる経路を維持する。画面とコマンド境界の回帰テスト、可能な範囲の専用Access実機検証を行う。予定: `ui/app.js`、`ui/i18n.js`、`ui/tests/`、`src-tauri/src/main.rs`、本記録と引継ぎ。

途中記録（2026-11-20）: 状態不明を別に保持して実行・コミットを止め、終了・切断・接続削除時は結果不明と未コミットの可能性を明示。実験アプリの専用Accessで重いSELECT停止後に状態不明と実行・コミット無効、終了確認を実画面で確認した。従来のJavaScript確認は実画面の操作時に確認表示を観察できないまま切断されたため、接続切断・削除の確認をアプリ内ダイアログへ変更した。修正版でダイアログ表示、キャンセル時の接続維持、続行時の切断を確認。画面自動テスト110件成功。終了確認テスト用の仮画面が新しい状態表示に追随せず初回5件失敗したため、仮画面を更新して再試験した。実験アプリとワーカーの終了を確認。標準インストーラーを再ビルド中。

## 状態不明の区別と接続確認（2026-11-20）
- 状態: 一部完了。接続状態不明を通常のトランザクションと区別し、SQL実行とコミットを防ぐ。ロールバックは可能とし、切断・接続削除・終了では未確定結果と未コミット変更の可能性を案内する。日本語・英語に対応。接続確認は明示的な操作を待つアプリ内ダイアログとし、キャンセル・Escapeでは拒否する。
- 検証: `node --test ui/tests/*.test.cjs` 110件成功・失敗0。専用Accessと実験アプリで停止後の状態不明、実行・コミット無効、終了確認を実画面で確認。修正版では別のSQLエラーで不明状態を作り、切断確認の表示、キャンセル時の接続維持、続行時の切断を実画面で確認。重いSQLは停止要求から応答まで約30秒以上を要した。ロールバック後の自動復旧や即時停止は確認していない。
- 配布物: 標準版 `cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-connection-state-preview-20261120-setup.exe` のSHA-256は `C9608DBF6848D3A873A965C32630FBF7D959619BC84F9A513D3E1E120B5F6E47`。試作ワーカーは含めていない。インストーラー経由と別PCの実動作は未検証。
- 未完了: 停止に応答しないドライバーへの復旧、実トランザクション中・ロック待ち・通信断の実画面、Oracle実DB、標準製品のAccess／Oracle DB側停止。正式対応ではない。追加依存なし。
- 変更: `ui/app.js`、`ui/index.html`、`ui/i18n.js`、`ui/tests/cancellation.test.cjs`、`ui/tests/i18n.test.cjs`、`ui/tests/ui.test.cjs`、上記インストーラー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 停止要求がないSQL失敗・ワーカー通信失敗・トランザクション失敗でも「停止要求と競合」と表示される問題を修正する。停止要求が実際にあった場合と、それ以外の結果不明を区別し、DB結果や接続状態を断定しない。回帰テストと専用Access実DBで確認する。予定: `core/src/error.rs`、`core/src/conn.rs`、`core/src/experimental_odbc_driver.rs`、関連テスト、`ui/i18n.js`、本記録と引継ぎ。

## 停止要求の有無と結果不明の区別（2026-11-20）
- 状態: 一部完了。一般的な処理結果不明と、停止要求後のSQL結果不明を別エラーにした。停止失敗は別扱いを維持。通常SQLエラー、ワーカー通信、トランザクション操作の不明結果を停止要求との競合と誤表示しない。英訳も更新した。
- 実DB・実画面: 専用Accessと試作ワーカーで、停止なしの存在しない表へのSELECTは一般的な結果不明となり、停止と誤表示しないことを自動試験・分離したWindows実画面で確認。停止要求ありの重いSELECTは停止後の結果不明として扱い、手動再接続後にSELECTできることを自動試験で確認。停止の即時完了は未確認。検証アプリとワーカーの終了を確認。
- テスト: `cargo test -p safesql-core --features odbc-worker-experimental --offline --lib` 81件成功、4件対象外。専用Accessの `sql_error_without_cancel_does_not_claim_stop_request` と `stopped_autocommit_explains_reconnect_without_claiming_rollback` は各1件成功。`node --test ui/tests/i18n.test.cjs` 7件成功。検証用の実験アプリをオフラインビルド成功。追加依存なし。
- 未完了: 試作ワーカーは一部の通常SQLエラーも詳細な原因を返さず、結果・接続状態不明として扱う。実トランザクション・ロック待ち・通信断の実画面、Oracle実DB、停止に応答しないドライバーからの復旧、標準版のAccess／Oracle DB側停止、インストーラー実動作は未検証。正式対応ではない。
- 変更: `core/src/error.rs`、`core/src/conn.rs`、`core/src/experimental_odbc_driver.rs`、`core/tests/odbc_worker_bridge.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品インストーラーは今回更新していない。

作業開始（2026-11-20）: 試作ODBCワーカーの通常SQL失敗時、資格情報やSQL値を含み得るドライバー原文を渡さず、検証済みのSQLSTATEのみで原因調査を支援する。停止要求後・通信断時は結果不明の扱いを維持し、不正なプロトコル情報は拒否する。専用Accessとプロトコル単体試験で検証する。予定: `core/tests/odbc_worker_prototype.cs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_driver.rs`、関連テスト・翻訳、本記録と引継ぎ。

## 試作ODBCワーカーのSQLSTATE表示（2026-11-20）
- 状態: 一部完了。通常SQLのODBCエラーでは、ドライバー原文を渡さず、英大文字・数字5文字に限ったSQLSTATEを結果不明の案内に付ける。実行結果・接続・トランザクションの確定はしない。停止要求後の結果不明と停止要求失敗は従来の扱いを維持し、診断値がない場合は一般の不明表示となる。英語表示にも対応。
- 実機・実DB: 専用Accessの存在しない表を実験アプリで検索し、Windows画面に `SQLSTATE: 42S02` と接続状態不明が表示された。専用試験の後、検証用アプリとワーカーの終了を確認した。Oracleでは未検証。
- テスト: `cargo test -p safesql-core --features odbc-worker-experimental --offline --lib` 82件成功・4件対象外。SQLSTATEの不正な文字、長さ、追加データを拒否する単体試験を含む。専用Accessの `odbc_worker_prototype_probe.ps1` 成功、Rustワーカー統合9件成功・失敗0。停止要求・ロールバック・再実行も含む。`node --test ui/tests/i18n.test.cjs` 7件成功。実験アプリのオフラインビルド成功。追加依存なし。
- 未完了: 複数のODBC診断のうち先頭のSQLSTATEのみ、原因の日本語説明やドライバー原文は表示しない。Oracle実DB、ロック待ち・通信断の実画面、ドライバーが応答しないときの復旧、標準製品のAccess／Oracle DB側停止、インストーラー経由の動作は未検証。正式対応ではない。
- 変更: `core/tests/odbc_worker_prototype.cs`、`core/tests/odbc_worker_prototype_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/error.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。試作版のみのため製品インストーラーは今回更新していない。

作業開始（2026-11-20）: 試作ODBCワーカーがSQL実行・停止で応答しない場合に、接続セッションのロックを待たず明示的にワーカーを終了できる別経路を実装する。終了は取消・コミット成功を保証せず、結果・接続状態は不明とする。専用Accessの未コミット更新と長時間SQL、終了後の再接続で検証する。画面への接続は安全な明示確認が整うまで行わない。予定: `core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/tests/odbc_worker_bridge.rs`、本記録と引継ぎ。

## 試作ワーカーの独立した緊急終了ハンドル（2026-11-20）
- 状態: 一部完了。対象ワーカー専用の終了ハンドルをセッションのロック外から保持できるようにし、SQL待ちやプロセス終了待ちと並行して明示的な終了を要求できる。終了要求は重複実行せず、要求直後はプロセス終了やDB結果を保証しない。要求後は状態不明とし、同じセッションでSQL開始・コミット等を拒否する。接続の自動再作成はしない。
- 専用Access検証: 未コミット更新後に重いSELECTを開始し、停止要求を出した後、セッションロック保持中でも別ハンドルから終了を要求できることを確認。終了処理後、古い接続の状態不明とコミット拒否、専用ファイルへの新規接続による値確認・後続SQLが実行されなかったことを確認した。別の試験ではプロセス終了待ちと緊急終了が互いを塞がないことも確認。これは今回の専用Accessでの観測であり、一般に更新の取消を保証しない。
- 失敗と改善: 最初の新規テストは診断用の型にDebug実装がなくビルド失敗し、診断形式への依存を除いた。次にWindowsの終了要求が非同期であるため連打が二重要求扱いとなりテスト失敗。共有フラグとロックで重複要求を抑制し、再試験成功。
- テスト: 専用Accessの `odbc_worker_prototype_probe.ps1` 成功、統合12件成功・失敗0。`cargo test -p safesql-core --features odbc-worker-experimental --offline --lib` 82件成功・4件対象外。実験feature付きTauriの `cargo check --locked --offline` と標準構成のcheck成功。追加依存なし。
- 未完了: 終了ハンドルは試作コアのみで、ユーザー確認・結果不明の説明を含む画面操作や製品版への統合は未実装。実画面、Oracle実DB、通信断・ロック待ち、強制終了中のコミット成否、インストーラー・別PCは未検証。試作ワーカーは配布していない。
- 変更: `core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/drivers/mod.rs`、`core/src/conn.rs`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ワーカーの緊急終了をTauriコマンド境界につなぎ、停止要求済み・同一接続・同一実行IDに限定する。終了と新規実行が競合して別のSQLを終了しないよう同期し、未コミットや結果不明を確定扱いしない。専用AccessでTauri境界を検証し、画面での明示確認は次の段階で扱う。予定: `src-tauri/src/main.rs`、関連テスト、本記録と引継ぎ。

## 試作ワーカー緊急終了のTauri境界（2026-11-20）
- 状態: 一部完了。試作ワーカーの実行に限り、停止要求済みで接続ID・実行IDが一致する場合に緊急終了を要求できる。実行登録のロックを要求送信まで保持し、確認待ちの古い要求が次の実行を終了しないようにする。SQL完了と緊急終了が競合した場合、最後の文の成功を表示せず、結果と接続状態を不明として扱う。終了要求はプロセス終了や更新取消を保証しない。
- 実DB: 専用Accessで未コミット更新後に重いSELECTを実行し、停止前・異なるIDの緊急終了を拒否。停止後の対象IDからの要求、後続SQLの中止、結果・接続状態不明、新しい接続による値の確認をTauriコマンド境界で自動検証した。専用DBでの観測は一般的なロールバックの保証ではない。
- 検証: 実験feature付きTauri `cargo test` 25件成功・9件対象外。専用Access境界テスト1件成功。標準Tauri `cargo test` 24件成功・7件対象外。緊急終了と完了の競合を模擬した単体テストを含む。初回の実DB試験は `--exact` の名前指定にモジュール名がなく0件実行だったため、フィルターを修正して1件成功を確認。追加依存なし。
- 未完了: 画面での明示的な確認と緊急終了操作、実画面、Oracle実DB、ロック待ち・通信断、コミット中の終了、インストーラー・別PCは未検証。標準版には試作ワーカーを同梱せず、緊急終了は利用できない。正式対応ではない。
- 変更: `src-tauri/src/main.rs`、`core/src/conn.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。インストーラーは今回更新していない。

作業開始（2026-11-20）: 試作ODBCワーカーの停止要求後、緊急終了が利用できる実行に限り画面で選択肢を表示する。実行結果不明・未コミット変更喪失の可能性を明記し、明示的な確認後に同じ実行IDへ要求する。確認中に実行が終了した場合は新しい実行へ要求しない。標準版は選択肢を表示しない。画面自動試験と専用Access実画面で確認する。予定: `ui/index.html`、`ui/app.js`、`ui/i18n.js`、`ui/tests/`、`src-tauri/src/main.rs`、本記録と引継ぎ。

## 試作ODBC緊急終了の画面操作（2026-11-20）
- 状態: 一部完了。停止要求後、試作ワーカーが対応する同じ実行に限り「接続を強制終了」を表示。未コミット変更の喪失可能性とSQL・コミット結果不明を明示し、確認後に要求する。確認中に実行が終わった場合はダイアログを閉じ、古い実行IDを新しい実行へ送らない。結果にはDB確認と手動切断・再接続を案内。通常版では機能なしとしてボタンを表示しない。
- 実機・実DB: 分離した実験アプリと専用Accessで、停止後のボタン表示、警告、キャンセルして停止待ちを続ける動作を確認。次の長時間SQLでは確認後にワーカーを強制終了し、結果・接続不明、後続SQL中止、手動切断・再接続後のSELECTと元の値を実画面で確認。ワーカーと検証アプリの終了も確認。実画面の試験では未コミット更新中の終了は行っておらず、前回の専用Accessコマンド境界試験で確認した範囲に限る。
- 失敗と改善: 最初の実験アプリビルドはTauri非同期コマンドの戻り値型・ロック寿命のエラーで失敗し、修正後に成功。最初の実画面試験は確認をキャンセル後にSQLが自然終了し、古い画面要素の操作が失敗したため、長時間のSQLで再試験した。
- テスト: `node --test ui/tests/*.test.cjs` 112件成功・失敗0。停止未対応時の非表示を追加確認後、`node --test ui/tests/cancellation.test.cjs` 8件成功。実験feature付きTauriテスト25件成功・9件対象外、標準Tauriテスト24件成功・7件対象外、専用Accessの緊急終了Tauri境界テスト1件成功。追加依存なし。
- 未完了: 試作ワーカーは標準インストーラーに含まれず、標準版で緊急終了は使えない。Oracle実DB、実トランザクション中の実画面終了、ロック待ち・通信断・コミット中の終了、別PC・インストーラーは未検証。DBの更新取消や即時終了は保証しない。今回インストーラーは更新していない。
- 変更: `src-tauri/src/main.rs`、`ui/app.js`、`ui/index.html`、`ui/style.css`、`ui/i18n.js`、`ui/tests/cancellation.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 分離した実験アプリと専用Accessファイルで明示トランザクションを開始し、未コミット更新後の長時間SQLを停止・緊急終了する。確認文、結果不明、後続更新の中止、手動再接続後の値をWindows実画面で確認し、失敗や制約を記録する。予定: 専用検証環境、必要な修正、本記録と引継ぎ。

## 未コミット中の強制終了をWindows実画面で検証（2026-11-20）
- 状態: 専用Access・実験アプリの該当シナリオを実機確認。開始前に専用DBの2行が元の値であることを確認。画面からトランザクションを開始し、1行を更新して未コミット表示を確認した。
- 重いSELECTと後続UPDATEを実行し、停止要求後に強制終了を選択。未コミット変更喪失と結果不明の警告、終了要求後の接続状態不明、SQL結果不明、後続SQL中止を画面で確認した。別接続および画面からの手動切断・再接続後のSELECTで、両対象行が元の値であることを確認。ワーカーと専用アプリの終了を確認した。
- 制約: 今回の専用Accessにおける観測であり、別ドライバーやコミット中の終了でロールバックを保証するものではない。標準版のODBC側停止・緊急終了、Oracle実DB、通信断・ロック待ち・別PC・インストーラーは未検証。試作ワーカーは配布していない。
- 変更: 実装・依存ライブラリの追加なし。検証用データは元の値を確認。本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md` を更新。インストーラーは今回更新していない。

作業開始（2026-11-20）: 分離した実験アプリと専用Accessファイルで、別接続の未コミット更新が保持する行ロックを作り、実画面で同じ行の更新待ち・停止要求・緊急終了・結果不明を検証する。ロックを解除後に手動再接続し、更新の成否と後続SQLを確認する。予定: 専用検証環境、必要な修正、本記録と引継ぎ。

## Accessロック競合の実画面検証（2026-11-20）
- 状態: 一部検証。分離した実験アプリで専用Accessへ接続後、別ODBC接続の未コミット更新で対象行をロックした。文字列列と数値列の2条件で、実画面はUPDATE実行中に操作可能だったが、停止ボタンを操作する前後に `HY000` の結果不明へ移行した。停止要求がドライバーに届いたかの順序は確認できず、ロック待ち中の画面からの緊急終了は未検証。
- ロック元のトランザクションは明示的にロールバックして解除した。別接続で対象行・後続更新対象が元の値であることを確認し、画面から手動切断・再接続後のSELECTも成功。専用の追加検証表を削除し、専用アプリとワーカーの終了を確認。
- 対照試験: 同じPCで専用Accessを新規作成する `odbc_worker_force_lock_probe.ps1` を通常接続と `-Transactional` で各1回実行。ワーカー単体とRustセッションの試験では停止要求後1.2秒間は処理が完了せず、強制終了後に結果不明とし、ロック解除後に元の値を観測した。各Rustテスト1件成功。画面の2試行と挙動が異なった理由は未特定。
- 未完了: 実画面で継続したロック待ちから緊急終了する検証、Oracle実DB、通信断、コミット中の終了、通常製品・別PC・インストーラーは未検証。`HY000` は汎用コードであり、ロック競合以外の可能性を排除できない。追加ライブラリ・実装変更・インストーラー更新なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 前回のAccessロック競合で実画面とワーカー単体の結果が異なったため、同じ専用ロック条件をTauriコマンド境界に接続する対照試験を追加する。停止要求前に実行が待機中であることを確認し、停止・緊急終了・状態不明・ロック解除後の値を検証する。画面との時刻差やエラー原因は観測できた範囲だけを記録する。予定: `src-tauri/src/main.rs`、`core/tests/odbc_worker_force_lock_probe.ps1`、本記録と引継ぎ。

- 状態: 一部完了。専用Accessファイルで、同じロック条件を生ワーカー、Rustセッション、Tauri内部のSQL実行経路に適用した。
- 実施結果: 通常時・トランザクション中の双方で、生ワーカーとRustセッションは停止要求後1.2秒以上待機し、強制終了を検証。Tauri経路は停止要求後1.2秒以内に結果不明エラーを返し、後続SQLを実行せず、接続・トランザクション状態を不明として扱った。ロック所有側のロールバック後、元の値を確認した。停止完了を証明するものではなく、経路による差の原因は未特定。
- 初回はTauri経路が想定より早く終了したため試験が失敗し、一時ワーカーファイルの削除にも失敗。試験を両方の結果を記録できるよう修正し、削除時の短い再試行を追加。修正後の通常時・トランザクション中の試験は成功。初回の一時フォルダーの残存可能性あり。専用プロセスの後片付け操作は自動承認レビューに拒否されたため実施していない。
- 変更: `src-tauri/src/main.rs`、`core/tests/odbc_worker_force_lock_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存追加なし。インストーラー更新・実画面での今回の対照試験・Oracle検証は未実施。試作ワーカーは標準版には未採用。

作業開始（2026-11-20）: ロック試験の停止要求までの待ち時間と、ドライバーが返すSQLSTATEを対照し、結果不明となる経路を切り分ける。SQL本文や接続文字列は診断に記録しない。予定: 専用試験コードと本記録、引継ぎ。

- 状態: 一部検証。Tauri経路の実行登録から停止要求までの待ちを変更できるよう、専用試験に `-BeforeStopMs` を追加。200msでは通常時・トランザクション中とも停止要求後1.2秒以上ロック待ちが続き、明示的なワーカー強制終了を確認。1200msでは通常時に結果不明が早期に返った。どちらも後続SQLは実行されず、ロック所有者のロールバック後に元の値を確認した。
- 一時診断では1200ms条件の結果にSQLSTATEは付かなかった。ワーカーは停止が絡む結果を意図的にUNKNOWNにまとめるため、元のODBC呼出しの成功・失敗やDB側キャンセルの成否は特定できない。診断出力は削除し、削除後も200ms条件を再実行して成功。待ち時間と挙動に関連が見られるが、原因の断定や停止完了の保証はできない。
- 専用試験の通常時200msは2回、トランザクション中200msと通常時1200msは各1回成功。強制終了では接続・更新結果は不明として扱う。変更は試験コードと記録のみ、依存追加・インストーラー更新なし。標準製品、今回の実画面、Oracle、通信断、別PCは未検証。

作業開始（2026-11-20）: 試作ワーカーの明示的な接続破棄が、DB接続の破棄応答だけでワーカープロセスの終了を待たずに成功している点を修正する。結果不明を維持し、未完了の操作を勝手に終了しない。専用Accessで終了と再接続を検証する。予定: `core/src/experimental_odbc_session.rs`、専用試験、記録。

- 状態: 試作経路を修正。明示的に破棄した接続はワーカーに終了を要求し、応答とプロセスの正常終了を制限時間内に確認してから戻る。途中エラーやタイムアウトは成功にせず、SQL・更新結果は不明のまま。実行中の処理を自動で破棄・強制終了しない。
- 検証: 新規専用Accessファイルと試作ワーカーの統合試験12件成功。結果不明後の破棄でプロセスが終了していることと、新規接続でSELECTできることを確認。コアライブラリ回帰82件成功・4件対象外。終了待機に失敗した場合の実機再現は未実施。
- 変更: `core/src/experimental_odbc_session.rs`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。アプリの切断操作への統合、実画面、通常製品、Oracle、インストーラーは未検証・未更新。

作業開始（2026-11-20）: ユーザー確認後の切断・接続削除について、試作ワーカーの明示的な破棄とプロセス終了確認を接続する。停止時の強制終了済みワーカーも扱い、終了を確認できなければ接続を失わず状態不明とする。専用Accessで未コミット・停止後を検証する。予定: コアの試作ドライバー、Tauri、専用試験、作業記録。

- 状態: 試作アプリ経路に統合。未コミット・状態不明では、既存の確認後にワーカーの明示破棄と終了確認を実行する。強制終了済みの場合もプロセス終了を確認する。終了確認が失敗すればセッションを保持して状態不明とし、画面にも切断・削除失敗を表示する。新規文言は日本語・英語を用意。
- 検証: 専用Accessの試作ワーカー統合12件成功。Tauri境界で未コミット変更の破棄・プロセス終了・再接続後の元値、および停止後ロールバックを確認。専用Accessロック待ちからの強制終了と後続SQL未実行をトランザクション中に確認。UI全体112件成功後、切断失敗テストを追加し関連16件成功。標準Tauriのオフライン `cargo check --locked` 成功。専用テストは実画面ではない。
- 制限: 終了待ちタイムアウトや接続破棄失敗の実DB再現、Windows実画面、通常製品のAccess停止、Oracle・通信断・別PCは未検証。試作ワーカーは標準インストーラーに未採用。追加依存・インストーラー更新なし。
- 変更: `core/src/{conn.rs,drivers/mod.rs,experimental_odbc_driver.rs,experimental_odbc_session.rs}`、`src-tauri/src/main.rs`、`ui/{app.js,i18n.js,tests/cancellation.test.cjs}`、`core/tests/odbc_worker_prototype_probe.ps1`、本記録、引継ぎ。

作業開始（2026-11-20）: 専用Accessと識別子を分けた試作アプリを更新し、未コミット更新後の切断確認、拒否時の接続維持、承諾後のワーカー終了と再接続後の元値をWindows実画面で検証する。通常版・業務DBは使用しない。予定: 専用のビルド出力と本記録、引継ぎ。

- 状態: 専用Accessと試作Windowsアプリで実画面の切断経路を確認。トランザクション開始後に専用表の1行を更新し、切断警告でキャンセルすると接続・未コミット表示を維持。再度切断して続行すると切断でき、手動再接続後、元の文字列と一致する行が1件と画面で確認できた。アプリ終了後、専用アプリとワーカーのプロセスが存在しないことを確認。
- 試作アプリは `experimental-odbc-worker` 付きオフラインdebugビルド成功。通常のインストール済みアプリとは別の識別子・ビルド出力を使用し、通常アプリは操作していない。起動時のランチャー経由では対象ウィンドウが現れず、専用実行ファイルを直接起動した。
- 制限: 今回は未コミット状態からの切断のみ。停止後の状態不明や強制終了後の切断、終了失敗・タイムアウト、Oracle、通常製品・インストーラー・別PCは実画面未検証。追加依存・製品インストーラー更新なし。

作業開始（2026-11-20）: 専用Accessと試作Windowsアプリで停止後の状態不明から切断・手動再接続を検証する。結果を断定せず、未コミット値と後続SQLを照合する。予定: 検証専用DB・アプリ、本記録、引継ぎ。

- 状態: 専用Accessと試作Windowsアプリの実画面で確認。未コミットUPDATE、5表の重いSELECT、後続UPDATEを実行し、停止要求後に応答待ちが続く状態から確認画面を経てワーカーを緊急終了した。結果画面は2文目を結果不明として表示し、3文目は実行されなかった。
- 状態不明の接続を切断する際、未コミット変更が失われる可能性を知らせる確認を表示。続行後に切断でき、手動再接続のSELECTで両対象行が元の値であることを確認。専用アプリとワーカーは検証後に終了した。特定の1試行の観測であり、すべてのSQLの停止完了や更新取消を保証しない。
- 発見: 実行状況にはスクリプト先頭の `UPDATE` が表示され、実際に待機中の2文目SELECTへは切り替わらなかった。現在どの文を処理中かの表示は未完成として残す。
- 制限: 試作ワーカーだけの実画面試験。標準製品、停止が自然完了する場合、ロック待ちからの画面緊急終了、Oracle、通信断、インストーラーと別PCは未検証。実装変更・追加依存なし。

作業開始（2026-11-20）: 複数文の実行位置を接続ロックを待たずに画面へ伝え、実際に開始した文番号を表示する。SQL本文・パラメータは進捗の通信に含めず、停止要求・別実行・終了後の遅延応答と競合しないことを検証する。予定: `core/src/conn.rs`、`src-tauri/src/main.rs`、`ui/app.js`、関連テストと記録。

- 状態: 文開始直前に1始まりの文番号を共有し、画面が実行IDを照合して取得するよう変更。停止前に後続文の番号を進めず、終了済み・別実行の古い応答は反映しない。進捗通信にSQL本文やパラメータは含めない。番号取得前は従来どおり「先頭」と明示する。
- 検証: 専用Accessと試作Windowsアプリで2文目の重いSELECTを実行し、実行中および停止要求中に「2文目」を表示することを確認。停止後は明示的緊急終了を行い、結果不明の確認後に切断。UI自動試験114件成功、文番号・実行ID・停止時のコア／Tauri試験各1件成功、標準Tauri `cargo check --locked --offline` 成功。
- 失敗と改善: 最初のTauriコンパイルは参照を含む非同期コマンドが `Option` を直接返したため失敗し、`Result<Option<_>>` に修正して再実行成功。
- 制限: 文番号とアプリ側の段階のみを表示し、DB内部の実行計画・処理率・ロック待ちの理由は取得しない。Oracle・通常版の実画面・他DBの長時間SQL・別PCは未検証。インストーラーは前回版のまま。依存追加なし。
- 変更: `core/src/conn.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/cancellation.test.cjs`、本記録、引継ぎ。

作業開始（2026-11-20）: 実行中の文番号に加え、方言に応じてコメント・リテラルを除いた先頭キーワードから安全な固定種類だけを表示する。SQL文や値は進捗通信に含めず、複雑な構文は推測しない。専用Access実画面と自動テストで確認する。予定: コア、Tauri、UI、テスト、作業記録。

- 状態: 実行中の文の種類を `SELECT`、`UPDATE` 等の固定語で表示。CTE等の先頭語から種類を確定できない場合は `SQL` とする。接続別の構文に合わせてコメント・文字列をマスクし、進捗には固定語と文番号だけを渡す。
- 検証: 専用Accessと試作Windowsアプリで重い2文目のSELECT実行中・停止要求中に「2文目: SELECT」を確認し、明示的な緊急終了・切断で終了。コアの進捗2件、Tauriの実行ID分離1件、UI全体114件成功。試作アプリdebugビルドと通常版release NSISビルド成功。
- 制限: 先頭語に基づく文の種類でありDB内部の処理率・実行計画・ロック理由は示さない。Oracle・他DB・通常版インストール後・別PCの実画面は未検証。追加依存なし。
- 変更: `core/src/conn.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/cancellation.test.cjs`、本記録、引継ぎ。

作業開始（2026-11-20）: 専用Oracleで重いSELECTの実行中にサーバーを停止し、試作ワーカーの結果不明・接続再利用防止を検証する。他のDB・コンテナーは操作しない。
- 状態: 一部検証。Oracle 26ai Free Lite・Instant Client ODBC 23.26 x64の専用環境で、重いSELECT中にコンテナーを強制停止し、停止要求後に結果不明となり同じ接続の後続SQLが拒否されることを確認。応答は31ms、ワーカーの強制終了は不要だった。1試行の観測でありDB側のキャンセル完了は示さない。
- コンテナー再起動後、新規ワーカー接続でSELECTとワーカー終了に成功。試験後はIDと停止状態を確認し専用コンテナーを削除。認証情報は記録していない。
- テスト: `oracle_worker_probe.ps1 -ServerLoss` 1件成功・4件対象外、`oracle_worker_probe.ps1 -ConnectOnly` 1件成功・4件対象外。`cargo test ... --test oracle_worker_connect --no-run` 成功。依存追加・インストーラー更新なし。
- 制限: サーバープロセス停止の試験であり、ネットワークのみの断絶ではない。更新・コミット中の通信断、後続スクリプトの停止、通常製品・実画面・別PCは未検証。試作ワーカーは標準版に未採用。
- 変更: `core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ODBCワーカーの長文切詰めを結果の不完全状態に反映し、比較エビデンスへ誤使用されないことを専用Access実DBで検証する。予定: `core/tests/odbc_worker_prototype.cs`、試作ワーカー試験、記録と引継ぎ。

- 状態: 試作を修正。長文の取得でセルを切り詰めた場合、ワーカー応答の打切り状態を立て、既存の警告と比較拒否へつなぐ。数値の文字列表現が上限を超える場合は推測せずエラーにする。
- 検証: 専用Access実DBでワーカーの長文応答とRustドライバー経由の警告・比較拒否・後続SELECTを確認。停止、ロールバック、強制終了などを含む試作ワーカー回帰13件成功。専用ファイルと試作プロセスは終了。追加依存なし。
- 未完了: 試作ワーカーの標準版統合、Oracleワーカーの長文条件、結合取込中の停止、実画面・インストーラー・別PC。標準版の停止機能が完成したわけではない。インストーラーは今回未更新。
- 変更: `core/tests/odbc_worker_prototype.cs`、`core/tests/odbc_worker_prototype_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ワーカーの1,000行・約1 MiBの一括応答を改善するため、分割結果の受信基盤を実装する。順序・列の一致・行数と総容量を検証し、途中エラーや停止の部分結果は公開しない。予定: `core/src/experimental_odbc_worker.rs`、関連単体試験、本記録と引継ぎ。送信側と製品統合は後続作業。

- 状態: 受信基盤のみ実装。実行ID、連番、列構成、チャンク当たりの行数とサイズ、結果全体の行数・32 MiB概算上限を検証する。不正なチャンクや終了件数の不一致では途中結果を返さず、切詰め済み結果は警告を保つ。
- 検証: 順序違い・別実行ID・列不一致・終了前の欠落・行数上限・総容量超過・正常な複数チャンクの単体試験3件成功。追加依存なし。
- 未完了: 分割送信、停止時の受信状態との統合、ODBC実DB・大量結果・実画面、標準版統合。従来のワーカー実行経路は引き続き1,000行・約1 MiBで打ち切られる。インストーラーは今回未更新。
- 変更: `core/src/experimental_odbc_worker.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ODBCワーカーに分割送信を追加し、受信側を実行と停止の状態管理に接続する。後続互換用の従来応答を残し、結果は最終応答まで公開しない。専用Accessで1,000行超、停止・再利用、既存回帰を確認する。予定: 試作C#ワーカー、Rust通信、専用Access試験、本記録と引継ぎ。

- 状態: 試作経路に分割送受信を統合。最大256行または概ね256 KiBごとに送信し、最大10万行・約32 MiBの結果を受け取る。最終応答とチャンク数が一致するまで結果は返さず、停止やエラーでは部分結果を破棄して状態不明とする。旧形式は試験用に残す。
- 検証: 専用Accessで1,225行の順序・値と、従来の1 MiBを超える日本語長文35行を欠落なく確認。最初のチャンク受信後の停止で部分結果を返さないこと、停止応答の遅延、後続SELECT、Txと強制終了を含む試作実DB回帰15件成功。試作Tauri境界の停止・切断2件成功。コア全機能単体97件成功・4件対象外、標準Tauri28件成功・7件対象外。追加依存なし。
- 失敗と改善: 初回はAccessの `LEFT` 式が期待した長さを返さず、長文保存済みMEMO列を直接読む試験に変更した。また分割により遅延停止試験で受信イベントが増えたため、チャンクと停止応答を含めて確認するよう修正した。再試験は成功。
- 制限: 容量は概算で、変換中の一時メモリを含むプロセス全体の厳密な上限ではない。Oracle実DB、通信断、大量結果の実画面・Excel、結合取込中の停止、試作の標準版統合・インストーラー・別PCは未検証または未完了。インストーラーは今回未更新。
- 変更: `core/tests/odbc_worker_prototype.cs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ワーカーの分割送受信を専用Oracle実DBで確認する。1,000行超、1 MiB超のCLOB、最初のチャンク受信後の停止と部分結果の破棄を確認する。予定: `core/tests/oracle_worker_connect.rs`、専用環境の試験スクリプト、本記録と引継ぎ。

- 状態: 一部検証。専用Oracle Database 26ai Free Lite・ODBC 23.26 x64の試作ワーカーで1,500行と25,000文字のCLOB 60行（計約1.5 MB）を分割受信し、行数と文字数を確認。最初のチャンク受信後の停止要求では部分結果を返さず、結果不明とし接続を破棄した。
- 検証: 試作Oracle実DB回帰9件成功・1件対象外。カタログ、ロック待ちの停止、Tx後の停止と再接続を含む。専用Oracleコンテナーを停止・ID照合後に削除。追加依存なし。
- 未検証: Windows実画面・Excelまでの大量結果、通信断、全データ型・クライアント版。試作ワーカーの標準版統合・インストーラー・別PCは未完了。停止要求の受付をDB側停止の保証とはしない。インストーラーは今回未更新。
- 変更: `core/tests/oracle_worker_connect.rs`、`core/tests/oracle_long_text_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作ワーカーへ呼出元の取得行数上限を渡し、余分な行の取得・転送を避ける。上限到達は打切りとして表示し、SQL結果がちょうど上限の場合は誤って打切りにしない。専用Accessと試作回帰を確認する。予定: 試作ワーカー、Rust通信・ドライバー、専用実DB試験、本記録と引継ぎ。

- 状態: 試作経路を修正。呼出元の上限をワーカーへ伝え、余分な結果の取得・転送を抑える。上限を超えるか判定するため次の1行を読む場合がある。0行・上限ちょうど・超過を区別し、10万行を超える指定は10万行に制限する。
- 検証: 専用Accessでパラメータ付きSQLの3行上限、上限ちょうど、0行上限、後続SELECTを確認し、試作実DB回帰15件成功。専用Oracleでも同じ3条件と分割受信・停止を確認し、試作実DB回帰9件成功・1件対象外。コア全機能単体97件成功・4件対象外。専用Oracleコンテナー削除済み。追加依存なし。
- 未完了: 試作ワーカーの標準版統合、実画面・大量結果のExcel・通信断、インストーラー・別PC。ドライバー内部の実行やソートを行数上限だけで中止できるとは限らない。インストーラーは今回未更新。
- 変更: `core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_driver.rs`、`core/tests/odbc_worker_prototype.cs`、`core/tests/odbc_worker_bridge.rs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: ODBCワーカーを製品側のソース位置へ移し、64bitの独立したビルド手順を追加する。診断用の人工遅延・失敗注入はテストビルドだけに限定する。標準版への接続・同梱は後続で行う。予定: `src-tauri/worker/`、ワーカー試験スクリプト、本記録と引継ぎ。

- 状態: 一部実装。ワーカーのソースを `src-tauri/worker/SafeSqlOdbcWorker.cs` に移し、.NET Frameworkのコンパイラーで64bit実行ファイルを生成する専用スクリプトを追加。人工遅延・失敗注入・診断出力はテスト用定義を指定した場合だけ含む。
- 検証: テスト用定義なしのワーカー実行ファイルに診断用文字列が含まれないことを確認し、専用Accessで1,225行・長文・行数制限・後続SQLを確認。テスト用定義ありの専用Access回帰15件成功。追加依存なし。
- 失敗と改善: 最初は試験ドライバーを明示終了せず、一時exeの削除が失敗した。正常終了を待つよう試験を修正し、残った一時ファイルも削除して再試験成功。別の回帰ではACEのインデックス取得が1回失敗し、同じ専用試験の再実行は成功した。原因は未確定で、再現・ロック条件の確認が必要。
- 未完了: アプリの既定経路への接続、ワーカーのインストーラー同梱、Oracleの通常ビルドと実画面・別PC確認。標準版の停止は未完成。インストーラーは今回未更新。
- 変更: `src-tauri/worker/SafeSqlOdbcWorker.cs`、`src-tauri/worker/build-worker.ps1`、`core/tests/odbc_worker_release_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、ワーカーの4試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。旧試作ソースは移動。

作業開始（2026-11-21）: 試験用フックを含まないx64ワーカーを専用Oracle 26ai Free Lite・ODBCで動かし、分割受信、停止、Txとカタログの回帰を確認する。専用コンテナー・ワーカーのみを使用し終了後に削除する。予定: Oracle専用試験スクリプト、本記録と引継ぎ。

- 状態: 一部検証。製品向けの診断フックなしx64ワーカーを専用Oracle Database 26ai Free Lite・ODBC 23.26で実行し、1,500行・約1.5 MBのCLOB分割受信と停止後の部分結果破棄を確認した。
- 検証: 接続・カタログ・ロック待ち・トランザクション・停止を含むOracle実DB回帰9件成功・1件対象外。専用コンテナーと一時ワーカーの削除を確認。追加依存なし。
- Accessの先行失敗: ACEによるインデックス取得は追加接続または10秒の子プロセス処理が失敗すると取得不可を返す構成だが、当該1回の失敗では詳細を記録していないため原因は特定できていない。再実行成功だけで問題解消とはしない。
- 未完了: アプリ既定経路への接続、ワーカーの配布・インストーラー、Accessの一時的なACE取得失敗の原因、実画面・通信断・別PC。インストーラーは今回未更新。
- 変更: `core/tests/oracle_long_text_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 配布候補ビルド用のODBCワーカー探索を追加する。アプリと同じフォルダーの固定名から起動し、不在時は安全にエラーを返す。既存の試験用環境変数経路と通常ビルドは維持し、配布候補を作る構成とテストを整える。実際のインストーラー生成・実画面確認は後続で行う。予定: `src-tauri/Cargo.toml`、`src-tauri/src/main.rs`、候補ビルド設定・スクリプト、本記録と引継ぎ。

- 状態: 配布候補用の機能を追加。Access・Oracleではアプリと同じフォルダーの `SafeSqlOdbcWorker.exe` を使い、不在ならエラーを返す。固定名でリソースを同梱するTauri設定と、テスト後に候補NSISを生成するスクリプトを追加。通常ビルドは従来経路のまま。
- 検証: ワーカー欠落・存在の判定を単体試験。診断フックなしワーカーを専用Accessで候補経路から起動し、更新・ロールバック・再検索を確認。候補機能付きTauri自動試験30件成功・13件環境依存で対象外、UI翻訳7件成功。追加依存なし。
- 制限: ワーカー経由のAccessは複数DB結合用取込に未対応で、候補ビルドでは当該機能が使えない。これを解消するまで候補を標準版の代わりとして扱わない。Oracleの候補探索経路、実際のNSIS生成・導入・実画面・別PCは未検証。インストーラーは今回未更新。
- 変更: `src-tauri/Cargo.toml`、`src-tauri/src/main.rs`、`src-tauri/tauri.worker.conf.json`、`build-worker-preview.ps1`、`core/tests/odbc_worker_release_probe.ps1`、`ui/i18n.js`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: Oracle試作ワーカーの列カタログSQLも通常SQLと同じODBCキャンセル経路を使うようにする。停止と完了の競合では結果不明を維持し、キャンセル呼出しが終わるまでコマンドを破棄しない。専用OracleとAccess回帰で検証する。予定: 試作ワーカー、専用試験、作業記録。
- 追記（2026-11-20）: Oracleを試作ワーカーへ実際に振り分ける修正後、専用Oracleと分離Windows実画面で子ワーカープロセスを確認し、長時間SELECTの停止要求・結果不明・後続SQL中止・確認付き切断・手動再接続後のSELECTを確認。通常版、DB側停止完了、未コミット更新中、ロック待ち、通信断、別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。
- 状態: 一部実装。Oracle列カタログの単一SQLを通常SQLと同じ試作ワーカーの実行・停止経路へ移し、別経路から `OdbcCommand.Cancel()` を要求できるようにした。停止と完了の競合では成功と断定せず、キャンセル呼出しが戻るまでコマンドを破棄しない。表・ビューの `GetSchema` はこの変更の対象外。
- 検証: 専用Oracle 26ai Free Lite・ODBC 23.26 x64で列カタログ取得中の停止要求、結果不明、同じ接続の再利用拒否、明示破棄後の新規接続とSELECTを確認。Oracle実DB試験8件成功・サーバー停止試験1件対象外。専用Accessワーカー回帰12件成功。C#試作ワーカーとRust試験のビルド成功。
- 制限: 停止要求が受け付けられたことは全てのSQLで即座にDB側の処理が止まる証拠ではない。ドライバー内部の停止完了を別経路で確認していない。実画面、ロック待ちの列カタログ、通信断、通常製品・別PCは未検証。DBのヘルスチェックが一時不健全になったが、同一コンテナーが回復後に試験を実施し、終了後は停止・ID照合後に削除。依存追加・標準インストーラー更新なし。
- 変更: `core/tests/odbc_worker_prototype.cs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: サーバー停止試験の誤対象を防ぐため、専用ラベルと公式イメージを確認し、名前ではなく確認済みコンテナーIDを停止対象にする。ラベルのない環境では実行を拒否する。変更予定: 同試験と作業記録。
作業開始（2026-11-20）: 分離した試作Windowsアプリと専用Oracleで、未コミット更新後の長時間SQL停止、後続SQL中止、明示ロールバックと再検索を実画面で確認する。試験接続がワーカーを使用することも確認し、専用資格情報は終了後に削除する。予定: 専用検証環境と本記録、引継ぎ。
- 方針変更により、実画面試験は最終段階に延期。開始済みの専用トランザクションを更新前にロールバックし、試作アプリ・ワーカー終了と専用資格情報削除を確認。専用Oracleは停止・ID照合後に削除した。この項目の実画面検証は未実施。
- 状態: 一部完了。ラベル `safesql.test=oracle-server-loss` と公式イメージを確認し、64桁の識別子を試験に渡して該当コンテナーだけを停止する。専用Oracleで再試験1件成功、4件対象外。停止要求後21msで結果不明となり、接続再利用を拒否した。停止済みコンテナーはID照合後に削除した。
- 初回はDockerテンプレートの引用符がPowerShellから渡らず識別に失敗し、安全側で停止を拒否した。JSON形式のinspectに変更して再試験を通した。ラベルなしの実コンテナーでの拒否は未実施。追加依存・製品版の変更・インストーラー更新なし。
- 変更: `core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
