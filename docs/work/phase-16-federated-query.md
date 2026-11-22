> **要約（2026-11-22整理時点）**
>
> - 複数DBのデータを一時SQLiteへ取り込みJOINする実装と性能・安全上限の履歴。
> - 直接INSERT／UPDATE／DELETEと接続名・DB／スキーマ修飾は [direct-federated-dml.md](direct-federated-dml.md) を参照。
> - 全7DBの過去の試験は [oracle-managed-and-all-db.md](oracle-managed-and-all-db.md)。分散Txは未対応で、反映先と参照時点の制約を維持する。
> - 以下の詳細本文は変更せず保持しています。

# Phase 16: 複数DBのSELECT結合

2026-11-21: 接続先の指定形式について、ユーザーが `接続名.テーブル名` を選択。空白や日本語を含む場合は `"営業DB".users` のようにSQLiteの識別子として引用する。既存の実装と一致する。実画面やOracle取込の検証状況は変更なし。

### 2026-11-21 取込停止の緊急終了（試作）

作業開始（2026-11-21）: PostgreSQL NUMERICの有限値を精度を失わず一時SQLiteへ取り込み、文字列としての比較・演算に注意を表示する。専用DBで境界値・NULL・非有限値・Excel出力を確認する。予定: `core/src/drivers/postgres.rs`、`core/src/federated.rs`、`core/tests/postgres.rs`、`ui/i18n.js`、作業記録と引継ぎ。

作業結果（2026-11-21）: 一部完了。PostgreSQLの有限NUMERICを桁数と小数部を保った文字列として一時SQLiteへ取り込み、SQLiteでの比較・並び順・演算が元DBと異なる可能性を日英で警告する。NaN等の非有限値は拒否する。
- 検証: 専用PostgreSQL 15.15とSQLiteの結合で38桁のNUMERIC、NULL、非有限値の拒否、結果不明後のロールバック、Excelに保存した値と警告の読み戻しを確認。PostgreSQL回帰17件成功、最終の値・警告読み戻し追加後の対象試験1件成功。日英UI自動テスト9件と全機能Clippy成功。専用コンテナー削除済み。
- 制限: NUMERICはSQLite上の文字列であり、数値としての比較・並び順・演算の正確さは保証しない。TIMESTAMPTZ、配列等は未対応。PostgreSQL取込中のDB側停止、Windows実画面、Excelの画面操作、他DB、インストーラー・別PCは未検証。インストーラー更新なし、追加依存なし。
- 変更: `core/src/drivers/postgres.rs`、`core/src/federated.rs`、`core/tests/postgres.rs`、`ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 前回失敗した全機能Clippyを解消する。既存公開APIを維持し、ODBCプロトコルと結合の動作を変えずに静的検査・回帰試験を行う。予定: `core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/federated.rs`、本記録と引継ぎ。

作業結果（2026-11-21）: 一部完了。ODBCワーカーの同等なエラー伝播・フィールド分割に修正し、試験モジュールの位置とOracle試験コードの不要な複製を整理した。公開API互換性を守るため結合APIの引数数警告2件は理由を付けて `expect` とし、テストは無効化していない。
- 検証: `cargo clippy -p safesql-core --all-features --all-targets --locked --offline -- -D warnings` 成功。依存のSQLxには非推奨・未使用の警告3件が残る。コア単体101件成功・4件環境依存で対象外。`core/tests/odbc_worker_release_probe.ps1` は製品候補ワーカーでAccessの大量結果1件とTauri境界3件成功。
- 失敗と改善: 初回のClippy再実行ではOracle試験コードの不要な複製3件が追加で検出され、修正後に成功した。実画面、Oracle実DB、インストーラー・別PCは今回未実行。追加依存・インストーラー更新なし。
- 変更: `core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_driver.rs`、`core/src/federated.rs`、`core/tests/oracle_ui_fixture.rs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: PostgreSQL接続の表を同じ物理接続から一時SQLiteへ取り込む。NULL・整数・有限浮動小数・文字列・日時・バイナリを保持し、精度を保証できない型は明示的に拒否する。専用PostgreSQLとSQLiteで未コミット変更を含む結合、制限、識別子、失敗時状態を検証する。予定: `core/src/drivers/postgres.rs`、`core/src/conn.rs`、`core/tests/postgres.rs`、本記録と引継ぎ。

作業結果（2026-11-21）: 一部実装。PostgreSQLの既存物理接続から対応型の行を順次読み、一時SQLiteへバインドして結合する。表名は引用し、未コミット変更を参照できる。途中中断で受信を終えていない場合はTx状態を不明とする。専用PostgreSQL 15.15とSQLiteで、特殊表名、未コミット更新、NULL、日本語、バイナリ内容、マイクロ秒日時、上限超過・ロールバック、NUMERICの明示拒否を検証した。
- テスト: PostgreSQL実DB `cargo test -p safesql-core --all-features --locked --offline --test postgres -- --ignored --test-threads=1` は17件成功、失敗0。コア単体は101件成功・4件環境依存で対象外、SQLiteは37件成功・1件Node.js環境依存で対象外。PostgreSQL単独機能の `cargo check` は成功。専用コンテナー削除済み。
- 静的検査: `cargo clippy -p safesql-core --all-features --all-targets --locked --offline -- -D warnings` は既存の試作ODBC・結合APIに関する6件の警告で失敗。警告を抑制せず、後続作業で解消が必要。
- 制限: NUMERIC、タイムゾーン付き日時、配列など未対応型は精度や意味を変えずに拒否。DBの照合規則はSQLiteで完全には再現しない。PostgreSQLの取込実行中はDB側キャンセル未対応で、現在の呼び出しの終了待ちとなる。実画面、Excel、通信断、他DB、インストーラー・別PCは未検証。製品インストーラーは未更新。追加依存なし。
- 変更: `core/src/drivers/postgres.rs`、`core/src/conn.rs`、`core/src/federated.rs`、`core/tests/postgres.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 前回の文字化けした記録を復元し、試験用フックを含まない製品候補ワーカーでAccessの接続・結合・停止を再検証する。変更予定: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`、必要な修正箇所。完了条件: 試験結果と製品未検証範囲を区別して記録する。

