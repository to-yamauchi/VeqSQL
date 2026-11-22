# フェーズ7: SQL Server

## MONEYのJavaScript経由検証開始（2026-11-20）
- 依頼: SQL ServerのMONEY・SMALLMONEYを `docs/specs/04-driver-mssql.md` と `08-excel.md` に従い、実DBからJavaScriptのJSON処理を経てExcelへ出力して確認する。
- 完了条件: 正負の境界値・NULLを専用SQL Serverから取得し、JavaScriptでJSONを読み書き後、Excelの値を読み戻す。Tauri実画面は別途扱う。
- 変更予定: `core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MONEYのJavaScript経由検証（2026-11-20）
- 状態: 一部完了。専用SQL Server 2022から取得したMONEY・SMALLMONEYの正負境界値とNULLを、Node.jsの `JSON.parse` / `JSON.stringify` で往復後にExcelへ出力し、値を読み戻して確認した。
- 検証: 専用SQL Serverで `money_preserves_precision` を含む実DB結合テスト11件成功・0件失敗。コア全ターゲットClippyと整形検査成功。Node.js v24.12.0を使用。専用コンテナー・サービス登録は削除済み。
- 未検証・申し送り: Node.jsでのJSON往復であり、Tauriの実画面・WebView・Excelアプリ・別PCを通した操作ではない。テスト実行には専用SQL ServerとNode.jsが必要。通常全件テスト・本体ビルドは今回未実行。
- 変更: `core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・追加ライブラリなし。

## 一時テーブル名の読み取り専用判定確認開始（2026-11-20）
- 依頼: `docs/specs/04-driver-mssql.md` と既存の一時テーブル対応を維持し、読み取り専用の追加判定が `#` を含む有効な名前を誤って拒否しないよう確認する。
- 完了条件: キーワードと同名の一時テーブルをSELECTでき、区切りなしの更新拒否を維持する。実DBと自動テストで検証する。
- 変更予定: `core/src/sqlutil.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 一時テーブル名の読み取り専用判定（2026-11-20）
- 状態: 一部完了。読み取り専用の追加判定が `#delete` 等の一時テーブル名を更新命令と誤認する不具合を修正。共通テーブル式内での一時テーブル参照、パラメータ、変数も名前として扱う。
- 検証: 修正前の単体テストで誤拒否を再現し、修正後は成功。専用SQL Server 2022で、通常SELECTと共通テーブル式による `##delete` の読み取り、およびセミコロンなしDELETEの拒否を確認。SQL Server実DB結合テスト11件成功・0件失敗。コア全ターゲットClippyとTauriデバッグビルド成功。
- 未検証・申し送り: Windows実画面・別PCおよびすべてのT-SQL構文は未検証。既存の検証用インストーラーに本修正は未反映。専用コンテナーとサービス登録は削除済み。
- 変更: `core/src/sqlutil.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## SQL Serverの最新実DB回帰試験開始（2026-11-20）
- 依頼: 読み取り専用の文区切り対策後、`docs/specs/04-driver-mssql.md` の既存SQL Server実DB試験を一括再実行する。
- 完了条件: 専用SQL Server 2022 DeveloperでMONEY精度、Tx、ツリー、型、整形などの結果を記録し、一時コンテナーを削除する。Windows画面は別途扱う。
- 変更予定: `core/tests/mssql_read_only_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Serverの最新実DB回帰試験（2026-11-20）
- 状態: 一部完了。承認済みの専用SQL Server 2022 Developerコンテナーで、読み取り専用の対照試験を含む結合テスト11件が成功・0件失敗。
- 確認範囲: MONEY・SMALLMONEYの境界値とNULL、型、ツリー、SQL整形、トランザクション、複数結果、特殊な識別子、大小文字を区別するDBなど。アプリ接続は専用CAで証明書を検証した。
- 後片付け: 専用コンテナーとサービス登録を削除。試験用パスワードはメモリ内で生成し記録していない。Windows実画面、統合認証、他のSQL Serverバージョン、別PCは未検証。
- 変更: `core/tests/mssql_read_only_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード変更・追加ライブラリなし。

## MONEYのJSON・Excel出力検証開始（2026-11-20）
- 依頼: SQL Server MONEY・SMALLMONEYの精度保持をSQL結果の取得後、JSONとExcel出力まで確認する。
- 完了条件: 正負の境界値とNULLを専用実DBで取得し、JSON往復後にExcelへ出力して文字列と空セルを読み戻す。
- 変更予定: `core/tests/mssql.rs`、必要な修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MONEYのJSON・Excel出力検証（2026-11-20）
- 状態: 一部完了。SQL Server 2022の専用実DBからMONEY・SMALLMONEYの正負の境界値とNULLを取得し、Rust側でJSON往復してExcelを生成。読み戻しで小数4桁を含む文字列と空セルが保持されたことを確認した。
- 検証: `money_preserves_precision` は1件成功。全ターゲットClippy・`cargo fmt --all --check` 成功。専用コンテナーは停止・削除し、停止したDocker Desktopを再起動して応答を確認。
- 未検証・申し送り: JavaScript・Windows画面・Excelアプリを通す操作、他SQL Serverバージョン、別PCは未実施。大きな整数・非有限Floatの別件は未解決。通常全件テストと本体ビルドは今回未実行。
- 変更: `core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・追加依存なし。

