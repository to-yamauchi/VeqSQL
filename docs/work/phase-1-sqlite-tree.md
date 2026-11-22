# フェーズ1: SQLiteとツリー

## 手動SQLのトランザクション状態同期開始（2026-11-19）
- 対象: SQLiteで手動のBEGIN・COMMIT・ROLLBACKやエラー後に未コミット状態が一致しない問題。
- 完了条件: 同じSQLite接続の実状態を使い、直接SQL・セーブポイント・自動ロールバック・結果上限後の状態を実DBで確認する。
- 判断: SQLx 0.8.6に既存の安全な内部関数を公開する最小変更を同梱し、アプリ独自のunsafeは追加しない。ライセンスと変更箇所を記録する。
- 変更予定: `vendor/sqlx-sqlite/`、両Cargo.toml・ロックファイル、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 手動SQLのトランザクション状態同期（2026-11-19）
- 状態: 一部完了。同じSQLite接続から実際のトランザクション状態を取得し、手動BEGIN・COMMIT・ROLLBACKやエラー後にもSessionの状態を同期する。
- 実DB検証: SQLiteの一時メモリDBで手動開始・コミット、セーブポイント、行数上限での打ち切り、制約違反時の `INSERT OR ROLLBACK` による自動ロールバックとデータ保持を確認。SQLite受け入れテスト19件成功。
- 検証: コア全機能テスト79件成功・41件ignore、Tauri通常14件成功・5件ignore、両方の全ターゲットClippy、整形検査、Tauriデバッグビルド成功。PostgreSQL同梱依存に上流由来の警告3件がある。
- 未検証・申し送り: Windows画面でのTx表示・終了確認、その他のSQLite環境と別PCは未実施。MySQLの直接SQL状態同期、配布版の更新は引き続き未完了。
- 追加依存: 新規クレートなし。既存の `sqlx-sqlite 0.8.6` を同梱し、既存の安全な状態取得関数の公開範囲のみ変更。MIT/Apache-2.0ライセンスと変更内容を同梱し、独自のunsafeは追加していない。
- 変更: `vendor/sqlx-sqlite/`、`Cargo.toml`、`Cargo.lock`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 依頼内容・完了条件
仕様01、06に従いSQLiteドライバーとツリーを実装する。受け入れテスト7件と追加条件を満たし、テスト、整形、Clippyを通す。

## 変更ファイル
core/Cargo.toml、Cargo.lock、core/src/drivers/、core/src/error.rs、HANDOFF.md、docs/work/CHANGELOG.md、本記録。

## 作業ログ・判断
- 2026-11-19: SQLite接続、SQL実行、トランザクション、ツリーとスキーマの途中実装を追加。
- raw_sqlと非同期traitの組み合わせでコンパイルエラーが発生したため暫定的にqueryを使用。仕様どおりの対応が必要。
- 受け入れテストのignoreは未解除。Clippyの既存指摘は後続作業で修正した。
- 文字コード変換で記録が破損したため、作業結果に基づいて復元した。

## 状態
一部完了。受け入れ条件未達。

## テスト結果
- cargo test -p safesql-core: 当時9 passed、0 failed、7 ignored。
- cargo test -p safesql-core --test sqlite -- --ignored: 6 passed、1 failed。宣言型が期待のtextではなくTEXT。
- cargo fmt --check: 失敗。既存ファイルにも整形差分あり。
- cargo clippy -p safesql-core -- -D warnings: 当初失敗、後続修正後に成功。
- 追加受け入れ条件の個別確認: 未実行。

## 未実装・既知の問題・申し送り
引数なしSQLのraw_sql、空結果の列名、宣言型の大文字小文字、巨大BLOBのメモリ使用、特殊な識別子、添付DB、性能を要確認。共通処理の切り出しと7テストのignore解除も未実施。

## 追加依存
sqlx 0.8.6（SQLite）、futures-util 0.3.34（ストリーム）。

