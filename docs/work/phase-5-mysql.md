# フェーズ5: MySQL / MariaDB

## 日本語メタデータと補完スキーマの確認（2026-11-21）

- 専用 MySQL 8.4.13 と MariaDB 11.4.13 で、日本語の表・ビュー・列が補完用スキーマにも正しく取得されることを対象試験で各1件確認。専用MySQLコンテナー削除・MariaDB停止済み。テストコードのみ追加し、製品コード・依存に変更なし。
- RC4と同一ソースの別識別子検証用インストーラーを専用フォルダーにインストールし、プロセス起動を確認。その直後、ユーザーのEscape操作により画面操作を停止した。画面内容・MySQL接続・補完操作は未確認。検証用アプリが起動中の可能性がある。

## MySQL 8.4.13 メタデータ取得エラーの修正開始（2026-11-21）

- 修正・検証: `information_schema` のDB・テーブル・列名とフォルダー種別を、型報告ではなくUTF-8文字列としてデコード。不正なUTF-8はエラーとして扱う。日本語のテーブル・列・コメントを含む試験を追加し、専用 MySQL 8.4.13 で対象18件、専用 MariaDB 11.4.13 で20件が成功。MySQLのMariaDB専用試験と、LinuxコンテナーではWindowsパスが使えないOUTFILE試験は対象外（後者は過去のWindows MySQL 8.4で確認済み）。
- 失敗と改善: 初回に3件が型不一致で失敗し、DB名のみの修正後もテーブル名などで同じ3件が失敗。該当メタデータ全体を修正し再試験した。専用MySQLコンテナーは削除、MariaDBは停止済み。MySQLイメージはローカルに残存。追加依存なし。
- 配布: 修正入り RC4 を生成。RC3以前には修正がない。RC4のインストール・Windows実画面・別PCは未検証。コード: `core/src/drivers/mysql.rs`、試験: `core/tests/mysql.rs`。全機能コアテスト、Clippy、UI148件、アプリ回帰・インストーラービルド成功。

- 依頼: 現行コードを専用MySQL実DBで回帰し、発見した不具合を解消する。
- 結果: Docker公式 `mysql:8.4.13` の専用DBで18件中15件成功・3件失敗。ツリー取得の `information_schema` のテキストが `VARBINARY` と報告され、文字列型の互換検査で拒否された。MariaDB専用試験とWindows固有のOUTFILEパス試験は対象外。
- 完了条件: 識別子・コメント等の文字列を損なわず取得し、MySQL 8.4.13とMariaDB 11.4.13の専用DBで該当の回帰と全対象テストを通す。RC更新・実画面状況を記録する。
- 変更予定: `core/src/drivers/mysql.rs`、必要なテスト、本記録、引き継ぎと配布候補。追加依存なし。

## MySQL・MariaDB生成DDLの実DB検証開始（2026-11-20）
- 依頼: `docs/specs/00-overview.md` の識別子引用規則に従い、画面で生成したDDLを専用MySQL・MariaDBで検証する。
- 完了条件: 特殊文字を含む主キー列が作成され、列名内のSQLで別表が変更されないことを両DBで確認する。実画面は別途扱う。
- 変更予定: `core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MySQL・MariaDB生成DDLの実DB検証（2026-11-20）
- 状態: 一部完了。画面のDDL生成処理を使い、バッククォート・セミコロンを含む主キー列を専用MariaDB 11.4とMySQL 8.4で作成。列名と主キーが正しく取得され、名前に含めた削除文が別表に作用しないことを確認した。
- 検証: `cargo test -p safesql-core --all-features --locked --offline --test mysql generated_ddl_quotes_special_column_and_primary_key -- --ignored` を両DBで各1件実行し成功。コア全ターゲットClippy成功。試験用サービスは両方停止して登録を削除した。
- 失敗と改善: MySQL初回は試験サーバーの名前解決を無効にして接続元を拒否された。専用サーバーを停止して設定を戻し再起動したところ成功した。ユーザーのDBは使用していない。
- 未検証・申し送り: 実画面、他バージョン、別PCは未確認。通常全件テストと本体ビルドは今回未実行。Node.jsが試験時に必要。
- 変更: `core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・追加ライブラリなし。