作業結果（2026-11-21）: 前回追加分の日本語記録を復元し、古い「画面未接続」のコード内説明を現在の実装に更新。試験用フックが含まれない製品候補ワーカーで、専用Accessの大量結果1件と、Tauri境界の接続・同一トランザクションの結合・取込中停止の3件が成功。製品候補構成の通常自動テストは30件成功・16件環境依存等で対象外。追加依存なし。Windows実画面・強制終了の製品ワーカー実測・Oracle結合・通信断・別PC・インストーラーは未検証。インストーラーは今回未更新。変更ファイル: `core/src/federated.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 状態: 一部実装。試作ODBCワーカー使用時、停止要求後に現在取込中の接続名を確認し、その接続だけを強制終了できる。実行IDと取込世代が変わった場合は拒否し、対象接続とトランザクションの状態を不明として扱う。
- 検証: 画面ロジック13件成功、通常構成のコンパイル成功。専用AccessとSQLiteのTauri境界試験で、誤った接続・世代の拒否、対象の強制終了、対象接続の状態不明を確認。Access取込2件と既存の停止・切断試験も成功。
- 失敗と改善: 試験コードの未導入ライブラリ参照を既存の待機方法に修正。停止遅延設定が既存試験に波及したため対象試験のみに限定。取込開始前の停止による試験失敗は取込開始を待つよう修正。再実行は成功。
- 未検証: Windows実画面、通常製品構成での強制終了、Oracle結合、通信断、別PCとインストーラー。試験用一時ディレクトリにAccessロックファイルが残存。インストーラー未更新。正式対応完了とはしない。
- 変更: core/src/federated.rs、src-tauri/src/main.rs、ui/app.js、ui/index.html、ui/tests/cancellation.test.cjs、core/tests/odbc_worker_prototype_probe.ps1、作業記録と引継ぎ。追加依存なし。

状態: 一部実装。SQLite・Access・PostgreSQLの対応型を専用DBで検証済み。実画面、Oracle結合、通信断、インストーラー経由は未検証。

依頼: `"接続名".テーブル名` 形式で異なるDBを指定し、各DBからデータを取得してアプリ内部のSQLiteに取り込み、必要なインデックスを作成してSQLiteのSQLとしてJOIN検索する。

完了条件: 専用DB間の結合でNULL、日本語、日時、高精度数値、識別子、取得制限、失敗時の後続処理中止、停止と一時データの削除を確認する。結果とExcel出力の一致も確認する。

変更予定: SQL解析・実行コア、Tauriコマンド境界、実行UI、検証テスト。

判断・要確認: データ取り込み後にSQLiteで検索するため、異なるDBをまたぐ時点の完全な整合性は保証できない。SQLの構文解析と識別子の安全な引用、型精度、容量制限、インデックス生成、アクセス先の権限・停止要求が必要。既存の単一DB実行を変えずに専用実行経路を設ける。実装は未着手。

2026-11-20 調査: 通常の `QueryResult` は100,000文字を超えるセルを切り詰め、バイナリを長さだけに変換する。これをJOIN用データとして利用すると誤った検索結果になるため再利用できない。JOIN用の値を損なわずに受け渡す専用の取得経路が必要。高精度数値のSQLite側の比較・演算も精度損失を避ける必要がある。データ取得に上限を設ける場合は、切り詰めた集合を完全な結果として実行せず中止する。実装・実DB検証は未実施。

作業開始（2026-11-20）: 結合用の値型と一時SQLite領域を用意し、接続名・表名・列名の引用、元データの損失防止、全体容量・行数上限の超過時に不完全なデータを公開しないことを検証する。SQL解析、各DBからの値取得、画面統合、高精度数値のSQLite演算は別途必要で、未実装を完了扱いしない。変更予定: `core/src/federated.rs`、`core/src/lib.rs`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 結合用一時SQLiteの取込基盤（2026-11-20）
- 状態: 一部実装。接続名ごとに一時SQLiteスキーマを作り、行を値バインドで取り込む。文字列とバイナリを切り詰めず、大きな整数と高精度小数の元文字列を保存する。取込後に指定列の一時インデックスを作成できる。未完了の表、上限超過や処理失敗がある場合は接続を次工程に渡さない。
- 制限: 容量上限は値の概算で、SQLite本体・インデックスの実メモリ総量ではない。小数は文字列として保持するだけで、SQLite標準の比較や演算の精度は保証できない。SQL解析、結合列の自動判定・インデックス生成、実DBからの取込、キャンセル、結果表示とExcel連携は未実装。製品画面からはまだ利用できず、正式機能ではない。
- 変更: `core/src/federated.rs`、`core/src/lib.rs`、`ui/app.js`（既存のタブ保存エラー文言の文字化けを修正）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存追加なし。実DB・実画面での複数DB結合は未実施。
- 検証: 一時SQLiteで2つの接続名に相当するスキーマを作り、引用符を含む接続名のJOIN、10万文字超の日本語、バイナリ、NULL、2^53超の整数、桁数の多い小数文字列、一時インデックスを確認。行数・容量超過、未完了表、接続名重複、不正なインデックス列では次工程に渡らない。`cargo test -p safesql-core --all-features --locked --offline` は125件成功・82件対象外・失敗0、UI106件成功、Clippy成功（依存側警告あり）。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-federated-foundation-preview-20261120-setup.exe`。NSISビルド成功、SHA-256 `7C1025EFC25791A3666BD564414F3143CC0D8E353D8992EADEE74465F5D32DEE`。複数DB結合は画面から利用できず、インストール操作・別PCは未検証。

