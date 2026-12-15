# vendorのforkと更新手順

2026-11-22整理時点。ここにはVeqSQLが修正して使用するクレートを保持する。今回、クレートの更新、依存の追加、Rustソースの変更はしていない。

## 元のクレートと差分

元の版は各Cargo.tomlと、ローカルCargoレジストリの同版ソースで確認した。Git開始以前のfork日時・作業者・上流へのPRの有無は**不明**。表のSHAは同梱 `.cargo_vcs_info.json` に記載された元ソースの値であり、このプロジェクトのforkコミットではない。

| fork | 元の版・リポジトリ | 元ソースSHA | 保存した差分 |
| --- | --- | --- | --- |
| sqlx-postgres | 0.8.6・[SQLx](https://github.com/launchbadge/sqlx) | `bab1b022bd56a64f9a08b46b36b97c5cff19d77e` | [patch](patches/sqlx-postgres-0.8.6.patch) |
| sqlx-sqlite | 0.8.6・[SQLx](https://github.com/launchbadge/sqlx) | 同上 | [patch](patches/sqlx-sqlite-0.8.6.patch) |
| sqlx-mysql | 0.8.6・[SQLx](https://github.com/launchbadge/sqlx) | 同上 | [patch](patches/sqlx-mysql-0.8.6.patch) |
| tiberius | 0.12.3・[tiberius](https://github.com/prisma/tiberius) | `c34fab2e14c52ab74519d073d7a7b65bd023fc1a` | [patch](patches/tiberius-0.12.3.patch) |

patchは上記のキャッシュ済み同版ソースと現行のRustソースを比較して生成した。元の上流ファイルはレジストリから取得した同版を用意し、patchと比較する。SQLxの3クレートはルートとsrc-tauri側の `[patch.crates-io]` で指定し、tiberiusはcoreのpath依存で指定している。設定値とlockfileは整理前から変更していない。

### sqlx-postgres

- 1.0.4 作業: `src/connection/executor.rs` の準備済みSQLキャッシュで、SQL文字列に加えて要求されたパラメーター型を照合する。型が異なるときは再準備し、既存キャッシュは通常の置換処理で閉じる。保存済み旧 patch には含まれていない。

- 理由：物理接続に対応する独立したキャンセル要求と、エラー／停止後のTx状態の把握。
- [src/connection/mod.rs](sqlx-postgres/src/connection/mod.rs)：`PgCancelHandle`、一度限りのCancelRequest、`safesql_cancel_handle`、`safesql_transaction_active` を追加。
- [src/connection/establish.rs](sqlx-postgres/src/connection/establish.rs)：キャンセル用接続オプションを保持し、保存するコピーからパスワードを除く。
- [src/lib.rs](sqlx-postgres/src/lib.rs)：キャンセルハンドルを公開。
- 注意：送信成功と元SQLの停止完了は別。遅い要求が後続SQLへ届かないよう、元SQLと停止要求の終了確認を維持する。
- 確認：[停止の履歴](../docs/work/phase-12-cancellation.md)、[PG試験](../docs/work/phase-6-postgres.md)、`core/tests/postgres.rs`。専用PGで長時間SQL・停止後のTx・接続再利用・通信断等を対象にする。

### sqlx-sqlite

- 理由：SQLiteが自動ロールバックした場合も、coreが実際のTx状態を確認できるようにする。
- [src/connection/mod.rs](sqlx-sqlite/src/connection/mod.rs)：既存の `in_transaction` を `pub(crate)` から `pub` にする。関数本体は上流と同一。
- 確認：`core/tests/sqlite.rs`、`core/tests/result_apply.rs`、`core/tests/federated_dml.rs` とアプリのSQLite停止・自動ロールバック試験。[配布受け入れの記録](../docs/work/rc17-remaining-acceptance.md)も参照。

### sqlx-mysql

- 1.0.4 作業: `src/query_result.rs` と `src/connection/executor.rs` で、結果セット終了時に列メタデータを保持する。空の結果セットも複数結果の順序と列名を維持するため。通常のコマンド完了にはメタデータを付けない。上記の保存済み旧 patch にはこの追加差分は含まれていないため、上流更新時にはこの2ファイルの現行差分も比較する。

- 理由：MySQL／MariaDBの停止・失敗後のTx状態をcoreで確認する。
- [src/connection/mod.rs](sqlx-mysql/src/connection/mod.rs)：直近サーバー応答の状態を読む既存 `in_transaction` を公開。関数本体は上流と同一。
- 確認：`core/tests/mysql.rs` と [MySQL／MariaDB記録](../docs/work/phase-5-mysql.md)。専用の各DBでエラー・停止・未コミット保持・再接続を確認する。

### tiberius

- 1.0.4 作業: `src/client.rs` と `src/client/connection.rs` に、送信完了済みのSQL要求へのTDS ATTENTION送信を追加。送信中や応答完了後の要求には送らない。送信は停止完了やロールバックを保証せず、呼び出し側は接続を使用不能・結果不明として扱う。保存済み旧 patch には含まれていない。

- 理由：SQL ServerのMONEY／SMALLMONEYを浮動小数点化せず取得し、OSの信頼証明書読み込み失敗でpanicしないようにする。
- [src/tds/codec/column_data/money.rs](tiberius/src/tds/codec/column_data/money.rs)：符号付き整数とscale=4の `Numeric` で復号し、境界値・NULL・メタデータの試験を追加。
- [src/tds/codec/token/token_col_metadata.rs](tiberius/src/tds/codec/token/token_col_metadata.rs)：MONEYのNULLメタデータもNumericへ合わせる。
- [src/client/tls_stream/rustls_tls_stream.rs](tiberius/src/client/tls_stream/rustls_tls_stream.rs)：CAの読み込み失敗・有効CAなしをエラーとして返す。検証を無効化しない。
- 確認：fork内の対象単体試験、`core/tests/mssql.rs`、coreのExcel精度試験、専用SQL ServerでTLS・MONEY／SMALLMONEY・NULLの実DB試験。[SQL Server記録](../docs/work/phase-7-sqlserver.md)を参照。

## TLS試験用秘密鍵の扱い

`tiberius/docker/certs/` の `customCA.key`、`server.key`、`server.pem` と `passphrase.txt` は、上流同版のキャッシュとバイト一致するTLS試験用資材だった。SQL Server用Dockerfile・CA生成スクリプトから使う。VeqSQL製品の通常接続からこれらの秘密鍵への参照は見つからない。

今回の指定に従い、この4ファイルはGitから個別に除外し、ローカルの現物を変更せず保持した。秘密鍵やpassphraseの値を記録へ転載しない。forkの実行ソース・試験ソース・公開証明書は追跡する。

新しいチェックアウトでvendorのDocker TLS試験を再現する場合は、信頼できるローカルの `tiberius-0.12.3` レジストリソースから、この4つの試験資材を同じ相対パスへ戻す方法がある。キャッシュのルートは環境により異なる。上流の公開試験鍵を実運用のサーバー認証に使わない。

新規生成する場合は [証明書生成README](tiberius/docker/certs/README.md) と付属スクリプトを別の試験用ディレクトリで使い、CA証明書・サーバー証明書・秘密鍵の組をまとめて生成する。既存CA証明書だけを残してCA生成をスキップすると、新しい鍵との対応が失われる。生成値はローカル資材として扱い、Gitに追加しない。今回、新規生成や既存ファイルの置換はしていない。

VeqSQL側のSQL Server専用試験スクリプトは `%TEMP%/safesql-mssql-tls-test-20261119` の別資材を参照する。今回の通常試験には、外部SQL ServerやvendorのDocker TLS試験の実行を含めていない。

## 上流のセキュリティ更新へ追従する手順

1. 上流のリリース・セキュリティアドバイザリ、RustSecの情報を確認し、影響する版・条件・修正版を記録する。今回、最新の公開脆弱性情報の調査は**未実行**。
2. 作業ブランチを切り、現行のタグとロックファイルを保存する。候補上流版を別ディレクトリに取得し、ライセンス・取得元・版・チェックサムを確認する。現行vendorへ直接上書きしない。
3. 保存したpatchと変更箇所を使い、上流で解決済みの差分と引き続き必要な差分を確認する。SQLx本体と各ドライバーの互換性を併せて評価する。既存のキャンセル・Tx状態・金額精度・TLS検証を落とさない。
4. 更新候補へ必要な差分を最小限で適用し、競合を解消する。自作coreのunsafe禁止を維持する。依存の内部実装と自作コードの責任範囲を区別し、安易なunsafe追加でAPI差を埋めない。
5. 共通のフォーマット・Clippy・core全機能・UI・アプリ試験を更新前後で実行する。forkに追加された対象単体試験も実行する。さらに対象DBの専用環境で停止・Tx・精度・TLSと失敗後の再利用を試験する。ignoreを成功扱いしない。
6. Windowsの配布内容と対象画面、Macの該当ドライバーも必要な環境で確認する。実行できない項目は未検証のまま残す。問題があれば作業ブランチの変更を戻し、旧版へ戻す。
7. 版・取得元・差分・lockfile・試験結果・未確認事項を更新し、変更をレビューする。上流へ取り込まれた差分は検証後に減らす。採用版とpatchを同じコミットで保存する。

## 確認頻度の提案

- 月1回、保守担当が上流リリースとセキュリティ情報を手動確認する。
- 製品の配布候補を確定する前にも確認する。
- 関連する脆弱性通知や重大な修正版が出た場合は、月次を待たず影響を調べる。

これは保守頻度の提案で、今回自動更新・定期実行・監視を設定していない。上流の最新版や全依存の脆弱性なしを保証する記録でもない。

### sqlx-postgres の追加変更（2026-11-30）

停止要求の送信後、Windows PostgreSQLが停止用ソケットを `ConnectionReset` で閉じる場合も送信完了として扱う。保存済み旧patchにはこの変更を含まない。送信完了は停止完了を証明しない。