## 実行可能コメントと読み取り専用の検証開始（2026-11-20）
- 対象: 読み取り専用接続の `SELECT` 内に実行可能コメントで `INTO OUTFILE` を含めた場合。
- 完了条件: 専用DB・専用一時フォルダーで、通常接続のファイル出力が可能なことを対照確認し、読み取り専用接続ではファイルが作成されないことを検証する。
- 変更予定: `core/tests/mysql.rs`、必要なSQL判定とテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 実行可能コメントと読み取り専用の検証・修正（2026-11-20）
- 状態: 一部完了。修正前の専用MariaDBで、読み取り専用接続の `SELECT` に実行可能コメントの `INTO OUTFILE` を含めると、対照ファイルだけでなく禁止すべきファイルも作成される問題を再現した。
- 修正: MySQL・MariaDBの読み取り専用接続では、文字列・通常コメント内を除く実行可能コメントを安全側で拒否する。ドライバーの直接呼び出しにも適用し、通常コメントや文字列リテラルは使用可能。読み書き可能な接続は対象外。
- 実DB検証: 通常接続で専用ファイルが作成可能なことを対照確認し、読み取り専用ではファイルが作成されないことをMariaDB 11.4・MySQL 8.4で確認。MariaDBの結合テスト15件、MySQLの14件成功（MariaDB専用1件は対象外）。両専用サーバーは停止・登録削除済み。
- 失敗と対応: MySQL初回はサーバーの `secure-file-priv` で対照出力が拒否され、13件成功・1件失敗・対象外1件。専用サーバーの出力許可先をテスト用一時フォルダーに限定して再起動し、14件すべて成功。
- 回帰: コア全機能85件成功・49件ignore、全ターゲットClippy・整形チェック成功。Windows画面・他バージョン・すべてのSQL構文は未検証。アプリ本体ビルドは後続で実施する。
- 制約: 読み取り専用では実行可能コメントが安全な内容でも拒否される。通常のコメントと文字列リテラル内の同じ記号は許可する。追加依存なし。
- 変更: `core/src/sqlutil.rs`、`core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 実行可能コメント内の文境界確認開始（2026-11-20）
- 対象: MySQL・MariaDBの `/*! ... */` など実行可能コメント中にセミコロンや後続更新を含むSQL。
- 完了条件: 専用実DBで後続の更新が意図せず実行されないことを検証し、問題があれば安全に拒否する。
- 変更予定: `core/tests/mysql.rs`、必要なSQL解析・画面コード、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 実行可能コメント内の文境界確認（2026-11-20）
- 状態: 一部確認。専用MariaDB 11.4とMySQL 8.4で、`/*! ... */` と `/*M! ... */` の中にセミコロンと後続UPDATEを含む2種類のSQLを試し、後続UPDATEが実行されないことを確認した。MariaDBで最初に試した `/*! ... */` のSQLは構文エラーとなった。
- 検証: `executable_comment_does_not_run_hidden_later_update` は両実DBで各1件成功。全ターゲットClippy・`cargo fmt --all --check` 成功。通常の全件テストと本体ビルドは今回未実行。専用サーバーは停止し登録を削除した。
- 未検証・申し送り: これは上記2つの具体例に限る結果であり、実行可能コメント内の全構文・バージョンや読み取り専用判定の網羅性を保証しない。Windows画面・別PCは未確認。
- 変更: `core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・追加依存なし。