## 後続作業（2026-11-19）
- 受け入れテストのうち確認済みの6件を通常実行に戻した。SQLite自身が宣言型を `TEXT` と返すため元の `text` を期待する1件は未解除。
- ファイルパスを指定してもメモリDBが開かれる不具合を修正。実ファイルへの接続、読取専用接続、存在しないファイルを作成しないことをテストした。
- 引数なしSQLはSQLxの `Executor` に文字列を渡す生SQL経路へ変更。空結果でも列名を取得し、BLOBの長さ取得時に追加コピーを作らないようにした。
- 日本語、空結果、長文の切り詰め、特殊文字を含む識別子のテストを追加。
- `cargo test -p safesql-core`: 19 passed、0 failed、7 ignored。`cargo clippy -p safesql-core -- -D warnings`: 成功。
- `cargo test -p safesql-core --test sqlite -- --ignored`: 6 passed、1 failed。SQLite自体が `PRAGMA table_info` の `text` を `TEXT` と返すため、元の宣言を取得する方法の検討が必要。仕様やテストは変更していない。
- 共通処理の分離、raw_sqlとの挙動の同等性、添付DB、性能の検証は未実行。

## 追加検証（2026-11-19）
- `core/tests/sqlite.rs` に、引用符を含む添付DBと引用符・コロンを含むテーブルのツリー、列、主キーのテストを追加。初回はテスト用CREATE文の引用符不足でSQL構文エラーとなり、テストSQLを修正して再実行した。
- 既存の一時ビルドキャッシュに `libsqlite3-sys` の生成ファイルが欠落してコンパイルに失敗したため、別のローカルターゲットで再ビルドした。
- `cargo test -p safesql-core --test sqlite attached_database_tree_quotes_names_and_lists_columns`: 1件成功、0件失敗。
- `cargo test -p safesql-core`: 33件成功、0件失敗、1件ignore。外部DB機能は既定で無効。SQLiteの宣言型の大文字小文字は引き続き未解決。
- 実装コード・依存ライブラリの変更なし。1万テーブル性能テストは未実行。

## 性能検証の開始（2026-11-19）
- `docs/specs/06-catalog-tree.md` の1万テーブル・3秒以内を、メモリDBの準備時間を除いて計測する。予定ファイルは `core/examples/sqlite_tree_benchmark.rs` と本記録、`HANDOFF.md`、変更履歴。通常のテストに長時間の準備処理を組み込まず、再実行可能な測定用プログラムとする。

## 性能検証の結果（2026-11-19）
- 状態: SQLiteコアの一覧取得について確認済み。メモリDBに1万テーブルを作成し、`Session::list_children` のテーブル一覧取得を計測した。
- `cargo run -p safesql-core --example sqlite_tree_benchmark`: 10,000件、0.022秒、正常終了。準備のCREATE文と画面描画は測定時間に含まない。Windowsの今回の環境での単一測定であり、他DBや実機UIの応答時間は未検証。
- `cargo clippy -p safesql-core --example sqlite_tree_benchmark -- -D warnings`: 成功。`rustfmt --edition 2021 core/examples/sqlite_tree_benchmark.rs`: 成功。
- 追加・変更ファイル: `core/examples/sqlite_tree_benchmark.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存ライブラリ追加なし。
- 未解決: SQLite宣言型の大文字小文字を要求する受け入れテスト1件、およびUIを含む一連の性能確認。

## 型名調査（2026-11-19）
- SQLiteの元のCREATE文には宣言時の表記が残る一方、`PRAGMA table_info` は組み込みの `text` / `integer` を大文字に正規化し、`decimal(10,2)` などは元の表記を返すことを確認。一律小文字化では大文字宣言を壊すため実装せず保留。CREATE文の引用・コメント・制約・生成列を正しく扱う復元方法の検討が必要。

## 読み取り専用の追加検証開始（2026-11-19）
- `:memory:` の読み取り専用接続はSQLiteのファイル読み取り専用フラグが適用されず、Session側のSQL判定に依存している。括弧形式の更新PRAGMAを含め、DB側でも拒否できるか検証する。変更予定は `core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録、引き継ぎ、変更履歴。

## 読み取り専用の修正結果（2026-11-19）
- 初回テストでは `:memory:` の読み取り専用接続で `PRAGMA user_version(123)` が成功し、更新される不具合を再現した。
- 読み取り専用のSQLite接続で `query_only` を有効化し、Sessionおよびドライバー経由のSQLで同設定を変更できないようにした。引用符・コメントを含む解除操作を拒否し、同名の表を調べる通常の `table_info` は許可する。
- `cargo test -p safesql-core`: 34件成功、0件失敗、1件ignore。`cargo clippy -p safesql-core -- -D warnings`: 成功。UIのNodeテストは4件成功。`cargo fmt --check` は既存ファイルを含む整形差分により失敗。
- 状態は一部完了。SQLite型名の大文字小文字の受け入れテストは未解決。変更ファイルは `core/src/drivers/sqlite.rs`、`core/src/conn.rs`、`core/src/sqlutil.rs`、`core/tests/sqlite.rs`、本記録、引き継ぎ、変更履歴。依存ライブラリの追加なし。

