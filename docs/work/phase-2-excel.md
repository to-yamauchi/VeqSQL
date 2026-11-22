# フェーズ2: Excel出力

## Microsoft Excelによる上限ファイル確認開始（2026-11-21）
- 依頼: UTF-16上限の修正後、専用データの出力をMicrosoft Excel自身で開いて読み取り、値・警告・シート名を検証する。
- 完了条件: 既存の利用者ファイルを使わず、上限ちょうど・超過のセルと補助平面文字のシート名を確認し、専用ファイルとExcelプロセスを終了する。
- 変更予定: 検証用example、試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部検証。Microsoft Excel 16.0.20527.20196 を専用の非表示インスタンスとして起動し、SafeSQLが生成した専用xlsxを読み取り専用で開いた。UTF-16上限ちょうどの補助平面文字を含むセル、切り詰め後の文字列と警告、シート名の長さをExcelの値として確認した。
- 検証: `core/tests/excel_utf16_app_probe.ps1` は成功。専用ファイル削除とExcelプロセス終了を確認。見た目の確認やSafeSQLの実画面・インストーラー経由は未実施。追加依存なし。変更: `core/examples/excel_utf16_probe.rs`、同試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-excel-utf16-preview-20261121-setup.exe`、SHA-256 `CF0BA18B13B8C11FFCD69E726FDA94C904219A2182C22183ED772BDA20EA9D73`。コア・UI・Tauriの自動テストとNSISビルド成功。インストール操作・別PCは未検証。

## Excel切り詰めの画面通知開始（2026-11-21）
- 依頼: 通常Excel出力でセル・列名が上限により切り詰められる場合、保存後の画面でも利用者に知らせる。上限は実装と同じUTF-16単位で判定する。
- 完了条件: 表示中の結果・全タブ出力の両方で警告し、上限以下は従来の成功通知を保つ。大量結果の検査は画面に制御を返し、日英表示を確認する。
- 変更予定: `ui/app.js`、`ui/i18n.js`、UIテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。表示中の結果・全タブ出力後、値または列名がExcel上限で切り詰められた場合は日英で注意を表示する。JavaScriptの文字列長をUTF-16単位として判定し、大量のセルは4096件ごとに画面に制御を返す。対象外の更新結果は検査しない。
- 検証: UI自動テスト134件成功・失敗0。補助平面文字の上限ちょうど・超過、値と列名、単一・全タブ出力、他の結果・数値警告と重なった場合の通知、日英翻訳を確認。Windows実画面、実データ大量出力での応答性は未検証。依存追加・インストーラー更新なし。変更: 変更予定のとおり。

## 補助平面文字のExcel上限対応開始（2026-11-21）
- 依頼: 補助平面文字を含むセルとシート名をExcel上限内に出力し、切り詰められる通常結果には警告を出し、比較エビデンスでは不完全な出力を拒否する。
- 完了条件: UTF-16単位でセル32767・シート名31の境界と重複、絵文字の途中での切断防止、Excel読み戻しを自動検証する。既存の日本語・ASCIIと比較の動作を回帰する。
- 判断: 現行依存ライブラリ0.82はUnicodeスカラー数で検査するが、[現行rust_xlsxwriterの実装](https://docs.rs/rust_xlsxwriter/latest/src/rust_xlsxwriter/worksheet.rs.html)と[XlsxWriterの実装](https://github.com/jmcnamara/XlsxWriter/blob/main/xlsxwriter/workbook.py)ではExcel上限をUTF-16単位で判定している。依存は更新せずSafeSQL側で制限する。
- 変更予定: `core/src/excel.rs`、関連試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。シート名は重複用接尾辞を含めUTF-16単位で31以下にする。通常出力のセル・列名はUTF-16単位32767以下に切り詰め、警告を付ける。比較エビデンスは同上限を超える値または列名を拒否する。補助平面文字の途中では切断しない。
- 検証: Excel出力関連の単体テスト12件成功・1件環境依存で対象外。補助平面文字の上限ちょうどと超過、切詰め警告、シート名の上限と重複、Excel読み戻し、比較拒否を確認。`cargo clippy -p safesql-core --all-features --lib --locked --offline -- -D warnings` 成功（依存SQLxに警告3件）。追加依存なし。
- 未検証: Microsoft Excelアプリ上での表示、Windows実画面からの出力、インストーラー・別PC。インストーラーは今回未更新。変更: `core/src/excel.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Tauri Excel出力境界の検証開始（2026-11-20）
- 依頼: `docs/specs/08-excel.md` に従い、画面から渡されるJSONをアプリ本体で受け、指定ファイルへExcelを書き出す境界を確認する。
- 完了条件: JSON形式の結果をTauriコマンドに渡して専用一時ファイルへ出力し、読み戻して型・値と数式化防止を確認する。実画面操作は別に記録する。
- 変更予定: `src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Tauri Excel出力境界の検証（2026-11-20）
- 状態: 一部完了。UI形式のJSONをデシリアライズしてTauri出力関数へ渡し、専用一時ファイルのExcelを読み戻した。数値が数値セル、数式に見える文字列が文字列セルで数式化されないことを確認。
- 検証: `cargo test --manifest-path src-tauri/Cargo.toml --offline` は15件成功・0件失敗・5件ignore。実画面、OSの保存ダイアログ、Excelアプリでの確認は未実施。
- 失敗と改善: 初回は試験用JSONに必須フィールドが不足して失敗し、実際のレスポンス形式を確認して修正。依存追加時に既存の複数バージョンが意図せず変更されたため、表示された変更を個別に元へ戻した。最後の復元コマンドは別の更新が既に同じバージョンを戻していたため対象なしで失敗し、その後テスト全体を再実行して成功した。
- 追加依存: Tauriの開発時のみ `calamine 0.31`（Excel読戻し）と `tempfile 3`（専用一時ファイル管理）。コアでは既に使用中。製品の実行時依存としては追加していない。
- 変更: `src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 保存ダイアログ中の結果切り替え対策開始（2026-11-20）
- 依頼: `docs/specs/08-excel.md` の表示中結果の出力で、保存先の選択中に結果が切り替わっても、選択時のデータとシート名を一致させる。
- 完了条件: 保存ダイアログ中に結果を切り替えるUI自動テストで、元の結果と元の番号が出力される。実画面の検証状況は別途記録する。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 保存ダイアログ中の結果切り替え対策（2026-11-20）
- 状態: 一部完了。保存先ダイアログを開いた後に結果タブを切り替えても、出力開始時の結果と対応するシート番号を維持する。
- 検証: `node --test --test-reporter=dot ui/tests/ui.test.cjs` は59件成功・0件失敗。ダイアログ待機中に切り替えた場合の出力データとシート名を確認。Tauriデバッグビルド成功。実画面は未検証。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## 合計100万行ちょうどのExcel実ファイル確認開始（2026-11-20）
- 依頼: 複数結果のExcel合計上限ちょうどのデータが実際に出力できるか確認する。
- 完了条件: 専用SQLiteから10万行ずつ10結果を生成し、Excelへ出力して各シートの行数と連番を読み戻す。実画面とExcelアプリの確認は別途扱う。
- 変更予定: 専用の一時検証プログラム・出力、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 合計100万行ちょうどのExcel実ファイル確認（2026-11-20）
- 状態: 一部完了。専用SQLiteメモリDBで10万行・1列の結果を10個取得し、合計100万行を10シートのExcelファイルに出力した。calamineで全シートを読み戻し、ヘッダーを除く全100万行の連番を確認した。
- 検証: `D:\SafeSQL-million-rows-probe-20261120` の専用プログラムが成功。出力 `result.xlsx` は同フォルダーに残存。通常の回帰テストは今回未実行。
- 未検証・申し送り: Tauri画面とExcelアプリを通した100万行の操作、複数列・長文でのメモリ使用、別PCは未確認。大きな整数・非有限値の精度問題は別途承認待ち。
- 変更: 上記専用の一時検証プログラム・出力、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・新規依存の変更なし。