## SQLモードと文分割の安全性検証開始（2026-11-20）
- 依頼: 複数SQLからの1文実行が、MySQL・MariaDBのSQLモードによって意図しない更新を実行しないか確認する。
- 完了条件: 専用DBで `NO_BACKSLASH_ESCAPES` とバックスラッシュを含む文字列を使い、文分割と後続UPDATEの挙動を検証する。問題があれば修正し、両モードで再確認する。
- 変更予定: `core/tests/mysql.rs`、必要なSQL解析・画面コードとテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQLモードと文分割の安全性検証・修正（2026-11-20）
- 状態: 一部完了。MySQL・MariaDBで、バックスラッシュの扱いや `--` の後の空白により文境界の解釈が異なる場合、SQL全体を実行前にエラーとして拒否する。引用符を2つ重ねる通常の文字列表現など、境界が一致するSQLは従来どおり実行する。
- 失敗と対応: 修正前、専用MariaDBで `NO_BACKSLASH_ESCAPES` を有効にし、引用符に続く複数UPDATEを実行すると、意図しない後続UPDATEが実行されることを再現（値0が2に変化）。修正後は実行前に拒否され、値が変わらないことを両SQLモードで確認した。
- 実DB検証: MariaDB 11.4は13件成功、MySQL 8.4は12件成功（MariaDB専用1件は対象外）。両DBで通常モード・`NO_BACKSLASH_ESCAPES`、空白のない `--`、安全な引用符表現を確認。専用サーバーは停止し登録を削除。
- 回帰: コア全機能84件成功・47件ignore、UI57件成功、全ターゲットClippy・整形チェック・アプリ本体ビルド成功。SQLx PostgreSQL同梱依存に上流由来の警告3件あり。
- 制約・申し送り: モードが実際には既知でも、解釈によって境界が変わるSQLは安全側で拒否する。文字列内の引用符は `''` 等の両モードで明確な表現を使う。全てのMySQL方言・SQLモードを網羅したものではない。Windows実画面、配布用・検証用インストーラー、別PCは未確認・未更新。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## 最新コードのMySQL・MariaDB実DB回帰確認開始（2026-11-20）
- 依頼: ユーザー指定のMySQL・MariaDB実DB検証を最新コードで再実行する。
- 完了条件: 専用DBで接続、型、SQL、ツリー、トランザクション、競合、整形、読み取り専用判定を確認する。MariaDB専用テストはMySQLでは対象外とする。
- 変更予定: 必要に応じた修正・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 最新コードのMySQL・MariaDB実DB回帰確認（2026-11-20）
- 状態: 一部完了。専用MariaDB 11.4で12件、専用MySQL 8.4で11件の結合テストが成功。接続・空パスワード、型、ツリー、整形、SELECT個別実行相当のSQL、読み取り専用判定、Tx、デッドロックを含む。
- 検証: `cargo test -p safesql-core --all-features --test mysql --offline -- --ignored --test-threads=1` はMariaDBで12件成功・失敗0。MySQLでは同コマンドにMariaDB専用テストの `--skip` を付け11件成功・失敗0・対象外1件。両専用サーバーは停止し登録を削除した。
- 未検証・申し送り: Windows画面での一連の操作、TLS設定、他バージョン、配布版・別PCは未確認。通常の全機能回帰テストと本体ビルドは今回未実行。製品コード・依存の追加なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## コメントを含むSELECT再実行の実DB確認開始（2026-11-20）
- 対象: `#` コメントにセミコロンや更新SQLが含まれる複数文からのSELECT再実行。
- 完了条件: 画面ロジックがSELECTを選び、専用MySQL・MariaDBでそのSQLを実行して更新されないことを確認する。Windows画面は別途検証する。
- 変更予定: `core/tests/mysql.rs`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## コメントを含むSELECT再実行の実DB確認（2026-11-20）
- 状態: 一部完了。画面ロジックの自動テストで `#` コメント中の疑似更新文とパラメータを除外してSELECTを選ぶことを確認。同じSQLを専用MariaDB 11.4とMySQL 8.4の各実DBで実行し、一時テーブルの値が変更されないことを確認した。各DBで1件成功。
- 検証: `node --test ui/tests/ui.test.cjs` は52件成功。`cargo test -p safesql-core --all-features --offline --quiet` は79件成功・45件ignore（実DB用試験は別途実行）。`cargo fmt --all --check` 成功。
- 終了処理: テストは接続ごとの一時テーブルを使用。両専用サーバーを停止しサービス登録を削除した。
- 未検証・申し送り: UIの実機操作とSQLモードの違いは未検証。配布用・検証用インストーラーは今回の画面修正を含まない。
- 変更: `core/tests/mysql.rs`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## デッドロック後の状態同期検証開始（2026-11-20）
- 対象: MySQL・MariaDBのInnoDBがデッドロックを検出して一方のトランザクションを自動ロールバックする場合。
- 完了条件: 専用DBの2接続で競合を発生させ、自動ロールバックされた側と継続中の側のSession状態を確認し、検証データを片付ける。
- 変更予定: `core/tests/mysql.rs`、必要に応じてドライバー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## デッドロック後の状態同期検証（2026-11-20）
- 状態: 一部完了。MySQL 8.4とMariaDB 11.4の専用InnoDBテーブルを2接続から逆順に更新してデッドロックを発生させ、自動ロールバックされた側はTx終了、もう一方はTx継続と認識することを各1件確認した。テスト用テーブルは削除し、両サーバーを停止・登録削除した。
- 検証: 専用MySQL実DB1件、専用MariaDB実DB1件、コア全機能テスト79件成功・43件ignore、全ターゲットClippyと整形検査成功。今回、製品コードの変更とビルドはなし。
- 失敗と対応: MariaDBの以前の展開済み実行ファイルが存在せず起動要求がタイムアウトした。保存済みアーカイブのSHA-256を検証し、`D:\SafeSQL-mariadb-bin-20261120` に展開して専用サーバーを再起動し、再試験は成功した。展開先は残存。
- 未検証・申し送り: Windows画面でのデッドロック時の状態表示、他バージョン、別PC・配布版は未実施。PostgreSQL同梱依存に上流由来の警告3件がある。
- 変更: `core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## MySQL手動SQLのトランザクション状態同期開始（2026-11-19）
- 対象: MySQLの手動BEGIN・COMMIT・ROLLBACKや暗黙コミット後に未コミット状態が一致しない問題。
- 完了条件: 同一物理接続のサーバー応答に含まれる状態を取得し、手動Tx・DDL・エラー・行数上限後をMySQLとMariaDBの専用実DBで確認する。
- 判断: SQLx 0.8.6にある安全な内部の状態取得関数を公開する最小変更を同梱し、アプリ独自のunsafeは追加しない。
- 変更予定: `vendor/sqlx-mysql/`、両Cargo.toml・ロックファイル、`core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MySQL手動SQLのトランザクション状態同期（2026-11-19）
- 状態: 一部完了。MySQLは同一接続で軽量な照会を行ってサーバーのTx状態フラグを更新し、手動SQL・エラー・DDLによる暗黙コミットをSessionに反映。MariaDBは従来の状態照会を維持する。
- 行数上限: MySQL・MariaDBの結果を上限で中断した場合は残りを読み続けず、状態未確認として警告して後続SQLを停止する。次の操作で再確認するまで未コミット確認が表示される場合がある。
- 実DB検証: MySQL 8.4で8件、MariaDB 11.4で9件成功。両DBで手動Tx、セーブポイント、SQLエラー、DDL暗黙コミット、行数上限後の不確定状態と復帰を確認。MySQLでMariaDB専用試験を除外し、空パスワード専用ユーザー試験は今回未実行。専用サーバーは停止しサービス登録を削除。
- 検証: コア全機能テスト79件成功・42件ignore、Tauri通常14件成功・5件ignore、両方の全ターゲットClippy、整形検査、Tauriデバッグビルド成功。SQLx PostgreSQL同梱依存に上流由来の警告3件がある。
- 未検証・申し送り: Windows画面のTx表示・終了確認、他バージョン・TLS、行数上限後の実画面、別PC・配布版は未実施。MySQLの状態確認にはSQLごとに追加の照会が1回必要。
- 追加依存: 新規クレートなし。既存の `sqlx-mysql 0.8.6` を同梱し、既存の安全な状態取得関数の公開範囲のみ変更。MIT/Apache-2.0ライセンスと変更内容を同梱し、独自のunsafeは追加していない。
- 変更: `vendor/sqlx-mysql/`、`Cargo.toml`、`Cargo.lock`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MySQL空パスワードの再検証開始（2026-11-19）
- 依頼内容: MariaDBで修正した空パスワード認証を、`docs/specs/03-driver-mysql.md` の対象であるMySQL 8.4でも確認する。
- 完了条件: 専用一時DBでパスワード未指定・空文字の両方と既存結合テストを確認し、失敗があれば記録・修正する。
- 変更予定: `core/tests/mysql.rs`、必要に応じて `core/src/drivers/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。一時サーバーは検証後に停止・登録削除する。

## MariaDB実DB検証の開始（2026-11-19）
- 依頼内容: `docs/specs/03-driver-mysql.md` のMariaDB互換性を、既存のMySQL検証とは別に確認する。
- 完了条件: 利用者のDBに触れない専用の一時MariaDB環境で結合テストを実行し、失敗があれば記録して修正する。サーバーは検証後に停止する。
- 変更予定: 必要に応じて `core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。Accessの接続形式は承認待ちのため、この検証とは独立して扱う。