作業開始（2026-11-20）: SQLite構文の解析基盤を追加し、引用符付き識別子と副問い合わせを含むSQLから接続名・表名を取得する。解析だけでは安全な実行の保証にならないため、実DB取込や実行経路への接続は行わない。変更予定: `core/Cargo.toml`、ロックファイル、`core/src/federated.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQL参照先の解析基盤（2026-11-20）
- 状態: 一部実装。SQLite方言で単一クエリを解析し、`接続名.表名` の参照を副問い合わせも含めて収集する。コメント・文字列の内容は表として扱わない。無修飾名や複数文は拒否する。
- 制限: これは参照の発見だけであり、読み取り専用性やSQLの実行可能性の検証ではない。CTE参照、結合列の自動判定、取得、実行、停止、画面、Excelは未接続。実DBと実画面の結合は未検証。小数の比較・演算の精度も未解決。
- 検証: 新規2テスト成功。コア全機能テスト成功（127件成功、82件対象外）、Tauriの `cargo check --locked --offline` 成功。全体 `cargo fmt --check` は既存の `workspace.rs` などの未整形で失敗し、今回の `federated.rs` は個別に整形した。実機テストとインストーラー更新は未実施。
- 依存: `sqlparser 0.64.0`（Apache-2.0）とその推移依存を追加。Tauri側ロックファイルはオフラインで再生成しているため、パッケージ更新の影響を製品ビルド・実機検証時に確認する。

作業開始（2026-11-20）: 既存セッションのトランザクションを保ったまま、SQLiteの表を省略せず一時領域へ行単位で取り込む経路を追加する。中断・取得失敗・上限超過時には不完全な結果を使わせない。他DBは未対応の旨を返す。予定ファイル: `core/src/drivers/mod.rs`、`core/src/drivers/sqlite.rs`、`core/src/conn.rs`、`core/src/federated.rs`、テスト、進捗記録。

## SQLiteセッションからの取込（2026-11-20）
- 状態: 基盤の一部実装。既存のSQLite接続を使い、列を取得して一時領域へ行ごとに取り込む。長い文字列とバイナリを省略せず、取得エラー、停止要求、上限超過時に一時領域を無効化する。他DBは未対応エラーを返す。
- 自動検証: 独立した2つのメモリ内SQLite接続で、未コミット変更、10万文字超、2^53超の整数、日本語、バイナリ、引用符を含む表名を取り込みJOIN。取込失敗・行数超過・開始前の停止で不完全な結果を拒否し、停止解除後の再実行も確認。コア全機能テスト129件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。依存追加なし。
- 限界: 途中停止の実機確認、ファイルDB・他種DBの組合せ、画面操作は未実施。結合SQLの実行制御、結合列の判定・インデックス自動生成、結果画面・Excel、数値精度対策は未完成。インストーラー更新は未実施。製品からは利用できない。
- 変更: `core/src/drivers/mod.rs`、`core/src/drivers/sqlite.rs`、`core/src/conn.rs`、`core/src/federated.rs`、`core/tests/sqlite.rs`、作業記録と引継ぎ。

作業開始（2026-11-20）: JOINのON句から接続・表・列を特定できる等価条件を抽出し、一時インデックス作成へつなぐ。曖昧な別名・副問い合わせ・複雑な条件は推測しない。専用のSQLiteファイル2つでも元の接続から取込・JOINを検証する。予定ファイル: `core/src/federated.rs`、`core/tests/sqlite.rs`、作業記録。

## JOIN列とファイルDBの検証（2026-11-20）
- 状態: 一部実装。最上位の単純な表参照とJOIN ONの列同士の等値条件からインデックス候補を抽出し、取込済みの一時表にインデックスを作成する。OR、関数、副問い合わせ等は候補として推測しない。追加ライブラリなし。
- 検証: 異なる2つの一時SQLiteファイルを実際に開き、各接続から取込、条件に応じた一時インデックスの存在、JOIN結果を自動テストで確認。別名衝突・副問い合わせ・OR・定数との比較を含む解析テスト成功。関連テスト4件成功、Tauri `cargo check --locked --offline` 成功。Windows実アプリでの確認は未実施。
- 未実装: 実行画面・SQL解析・取込・インデックス・結果表示を連結する処理、他DBの取込、Excel、精度対策、実行中の停止とインストーラー更新。複雑なJOINはインデックス生成の対象外でも結果の保証にはならず、製品機能は未完成。
- 変更: `core/src/federated.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 複数DB結合の取込先世代をTauriと確認画面へ接続し、停止要求後に確認したAccessワーカーだけを強制終了できるようにする。対象変更時は拒否し、終了対象の状態は不明とする。専用Accessで停止競合を検証する。予定: `src-tauri/src/main.rs`、`ui/`、専用試験、本記録と引継ぎ。

作業開始（2026-11-20）: 既存セッションを明示的に渡すコアの統合経路として、接続名解決・表の取込・インデックス・読み取り専用SQLite検索をつなぎ、パラメータと結果上限を既存処理に合わせる。途中失敗・停止・接続名重複を検証する。取込中の停止とUIへの接続は別途検討し、精度や型の意味が未解決のまま製品公開しない。予定: `core/src/federated.rs`、`core/src/drivers/{mod,sqlite}.rs`、`core/tests/sqlite.rs`、進捗記録。

## コア統合経路（2026-11-20）
- 状態: 試験用のコア経路を追加。指定セッションの接続名解決、完全な表の取込、単純なJOIN列へのインデックス生成、読み取り専用の一時SQLiteでのパラメータ付き検索と既存の結果上限を接続した。共通停止フラグを表の取込間と最終検索中に確認する。
- 検証: 2つの専用SQLiteファイルと別接続を用いたJOINとパラメータ、接続不足、開始前の停止を自動テストで確認。コア全機能テスト131件成功、82件対象外、失敗0。Tauriの `cargo check --locked --offline` 成功。ライブラリ追加なし。
- 未確認・制約: 接続名重複の自動テストは未実施。取込中の停止は各セッションのフラグが必要で、共通停止のみでは中断できない。インデックス作成中も停止未確認。現在の一時表は型親和性を保存しないため、元SQLiteの型宣言による比較結果と異なる可能性がある。高精度小数と他DB間の型・照合順序も未解決。画面・他DB・Excel・Windows実アプリは未接続／未検証。インストーラー更新は未実施。
- 変更: `core/src/federated.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 結合処理の共通停止要求を元SQLiteでの取込中・一時SQLiteのインデックス作成中にも伝える。元接続に残る停止設定を防ぎ、停止後の接続再利用と未コミットTx維持を専用SQLiteで検証する。予定: `core/src/drivers/{mod,sqlite}.rs`、`core/src/{conn,federated}.rs`、`core/tests/sqlite.rs`、進捗記録。

## 結合処理の停止（2026-11-20）
- 状態: 一部実装。共通停止フラグを元SQLite取込と一時SQLiteでのインデックス作成・検索に伝える。元接続への一時的な登録は処理終了またはfuture破棄時に解除する。追加依存なし。
- 検証: 100万行超のクロス結合ビューの取込を開始後に停止し、未コミットTxが残り、停止フラグが立ったまま元接続で後続SELECTできることを自動テストで確認。5万行の一時表でインデックス作成前に停止要求を立てた場合にSQLiteが中断し、不完全な一時領域を破棄できることを確認。コア全機能テスト133件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。
- 制限: インデックス作成途中の停止、画面操作、通信断、他DBの取込や停止は未検証。実SQLiteファイル・Windows実アプリでの本停止経路は未検証。型親和性、小数、照合順序、画面・Excel統合、インストーラー更新は未完了。
- 変更: `core/src/drivers/mod.rs`、`core/src/drivers/sqlite.rs`、`core/src/conn.rs`、`core/src/federated.rs`、`core/tests/sqlite.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: SQLite元表の型親和性を安全な固定型名に変換して一時表に反映する。元表と取込後の文字列・数値比較を実DBテストで比較する。ビューの式・照合順序・他DBの型は別途検証が必要。予定: `core/src/federated.rs`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、進捗記録。