## 最新コードのSQL Server実DB回帰確認開始（2026-11-20）
- 依頼: SQL Server MONEYの精度を含む既存の実DB結合テストを最新コードで再確認する。
- 完了条件: ユーザー承認済みの公式SQL Server 2022 Developer専用コンテナーで結合テストを実行し、テスト後にコンテナーを停止・削除する。
- 変更予定: 必要に応じた修正・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 最新コードのSQL Server実DB回帰確認（2026-11-20）
- 状態: 一部完了。専用SQL Server 2022 DeveloperでMONEY・SMALLMONEYの精度、型、ツリー、SQL整形、Tx、複数結果、読み取り専用などの結合テスト11件が成功した。
- 失敗と対応: 初回はシステムDB `master` を指定したため、通常のユーザーDBを対象とするツリー関連2件が失敗し、残り9件が成功した。専用のユーザーテストDBを作り、同じ11件を再実行して全件成功した。
- 証明書: アプリの結合テストは専用CAを指定し、証明書検証を維持。テストDB作成に限りコンテナー内の `sqlcmd -C` を使ったが、アプリの接続設定やOSの信頼設定は変更していない。
- 終了処理: 専用サービスを停止し登録を削除。Docker Desktopが停止したため再起動し、Linuxエンジンの応答と専用コンテナーが残っていないことを確認した。
- 未検証・申し送り: Windows画面、統合認証、他バージョン、配布版・別PCは未確認。通常の全機能回帰テストと本体ビルドは今回未実行。製品コード・依存の追加なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Server構文の実DB修正開始（2026-11-19）
- 依頼内容: 実DBで再現した一時テーブル `#...`、エスケープした `]` を含む識別子、セミコロン・パラメータのSQL解析を修正する。
- 完了条件: SQL Server接続時に文分割・パラメータ・危険SQL判定とUIの文選択が正しく動き、他DBの既存動作を維持する。実DB・単体・UIテストを実行する。
- 変更予定: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SQL Server実DB検証開始（2026-11-19）
- ユーザーがMicrosoft公式SQL Server 2022 Developerコンテナーの使用許諾への同意と、専用一時DBの起動・テスト後の停止／削除を承認した。
- 依頼内容: `docs/specs/04-driver-mssql.md` と `06-catalog-tree.md` の接続、MONEY、パラメータ、複数結果セットとカタログを実DBで検証する。
- 完了条件: ループバックに限定した専用コンテナーで証明書検証を維持し、結合テストを実行して不具合を修正・再検証する。パスワードや秘密鍵の内容は記録しない。
- 変更予定: 必要に応じて `core/src/drivers/mssql/`、`core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、同梱Tiberius、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。Accessの仕様例外は引き続き別件で承認待ち。

## SQL Serverカタログの受け入れ検証準備（2026-11-19）
- 依頼内容: `docs/specs/04-driver-mssql.md` と `06-catalog-tree.md` の特殊な識別子、列コメント、主キー、ビュー、別スキーマのカタログ取得を実DBで検証できるようにする。
- 完了条件: 専用SQL Server内にテスト用オブジェクトを作り、ツリーと補完スキーマを確認してから片付ける。実行できない場合は未実行と明記する。
- 変更予定: `core/tests/mssql.rs`、必要に応じて `core/src/drivers/mssql/`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SQL Server複数結果セットの処理開始（2026-11-19）
- 依頼内容: `docs/specs/04-driver-mssql.md` の「最初の結果セットのみ返し、残りは読み捨てる」要件を確認する。
- 完了条件: 後続の結果セットを保持せず読み捨て、処理中のエラーを返す。行数上限時は従来どおり読み取りを打ち切る。単体テストと実DB向け受け入れテストを用意し、実DBの実行状況を明記する。
- 変更予定: `core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SQL Server証明書エラーの安全な処理開始（2026-11-19）
- 依頼内容: `docs/specs/04-driver-mssql.md` の証明書検証を維持しつつ、同梱Tiberiusが信頼ルートの読み込み失敗でパニックする経路をエラーに変える。
- 完了条件: 読み込み失敗、空の証明書一覧、不正な証明書でパニックせずエラーを返し、証明書検証を無効化しない。同梱ライブラリのテストとビルドを確認する。
- 変更予定: `vendor/tiberius/src/client/tls_stream/rustls_tls_stream.rs`、`vendor/tiberius/SAFESQL_PATCH.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。公開接続設定と既定の信頼方針は変更しない。

## MONEYのTDS経路の追加検証開始（2026-11-19）
- 依頼内容: `docs/specs/04-driver-mssql.md` の精度保持について、前回の個別デコーダーに加え、TDSの型情報を通す実際のデコード経路とNULLメタデータを検証する。
- 完了条件: MONEYとSMALLMONEYの固定長・可変長・NULLで、生の符号付き値と小数4桁を維持することを確認する。SQL Server実DBは別途必要。
- 変更予定: `vendor/tiberius/src/tds/codec/column_data/money.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## MONEYの精度保持の実装開始（2026-11-19）
- 依頼内容: `docs/specs/04-driver-mssql.md` のMONEY・SMALLMONEYを精度を落とさず文字列として返す要件に対応する。
- 完了条件: TDSの固定小数点整数を浮動小数点に変換せず取得し、正負の境界、NULL、両型のテストとビルドを確認する。SQL Server実DBでの受け入れテストも可能な環境では実行する。
- 変更予定: `vendor/tiberius/`（依存ライブラリのソースとライセンス）、`core/Cargo.toml`、ロックファイル、`core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 判断: 仕様 `00-overview.md` は依存クレート内部を `unsafe` 禁止の対象外としている。アプリ独自の `unsafe` は追加しない。変更範囲を限定し、元ライブラリのライセンスと来歴を保持する。

## 依頼内容・完了条件
`docs/specs/04-driver-mssql.md` と `06-catalog-tree.md` に従いSQL Serverドライバーとツリーを実装し、feature単位のビルド、既存テスト、実DBの受け入れ条件を確認する。

## 変更予定ファイル
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/`、`core/tests/mssql.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。

## 作業ログ・判断
- 2026-11-19: 仕様と既存インターフェースを確認し、作業を開始。
- 証明書の信頼設定は既存の公開接続設定に項目がなく、仕様は変更提案を要求している。項目追加の承認がない間は証明書検証を維持し、既存の公開インターフェースを変えない。
- 実DB検証前は既定featureを変更しない。

## 作業ログ（2026-11-19）
- `mssql` featureの接続、SQL認証・Windows統合認証、暗号化、型付きパラメータ、逐次読み取り、トランザクション、ツリーとスキーマの初期実装を追加。
- 数値の符号・小数桁とDB識別子の引用処理を単体テストした。専用DB向け結合テスト3件を `#[ignore]` 付きで追加した。
- Tiberius 0.12.3がMONEY型を内部で浮動小数点に変換することをソースで確認。精度損失を隠さないため、非NULLのMONEY型はエラーとし、SQLでDECIMALへ変換するよう案内する。MONEYの受け入れ条件は未達。