## 依頼内容
`docs/specs/03-driver-mysql.md` と `06-catalog-tree.md` に従いドライバーとツリーを実装する。

## 完了条件
feature単位でコンパイルし、SQLiteを含む既存テストを通す。環境変数で指定したMySQLとMariaDBを使い、接続、型変換、トランザクション、読み取り専用、ツリーを検証する。

## 変更予定ファイル
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/`、`core/src/error.rs`、`core/tests/mysql.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。

## 作業ログ
- 2026-11-19: 仕様と既存のドライバーインターフェースを確認し、作業を開始。

## 判断・決定事項
接続先が利用できない場合もビルドとSQLiteテストを検証し、実DBの未検証を記録する。

## 作業ログ（2026-11-19）
- `mysql` featureで有効になる接続、SQL実行、バインド、ストリーム、型変換、トランザクション、ツリーとスキーマの初期実装を追加。
- SQLxがゼロ日時をNULLと判定する場合があるため、日時の生データからNULLとゼロ日時を区別する実装を追加。MySQLとMariaDBの実機での確認はまだ必要。
- 専用テストDB向けの結合テスト2件を `#[ignore]` 付きで追加。既存のSQLiteテストは無効化していない。

## 状態
一部完了。コンパイルと既存テストは通過したが、実DB検証と受け入れテストの網羅が未完了。安全な検証前のためMySQL featureは既定では無効で、通常のTauriビルドでは利用できない。