## Excel行数上限の画面側事前確認開始（2026-11-20）
- 対象: 複数タブの結果をExcelへ出力する前の画面からアプリ内部への転送。
- 完了条件: 合計100万行超は保存ダイアログや大量データ転送の前に知らせ、内部側の上限確認も維持する。上限以下と列のない結果の扱いは既存仕様に合わせる。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Excel行数上限の画面側事前確認（2026-11-20）
- 状態: 一部完了。表示中の結果と全タブのExcel出力で、対象行の合計が100万行を超えた場合は保存ダイアログやデータ転送の前にエラーを通知する。列のない結果は対象外。アプリ内部の上限確認も維持する。
- 検証: UI自動テスト55件成功。100万行ちょうど・超過・列なしの判定と、超過時にダイアログも転送も呼ばれないことを確認。`cargo tauri build --no-bundle` 成功。
- 未検証・申し送り: Windows実画面での通知、実際の100万行超の複数タブ、別PC・インストーラーは未確認。大きな整数・非有限値の根本修正は承認待ち。依存追加なし。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 複数結果のExcel合計行数制限開始（2026-11-20）
- 依頼: `docs/specs/08-excel.md` の「100万行を超える出力はしない」メモリ制限を複数タブの出力にも適用する。
- 完了条件: 出力対象シートの合計が100万行を超える場合、ワークブック作成前にエラーとし、100万行以下と列のない更新結果は従来どおり扱う。
- 変更予定: `core/src/excel.rs`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 複数結果のExcel合計行数制限（2026-11-20）
- 状態: 一部完了。Excel出力対象の複数結果の行数を生成前に合算し、100万行を超える場合はエラーで中止する。列がない更新結果は出力対象外として数えない。上限以下は従来どおり出力する。
- 検証: 合計上限の境界、複数結果、列のない結果、100万1行での生成拒否をテスト。Excel単体テスト6件成功、コア全機能83件成功・46件ignore、全ターゲットClippy・整形検査・アプリ本体のリリースビルド成功。上限ちょうど100万行の実Excel生成・実画面は未実施。
- 未検証・申し送り: 100万行以下でも列数やセル長によってメモリ使用量は変わる。画面でのエラー表示、別PC、配布用インストーラーは未検証・未更新。大きな整数と非有限値の根本修正は承認待ち。
- 変更: `core/src/excel.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。同梱SQLx PostgreSQLに上流由来の警告3件あり。

## JavaScript経由の10万行Excel検証開始（2026-11-20）
- 依頼: 分析結果の10万行をJavaScript経由でExcelに渡しても欠落しないことを確認する。
- 完了条件: 専用SQLiteの結果をJavaScriptでJSON解析・再生成し、Excelに出力して全行の連番を読み戻す。実画面とExcelアプリによる確認は別途扱う。
- 変更予定: 一時検証プログラム、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## JavaScript経由の10万行Excel検証（2026-11-20）
- 状態: 一部完了。専用SQLiteメモリDBで10万行の連番を取得し、実際にJavaScriptでJSONを解析・再生成してからExcelを作成。JavaScript上の全10万行と、Excelを読み戻した全10万行の連番が一致した。
- 検証: `D:\SafeSQL-large-js-probe-20261120` の専用プログラムで実行し成功。実DB・JavaScript・Excelファイルの組み合わせだが、Tauri画面・Excelアプリの操作ではない。通常の回帰テストは今回未実行。
- 未検証・申し送り: 複数列や多様な型での同規模試験、Windows実画面・Excelアプリ・別PCは未確認。大きな整数・非有限Floatは別途報告した精度問題が残り、形式変更の承認待ち。
- 変更: 上記一時プログラム、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・依存追加なし。

## SQLiteの10万行Excel出力確認開始（2026-11-20）
- 依頼: 分析結果をExcelへ出力する際、既定上限の10万行を欠かさず扱えることを確認する。
- 完了条件: 専用SQLiteメモリDBで10万行を取得し、JSON往復後にExcelファイルへ書き、ヘッダー・先頭・末尾・行数を読み戻して検証する。
- 変更予定: `core/tests/sqlite.rs`、必要な修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SQLiteの10万行Excel出力確認（2026-11-20）
- 状態: 一部完了。専用SQLiteメモリDBから10万行・2列を取得し、JSONのシリアライズ・復元後にExcelファイルを生成。読み戻しでヘッダー、全10万行の連番と末尾の日本語を確認した。上限による打ち切りは発生しなかった。
- 検証: `sqlite_100000_rows_export_to_excel_without_missing_rows` は1件成功。全ターゲットClippyと `cargo fmt --all --check` 成功。テスト用Excelは一時ファイルで、終了時に削除。
- 制限・申し送り: JSON往復はRust側であり、Windows画面・JavaScript・Excelアプリを通した10万行の操作や性能は未検証。大きな整数・非有限値の問題は別途承認待ち。
- 変更: `core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・依存追加なし。

