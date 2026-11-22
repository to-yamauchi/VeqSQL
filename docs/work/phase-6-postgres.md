# フェーズ6: PostgreSQL

## PostgreSQLエスケープ文字列の色分け修正開始（2026-11-21）
- 依頼: 実画面で見つかった `E'...'` 内の誤った構文色分けを修正する。対象は `docs/specs/02-driver-postgres.md` とエディタ表示。
- 完了条件: エスケープ引用符、文字列内のキーワード・コメント記号、文字列外のキーワードを区別し、接続の種類を切り替えた際に画面を更新する。既存DBの表示とエスケープ処理を維持する。
- 変更予定: `ui/app.js`, `ui/tests/ui.test.cjs`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。
- 状態: 一部完了。PostgreSQLの `E'...'` 内の引用符やコメント記号を含む部分を文字列として色分けし、接続先の切替時に再描画する。その他の接続種別は従来の字句規則を維持する。
- 検証: `node --test ui/tests/*.test.cjs` 144件成功。`build-worker-preview.ps1` はコア108件成功・4件対象外、UI144件成功、アプリ34件成功・24件対象外、NSISビルド成功。分離Windows実アプリで前回保存したエスケープ文字列の全体が文字列色、文字列外の `AS` がキーワード色になることを確認した。
- 配布: `dist/SafeSQL_0.1.0_x64-postgres-highlight-preview-20261121-setup.exe`、SHA-256 `FB44D27A8E1FCD8045DA45F1C3FB0EE2695EB50769204BB49F48469E5D08F31E`。追加依存なし。
- 未検証・申し送り: 接続先を切り替える操作の実画面、他のPostgreSQL特殊構文の色分け、インストーラーによる実行・別PCは未検証。今回の色分け確認はDB接続なしの画面表示で、SQL実行は前回の専用DB試験で確認。
- 変更: `ui/app.js`, `ui/tests/ui.test.cjs`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`、上記試用インストーラー。

## PostgreSQLエスケープ文字列の実画面確認開始（2026-11-21）
- 依頼: `docs/specs/02-driver-postgres.md` とSQL実行仕様に従い、前回修正した `E'...'` の画面側解析をWindows実アプリと専用PostgreSQLで確認する。
- 完了条件: 文字列内のセミコロン・疑似パラメータが文や入力項目と誤認されず、カーソル位置実行と結果を確認する。専用DBと独立したアプリ設定を使用する。
- 変更予定: 専用アプリ設定、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。独立したアプリ識別子と専用PostgreSQL 15.15コンテナーを使用し、Windowsの実アプリから接続テスト・接続を確認した。専用DBはローカルループバックのみで一時的にtrust認証とし、試験後にコンテナーを識別して停止・削除した。
- 実画面検証: `SELECT E'escaped\'; :hidden; ORDER BY id' AS sample; SELECT 42 AS second;` で、カーソル位置の1文実行は入力ダイアログなしで1結果を返し、`escaped'; :hidden; ORDER BY id` の値を確認。すべて実行では2結果となり、2つ目の `42` を確認した。
- 未検証・申し送り: 今回は1文選択・複数文実行と値表示を確認した。実パラメータ入力、比較実行時の並べ替え選択、停止、インストーラー経由、別PCは未検証。エスケープ文字列内の構文色分けが画面上で通常文字列と異なる表示となる点も別途確認が必要。追加依存なし。専用アプリ設定とWebViewのデータは残存。
- 変更: `src-tauri/tauri.postgres-ui-escape-20261121.conf.json`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コードとインストーラーの変更なし。