## テスト結果
- `cargo test -p safesql-core --features mysql`: 25 passed、0 failed、9 ignored（SQLite 7件、MySQL 2件）。
- `cargo check -p safesql-core --no-default-features --features mysql`: 成功。
- `cargo clippy -p safesql-core --features mysql -- -D warnings`: 成功。
- 実MySQL・MariaDB結合テスト: 未実行。`SAFESQL_TEST_MYSQL_URL` はこの環境に設定されていなかった。

## 未実装・既知の問題・動作確認
- 日本語・絵文字、読み取り専用のDB側拒否、ゼロ日時、符号なし最大値、ツリーの実DB検証は未実行。
- SQLite相当の結合テスト全件、MariaDBのバージョン検出・差異、コメントやビュー、性能、SHOW等の互換性は未検証。必要に応じて追加する。
- ユーザーが指定する専用テストDBではテストがテーブルを作成・削除するため、実行する場合は適切なテスト環境を使う。

## 変更ファイル・申し送り
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/mod.rs`、`core/src/drivers/mysql.rs`、`core/src/error.rs`、`core/tests/mysql.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。実DBで受け入れ条件を確認してから既定有効化を判断する。

## 追加依存
- `sqlx` 0.8.6のMySQL、chrono、decimal、JSON、TLS機能を有効化。
- テスト用 `url` 2.5.8、`percent-encoding` 2.3.2（接続先URLの解析）。

