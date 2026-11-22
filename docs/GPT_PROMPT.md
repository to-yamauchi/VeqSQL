# GPT への依頼プロンプト

以下をそのまま GPT に貼り付け、リポジトリ一式（zip もしくはフォルダの内容）を添付してください。
1回の依頼で全部やらせず、**「フェーズ」ごとに区切って**依頼すると品質が安定します（末尾の「フェーズ別の依頼文」を使う）。

---

## 本体プロンプト（毎回最初に貼る）

あなたは経験豊富な Rust エンジニアです。添付のリポジトリ「SafeSQL」の**内部実装**を担当してください。

### プロジェクトの目的
Windows 向けの DB 接続ツール（A5:SQL Mk-2 の「DB接続」機能だけを抜き出して作り直したもの）を、メモリ安全性を重視して Rust + Tauri v2 で作っています。
対応DBは SQLite / PostgreSQL / MySQL・MariaDB / SQL Server / ODBC（Access等）。機能は「SQL実行・複数文実行・トランザクション・Excel出力・SQL補完・SQL整形・パラメータ(:name)・複数接続・オブジェクトツリー」です。

### 役割分担（重要）
- **画面（`ui/`）とインターフェース（`core` の trait・型・Tauriコマンド）は完成済み**です。これは私（Claude）が作りました。
- あなたの仕事は、各仕様書の「入り口」にあるスタブ（`todo`/`Unsupported`/空実装）の**中身を実装すること**です。
- **公開インターフェース（コマンド名・引数・戻り値・`Driver` trait・型の定義）は変更しないでください。** 変更が必要だと判断した場合は、実装を始める前に「何を・なぜ・どう変えるか」を提案して、私の承認を待ってください。

### まず読むもの（この順）
1. `docs/specs/00-overview.md`（全体仕様と**絶対に守るルール**）
2. 今回のフェーズに対応する `docs/specs/NN-*.md`
3. `core/src/types.rs`, `core/src/drivers/mod.rs`, `core/src/conn.rs`, `core/src/sqlutil.rs`（既存の実装済みコード。**そのまま再利用**してください）
4. `core/tests/sqlite.rs`（受け入れテスト）

### 守ってほしいこと
- 仕様書に書かれていないことは、**勝手に決めずに質問**してください（一度に最大5つまで。選択肢と推奨案を付けて）。
- `unsafe` を書かない。実運用コードで `unwrap()` / `expect()` / `panic!` を使わない。SQLを文字列連結で組み立てない（値は必ずバインド、識別子は必ず引用符処理）。
- 巨大結果対策（`max_rows` で**ストリーム読み取りを打ち切る**、`types::clip()`、BLOBは `Bytes(len)`）を必ず守る。
- 既存のテスト（`cargo test -p safesql-core`）を壊さない。新しい機能には**必ずテスト**を付ける。
- Windows（PowerShell）で動くこと。パス区切り・文字コード（UTF-8）に注意する。
- 日本語のコメント・エラーメッセージを使う（ユーザーは日本語話者）。
- 変更のたびに `cargo fmt` と `cargo clippy -p safesql-core -- -D warnings` を通す。

### 出力の形式
1. **変更ファイルの一覧**（新規/修正）と、各ファイルの要点を1〜2行で。
2. **ファイルの全文**（差分ではなく、コピーして置き換えられる完全な内容。長いファイルは分割して）。
3. 実行したコマンドと**結果**（`cargo test` の出力の要約。実行できない環境の場合は「未実行」と明記し、実行方法を書く）。
4. 受け入れ条件（仕様書の末尾）の**チェックリスト**（○/×と、×の理由）。
5. 気づいた**リスク・未解決事項**。

### 禁止事項
- 結果を要約・省略して「…以下同様」としない（全文を出す）。
- 動作確認していないものを「動作しました」と書かない。
- 依頼範囲外のファイル（特に `ui/`）を黙って変更しない。

---

## フェーズ別の依頼文（1つずつ、本体プロンプトの後に続けて貼る）

### フェーズ1: SQLite ドライバー（最優先）
`docs/specs/01-driver-sqlite.md` に従って SQLite ドライバーを実装してください。共通処理は `drivers/common.rs` に切り出し、後続のドライバーで再利用できる形にしてください。完了条件は `core/tests/sqlite.rs` の `#[ignore]` を外した状態で `cargo test -p safesql-core` が全て通ることです。ただし `catalog_tree_sqlite` は `docs/specs/06-catalog-tree.md` の SQLite 節の実装も必要なので、このフェーズで一緒に実装してください。

### フェーズ2: Excel出力
`docs/specs/08-excel.md` に従って `core/src/excel.rs` の `to_xlsx_bytes` を実装してください。`calamine` を dev-dependency に入れて読み戻しテストを書いてください。

### フェーズ3: SQL補完
`docs/specs/07-completion.md` に従って `core/src/complete.rs` の `complete` を実装してください。受け入れ条件の11ケースを単体テストにしてください。

### フェーズ4: SQL整形
`docs/specs/09-sql-format.md` に従って `core/src/format.rs` の `format_sql` を実装してください。`docs/specs/fixtures/format_cases.json` をゴールデンテストとして読み込んでください。

### フェーズ5: MySQL / MariaDB ドライバー
`docs/specs/03-driver-mysql.md` と `docs/specs/06-catalog-tree.md` の MySQL 節に従って実装してください。接続先が無い環境でもコンパイルとSQLiteテストが通るよう、結合テストは `#[ignore]` ＋環境変数で指定する形にしてください。

### フェーズ6: PostgreSQL ドライバー
`docs/specs/02-driver-postgres.md` と `06` の PostgreSQL 節に従って実装してください。

### フェーズ7: SQL Server ドライバー
`docs/specs/04-driver-mssql.md` と `06` の SQL Server 節に従って実装してください。

### フェーズ8: ODBC ドライバー（Access等）
`docs/specs/05-driver-odbc.md` と `06` の ODBC 節に従って実装してください。Windows 専用なので `cfg(all(feature = "odbc", windows))` で囲み、Linux では `Unsupported` を返すようにしてください。

### フェーズ9: UI側の仕上げと配布
`docs/specs/10-ui-wiring.md` に従って進めてください。このフェーズだけは `ui/` と `src-tauri/` の変更が含まれます。変更は `10` に書かれた項目に限ってください。

---

## 質問が来たとき
GPT が質問してきたら、わからない点は私（Claude）に貼ってください。仕様書の不足や矛盾であれば、仕様書を修正します。