## 作業開始: エスケープ文字列の画面側解析（2026-11-21）
- 依頼内容: PostgreSQL の通常実行・比較に使う画面側の SQL 解析を、`docs/specs/` の SQL 実行・パラメータと比較仕様に沿って修正する。
- 完了条件: `E'...'` 内のエスケープされた引用符、セミコロン、疑似パラメータ、ORDER BY を文字列外と誤認しないことを回帰テストで確認し、既存 DB の解析を維持する。
- 変更予定: `ui/app.js`, `ui/tests/ui.test.cjs`, 必要な比較テスト、本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。
- 作業ログ: 修正前の再現試験は `:hidden` を誤認して失敗。PostgreSQL の明示的 `E'...'` をバックスラッシュと引用符を考慮してマスクするよう修正し、同じ試験と UI 全体143件が成功。通常文字列や他 DB の解析は従来どおり。今回の画面側修正の Windows 実画面・実DBは未確認。
- 状態: 一部完了。変更は `ui/app.js`, `ui/tests/ui.test.cjs`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。対象仕様は `docs/specs/02-driver-postgres.md` と `docs/specs/12-comparison-evidence.md`。追加依存なし。
- 検証: `node --test --test-name-pattern 'PostgreSQLのE文字列内' ui/tests/ui.test.cjs` 1件成功、`node --test ui/tests/*.test.cjs` 143件成功。`build-worker-preview.ps1` はコア108件成功・4件対象外、UI 143件成功、アプリ34件成功・24件対象外、NSISビルド成功。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-postgres-ui-escape-preview-20261121-setup.exe`、SHA-256 `81D4464A86A06A3F792CC5A477E09A50AFEE4282B38E5BDFB546841CB6EBD2A3`。今回の実画面・実DB・インストール操作・別PCは未検証。既存の各 DB の未検証項目と正式対応の残件は継続する。

## PostgreSQLの明示的エスケープ文字列の対応開始（2026-11-21）
- 依頼: `docs/specs/02-driver-postgres.md` のSQL実行で、文字列境界の安全性を維持しつつ、前回安全側に拒否した明示的な `E'...'` 文字列を扱う。
- 完了条件: 実DBで通常・読み取り専用の `E'...'` と複数文を実行し、文字列内の区切りとパラメータを誤認しない。設定次第で意味が変わる通常文字列は引き続き拒否する。
- 変更予定: `core/src/sqlutil.rs`、`core/tests/postgres.rs`、必要な単体テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。PostgreSQLの明示的な `E'...'` / `e'...'` をエスケープ文字列として解釈し、設定次第で曖昧になる通常文字列の実行前拒否は維持する。文字列内のセミコロンや `:名前` は文・パラメータとして扱わない。
- 検証: 修正前の対象単体1件失敗、修正後PostgreSQL関連単体4件成功。専用PostgreSQL 15.15の実DB対象1件で通常・読み取り専用の複数文、文字列内の疑似パラメータと外側の実パラメータ、曖昧な通常文字列の拒否を確認。専用コンテナー削除済み。
- 試行と失敗: パラメータ追加後の最初の実DB再試験はSQL開始前のSSLRequest応答異常で接続失敗。専用コンテナー削除とポート解放を確認し、再試験は成功。初回接続失敗の原因は未確定。
- 回帰・配布: `build-worker-preview.ps1` のコア108件成功・4件対象外、UI・アプリ自動試験とNSISビルド成功（環境依存試験は対象外）。試用版 `dist/SafeSQL_0.1.0_x64-postgres-escape-strings-preview-20261121-setup.exe`、SHA-256 `7AA0D209A45EC60B305AF72584E75569F6759482C62E265E36829B097C66C7D4`。追加依存なし。
- 制限: 他のPostgreSQL設定・バージョン、実画面、インストール・別PCは未検証。曖昧な通常文字列は引き続きドル引用などへの書換えが必要。任意の関数の副作用は網羅的に判定しない。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs` の試験、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記試用インストーラー。