## 大きな整数のSQLiteからExcelまでの再現開始（2026-11-20）
- 対象: 大きな整数のJSON表現変更について、実際のSQL結果とExcel出力への影響を調べる。
- 完了条件: 専用SQLiteで正負の境界外整数を取得し、JavaScriptを通してExcel出力する検証で元の値と出力値を比較する。
- 変更予定: 専用の調査用ファイル、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品のインターフェースは承認前に変更しない。

## 大きな整数のSQLiteからExcelまでの再現（2026-11-20）
- 状態: 未解決。専用SQLiteメモリDBのSQLで正負の `9007199254740993` を取得し、コアでは正しい `Int` であることを確認。JSONをJavaScriptで読み書きし、Excelを書き出して読み戻すと正負とも `9007199254740992` になった。
- 検証: 一時プログラム `D:\SafeSQL-integer-probe-20261120` でSQL取得、JSON、JavaScriptの往復、Excel生成とcalamineによる読み戻しを実施。Windows画面・Excelアプリでの再現は未実施。通常回帰テストは今回未実行。
- 判断: 画面・Excel経由で実データが変わるため、フェーズ2のJSON形式変更案の承認を引き続き待つ。製品コードと公開インターフェースは変更していない。追加依存なし。
- 変更: 上記調査用の一時プログラム、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 非有限小数の実DBとJSON経由の調査開始（2026-11-20）
- 依頼: SQLの分析結果が画面とExcelへ値を保って渡ることを確認する。
- 完了条件: 専用PostgreSQLの `float8` のNaN・正負Infinityをコアから取得し、JSON化後に値が保持されるか確認する。失敗時は記録し、インターフェース変更が必要なら提案する。
- 変更予定: 調査用の一時ファイル、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 非有限小数の実DBとJSON経由の調査（2026-11-20）
- 状態: 未解決。専用PostgreSQL 15で `NaN`、正のInfinity、負のInfinityを `float8` として取得し、コアがそれぞれ `Value::Float` で保持することを確認した。`serde_json` で結果をシリアライズすると3つとも `{t:"Float",v:null}` になり、値の種類と符号が失われた。
- 影響: JSONを受けた画面で元の値を区別できず、同じ結果をExcelへ戻すと `Float` の値が不正となり、出力が失敗する可能性がある。画面・Excelアプリ上での再現は未実施。
- 修正提案: 有限FloatはJSON数値のままにし、非有限値のみ `NaN`・`Inf`・`-Inf` の文字列を渡す。返却時は元のFloatに復元し、Excel仕様どおり文字列セルとして書く。公開JSONの形が増えるため、ユーザーへ承認を確認中。大きな整数の提案とは別の変更。
- 検証: 専用の調査プログラム `D:\SafeSQL-nonfinite-probe-20261120` で上記3値の取得とJSON結果を確認。専用サーバーは停止し登録を削除した。通常の回帰テスト・Windows実画面は今回未実施。新規依存なし。
- 変更: 調査用の一時プログラム、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コードの変更なし。