## 状態
一部完了。feature単位でコンパイルし、既存テストと単体テストは通過。SQL Server実DBは未検証で、featureは既定無効。

## テスト結果
- `cargo test -p safesql-core --features 'mssql,postgres,mysql'`: 28 passed、0 failed、15 ignored（SQLite 7、MySQL 2、PostgreSQL 3、SQL Server 3）。
- `cargo check -p safesql-core --no-default-features --features mssql`: 成功。
- `cargo clippy -p safesql-core --features 'mssql,postgres,mysql' --all-targets -- -D warnings`: 成功。
- SQL Server実DBテスト: 未実行。`SAFESQL_TEST_MSSQL` は未設定で、ローカルのSQL Serverサービスも確認できなかった。

## 未実装・既知の問題・動作確認
- MONEY/SMALLMONEYの精度保持は同梱したTiberiusの受信処理を修正済み。バイト列と整数境界は単体テスト済みだが、SQL Server実DBでの受け入れテストは未実行。
- 自己署名証明書の信頼設定は未実装。接続設定に `trust_server_certificate: bool` を追加し、既定falseとし、UIに明示的な選択肢を設ける変更が必要。公開インターフェース変更のため、実施前に承認が必要。
- 日本語、日付パラメータ、結果上限、複数結果セット、証明書エラー、他DBのツリーとコメント、統合認証は実DB未検証。
- `ApplicationIntent=ReadOnly` は読み取り専用レプリカの選択要求であり、DB側の書き込み拒否を保証しない。通常の読取専用接続はSession側の判定を使う。
- Tiberiusのパラメータ宣言は `@P1`、既存のSQL書き換えは `@p1`。大文字小文字を区別する照合順序での互換性は未検証。