## PostgreSQL文字列解釈差とSQL実行の安全性確認開始（2026-11-21）
- 依頼: `docs/specs/02-driver-postgres.md` の通常実行・読み取り専用接続における文分割とパラメータ認識が、バックスラッシュ解釈差でずれないようにする。
- 完了条件: 異なる文字列解釈で文・パラメータを誤認するSQLは実行前に理由を表示し、通常の文字列やコメント・別DBを維持する。専用PostgreSQLと回帰試験で確認する。
- 変更予定: `core/src/conn.rs`、`core/tests/postgres.rs`、日英メッセージ・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。PostgreSQLの文分割前に、バックスラッシュをエスケープとして扱う場合と扱わない場合の字句解釈を比較し、異なるSQLを実行前に日英で拒否する。通常接続・読み取り専用接続の両方が対象。ドル引用への書換えを案内する。
- 判断・制限: 安全側の判定のため、実際には解釈が確定する `E'...'` なども拒否される場合がある。文字列の意味を変えないよう利用者がドル引用などへ書き換える必要がある。今回の検査はすべてのSQLや任意関数の副作用を保証するものではない。
- 検証: 修正前のドライバー未呼出し単体試験1件は失敗、修正後1件成功。日英翻訳11件成功。専用PostgreSQL 15.15の実DB試験1件で通常・読み取り専用接続の拒否、曖昧SQL後のUPDATE不実行、ドル引用の実行とシーケンス値を確認。専用コンテナー削除済み。
- 回帰・配布: `build-worker-preview.ps1` のコア・UI・アプリ自動試験とNSISビルド成功（環境依存試験は対象外）。試用版 `dist/SafeSQL_0.1.0_x64-postgres-string-safety-preview-20261121-setup.exe`、SHA-256 `825B51AA6EBFC9EE4C7C8C3190C4700B5683F2E8851FE97CEBA24391BBA6AA29`。実画面・インストール・別PC、他のPostgreSQL設定は未検証。追加依存なし。
- 変更: `core/src/conn.rs`、`core/tests/postgres.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、上記試用インストーラー。

## 現行コードの専用PostgreSQL回帰開始（2026-11-21）
- 依頼: `docs/specs/02-driver-postgres.md` と `06-catalog-tree.md` の実DB試験を現行コードで再実行する。
- 完了条件: 専用一時DBで既存の接続・型・トランザクション・ツリー等の試験を実施し、件数と未検証事項を記録。業務DBは使わず専用環境を後片付けする。
- 変更予定: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、不具合発見時のみ必要な製品コードと試験。

### 結果（2026-11-21）
- 状態: 一部完了。ローカル限定の専用PostgreSQL 15.15コンテナーで接続・型・複合主キー・ツリー・読取専用・トランザクション・デッドロック等を再確認し、専用コンテナーを削除した。
- テスト: `cargo test -p safesql-core --all-features --locked --offline --test postgres -- --ignored --test-threads=1` は16件成功、失敗0、対象外0。パスワードは一時生成し、記録していない。
- 未検証: この回のWindows実画面、TLS、他バージョン、別PC、インストーラーおよびPostgreSQLを取込元とする複数DB結合。製品コード変更・追加依存・インストーラー更新なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。申し送り: 未対応の複数DB取込と実画面・配布経路の確認を続ける。

## デッドロック後の状態確認開始（2026-11-20）
- 依頼: 実DBで競合時のトランザクション状態を確認する。
- 完了条件: 専用PostgreSQLでデッドロックを発生させ、両接続の状態とロールバックを確認する。
- 変更予定: `core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## PostgreSQL生成DDLの実DB検証（2026-11-20）
- 状態: 一部完了。専用PostgreSQL 15で、画面生成DDLにより二重引用符・セミコロンを含む主キー列を作成。列名と主キーが再取得でき、列名内の削除文が別表に作用しないことを確認した。
- 検証: `cargo test -p safesql-core --all-features --locked --offline --test postgres -- --ignored --test-threads=1` は13件成功・0件失敗。コア全ターゲットClippy成功。専用サーバーは停止しサービス登録を削除した。
- 失敗と改善: 初回は試験サービスの起動コマンドがスペースを含む実行パスを正しく扱えず失敗。パスを修正して再起動し、実DB試験が成功した。
- 未検証・申し送り: 実画面、他バージョン、TLS、別PCは未確認。Node.jsが試験時に必要。通常全件テスト・本体ビルドは今回未実行。
- 変更: `core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・追加ライブラリなし。

## デッドロック後の状態確認（2026-11-20）
- 状態: 実DBの競合試験を確認。専用PostgreSQL 15で二つの接続を競合させ、片方のSQLが失敗した後も両方のTxがロールバックまで残り、その後終了することを確認した。
- 実DB試験: 追加した競合試験を含むPostgreSQL結合テスト12件成功。既存の一時クラスタは必要なディレクトリが欠けて起動できず、新規クラスタも当初はサービス経由で起動失敗した。コマンドを `cmd.exe /d /c` で実行し標準出力・エラーをファイルにリダイレクトしたところ起動できた。専用サービスは停止し登録を削除した。
- 自動検証: コアの通常テスト79件成功・44件ignore、Clippyと整形検査成功。PostgreSQL実DBテスト12件は別途実行。
- 申し送り: 新規クラスタ `D:\SafeSQL-pg-deadlock-20261120` と起動ログは残存。Windows画面、別PCも未検証。サービス直接起動が失敗した根本原因は未特定。
- 変更: `core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存追加なし。