## 実DB検証の開始（2026-11-19）
- ローカルに MySQL 8.4 の実行ファイルを確認。既存の利用者DBには接続せず、専用の一時データディレクトリとループバックポートを使って結合テストする。サービスの起動・停止は Local Service Console で管理する。
- 変更予定はテストで発見した不具合に応じた `core/src/drivers/mysql.rs` と `core/tests/mysql.rs`、本記録、`HANDOFF.md`、変更履歴。MariaDBは別途必要。

## 実DB検証・修正（2026-11-19）
- MySQL 8.4 の専用一時DBで初回の結合テストは0件成功、2件失敗。列メタデータの型名・コメントがBLOB型と報告されてSQLxの型チェックで拒否されたため、値を文字列としてデコードするよう修正した。
- ゼロ日時は既定の `NO_ZERO_DATE` モードではMySQL側がCAST時点でNULLに変換することを確認。テスト接続だけ互換モードに切り替え、実際のゼロ日時とNULLを区別するテストに修正した。製品側のSQLモード設定は変更していない。
- 修正後の `cargo test -p safesql-core --features mysql --test mysql -- --ignored --nocapture`: 2件成功、0件失敗。日本語・絵文字のパラメータ、符号なし最大値、ゼロ日時とNULL、Tx、DB側の読み取り専用拒否、テーブル・主キー取得を確認。
- `cargo test -p safesql-core --features mysql`: 33件成功、0件失敗、3件ignore（MySQL結合2件・SQLite型名1件）。`cargo clippy -p safesql-core --features mysql --all-targets -- -D warnings`: 成功。UIのNodeテスト4件も成功。
- 検証サーバーは Local Service Console で停止し登録を削除。一時DBディレクトリ `C:\Users\t-yam\AppData\Local\Temp\safesql-mysql-20261119` は残存。MariaDB、ビュー・コメントなどの網羅的検証は未実施。
- 変更ファイル: `core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、変更履歴。追加依存なし。Tauriアプリ側ではMySQL featureを既に有効化済み。

## コメント・ビューの実DB検証（2026-11-19）
- `core/tests/mysql.rs` に専用DB向けの結合テストを追加。日本語のテーブル・列コメント、ビューとビューの列、主キーを確認し、テスト内で作成したビューとテーブルを削除した。
- MySQL 8.4 で `cargo test -p safesql-core --features mysql --test mysql -- --ignored --nocapture`: 3件成功、0件失敗、0件未実行。`cargo clippy -p safesql-core --features mysql --test mysql -- -D warnings`: 成功。
- 状態は一部完了。MariaDB、その他の型・SQL互換性の網羅的な検証は未実施。追加依存なし。専用の一時MySQLは停止し、サービス登録を削除した。一時データディレクトリは残存。

## 型変換の追加検証開始（2026-11-19）
- 同じ専用DBで、パラメータあり・なしの実行経路における日時、DECIMAL、バイナリ、TIME、ゼロ日時とNULLの扱いを比較する。変更予定は `core/tests/mysql.rs`、必要なドライバー修正と本記録、引き継ぎ、変更履歴。

## 型変換の追加検証結果（2026-11-19）
- `core/tests/mysql.rs` に結合テストを追加。MySQL 8.4でパラメータなしとありの両経路により、DATE、マイクロ秒付きDATETIME、DECIMAL、バイナリ、負のTIME、ゼロ日付、NULLの結果が一致すること、およびDATE・DATETIMEの値をパラメータとしてバインドできることを確認。
- `cargo test -p safesql-core --features mysql --test mysql -- --ignored --nocapture`: 4件成功、0件失敗、0件未実行。`cargo clippy -p safesql-core --features mysql --test mysql -- -D warnings`: 成功。
- 状態は一部完了。MariaDBでの検証、全型・SQLの網羅確認は未実施。実装コードの変更や依存ライブラリの追加なし。検証用サーバーを停止し、サービス登録を削除した。一時DBのディレクトリは残存。

## 行数上限の実DB検証開始（2026-11-19）
- MySQLの結果上限と、その後も同一接続でSQLを実行できることを専用DBで検証する。変更予定は `core/tests/mysql.rs`、必要なドライバー修正、本記録、引き継ぎ、変更履歴。

## 行数上限・トランザクションの実DB検証結果（2026-11-19）
- `core/tests/mysql.rs` に、パラメータあり・なしの結果を指定上限で打ち切った後、同一接続で次のSQLを実行できるテストと、InnoDBの実際の変更に対するコミット・ロールバックのテストを追加。
- MySQL 8.4で `cargo test -p safesql-core --features mysql --test mysql -- --ignored --nocapture`: 6件成功、0件失敗。`cargo clippy -p safesql-core --features mysql --test mysql -- -D warnings`: 成功。
- 状態は一部完了。MariaDBは未検証。実装コードと依存ライブラリの変更なし。専用DBサーバーは停止し、サービス登録を削除した。一時ディレクトリは残存。

## MariaDB実DB検証結果（2026-11-19）
- 状態: 一部完了。MariaDB 11.4.13の専用DBで、日本語、数値・日付、上限後の接続、トランザクション、読み取り専用、ビュー・コメント、空パスワードを検証した。`cargo test -p safesql-core --features mysql --test mysql -- --ignored --test-threads=1`: 7件成功・0件失敗。
- 初回はパスワードを明示的に空文字で設定した場合に認証が失敗し、6件が接続前に失敗。SQLxへ空文字を渡さず、パスワードなしとして接続する修正を実施し、`None` と空文字の両方を実DBで確認した。通常のパスワード認証でも既存6件は成功。
- 最初のミラーは証明書の検証に失敗したため利用せず、MariaDB公式アーカイブから取得。チェックサム一覧のパス表記を初回の照合コマンドが見落として失敗したため修正し、SHA-256を確認してから展開した。
- 全機能コアテスト52件成功・25件ignore、ClippyとRust整形チェック成功。検証サーバーは停止しサービス登録を削除。一時バイナリ・DBディレクトリは残存。TLS・他のMariaDBバージョンは未検証。
- 変更: `core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。Accessの仕様例外は承認待ちで、配布版は今回の修正を含まない。