## 大きな整数の画面・Excel間の精度調査（2026-11-20）
- 依頼: SQLの分析結果を画面で確認し、値を保ってExcelに出力する。
- 発見: コアは `Int(i64)` をJSON数値として返すが、JavaScriptの数値が正確に表せない範囲の整数は画面で丸められ、その値がExcel出力へ戻る。例えば `9007199254740993` は `9007199254740992` になる。コア単体のExcel読み戻しテストではこの画面経由の損失を検出できない。
- 再現: Node.jsで `Number(9007199254740993n)` を評価し、結果が `9007199254740992` になることを確認。Windows画面・実DB経由の再現は未実施。
- 既存検証: `cargo test -p safesql-core --all-features --lib excel::tests --offline --quiet` は5件成功。これはコア内のExcel出力確認であり、JSONとJavaScriptを通過する精度の保証にはならない。
- 修正提案: 安全整数範囲内は既存の `{t:"Int",v:数値}` を維持し、範囲外だけ `v` を十進文字列で送る。受信側は数値と文字列を受け付け、`Int(i64)` のままExcelへ渡す。画面では文字列の整数もそのまま表示する。境界・正負・i64両端、実DBから画面を通った出力を検証する。
- 要確認: 画面とTauri間のJSON戻り値・入力値に文字列表現を追加するため、`docs/GPT_PROMPT.md` の公開インターフェース変更禁止に該当する。承認待ちで製品コードは変更していない。承認後の変更予定は `core/src/types.rs`、`ui/app.js`、関連テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 未解決。回避策として、大きな整数をSQLで文字列型に変換すれば精度損失を避けられる場合があるが、利用DBの構文に依存する。新規依存なし。