## 手動SQLのトランザクション状態同期開始（2026-11-19）
- 対象: SQL文によるBEGIN・COMMIT・ROLLBACKおよびエラー後に、画面上の未コミット状態が実DBと一致しない問題。
- 完了条件: 同じ物理接続のPostgreSQLプロトコル応答から状態を取得し、SQLの成功・失敗、セーブポイント、エラー中、行数上限後、ツールバー操作を専用実DBで確認する。
- 判断: SQLx 0.8.6が保持するサーバー応答の状態を、安全な公開メソッドとして取り出す最小変更を同梱し、アプリ独自のunsafeは追加しない。ライセンスと変更箇所を記録する。
- 変更予定: `vendor/sqlx-postgres/`、`Cargo.toml`、`Cargo.lock`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`core/src/drivers/postgres.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 手動SQLのトランザクション状態同期（2026-11-19）
- 状態: 一部完了。PostgreSQLの `ReadyForQuery` に含まれる同一接続の実状態を使い、手動BEGIN・COMMIT・ROLLBACK、セーブポイント、エラー中もSessionの状態に同期する。エラー中もロールバックまでトランザクションが残るものとして扱う。
- 行数上限: 上限を超えた結果は残りを読み続けず、状態未確認として警告し、後続SQLを停止する。次の操作で状態を再取得するため、一時的に未コミット確認が表示される場合がある。
- 実DB検証: 専用PostgreSQL 15で手動Tx、エラー後・セーブポイント、上限打ち切り後、ツールバー用の開始・ロールバックを含む11件成功。専用サーバーは停止し登録を削除。
- 検証: コア全機能テスト78件成功・41件ignore（PostgreSQL実DB11件は別途実行）、Tauri通常14件成功・5件ignore、UI46件、両方の全ターゲットClippy、整形検査、Tauriデバッグビルド成功。同梱SQLxから上流由来の非推奨・未使用コードの警告3件が出る。
- 未検証・申し送り: Windows画面のTx表示・終了確認、PostgreSQLの他バージョンやTLS、SQLite・MySQLの直接SQL状態同期、別PC・配布版は未完了。行数上限後の状態未確認は明示的な制約。
- 追加依存: 新規クレートなし。既存の `sqlx-postgres 0.8.6` を同梱し、安全な状態取得メソッドを追加。上流のMIT/Apache-2.0ライセンスと変更内容を同梱した。独自のunsafe追加なし。
- 変更: `vendor/sqlx-postgres/`、`Cargo.toml`、`Cargo.lock`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`core/src/drivers/postgres.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 読み取り専用EXPLAINの更新文対策開始（2026-11-19）
- 対象: 読み取り専用接続で実行される `EXPLAIN ANALYZE` 内の更新文。
- 完了条件: 更新を実行する可能性のある説明文を拒否し、安全なSELECTの説明を維持する。PostgreSQL実DBと共通判定のテストで確認する。
- 変更予定: `core/src/sqlutil.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 読み取り専用EXPLAINの更新文対策（2026-11-19）
- 状態: 一部完了。読み取り専用のSQL判定で、`EXPLAIN` 内の更新文と内容を判定できない準備済み文の実行を拒否する。通常のSELECTを対象とした `EXPLAIN ANALYZE` は許可する。
- 検証: PostgreSQL 15の専用DBで、通常接続の `EXPLAIN ANALYZE UPDATE` が実際に値を更新すること、読み取り専用Sessionは同文をアプリ側で拒否して値を保持すること、SELECTの実行計画は取得できることを確認。専用サーバーは停止し、サービス登録を削除した。
- `cargo test -p safesql-core --all-features --offline --quiet`: 78件成功・40件ignore（PostgreSQL実DB試験は別途1件成功）。全ターゲットClippy、整形検査、Tauriデバッグビルド成功。
- 未検証・申し送り: Windows画面からの実行、他DBの実DBでの同操作は未実施。SQL構文だけでは副作用を持つユーザー定義関数などを網羅的に判定できないため、DB側の読み取り専用権限も必要。SQLで直接開始したTxの状態同期、配布版、別PCは引き続き未完了。
- 変更: `core/src/sqlutil.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## SQL Server構文修正後の回帰確認（2026-11-19）
- SQL Server専用の文分割・パラメータ解析を追加した後、PostgreSQL 15の専用DBで `cargo test -p safesql-core --features postgres --test postgres -- --ignored --test-threads=1` を実行し、9件成功・0件失敗。
- テスト用サーバーは停止しサービス登録を削除。一時クラスタは残存。製品コード・依存追加なし。Windows画面での確認は未実施。