## SQLite型親和性（2026-11-20）
- 状態: 一部実装。SQLiteの列定義から5種の型親和性を求め、固定型名で一時表を作成する。STRICT表のANYは値を変換しない型として扱う。取得中に列情報が一致しない場合は中止。追加依存なし。
- 根拠: SQLite公式 [型親和性](https://www.sqlite.org/datatype3.html) と [STRICT表](https://www.sqlite.org/stricttables.html)。
- 検証: SQLite接続でTEXT・NUMERIC・REAL・BLOBの元表と取込後の文字列／数値比較を照合し、STRICT ANYの文字列値も確認。優先順位の単体テストも成功。コア全機能テスト135件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。
- 未解決: ビューの式の親和性と照合順序（COLLATE）はまだ保持・検証しておらず、他DBの高精度小数や型の意味も未対応。実アプリ・異種DBの画面、Excel、インストーラー更新は未実施。正式機能として公開できない。
- 変更: `core/src/federated.rs`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: SQLite通常表の組込み照合順序（BINARY、NOCASE、RTRIM）を一時表に反映し、判別・再現できない定義はエラーにする。ビュー・仮想表は照合規則と式の親和性を確実に再現できるまで結合用取込を拒否する。元表の比較結果と一時表を照合する。予定: `core/src/drivers/sqlite/{declarations.rs}`、`core/src/drivers/sqlite.rs`、`core/src/federated.rs`、テストと記録。

## SQLite照合順序（2026-11-20）
- 状態: 一部実装。通常表の列宣言から組込み照合順序を読み取り、一時表の列に設定する。独自照合順序、判読できない表定義、ビュー、仮想表は再現できない理由を返す。ビューへの対応自体は今後の残件。追加依存なし。
- 検証: NOCASEとRTRIMの元表・取込先の比較結果、CHECK式内や文字列内のCOLLATEを列定義と誤認しないこと、ビューの明示的な拒否をSQLite自動テストで確認。停止テストは10万行の通常表を使うよう変更し引き続き成功。コア全機能テスト136件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。
- 未解決: ビュー・仮想表や独自照合順序を含むDB、暗黙のrowid参照の意味、他DBの型と高精度小数、実アプリやExcelへの接続は未対応・未検証。インストーラー更新は未実施。
- 変更: `core/src/drivers/sqlite/declarations.rs`、`core/src/drivers/sqlite.rs`、`core/src/federated.rs`、`core/tests/sqlite.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: SQLite通常表の暗黙rowidを一時表に保持し、rowid別名を実列が覆う場合も扱う。WITHOUT ROWID表は誤った暗黙rowidを生成しないよう未対応エラーとする。型判定の表名照合もSQLiteに合わせる。予定: `core/src/{federated.rs,drivers/sqlite.rs}`、`core/tests/sqlite.rs`、作業記録。

## SQLite rowidの保持（2026-11-20）
- 状態: 一部実装。通常表の使用可能な暗黙rowid別名を選び、元の行IDをバインドして一時表へコピーする。実列が別名を覆う場合も対応。WITHOUT ROWID表は誤った暗黙rowidを提供しないため取込を拒否する。STRICT表の型取得で表名の英字大小文字を区別していた問題も修正。追加依存なし。
- 検証: 負数・欠番のあるrowid、実列rowidと暗黙別名の共存、WITHOUT ROWIDの拒否、大小文字を変えたSTRICT ANY表の参照をSQLite自動テストで確認。コア全機能テスト137件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。
- 未解決: WITHOUT ROWID表、ビュー・仮想表、独自照合順序、他DBの型と高精度小数、画面・Excelの結合、実アプリ検証、インストーラー更新は未対応・未検証。
- 変更: `core/src/federated.rs`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: WITHOUT ROWID表について主キーの列順・照合順序・昇降順を取得し、一時表に同じ形式を再現して取り込む。暗黙rowidを持たないことと複合主キーを実DBテストで検証する。予定: `core/src/{federated.rs,drivers/sqlite.rs}`、`core/tests/sqlite.rs`、進捗記録。

## WITHOUT ROWID表の取込（2026-11-20）
- 状態: 一部実装。主キーの列順、各キーの組込み照合順序と昇降順を取得し、同じWITHOUT ROWID形式の一時表に取り込む。判別できない主キー・独自照合順序はエラーとする。追加依存なし。
- 検証: 複合主キーと、列の既定照合順序と主キーの照合順序が異なるSQLite表を取り込み、元表と同じ値を確認。取込後も暗黙rowidが存在しないことを確認。コア全機能テスト137件成功、82件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。
- 未解決: ビュー・仮想表、独自照合順序、他DBの型・高精度小数、画面・Excel連携、実アプリ検証、インストーラー更新は未対応・未検証。
- 変更: `core/src/federated.rs`、`core/src/drivers/sqlite.rs`、`core/tests/sqlite.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: Accessの既存ODBCセッションから、表示用の切詰めを経由せずに結合用データを行単位で転送する試験経路を実装する。途中欠落や小数の不正確な比較を避けるため、転送上限や未対応型は失敗として扱う。ODBC側キャンセルが未実装のため製品画面には接続しない。専用AccessファイルとSQLiteで自動検証する。予定: `core/src/drivers/odbc{.rs,/query.rs}`、`core/Cargo.toml`、`core/tests/odbc.rs`、進捗記録。

## AccessとSQLiteの結合用取込（2026-11-20）
- 状態: 試験用コア経路を一部実装。既存Access ODBC接続から上限付きバッファと最大2行の転送待ちを使い、一時SQLiteへ型付きで転送する。取得途中のエラー・上限超過は処理を中止し、ODBCのTx状態を不明として扱う。初回ビルドはODBCメタデータ用traitのimport不足で失敗し、追加後に再実行成功。
- 実DB検証: Windows x64、Microsoft Access Driverと専用 `.accdb`、SQLiteの組合せで日本語・NULLのJOIN、同じ接続の未コミット値の取込、行数上限エラー、Tx状態不明、ロールバックを確認。高精度DECIMALは誤った比較を避けるため明示的に未対応とすることを確認。実施後に専用ファイルはテストスクリプトが削除。
- 回帰: 専用Access実DBテスト1件成功。コア全機能テスト137件成功、83件対象外、失敗0。Tauri `cargo check --locked --offline` 成功。新規ライブラリなし、既存tokioのsync機能を有効化。
- 未解決: ODBC呼出し中にDB側へ停止できず、停止要求後もドライバーから戻るまで待つ。高精度小数、文字・バイナリの上限超過、独自照合順序、Oracle、他DBの取込、日時・長文・バイナリの実DB検証、画面・Excel統合は未完成。Windows実アプリ・インストーラー更新・別PCは未実施。製品機能としては公開しない。
- 変更: `core/Cargo.toml`、`core/src/conn.rs`、`core/src/drivers/odbc.rs`、`core/src/drivers/odbc/query.rs`、`core/tests/odbc.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: 専用Accessファイルで10万文字を超えるMEMOとバイナリの結合用取込を検証し、表示向け切詰めが起きないこと、バッファ上限超過を失敗として扱うことを確認する。必要な不具合を修正する。予定: `core/src/drivers/odbc/query.rs`、`core/tests/odbc.rs`、進捗記録。

## Accessの長文・バイナリ実DB検証（2026-11-20）
- 状態: 試験用コア経路を実DB検証。専用 `.accdb` のMEMOに日本語100,001文字を保存し、一時SQLiteから元の全文を読み戻して一致を確認。12,345バイトの全パターンを含むバイナリとNULLも読み戻して一致を確認。
- 上限: 1列の文字列1,000,001文字とバイナリ1,000,001バイトはそれぞれ失敗し、取込途中の一時領域を使えないことを確認。実際の1セル上限は列数に応じても変わる。
- 検証: Windows x64のAccess ODBCを使用した専用Access実DBテスト3件成功・失敗0（JOINと未コミット値も含む）。実施後に専用ファイルはテストスクリプトが削除。実装コードの変更・依存追加なし。前回のコア回帰結果は本記録の前節を参照。
- 未解決: ODBC呼出し中のDB側停止、高精度小数、Oracle、文字コードやバイナリの全形式、画面・Excel統合、実アプリ検証、インストーラー更新は未完了。
- 変更: `core/tests/odbc.rs`、本記録と引継ぎ。

作業開始（2026-11-20）: これまでの変更を含む試用NSISインストーラーを更新し、生成結果とハッシュを記録する。複数DB結合の試作経路は画面未接続であり、製品機能としては利用できない。インストール操作・別PC検証は別に行う。予定: `dist/` と進捗記録。

## 試用インストーラー更新（2026-11-20）
- 状態: 試用版をビルド。`cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-access-staging-preview-20261120-setup.exe`（5,602,167バイト）、SHA-256 `98BD2E4CA33E0F2EEA66BAD171AF1328D196521DA65FB53A960EEAD0BC3C5C31`。
- 検証: 画面自動テスト106件成功・失敗0。インストーラーでのインストール、起動、別PC・クリーン環境は未実施。
- 制限: 複数DB結合の試作は画面未接続。ODBC呼出し中のDB側停止、Oracle実DB・高精度小数、ビュー・Excel統合も未完成。ドライバーの同梱は追加していない。正式対応版ではない。

作業開始（2026-11-20）: 現在の通常版コードを含む試用NSISインストーラーを再生成し、別名で保存してハッシュを記録する。試作ODBCワーカーを同梱しない。インストール・別PC検証は未確認として残す。予定: `dist/`、本記録、引継ぎ。

- 状態: 試用NSIS生成成功。`dist/SafeSQL_0.1.0_x64-disconnect-preview-20261120-setup.exe`、5,611,469バイト、SHA-256 `B7FA7956D505D323F06FC0F152EDD0FA5C8C26F3E5D42DF15A617CA8E1917A93`。通常機能のビルドで、試作ODBCワーカーやドライバーを追加同梱していない。
- 検証: `cargo tauri build --bundles nsis -- --locked --offline` 成功。インストール操作・更新・起動・別PCは未実施。複数DB結合は画面未接続、Access停止は試作のみ、Oracle実DBは未検証で正式対応版ではない。追加依存なし。

作業開始（2026-11-20）: 実行中の文番号とSQL種類を含む通常版の試用NSISを再生成する。試作ワーカーは含めず、インストール・別PC検証の状態を明記する。予定: `dist/`、本記録、引継ぎ。

- 状態: 試用NSIS生成成功。`dist/SafeSQL_0.1.0_x64-progress-preview-20261120-setup.exe`、5,628,141バイト、SHA-256 `94F0EC61ACF3C3B9B4670C4E503AA1D5A926F41070EB8AC93A15FB01297E988D`。試作ワーカーや追加ドライバーは同梱していない。
- 検証: `cargo tauri build --bundles nsis -- --locked --offline` 成功、UI自動試験114件成功。インストール・更新・別PCは未検証。Access停止は試作のみ、Oracle実DBと複数DB結合画面は未完成で正式対応版ではない。
- 変更: 試用インストーラー、本記録と引継ぎ。追加依存なし。

作業開始（2026-11-20）: AccessのYES/NO列を結合用SQLiteへ取り込む際、真が `-1` から `1` に変化して条件やJOIN結果が変わる問題を修正する。専用Accessで元の数値表現を確認し、取込後の値とSQLiteの表とのJOINを実DBテストする。既存のSQLite真偽値変換には影響させない。予定: `core/src/drivers/odbc/query.rs`、`core/tests/odbc.rs`、本記録と引継ぎ。

## Access真偽値の結合用取込（2026-11-20）
- 状態: 試験用コア経路を一部修正。Access YES/NOの真を `-1`、偽を `0` として一時SQLiteへ転送し、元の数値表現を保持する。SQLiteの `TRUE` は `1` のため、Accessの真と比較するSQLではこの違いを考慮する必要がある。通常の単一DBの結果表示や他DBの値変換は変更していない。
- 実DB: 専用Accessで `CInt(真)` が `-1` と確認。専用Access・SQLite間のJOIN試験は修正前に真の行が欠落して失敗し、修正後は真・偽の両行と値が一致して成功。専用Access実DBの結合関連4件は全成功・失敗0。
- 回帰: `cargo test -p safesql-core --features odbc-worker-experimental --offline --lib` 82件成功・4件対象外。初回の試験スクリプト起動はPowerShellの相対パス指定誤りで失敗し、正しいパスで再実行した。追加依存なし。
- 未完了: 複数DB結合は画面未接続。Access取込中のDB側停止、他DB・Oracleの取込、高精度小数、日時や照合順序の意味、Excelとの一連操作、インストーラー・別PCでの検証は未完了。今回インストーラーは更新していない。
- 変更: `core/src/drivers/odbc/query.rs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access日時の結合用取込と精度検査（2026-11-20）
- 状態: 一部完了。専用AccessとSQLiteで秒単位の日時、日付のみ、NULLの取込・JOINを確認。Accessに保存された秒未満がODBC経由では欠落する例を確認し、同一行に対してAccess内で元日時と秒単位に再構成した値を比較する。秒未満がある値は一時SQLiteでの検索前に取込を中止する。
- 失敗と修正: 最初の検証SQLは `SELECT *, 式` の列順がAccess ODBCで想定と異なりエラーになったため、元の全列を明示指定するよう修正。続いてNULLを日時関数に渡した際のエラーを確認し、同じ式内でNULLを置き換えて検証するよう修正した。安全に引用できない列名や検証できない結果はエラーにする。
- 検証: 専用AccessとSQLiteの結合関連 `access_federated_` 6件成功・失敗0。秒未満を持つ値の拒否、通常日時・NULLのJOIN、真偽値、長文・バイナリと上限、未コミット値を含む。`cargo test -p safesql-core --features odbc-worker-experimental --offline --lib` 82件成功・4件対象外。追加依存なし。
- 制限: 秒未満の日時を含む表は現在取り込めない。Access日時の全範囲・全ドライバー、外部からの同時スキーマ変更、Oracle、ODBC呼出し中の停止は未検証。複数DB結合は画面未接続で、Excelとインストーラー・別PCの一連確認も未完了。今回インストーラーは更新していない。
- 変更: `core/src/drivers/odbc/query.rs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 実装優先の方針に沿い、複数DB結合の取込で各行のINSERT文を再構築しているコストを測定し、SQL・値・rowid・上限・失敗時の意味を変えずに改善する。画面・インストーラーの検証は最終段階にまとめる。予定: `core/src/federated.rs`、取込のベンチマーク、既存結合試験、作業記録。
- 状態: 一部実装。結合用SQLite取込のINSERT文を表単位で再利用し、rowidを含む文は必要な別名だけ初回に生成して再利用する。値は従来どおり各行でバインドし、rowidを隠す同名列、不正な別名、行数・容量上限と取込失敗時の扱いを維持する。SQLの意味を変える列・行の絞り込みは追加していない。
- 測定: 専用メモリSQLiteに整数8列×1万行を取り込むリリース版ベンチマークで、変更前の3回は182〜199ms、変更後の3回は157〜164ms、追加の3回は118〜127ms。各回で行数と合計値を検証した。ただし別時点の小規模な測定で負荷変動があり、実DB・大規模JOINの速度向上を断定できない。DuckDBとの比較は未実施。
- 検証: SQLite全体37件成功・1件対象外、最終版のSQLite結合関連7件成功、専用Accessの結合関連6件成功。コア単体86件成功・4件対象外（rowid用の遅延生成への最終調整前）。途中の最初のパッチは整形差分で照合に失敗し、実ファイルを読み直して適用した。追加依存なし。
- 制限: 複数DB結合は製品画面に未接続。Access/Oracle取込中のDB側停止、高精度小数、必要列・行の安全な限定、他DBと大規模データでの速度・メモリ測定は未完了。最終版の実画面・インストーラー・別PCは未検証。方針どおり今回はインストーラーを生成していない。
- 変更: `core/src/federated.rs`、`core/examples/federated_staging_bench.rs`、本記録、`docs/work/phase-12-cancellation.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 一時SQLiteへの取込を明示的な一括トランザクションにまとめ、正常取込後にコミットしてから検索する。途中失敗・停止では結果を公開せず、ソースDBのトランザクションとは分離する。複数接続のATTACH、rowid、上限、停止、専用Access結合を回帰し、同一ベンチマークで比較する。予定: `core/src/federated.rs`、呼出箇所、試験、記録。
- 状態: 比較の結果、一括トランザクション方式は採用しなかった。リリース版で整数8列×1万行の取込・完了を測定し、採用前の試行は118〜164ms、試作した方式は96〜184msで範囲が重なり、負荷変動を超える改善を確認できなかった。専用メモリ上の小規模測定であり、他の条件に一般化しない。
- 検証中に、取込完了直前に停止フラグが立った場合は、一時SQLite接続を呼出元へ返さない保護を追加して残した。複数の接続を順に追加しJOINできること、停止済み結果を公開しないことを新規試験で確認。最終版の結合コア試験9件、SQLite結合7件、専用Access結合6件が成功。追加依存なし。
- 追加回帰: 最終版の `cargo test -p safesql-core --all-features --locked --offline --lib` は92件成功・4件対象外。通常Tauriの `cargo check --locked --offline` 成功。
- 最初のPython確認コマンドはシェル引用が不正で失敗し、固定の複数行スクリプトでATTACHの挙動を再確認した。今回、画面・インストーラーは方針に従って未実施。製品UI統合、DB取込中の停止、高精度小数、実DB・大規模データでの速度とメモリ測定は未完了。
- 変更: `core/src/federated.rs`、ベンチマーク `core/examples/federated_staging_bench.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。一括トランザクション用に試行した呼出箇所の変更は元に戻した。

作業開始（2026-11-20）: 複数DB結合のコア処理をTauriコマンド境界へ接続する。対象接続を同時使用中なら待ち行列にせず拒否し、停止フラグと各接続のトランザクション状態、結果の分割転送を維持する。まずSQLiteの専用接続で正常・競合・停止を自動検証する。未対応DB・型や画面への公開は未完了として扱う。予定: `src-tauri/src/main.rs`、Tauri自動試験、本記録、引継ぎ。

作業開始（2026-11-20）: Access日時を結合用SQLiteへ転送した値を専用実DBで調べ、SQLiteの日時文字列とのJOIN、NULL、日付のみ、時刻を含む値を検証する。元の時刻精度を失う変換や推測はせず、異なる表記で比較できない場合は理由を記録する。予定: `core/tests/odbc.rs`、必要な場合の取込コード、本記録と引継ぎ。

途中記録（2026-11-20）: 専用Accessの秒単位・日付のみ・NULLとSQLiteのJOINは成功。一方、OLE DBで秒未満を持つ日時を保存した場合、ODBC経由の日時取得は秒未満を返さないことを確認した。元データと同じ行のAccess式で精度損失を検出し、損失する値を含む取込は中止する方針で検証する。

- 状態: 複数DB結合をTauriコマンドへ接続し、接続の不足・重複・使用中を拒否する。停止要求と接続ごとのトランザクション状態、結果の分割転送を扱う。ODBCの即時停止は保証せず、画面には未公開。
- 検証: SQLiteの結合、競合・不正な接続の拒否、停止後の元接続とトランザクション維持を確認。Tauri自動試験27件成功、7件環境依存で対象外。追加依存なし。
- 未完了: UI統合、Access取込中のDB側停止、Oracleやその他のDBの取込、高精度小数、実画面・大量データ・インストーラーと別PCの検証。今回はインストーラー未更新。
- 変更: `src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 接続名の解決（2026-11-20）
- 状態: 一部実装。SQLに記載された接続名を保存済み設定のIDに照合し、資格情報を返さず、未登録・同名・異なる接続でのID重複・10接続超を拒否する。接続は自動で開かず、画面からはまだ呼び出していない。
- 検証: 日本語名・英字の大文字小文字・同一接続の複数表・未登録・同名・ID重複・SELECT以外の拒否を自動試験。Tauri全体28件成功、7件は環境依存で対象外。追加依存なし。
- 失敗と改善: 前回の作業記録追記に使用したPowerShell経由で日本語が文字化けしたため、該当する3ファイルの追記を修復した。
- 未完了: 結合の画面統合、Access取込中の停止、未対応DB・型、実画面・インストーラー・別PCでの検証。インストーラーは今回未更新。
- 変更: `src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 複数DB結合を明示して実行する画面操作を追加する。接続名の解決後、参照先がすべて接続済みか確認し、実行中の各接続の切断・トランザクション操作を防ぐ。既存の停止、分割転送、結果と接続状態を利用する。予定: `ui/index.html`、`ui/app.js`、`ui/i18n.js`、UI自動試験、本記録と引継ぎ。

- 状態: 一部実装。ツールバーの「複数DB結合」で単一SELECTを実行し、名前解決、各接続の競合防止、停止要求、結果表示とExcel側の接続情報を既存経路へつないだ。接続先は事前にすべて接続し、現在選択中の接続もSQLに含める。比較実行と実行計画は未対応として明示する。接続の使用中判定が失敗した場合に他の実行の保護を解除しないよう修正した。
- 動作上の制約: SQLiteの構文・型・照合順序で検索するため、元DBと比較結果が異なる場合がある。Access高精度小数などは精度を保てないため取込を拒否する。ODBC取込中の即時停止は保証されない。Oracleほか未対応の取込はエラーになる。
- 検証: UI全体118件成功、最終の構文選択修正後にUI対象89件成功。Tauri `cargo check --locked --offline` 成功。追加依存なし。
- 未検証: Windows実画面での操作、Accessを含む画面経由の一連操作、Excel出力、停止、インストーラー・別PC。作業方針に従いインストーラーは今回未更新。
- 変更: `ui/index.html`、`ui/app.js`、`ui/i18n.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 複数DB結合の進捗を、接続先からの取込、一時インデックス作成、SQLite検索の段階として表示する。既存SQLの文番号表示や停止要求を維持し、DB内部の実際の待機理由は推測しない。予定: `core/src/federated.rs`、`src-tauri/src/main.rs`、`ui/app.js`、関連試験と記録。

作業開始（2026-11-20）: 複数DB取込は接続先間の同一時点を保証せず、SQLiteの型と照合順序を使うことを結果に表示する。結果の警告と上限打切りをExcel出力にも残し、分割シートの読み戻しを検証する。予定: `core/src/federated.rs`、`core/src/excel.rs`、関連試験と記録。

作業開始（2026-11-20）: セル長上限で取得値が切り詰められた結果が比較エビデンスに使われないよう、結果の打切り状態と警告を設定する。通常Excel出力でもExcel固有のセル長上限を記録し、比較エビデンスは値を保持できない場合に拒否する。予定: `core/src/types.rs`、各DBドライバーの結果予算、`core/src/excel.rs`、試験と記録。

- 状態: 一部実装。ドライバー共通のセル切詰めを検知して結果を不完全とし、比較を拒否する。SQL Serverにも既存の結果容量上限を適用。通常Excel出力でExcelのセル上限による切詰めを警告し、比較エビデンスでは上限を超える値の出力を拒否する。
- 検証: SQLiteの10万文字超の取得と比較拒否、通常Excelの警告と比較エビデンスの拒否を自動検証。短い文字列が切詰め表示と同じ末尾を持っても誤検知しないことも確認。コア全機能の単体試験93件成功・4件対象外（追加の境界試験前）、追加境界試験1件成功、UI120件成功。追加依存なし。
- 未検証: SQL Server実DBでの容量制限と後続操作、Access・Oracle実DBの長い文字列、実画面・インストーラー・別PC。インストーラーは今回未更新。
- 追検証（2026-11-20）: 上記のSQL Server容量制限と後続操作は専用SQL Server 2022実DBで確認済み。トランザクションを維持した後続SELECTとロールバックも成功。詳細は `docs/work/phase-7-sqlserver.md`。
- 追検証（2026-11-20）: 専用Access実DBで長文の切詰め・警告・比較拒否を確認し、Access実DB回帰27件成功。Oracleの同条件と実画面は未検証。詳細は `docs/work/phase-13-access-oracle.md`。
- 追検証（2026-11-20）: 専用Oracle 26ai Free Lite・ODBC 23.26の100,001文字CLOBで切詰め・警告・比較拒否と後続SELECTを確認。Oracle実DB回帰12件成功。実画面は未検証。詳細は `docs/work/phase-13-access-oracle.md`。
- 変更: `core/src/types.rs`、`core/src/drivers/mssql.rs`、`core/src/excel.rs`、`core/tests/sqlite.rs`、`ui/i18n.js`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: ワーカーと同じODBC接続からAccess表を結合用SQLiteへ取り込めるようにする。通常取込と同等に未コミット値、型、長文・バイナリ、日時精度を守り、途中停止や上限超過で部分結果を返さない。最初に専用Accessで.NET ODBCの型情報と値の取得方法を測定する。予定: 専用型調査、ワーカープロトコル・Rustドライバー、実DB試験、本記録と引継ぎ。

- 状態: 取込の基盤を一部実装。専用Accessの整数・真偽値・実数・文字列・日時・バイナリのODBC型と.NET型を照合する判定、および長文・バイナリ本体を保持する分割受信の検証を追加。通貨・高精度小数と型の不一致は推測せず未対応とする。
- 検証: 専用Accessの11列で実際のODBC型と判定を確認。受信基盤の単体試験で10万文字超、バイナリ、真偽値の数値表現、列型変更、異常値、長文・バイナリ上限、部分結果拒否を確認。コア全機能単体99件成功・4件対象外。追加依存なし。
- 未完了: ワーカーからの実データ送信、SQLite取込と実行・停止経路への接続、日時の秒未満検査、未コミット値・Access実DB結合の一連検証。配布候補のAccess複数DB結合は引き続き利用できない。インストーラーは今回未更新。
- 変更: `src-tauri/worker/SafeSqlOdbcWorker.cs`、`core/src/experimental_odbc_worker.rs`、`core/tests/access_worker_schema_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: ワーカーの同じAccess ODBC接続から結合用データを分割送信する。長文・バイナリを保持し、日時の秒未満や未対応型・取込上限を検査する。専用Accessでプロトコルと未コミット値を検証する。予定: `src-tauri/worker/SafeSqlOdbcWorker.cs`、ワーカーの実DB試験、本記録と引継ぎ。Rustドライバーへの統合は別途行う。

- 状態: ワーカーの取込送信を一部実装。同じODBC接続上の未コミット値、Access真偽値、秒単位日時、10万文字超の長文、バイナリ本体を型付きチャンクで送る。秒未満の日時、通貨・小数、危険な識別子や上限超過は拒否する。
- 検証: 専用Accessで未コミット更新を取得し、長文・バイナリ・真偽値・日時とロールバック後の元値を確認。秒未満日時・小数列・引用できない表名の拒否、既存の停止・Txを含む試作実DB回帰17件成功。取込受信の単体試験2件成功。追加依存なし。
- 失敗と改善: 初回は日時の精度検査結果を真偽値として取得して失敗した。専用Accessで比較式がSMALLINTとして返ることを確認し、真を整数で判定するよう修正して再試験成功。
- 未完了: Rustの実行・停止状態管理とSQLiteへの取込接続、取込中の停止、上限超過と通信断の実DB試験、配布候補・実画面・インストーラー。配布候補のAccess複数DB結合はまだ利用できない。インストーラーは今回未更新。
- 変更: `src-tauri/worker/SafeSqlOdbcWorker.cs`、`core/tests/access_worker_schema_probe.ps1`、`core/tests/odbc_worker_prototype_probe.ps1`、`core/tests/odbc_worker_bridge.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: Accessワーカーの取込チャンクをRustの実行・停止状態管理とSQLite取込へ接続する。ワーカーの同じ接続で未コミット値を読み、失敗・停止・容量超過は部分結果を公開しない。専用AccessとSQLiteでJOIN・Tx・エラーを検証する。予定: `core/src/experimental_odbc_{worker,session,driver}.rs`、専用実DB試験、本記録と引継ぎ。

- 状態: 一部実装。ワーカーの同一Access接続から一時SQLiteへ値を取り込み、複数DB結合で利用する。未対応型・秒未満の日時・取込容量等は理由を区別し、停止・失敗時には部分結果を破棄し接続状態を不明とする。SQLiteとワーカー接続だけの結合では停止要求を取込中のワーカーへ送る。
- 実DB検証: 専用AccessとSQLiteのJOINで未コミット更新、真偽値、日時、10万文字超の長文とバイナリの長さ、ロールバック後の元値を確認。専用Accessで取込中の停止、秒未満日時と小数の理由付き拒否も確認。試作ワーカー実DB回帰20件、診断フックなしワーカーの候補Tauri境界で結合・停止・通常接続の3件が成功。
- 回帰: コア全機能単体99件成功・4件対象外、候補Tauri30件成功・15件環境依存で対象外。SQLiteを含まないODBC試作機能の `cargo check` 成功。追加依存なし。
- 制限: 受信した取込データは一時SQLiteに入れる前にも保持するため、64 MiBはプロセス全体の厳密なメモリ上限ではない。Accessの秒未満日時・通貨・小数列は拒否する。ODBCのCancelが戻らない場合、複数DB結合の画面からワーカーを強制終了する経路は未実装。Oracle等の結合取込、実画面・Excel・通信断・インストーラー・別PCは未検証または未完了。インストーラーは今回未更新。
- 変更: `core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/src/experimental_odbc_driver.rs`、`src-tauri/worker/SafeSqlOdbcWorker.cs`、`src-tauri/src/main.rs`、Accessの専用試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: 複数DB結合中の強制終了に備え、現在取込中の接続を世代付きで追跡する。確認画面を開いている間に対象が変わった場合、古い確認で別のワーカーを終了しない。まずコアの対象管理と競合試験を実装し、次にTauri・確認画面と実DBへ統合する。予定: `core/src/federated.rs`、対象管理試験、本記録と引継ぎ。

- 状態: コアの対象管理を実装。取込中の接続と世代を追跡し、確認した対象が失効していれば操作を拒否する。対象を操作している間は取込先の切替を待つ。取込完了・失敗・中断時に対象を解除する。
- 検証: 別の取込先へ移った後の古い確認の拒否、確認済み操作中の切替待ちを単体試験。SQLite実DBの取込中止で対象解除と元接続・未コミット状態の維持を確認。コア全機能単体101件成功・4件対象外。追加依存なし。
- 未完了: Tauriからの対象取得・強制終了、確認画面での接続名表示、Access実DB・複数接続の競合、実画面・インストーラー。現時点で結合中の強制終了ボタンは使えない。インストーラーは今回未更新。
- 変更: `core/src/federated.rs`、`core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 状態: 一部実装。結合結果に、接続先ごとの取込時点が異なる可能性とSQLiteの型・照合順序の適用を警告として追加。通常のExcel出力では、結果の警告と上限による打切りを各シートの列見出し前に出力する。
- 検証: SQLite結合の実ファイル2DBを含む7試験成功。分割したExcelの各シートを読み戻し、警告・打切り・見出し・データを確認。コア全機能の単体試験93件成功・4件対象外、UI自動試験120件成功。追加依存なし。
- 未検証: 実画面からの結合とExcel出力、ODBC取込中の停止、インストーラー・別PC。接続先間の同一時点の保証は実装していない。インストーラーは今回未更新。
- 変更: `core/src/federated.rs`、`core/src/excel.rs`、`core/tests/sqlite.rs`、`ui/app.js`、`ui/i18n.js`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 状態: 一部実装。結合処理が取込、一時インデックス作成、一時SQLiteの検索へ進んだ時点を画面へ返す。ODBCが停止に即応しない場合は、現在の呼び出しの終了待ちと表示する。DB内部の進捗やロック待ちの原因を取得したものではない。
- 検証: UI自動試験120件成功。Tauri自動試験28件成功・環境依存7件対象外。コア全機能の単体試験92件成功・4件対象外。既存のSQL進捗と停止要求の試験も成功。追加依存なし。
- 未検証: 実画面での段階表示、大量データ・ODBC取込中の停止、Excel出力、インストーラー・別PC。インストーラーは今回未更新。ODBCの呼び出しそのものを強制停止する機能は結合経路に未実装。
- 変更: `core/src/federated.rs`、`src-tauri/src/main.rs`、`ui/app.js`、`ui/i18n.js`、`ui/tests/cancellation.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: SQLに書かれた接続名を保存済み設定の接続IDへ解決するTauri境界を追加する。接続名が存在しない場合や大文字小文字だけが異なる同名設定は実行前に拒否し、資格情報は返さない。予定: `src-tauri/src/main.rs`、自動試験、本記録、引継ぎ。