## 依頼内容・完了条件
仕様08に従いxlsx出力を実装し、受け入れ条件を読み戻しテストで確認、coreテストとClippyを通す。

## 変更ファイル
core/src/excel.rs、core/src/sqlutil.rs、core/Cargo.toml、Cargo.lock、HANDOFF.md、docs/work/CHANGELOG.md、本記録。

## 作業ログ・判断
- 2026-11-19: Excel出力とcalamineによる読み戻しテストを追加。既存のClippy指摘を修正。
- calamine 0.26.1とzip 2.6.1の組み合わせでコンパイルに失敗したため、calamineを0.31.0に更新した。
- 文字コード変換で破損した記録を作業結果に基づいて復元。

## 状態・実装内容
一部完了。シート名、ヘッダー、型付きセル、数式化防止、列幅、長文切り詰め、シート分割、上限エラーを実装。読み戻しテスト3件を追加。

## テスト結果
- cargo test -p safesql-core: 当時12 passed、0 failed、7 ignored（SQLite）。
- cargo clippy -p safesql-core -- -D warnings: 成功。
- rustfmt --edition 2021 core/src/excel.rs: 成功。全体の整形確認は未完了。
- Excelアプリによる手動確認: 未実行。

## 未実装・確認事項・申し送り
シート名を切り詰めた結果、末尾がアポストロフィになる場合は未確認。最大行数のファイルは未検証（小さなしきい値で分割を検証）。Excelで表示を確認する。SQLiteの残件はフェーズ1記録を参照。

## 追加依存
rust_xlsxwriter 0.82.0（xlsx作成）、unicode-width 0.2.3（列幅）、calamine 0.31.0（テスト用）。