## PostgreSQL演算子・コメント解析の改善開始（2026-11-19）
- 依頼内容: `docs/specs/02-driver-postgres.md` および共通仕様に基づき、PostgreSQLの `#` 系演算子とネストしたブロックコメントを正しく解析する。
- 完了条件: 文分割、パラメータ、読み取り専用判定、危険SQL警告、UIの文選択がDB種別に応じて正しく動作し、他DBの既存動作を維持する。単体・UI・実DBテストを行う。
- 変更予定: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/src/drivers/postgres.rs`、`core/tests/postgres.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 依頼内容・完了条件
`docs/specs/02-driver-postgres.md` と `06-catalog-tree.md` に従いPostgreSQLドライバーとツリーを実装する。feature単位のコンパイル、既存テスト、実DBでの型・トランザクション・読取専用・補完用スキーマの検証が完了条件。

## 変更予定ファイル
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/`、`core/src/error.rs`、`core/tests/postgres.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。

## 作業ログ・判断
- 2026-11-19: 仕様、既存の公開インターフェース、ツリー階層を確認し、作業を開始。
- 実DBが使えない場合、接続検証を未実行と記録する。実DB検証前は既定featureを変更しない。

## 作業ログ（2026-11-19）
- `postgres` featureで接続、型付きバインド、結果のストリーム、トランザクション、ツリー、スキーマを実装。エラー後のCOMMITでは中止を検出し、ロールバック後にセッション状態を更新する。
- PostgreSQL 15のローカル専用一時DBで結合テストを実行。NUMERICの小数桁が余分になる不具合を検出し、サーバーが返す桁数を保持するよう修正して再実行した。
- 一時サーバーは停止し、サービス登録を削除した。一時DBディレクトリの再帰削除は実行環境のポリシーで拒否されたため残っている。

## 状態
一部完了。基本の実DBテストは通過したが、全受け入れ条件と型・環境の網羅には追加検証が必要。featureは既定無効。

## テスト結果
- `cargo test -p safesql-core --features postgres --test postgres -- --ignored`: PostgreSQL 15の一時DBで3 passed、0 failed、0 ignored。日付バインド、NUMERIC、型、結果上限、エラー後のCOMMITとROLLBACK、ツリーと読取専用を確認。
- `cargo test -p safesql-core --features 'postgres,mysql'`: 25 passed、0 failed、12 ignored（SQLite 7、MySQL 2、PostgreSQL 3）。
- `cargo check -p safesql-core --no-default-features --features postgres`: 成功。
- `cargo clippy -p safesql-core --features 'postgres,mysql' --all-targets -- -D warnings`: 成功。

## 未実装・既知の問題・動作確認
- PostgreSQL 15以外、TLS構成、各種配列・特殊型、コメント・複数スキーマ・マテリアライズドビュー、権限エラー、大規模スキーマ性能は未検証。バイナリ形式の未対応型は型名を表示する。
- PostgreSQL結合テストは専用DBが必要なため通常はignore。SQLite・MySQLの残件は各記録を参照。
- 一時DBディレクトリ `C:\Users\t-yam\AppData\Local\Temp\safesql-pg-test-20261119` は停止済みで残存。削除コマンドはポリシーに拒否された。