## 宣言型の表記復元（2026-11-19）
- `PRAGMA table_info` の型名とCREATE文から検出した型名が大文字小文字以外で一致する場合に限り、元の表記を採用する。判定できない場合はSQLiteの返す型名を維持する。引用・コメント・制約・添付DBなどをテストし、変更予定はSQLiteドライバーとテスト、本記録、引き継ぎ、変更履歴。
- CREATE文の列宣言を安全に区切る内部処理を追加し、SQLiteが返す型と照合できた場合のみ元の表記を返す。識別子の引用、コメント、型や制約内の括弧・カンマ、生成列を含むケースを検証。解析不能・不一致の場合はSQLiteの値を維持するため、すべての特殊な宣言で元表記を保証するものではない。
- `catalog_tree_sqlite` を個別実行して成功を確認後、既存の `#[ignore]` を解除した。`cargo test -p safesql-core`: 41件成功、0件失敗、0件ignore。`cargo test -p safesql-core --all-features`: 48件成功、0件失敗、16件ignore（外部DB）。
- 初回の全機能Clippyはループ境界の書き方の指摘で失敗し、修正後の `cargo clippy -p safesql-core --all-features --all-targets -- -D warnings` は成功。UIテスト6件成功。
- 追加で不完全なCREATE文の安全なフォールバックをテストし、最終の `cargo test -p safesql-core --all-features` は49件成功、0件失敗、16件ignore（外部DB）。
- 状態は一部完了。CREATE文の特殊構文で照合できない場合の元表記と、画面を含む一連の受け入れ確認は未検証。変更は `core/src/drivers/sqlite.rs`、`core/src/drivers/sqlite/declarations.rs`、`core/tests/sqlite.rs`、本記録、引き継ぎ、変更履歴。追加依存なし。

## SQLite CTE????????????2026-11-19?
- Windows???? `WITH RECURSIVE ... UPDATE` ?1????????????0?????????????????????????????????????????????SQLite????????????????????????


## SQLite CTE更新の影響行数修正（2026-11-19）
- 状態: 一部完了。WITHから始まるUPDATEの影響行数が0と表示される問題を修正。結果列がない場合は実行結果の影響行数を使用し、RETURNINGの結果行は維持する。
- 修正前に回帰テストで期待値1に対し0となる失敗を再現。通常・パラメータ付きCTE更新およびRETURNINGを追加検証。
- `cargo test -p safesql-core --test sqlite`: 18 passed、0 failed、0 ignored。Windowsデバッグ版の一時SQLite DBでもCTE更新の「1 行に影響」を確認。
- 変更ファイル: `core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存追加なし。
- 未検証: 本修正を含むインストーラーと別PCでの動作。フェーズ全体の未完了事項は既存の申し送りを参照。

- 追加全機能テスト: `cargo test -p safesql-core --all-features` は58 passed、0 failed、33 ignored。ignoredは専用実DB・Accessファイルを要する既存テストで、今回のコマンドでは未実行。過去の実DB確認は各フェーズ記録を参照。
- 記録追記の初回はPowerShellのプロバイダーパスを.NETのファイルAPIへ渡して失敗し、書き込みは行われなかった。相対パスを使うUTF-8の方法に切り替えて追記した。
## 複合主キーの生成DDL再検証（2026-11-21）

- 状態: 一部完了。通常はNode.js環境依存で対象外となる `generated_ddl_round_trips_composite_primary_key_order` を、現在の全機能ビルドで明示的に実行し1件成功。画面側生成処理によるDDLとSQLiteでの複合主キー列順の往復を確認した。
- 実行: `cargo test -p safesql-core --all-features --locked --offline --test sqlite generated_ddl_round_trips_composite_primary_key_order -- --ignored --exact`。実画面操作と他PCは今回未検証。コード変更・依存追加なし。

## SQLite 1万テーブル再測定（2026-11-21）

- 現行コードのreleaseビルドで、専用メモリDBの1万テーブル一覧取得が0.017秒、件数10,000で成功。DB作成と画面描画・IPCは測定外。今回1回の測定であり、他の環境での3秒以内を保証しない。
- `cargo run -p safesql-core --release --locked --offline --example sqlite_tree_benchmark`。製品コード・依存変更なし。RC5実画面・別PCは未検証。