## MySQL空パスワードの再検証結果（2026-11-19）
- 状態: 一部完了。MySQL 8.4.0の専用DBで、空文字・未指定のパスワードを含む結合テスト7件が成功。初期化とテスト用接続はループバックのみで実施し、サーバーは停止・サービス登録削除済み。一時データディレクトリは残存。
- `cargo test -p safesql-core --features mysql --test mysql -- --ignored --test-threads=1`: 7件成功。全機能テスト54件成功・25件ignore、Clippyと整形チェック成功。TLS・他バージョンは未検証。
- 今回の製品コード・依存ライブラリの追加なし。変更はSQLite整形テスト、各作業記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。配布版は今回の未承認Access案を含む作業ツリーから再生成していない。
# MariaDBのTx状態同期開始（2026-11-19）
- 依頼内容: 手動SQLやDDLによる暗黙コミット後のSession・画面の状態を、MariaDBの同一接続で取得した実状態に同期する。
- 完了条件: MariaDBの `@@session.in_transaction` を文・Tx操作の後に照会し、手動BEGIN・COMMIT・ROLLBACK・DDL後を専用実DBで検証する。MySQLには未対応の変数を送らない。
- 変更予定: `core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## MySQLの手動Tx状態の調査（2026-11-19）
- MySQL 8.4の専用DBで、`performance_schema.events_transactions_current` と `threads` の組み合わせは、管理者権限では手動BEGIN後のACTIVEとROLLBACK後の状態を取得できた。
- DBにSELECT権限だけを与えた専用ユーザーでは、performance_schemaのテーブルへのSELECTが拒否された。MySQL公式の [トランザクション監視テーブルの説明](https://dev.mysql.com/doc/refman/8.4/en/performance-schema-transaction-tables.html) にも監視設定の依存があり、すべての接続で信頼できる手段としては採用しない。
- SQLx内にはサーバーのTxフラグがあるが公開APIではない。MySQLの手動SQLによる状態不一致は未解決。専用ユーザーは削除、検証サーバーは停止・登録削除済み。製品コードの変更・依存追加なし。

## MariaDBのTx状態同期（2026-11-19）
- 状態: 一部完了。接続時のバージョンでMariaDBを判別し、各文・Tx操作後に同一接続の `@@session.in_transaction` を照会してSessionと画面の状態へ反映する。MySQLにはこのMariaDB固有の照会を送らない。
- 実DB検証: MariaDB 11.4.13で手動開始・コミット・ロールバック、DDLによる暗黙コミットを含む統合テスト9件が成功。MySQL 8.4.0ではMariaDB専用1件を対象外として既存8件が成功。専用サーバーはいずれも停止・登録削除済み。一時データは `D:\SafeSQL-mariadb-tx-20261119` と `D:\SafeSQL-mysql-compat-20261119` に残存。
- 失敗と対応: MariaDBの初回は状態値をSQLxが整数型として受け取れず状態が未確認になった。符号付き整数へ明示変換して再実行し成功。MySQLの初回は整形テストのSQLが一時テーブルを2回参照するMySQL固有の制約に当たり1件失敗。入れ子SELECTのテストは維持したまま内側のデータを導出表に変更し再実行した。
- その他の検証: コア全機能テスト73件成功・36件ignore、全ターゲットClippyとTauriデバッグビルド成功。共通整形テスト変更後のPostgreSQL実DB再検証は後に9件成功。Windows画面での状態確認は未実施。
- 未解決: MySQL自体、SQLite、PostgreSQLなどの直接SQLによるTx状態不一致。MariaDBの接続判別はサーバーバージョン文字列に依存し、各文後に照会が1回増える。配布用インストーラー未更新。
- 変更: `core/src/drivers/mysql.rs`、`core/tests/mysql.rs`、`core/tests/common/format_cases.rs`、本記録、`docs/work/phase-4-format.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## MariaDB 11.4.13 実DB全回帰（2026-11-21）

- 状態: 一部完了。既存の MariaDB 11.4.13 バイナリと新規専用DBを使い、全機能ビルドのMySQL/MariaDB統合テスト20件が成功。型・日本語・空パスワード・DDL・主キー・Tx・デッドロック・読み取り専用・結果上限を含む。試験用の比較テストも含むが、配布候補の自動比較は制限している。
- 初回は既定の文字コードの専用DBで19件成功・1件失敗。日本語を保存できない設定が原因で、`utf8mb4` の新しい専用DBを作成し全20件成功。これは日本語非対応の文字コードで日本語を保存できることを意味しない。
- DBは127.0.0.1のみで起動し、検証用のパスワードなしユーザーを使用。専用DBプロセスは終了を確認し、データディレクトリ `D:\SafeSQL-mariadb-regression-20261121` は残存。サービス登録・追加依存なし。TLS、MySQLでの今回の再試験、RC3実画面・製品インストーラー・別PCは未検証。