## 変更ファイル・申し送り
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/mod.rs`、`core/src/drivers/postgres.rs`、`core/src/drivers/postgres/catalog.rs`、`core/src/conn.rs`、`core/src/error.rs`、`core/tests/postgres.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。残りの型・環境を検証して既定featureへの組み込みを判断する。

## 追加依存
`sqlx` 0.8.6のPostgreSQL、chrono、decimal、UUID、JSON、TLS機能を有効化。`uuid` 1.29.3、SQLx経由の `bigdecimal` 0.4.11を使用。

## 複数スキーマ・コメントの実DB検証開始（2026-11-19）
- 専用PostgreSQL 15の一時DBを再利用し、別スキーマ、特殊文字を含む識別子、テーブル・列コメント、マテリアライズドビューと補完用スキーマを検証する。変更予定は `core/tests/postgres.rs`、必要なドライバー修正、本記録、引き継ぎ、変更履歴。

## 複数スキーマ・日時の実DB検証結果（2026-11-19）
- 初回のサーバー起動は空白を含む実行ファイルパスの解釈で失敗。短縮パスを使うと、前回の一時クラスタから `pg_notify` が欠けており起動できなかったため、新しい一時クラスタを作成して再試行した。
- `core/tests/postgres.rs` に、別スキーマ、引用符とコロンを含むテーブル名、日本語コメント、マテリアライズドビューと補完用スキーマ、日付・時刻・タイムゾーン型のパラメータあり／なしのテストを追加した。作成したテストスキーマはテスト内で削除した。
- PostgreSQL 15で `cargo test -p safesql-core --features postgres --test postgres -- --ignored --test-threads=1`: 5件成功、0件失敗、0件未実行。`cargo clippy -p safesql-core --features postgres --test postgres -- -D warnings`: 成功。
- 検証サーバーは停止し、サービス登録を削除した。新しい一時クラスタ `C:\Users\t-yam\AppData\Local\Temp\safesql-pg-test-20261119-v2` は残存。TLS、他バージョン、特殊型などは引き続き未検証。製品コード・依存ライブラリの変更なし。

## NUMERIC特殊値の検証開始（2026-11-19）
- PostgreSQLのNUMERIC特殊値について、パラメータあり・なしの両経路で文字列として取得できるか一時DBで検証する。変更予定は `core/tests/postgres.rs`、必要な `core/src/drivers/postgres.rs`、本記録、引き継ぎ、変更履歴。

## NUMERIC特殊値の修正結果（2026-11-19）
- 初回の実DBテストでは、パラメータ付きSQLのバイナリ形式でNUMERICのNaNをBigDecimalに変換できず失敗。PostgreSQL 15が返すバイナリ表現を確認し、NaN・Infinity・-Infinityを文字列として処理するよう修正した。
- PostgreSQL 15で `cargo test -p safesql-core --features postgres --test postgres -- --ignored --test-threads=1`: 6件成功、0件失敗。`cargo test -p safesql-core --all-features`: 49件成功、0件失敗、20件ignore。`cargo clippy -p safesql-core --all-features --all-targets -- -D warnings`: 成功。
- 状態は一部完了。他のPostgreSQLバージョンやTLS環境は未検証。テスト用サーバーは停止しサービス登録を削除、一時データディレクトリは残存。追加依存なし。変更は `core/src/drivers/postgres.rs`、`core/tests/postgres.rs`、本記録、引き継ぎ、変更履歴。