## 変更ファイル・申し送り
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/mod.rs`、`core/src/drivers/mssql.rs`、`core/src/drivers/mssql/catalog.rs`、`core/tests/mssql.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。MONEY精度を保てるドライバー対応を検討し、SQL Server実機で受け入れテストを実施する。

## 追加依存
`tiberius` 0.12.3（SQL Server/TLS/日時/Windows認証）、`tokio` 1.54.1（TCP）、`tokio-util` 0.7.20（非同期I/O互換）、テスト用 `connection-string` 0.2.0（ADO接続文字列解析）。

## MONEYの再調査（2026-11-19）
- Tiberius 0.12.3の `src/tds/codec/column_data/money.rs` を確認。4バイト・8バイトのMONEY値は公開前に `f64` に変換され、生の整数は取得できない。精度を失う可能性があるため、非NULL値の明示エラーを維持する。精度保持の実装と実DBテストは未完了。
- SQL Serverの実DBは未使用。ソース調査のみで、テスト・ビルドは未実行。追加依存なし。

## MONEY精度保持の作業ログ（2026-11-19）
- Tiberius 0.12.3をライセンス付きで同梱し、MONEY/SMALLMONEYの受信処理をスケール4の `Numeric` に変更。NULLのメタデータも統一し、元のライブラリと異なる型表現を `vendor/tiberius/SAFESQL_PATCH.md` に記録した。
- デコーダーに符号付き整数の最大値・最小値・ゼロ・NULL・不正な長さのテストを追加。アプリ側の文字列化にもMONEYの両端の値を追加し、実DB向け受け入れテストを拡張した。
- オフラインの依存クレート単体テストは未キャッシュのパッケージがあり失敗。オンラインで依存を解決して再実行し成功した。最初の整形コマンドは対象ファイルの相対パス指定が誤って失敗し、`rustfmt` で対象ファイルを指定し直した。