## 後続作業（2026-11-19）
シート名の切り詰め後に末尾がアポストロフィになる場合を修正し、読み戻しテストを追加。`cargo test -p safesql-core` は19 passed、0 failed、7 ignored。

## 境界値の追加検証開始（2026-11-19）
- 仕様08の数式化防止の全接頭文字、数値の精度境界、非有限値、空行・空結果を読み戻し検証する。変更予定は `core/src/excel.rs`、必要な実装修正、本記録、引き継ぎ、変更履歴。

## 境界値の追加検証結果（2026-11-19）
- `core/src/excel.rs` に読み戻しテストを追加し、`=`、`+`、`-`、`@`、タブ、復帰で始まる文字列が値を保ち数式にならないこと、正負の2^53境界、境界外の整数、NaN・負の無限大、NULL、ヘッダーのみの結果を確認した。
- `cargo test -p safesql-core`: 38件成功、0件失敗、1件ignore。最後に追加したヘッダーの検証を含む `cargo test -p safesql-core excel::tests`: 5件成功、0件失敗。`cargo clippy -p safesql-core --all-targets -- -D warnings`: 成功。UIテスト6件成功。
- 状態は一部完了。Excelアプリ上での表示や本番上限の行数は未検証。実装の変更・依存追加なし。変更ファイルは `core/src/excel.rs` のテスト、本記録、引き継ぎ、変更履歴。
# SELECT再実行からExcel出力の実DB検証開始（2026-11-20）
- 依頼: 同一エディタの複数SQLのうちSELECTだけを再実行し、更新後の値をExcelへ出力する操作を、`docs/specs/08-excel.md` と追加依頼に従って確認する。
- 完了条件: 専用SQLite接続で更新後にSELECTのみを繰り返し、更新が再実行されないこととExcel読み戻しの値を確認する。画面操作は別に検証状況を記録する。
- 変更予定: `core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## SELECT再実行からExcel出力の実DB検証（2026-11-20）
- 状態: 一部完了。専用SQLiteインメモリDBで、複数文のUPDATEを1回実行後、SELECTのみを2回実行した。いずれも更新値が変わらず、Excelを生成して読み戻した値が一致することを確認した。
- 検証: `cargo test -p safesql-core --test sqlite sqlite_select_rerun_exports_current_value_without_repeating_update --offline` は1件成功・0件失敗。UI側のSELECT文選択と出力データ受け渡しは別の自動テストで確認済みだが、本テストは実画面操作を含まない。
- 未検証・申し送り: 最新コードの実画面で一連の操作、他DB画面、および別PCインストーラーは未検証。大きな整数等のJSON表現に関する仕様確認待ちも残る。
- 変更: `core/tests/sqlite.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

作業開始（2026-11-21）: 文字置換や取得上限などの警告付き結果をコピー・Excel出力した際、成功だけを表示せず警告を確認できる通知にする。クリップボード書込み失敗を成功で上書きしない。日英表示と既存の数値精度警告を確認する。変更予定: UI、翻訳、テスト、作業記録。

## コピー・Excel 出力後の警告維持（2026-11-21）
- 状態: 実装・自動試験済み、実画面未検証。結果の文字置換などの警告または取得打切りがある場合、表示中の結果・全タブの Excel 出力後と結果コピー後に、結果の警告を確認するよう通知する。Excel 本体の既存警告記載は維持。警告通知は日本語・英語に対応し、数値精度だけの既存通知も維持する。
- クリップボード書込みが失敗した際は失敗通知を保持し、後続のコピー成功通知で上書きしない。UI 全体131件成功（対象テスト103件を含む）。実画面・インストーラー経由は未検証で、試用インストーラーは今回未更新。Oracle の文字置換自体は未解決。追加依存なし。
- 変更: `ui/app.js`, `ui/i18n.js`, `ui/tests/ui.test.cjs`, `ui/tests/i18n.test.cjs`, 本記録と引継ぎ。