## ドル引用の調査と対応（2026-11-19）
- `docs/specs/02-driver-postgres.md` と共通仕様に基づき、PostgreSQLのドル引用内のセミコロンや `:name` が文分割・パラメータ解析で誤認される問題を修正した。PostgreSQL接続に限定し、UI、Session、読み取り専用判定と危険SQL警告に反映。他DBの動作は維持した。
- PostgreSQL 15の実DBテストは7件成功。関数定義と後続のパラメータ付きSELECTを検証した。コア全機能テストは50件成功・21件ignore、UIテストは7件成功。Rust整形チェック、Clippy、Tauriコンパイルはいずれも成功。
- 一時DBの初回起動はポートがWindowsの予約範囲で失敗。別ポートで起動してテスト後に停止・登録削除した。一時クラスタは残存。
- `cargo tauri build --bundles nsis` は成功し、`dist/SafeSQL_0.1.0_x64-release-setup.exe` にコピーしてSHA-256一致を確認。別PCへのインストールとTauri実機でのドル引用操作は未検証。
- 変更は `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/tests/postgres.rs`、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## PostgreSQL演算子・コメント解析の結果（2026-11-19）
- 状態: 一部完了。PostgreSQLの `#` 演算子、配列内のパラメータ、ネストしたブロックコメントをUIとコアで扱い、文頭のコメントが結果セット判定に影響しないようドライバーも修正。読み取り専用判定と危険SQL警告でも再マスクによる誤認を防止した。
- PostgreSQL 15の実DBテスト: 8件成功・0件失敗。UIテスト: 8件成功。全機能コアテスト: 51件成功・22件ignore（PostgreSQL 8件は別途実行）。Rust整形チェックとClippyは成功。
- 途中のリリースビルドは、ドライバー側の追加修正を見つけたため意図的に中断し、最新版の `cargo tauri build --bundles nsis` は成功。`dist/SafeSQL_0.1.0_x64-release-setup.exe` にコピーしてSHA-256一致を確認した。別PCへのインストールは未実施。一時DBは停止・登録削除済みで、一時クラスタは残存。
- 先行作業の記録の一部が文字化けしていたため復元。Tauri実機での操作、他のPostgreSQLバージョンは未検証。追加依存なし。
# 共通整形試験変更後のPostgreSQL実DB検証開始（2026-11-19）
- 対象: MySQLの一時テーブル制約に対応した共通整形試験とPostgreSQL既存機能。
- 完了条件: 専用PostgreSQL 15の一時クラスタで整形前後の結果および関連する実DBテストを実行し、失敗時は原因を記録して修正する。
- 変更予定: 必要に応じて `core/tests/common/format_cases.rs` とPostgreSQLドライバー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 共通整形試験変更後のPostgreSQL実DB検証（2026-11-19）
- 状態: 一部完了。専用PostgreSQL 15クラスタに一時DBを作成し、変更後の入れ子SELECTを含む整形前後の結果一致、ドル引用、パラメータ、カタログ、数値・日時、トランザクションの既存統合テスト9件が成功した。
- 検証: `cargo test -p safesql-core --all-features --test postgres --offline -- --ignored --test-threads=1` は9件成功・0件失敗。ローカル限定の一時クラスタはTLSなしで実施し、テストDBを削除後に一時サーバーを停止・登録削除。既存のPostgreSQL Windowsサービスは稼働中のまま。
- 未検証・申し送り: TLS・他バージョン・画面の整形操作、および手動SQLによるTx状態同期は未確認または未対応。製品コード・依存ライブラリの追加なし。
- 変更: 本記録、`docs/work/phase-4-format.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

# PostgreSQL生成DDLの実DB検証開始（2026-11-20）
- 依頼: `docs/specs/00-overview.md` の識別子引用規則に従い、画面で生成したDDLを専用PostgreSQL実DBで確認する。
- 完了条件: 特殊文字を含む主キー列が作成され、列名内のSQLで別表が変更されないことを確認する。実画面は別途扱う。
- 変更予定: `core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## PostgreSQL 15.15 実DB全回帰（2026-11-21）

- 状態: 一部完了。既存の PostgreSQL 15.15 イメージから作ったループバック専用の一時検証DBで、全機能ビルドの実DB統合テスト20件が成功。接続、型、パラメータ、ツリー、複合主キー、生成DDL、整形、トランザクション、デッドロック、結果上限、停止後の復旧などを含む。
- `cargo test -p safesql-core --all-features --locked --offline --test postgres -- --ignored --test-threads=1`: 20件成功・失敗0。専用コンテナーは試験後に削除を確認。他のコンテナーは変更していない。追加依存なし。
- 本試験には試験用ビルドの比較・複数DB結合のテストも含まれ、配布候補では両機能を制限している。RC3のWindows実画面・製品版インストーラー・別PCは未検証。Windowsセッションは切断中。