## MONEY精度保持の検証結果（2026-11-19）
- 状態: 一部完了。MONEY/SMALLMONEYの受信整数を小数4桁の `Numeric` として保持し、アプリの既存文字列化を通して値を返す。SQL Server実DBでの受け入れ試験は未実施。
- 同梱Tiberiusの `cargo test --manifest-path vendor/tiberius/Cargo.toml --lib --no-default-features --features 'tds73,rustls,chrono,rust_decimal,winauth'`: 122件成功・0件失敗。`cargo test -p safesql-core --all-features`: 51件成功・0件失敗・22件ignore。全機能ClippyとSQL Server機能単独の `cargo check` は成功。
- 変更: `vendor/tiberius/`（0.12.3を同梱し受信コード・NULLメタデータとテストを変更）、`Cargo.toml`、`Cargo.lock`、`core/Cargo.toml`、`core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、Tauri側ロックファイル、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。ライブラリの新規追加はなく、既存Tiberiusをローカルコピーに切り替えた。
- `cargo tauri build --bundles nsis`: 成功。リリース版インストーラーを `dist/SafeSQL_0.1.0_x64-release-setup.exe` にコピーしSHA-256一致を確認。別PCへのインストールは未検証。

## MONEYのTDS経路の追加検証結果（2026-11-19）
- 状態: 一部完了。MONEY・SMALLMONEYの固定長／可変長型情報を経由し、符号付き境界値、可変長NULL、NULLメタデータがスケール4の数値として保持されることを検証した。
- 同梱Tiberiusのライブラリテストは123件成功・0件失敗。対象ファイルの `rustfmt --check` 成功。SQL Server実DBの受け入れテストは未実施。
- 変更: `vendor/tiberius/src/tds/codec/column_data/money.rs` のテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・依存ライブラリの追加なし。

## SQL Server証明書エラーの安全な処理結果（2026-11-19）
- 状態: 一部完了。信頼ルートの読み込み失敗、空の証明書一覧、無効な証明書の場合にTiberiusがパニックせずTLSエラーを返すよう修正。既定の証明書検証は維持した。
- 同梱Tiberiusのライブラリテスト124件成功・0件失敗。全機能コアテスト54件成功・27件ignore、Clippyと対象ファイルのRust整形チェック成功。SQL Server実DBでのTLS・MONEY検証は未実施。
- Dockerは利用可能だが、Microsoft公式SQL Server 2022 Developerコンテナーの起動には使用許諾への同意が必要なため、ユーザーに確認中。[Microsoft公式のコンテナー手順](https://learn.microsoft.com/sql/linux/install-upgrade/quickstart-install-docker)を参照。承認までは取得・起動しない。
- 実DB検証時は、一時CAをテストプロセスの `SSL_CERT_FILE` で指定できることをライブラリのソースで確認した。実際の証明書設定・接続は未検証であり、OS全体の信頼設定は変更していない。
- 変更: `vendor/tiberius/src/client/tls_stream/rustls_tls_stream.rs`、`vendor/tiberius/SAFESQL_PATCH.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。Access仕様例外の承認待ちがあるためリリース版は未更新。

## SQL Server複数結果セットの処理結果（2026-11-19）
- 状態: 一部完了。先頭以外の結果セットを保持せず逐次読み捨て、読み捨て途中に発生したエラーを返すようにした。先頭の結果が行数上限を超えた場合は、既存の上限仕様に従い読み取りを打ち切る。
- 単体テストで残りのストリームの消費とエラー伝播を確認。`cargo test -p safesql-core --all-features`: 56件成功・0件失敗・28件ignore。ClippyとRust整形チェック成功。
- 複数結果セットの先頭のみ取得した後に同じ接続で次のSQLを実行する実DBテストを追加したが、専用SQL Serverがないため未実行。公式コンテナーの使用許諾・起動は承認待ち。
- 変更: `core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。承認待ちのAccess変更を含むため、配布版は未更新。

## SQL Server 2022実DB検証結果（2026-11-19）
- 状態: 一部完了。ユーザー承認のもとMicrosoft公式SQL Server 2022 Developer（16.0.4325.4、CU28）の一時コンテナーを起動し、接続先はループバックに限定。独自の一時CAとサーバー証明書を使用し、テストプロセスのみがCAを信頼する設定で、既定の証明書検証を維持した。
- 最初の実DBテストは3件成功・1件失敗。BEGINをRPCで実行するとエラー266になったため、固定のBEGIN／COMMIT／ROLLBACKをSQLバッチで送るよう修正し、実データでロールバック・コミットを追加検証した。
- ビュー作成はRPCでは構文エラーになり、SQLバッチでは成功した。バインド値のないCREATE／ALTERを補間せずSQLバッチで送信するよう修正。日本語・特殊文字の表名、主キー、列とテーブルのコメント、ビューを実DBで確認した。
- 一時テーブル名の `#` と `]` のエスケープを共通解析が誤認したため、SQL Server専用の文分割・パラメータ・読取専用判定とUIの解析を修正。再検証では複数文・識別子内のセミコロン・名前付きパラメータが正しく動作した。
- `cargo test -p safesql-core --features mssql --test mssql -- --ignored --test-threads=1`: 9件成功・0件失敗。MONEY／SMALLMONEYの正負の境界・NULL、日時、最大行数、複数結果セット後の接続、大小文字を区別する照合順序のDBを確認。別のCAでは `UnknownIssuer` で拒否されることも確認した。大小文字を区別する**サーバー全体**の照合順序、統合認証、別バージョン、Windows画面は未検証。
- `cargo test -p safesql-core --all-features`: 57件成功・33件ignore。UIテスト10件、Clippy、Rust整形チェック、Tauriコンパイルは成功。通常テストのignoreには上記で別途実行したSQL Server9件が含まれる。
- 共通SQL解析の回帰確認として、PostgreSQL 15の実DBテストも9件成功。テスト用サーバーは停止・登録削除した。
- 初回の証明書作成はPowerShellがOpenSSLの標準エラーを例外扱いして中断したが、生成済みファイルを確認して続行した。最初のサービス起動はWindowsパスの解釈に失敗し、短いパスで修正。初回のコンテナー停止に伴いDocker Desktopも停止したため再起動して復帰を確認。2回目はコンテナーだけ停止・削除し、Docker Engineの稼働を確認した。
- 実行前に生成した未使用の一時認証値をサービス設定に一時登録したが、起動前に定義を削除した。再試行では一時鍵からプロセス内で認証値を生成し、パスワードそのものを記録していない。
- 一時コンテナーとサービス登録は削除済み。再利用可能な公式イメージは残存。一時CA・サーバー鍵のディレクトリは自動承認審査が削除を「ポリシーによりブロック」として拒否したため `C:\Users\t-yam\AppData\Local\Temp\safesql-mssql-tls-test-20261119` に残存。コンテナーはなく、テスト用認証は無効。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/src/drivers/mssql.rs`、`core/tests/mssql.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。検証用の一時Rust例は削除済み。追加依存なし。Access接続形式の承認待ちがあるため配布版は未更新。
# SQLによるTx状態の同期調査（2026-11-19）
- 対象: SQLエディターからのBEGIN・COMMIT・ROLLBACKやDB側のロールバックと、Session・UIの状態不一致。
- 調査結果: Microsoftの [@@TRANCOUNTの仕様](https://learn.microsoft.com/en-us/sql/t-sql/functions/trancount-transact-sql) では、接続のBEGIN回数を取得でき、COMMITは1減算、セーブポイント以外へのROLLBACKは0になる。SQL Serverでは同じ物理接続上で実行結果とエラーの後に照会し、SessionとUIへ同期する方法が候補。
- 実装上の要件: 複数文の途中エラー後も照会し、照会不能なら未確認として扱う。RPCではBEGINがエラー266になった既知の経緯があるためバッチ実行を検討する。入れ子、セーブポイント、自動ロールバック、終了確認、他DBへの影響を専用SQL Serverで検証する。
- 状態: 一部完了、調査のみ。実装・実DBテストは未実行。SQLiteのSQLx公開APIは実DBのautocommit状態を公開しておらず、別途安全な方法が必要。追加依存なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

# SQL ServerのTx状態同期の実装開始（2026-11-19）

## 状態照会失敗時の複数文停止開始（2026-11-19）
- 対象: SQL成功後のTx状態照会に失敗した場合、同じスクリプトの後続文が続けて実行される問題。
- 完了条件: 実行済みの結果は保持しつつ後続文を停止して警告し、ユーザー操作による状態確認や再試行を可能にする。
- 変更予定: `core/src/conn.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 状態照会失敗時の複数文停止（2026-11-19）
- 状態: 一部完了。SQLは成功したがTx状態を照会できない場合、実行済みの結果を保持し、同じスクリプトの後続文を実行せず警告する。UIは警告のある結果を選択し、終了確認も維持する。後で状態を取得できれば不明状態を解除する。
- 検証: 状態照会失敗を模擬したコア単体テストとUIテストを追加。コア全機能テスト74件成功・38件ignore、UI自動テスト37件、Tauriテスト8件、コア全ターゲットClippy、デバッグビルド成功。実DBでの意図的な照会失敗とWindows画面は未検証。
- 残件: SQLxの公開APIではSQLiteの実autocommit状態を取得できず、SQLite仕様はSQLxを明記しているため、別ライブラリへの置換は行っていない。他DBの手動SQLの状態同期も引き続き未解決。
- 変更: `core/src/conn.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。
- 対象: 手動SQL、入れ子、エラー後の `@@TRANCOUNT` とSession・画面の状態の同期。
- 完了条件: 同じ物理接続の実状態をSQL処理後に照会し、画面と終了確認に反映する。照会失敗時は未確認として安全側に扱う。実DBが使えない場合は未検証と記録する。
- 変更予定: `core/src/drivers/mod.rs`、`core/src/drivers/mssql.rs`、`core/src/conn.rs`、`core/tests/mssql.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 状態照会失敗時の実行結果保持の調査開始（2026-11-19）
- 対象: SQL実行は成功したが、後続のトランザクション状態照会だけが失敗する場合。
- 完了条件: 実行済みのSQLの結果を失わず、状態確認の失敗と終了確認の必要性を警告する。失敗したSQLは元のエラーを維持する。
- 変更予定: `core/src/conn.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 状態照会失敗時の実行結果保持（2026-11-19）
- 状態: 一部完了。SQLが成功し状態照会だけ失敗した場合、影響行数等を保持して成功結果として返し、再実行前の確認を警告する。照会失敗時は未コミット確認を安全側に維持する。SQL自体が失敗した場合は元のエラーを保持する。
- 検証: 状態照会失敗を模擬する単体テスト2件を追加。コア全機能テスト73件成功・35件ignore、全機能・全ターゲットClippy成功、Tauriデバッグビルド成功。SQL Server実DBでの意図的な照会失敗、Windows画面の警告表示は未実施。
- 変更: `core/src/conn.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SQL ServerのTx状態同期（2026-11-19）
- 状態: 一部完了。SQL Serverでは文の成功・失敗後およびツールバー操作後に、同じ物理接続で `@@TRANCOUNT` を取得してSessionに反映。手動のBEGIN・COMMIT・ROLLBACKはSQLバッチで実行し、SQL実行結果と一緒に状態を画面へ返す。照会不能時は確認を省略しない扱いとする。
- 実DB検証: 承認済みSQL Server 2022 Developerの専用一時コンテナーで、手動BEGINの入れ子、COMMIT、SAVEPOINT、セーブポイントへのROLLBACK、全体ROLLBACK、エラー後の状態を確認。専用DBでSQL Server統合テスト10件成功。テスト時の接続では一時CAを使用し、テスト用DB・コンテナーは削除済み。
- 失敗と対応: 既存統合テストの初回はシステムDB `master` を指定し、カタログからシステムDBが除外されるため2件失敗。通常の専用DBを作って再実行し10件成功。コンテナー停止時にDocker Desktopも停止したため復帰し、Dockerエンジンが応答することを確認。
- その他の検証: コア全機能テスト71件成功・35件ignore（実DBテストは別途実行）、Tauriテスト5件、UIテスト35件、コアライブラリのClippy、デバッグビルド成功。`--all-targets` のClippyは既存 `core/tests/fileio.rs` のWindows限定の読み取り専用属性解除に対する `permissions_set_readonly_false` 警告で失敗した。
- 未検証・申し送り: Windows画面での状態表示と終了確認は未実施。SQLite・PostgreSQLなど他DBの手動SQLによる状態不一致は未解決。SQL Serverでは文ごとに状態照会が1回増える。配布用インストーラーは未更新。
- 変更: `core/src/drivers/mod.rs`、`core/src/drivers/mssql.rs`、`core/src/conn.rs`、`core/tests/mssql.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

# SQL Server読み取り専用の文区切り確認開始（2026-11-20）
- 依頼: `docs/specs/00-overview.md` の読み取り専用規則を、セミコロンを省略したSQL Serverの複数文でも維持する。
- 完了条件: SELECTに区切りなしで更新文を続ける入力を拒否し、通常のSELECT、引用識別子、文字列、パラメータを許可する。専用SQL Serverでの確認状況を明記する。
- 変更予定: `core/src/sqlutil.rs`、`core/src/conn.rs`、SQL Serverテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Server読み取り専用の実DB確認（2026-11-20）
- 状態: 一部完了。ユーザー承認済みのSQL Server 2022 Developer専用一時コンテナーで、`SELECT 1 DELETE FROM ...` が通常接続では実際に削除を実行し、読み取り専用Sessionでは拒否されてデータが残ることを確認した。
- テスト: `cargo test --manifest-path <workspace>/Cargo.toml -p safesql-core --all-features --locked --offline --test mssql catalog_and_read_only_session -- --ignored` は1件成功・0件失敗。ローカルの専用CAをテストプロセスに指定し、OS全体の信頼設定は変更していない。実画面・その他のT-SQL構文は未検証。
- 失敗と改善: 初回はDB起動途中の接続エラーを待機せず終了した。次回は試験スクリプトの作業ディレクトリが異なりCargoが対象を見つけられなかった。リトライ処理とmanifestの明示で改善し、対照試験も含め成功した。
- 後片付け: 専用コンテナーと一時サービス登録を削除。試験パスワードはメモリ内で生成し、記録していない。TLS用の既存一時CAディレクトリは触っていない。
- 参考: [MicrosoftのT-SQL構文規約](https://learn.microsoft.com/lb-lu/sql/t-sql/language-elements/transact-sql-syntax-conventions-transact-sql?view=sql-server-ver17) は多くの文でセミコロンが必須ではないと説明している。
- 変更: `core/tests/mssql.rs`（通常接続の対照を追加）、`core/tests/mssql_read_only_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## SQL Server読み取り専用の文区切り対策（2026-11-20）
- 状態: 一部完了。SQL ServerではセミコロンなしでSELECT後に更新文を続けられるため、読み取り専用Sessionで更新などのキーワードをSQL外の文字列・引用識別子・パラメータと区別して拒否する。これは構文解析による完全な権限境界ではない。
- 検証: キーワード判定とSessionを通る拒否について単体テスト追加。通常SELECT、文字列、角括弧の識別子、パラメータも確認。`cargo test -p safesql-core --all-features --locked --offline` は89件成功・0件失敗・51件ignore。全ターゲットClippy・Tauriデバッグビルド成功。
- 未検証・申し送り: 専用SQL Serverで更新の有無を確認する既存結合テストを拡張したが、今回は実DBテスト未実行。全T-SQL構文や副作用のある関数の防止は保証できないため、DB権限の読み取り専用設定も必要。最新の候補インストーラーにはこの修正が入っていない。Windows画面・別PCも未検証。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/tests/mssql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

作業開始（2026-11-20）: 承認済みの専用SQL Serverコンテナーで、結果容量超過時に不完全と警告し、同じ接続・トランザクションで後続SQLを実行できるか検証する。専用DBのみ使用し、終了後にコンテナーを削除する。予定: `core/tests/mssql.rs`、必要な修正、本記録と引継ぎ。

- 状態: 一部完了。SQL Server 2022 Developer専用一時コンテナーで、長い文字列を含む大量SELECTが結果容量上限で打ち切られ、警告されることを確認。その後、同じ接続と未コミットのトランザクションでSELECTを実行し、ロールバックできた。
- 検証: 証明書検証を有効にした専用SQL Server実DBテスト14件成功・0件失敗。新規の大量結果試験に加え、既存の接続、型、MONEY精度の安全な扱い、Tx、読み取り専用などを実行。追加依存なし。
- 後片付け: 専用DBコンテナーの停止・削除を確認。他の稼働コンテナーは操作していない。
- 未検証: Windows実画面からの大量結果と停止、通信断・別PC、インストーラー経由。SQL Serverのすべてのドライバー・型や実行中SQLの即時停止を保証するものではない。インストーラーは今回未更新。
- 変更: `core/tests/mssql.rs`、本記録、`docs/work/phase-16-federated-query.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL Server 2022 実DB全回帰（2026-11-21）

- 状態: 一部完了。承認済み SQL Server 2022 Developer の専用一時コンテナーで、現在の全機能ビルドに対するSQL Server統合テスト15件すべて成功。MONEYの精度・JSON/Excel往復、型、パラメータ、生成DDL、主キー、ツリー、Tx、読み取り専用と大量結果後の接続を含む。
- `core/tests/mssql_read_only_probe.ps1` を実行。テスト用CAをプロセスに限定して使用し、認証情報は記録していない。専用コンテナーは終了後に削除を確認。他のコンテナーは変更していない。追加依存なし。
- 試験用ビルドの比較テストも含むが、配布候補では自動比較を制限している。RC3のWindows実画面・製品インストーラー・別PC、全型・全サーバー構成は未検証。Windowsセッションは切断中。

