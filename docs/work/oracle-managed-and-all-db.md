# Oracle取得修正・全DB結合・誤更新防止（2026-11-22）

## 課題と進捗

1. Oracle文字欠落修正：実装済み。専用Oracle実DBのワーカー試験10件成功、0件失敗（38.55秒）。
2. Oracleを含む7種類のDBの結合・参照・INSERT/UPDATE/DELETE：実装済み。専用実DBの148パターンが成功。
3. 誤更新防止の追加実装・検証：実装済み。追加19件の自動試験、全7DBの競合試験成功。画面確認は次の課題で行う。
4. 最終画面確認・配布候補：基本画面の15項目成功。既存の設定と別のidentifierで検証する。後続でOS別ビルド準備を行い、Windows日本語候補を生成する。

ユーザー指定により、各課題の完了ごとに「対応済（試験件数と結果）／次の課題／残課題数」を報告する。

## Oracleの修正

ODBCでのCLOB逐次取得に、補助平面文字の欠落・NULL文字での切断がある。列の事前バインドで文字を取得できても、NUMBERが浮動小数点経由で丸められるケースが追加試験で見つかった。試作したネイティブODBC経路は採用せず削除した。

Oracle専用に公式の `Oracle.ManagedDataAccess 23.26.400`（2026-10公開、net472）を採用。共通Rust core、別プロセスのワーカー、トランザクション・停止・状態不明時の再利用禁止は維持する。Accessは従来のODBC経路を維持。Rustにunsafeを追加していない。

- OracleDecimalで38桁の数値を取得し、.NET Decimal/doubleへの変換を避ける。
- CLOB/NCLOBはOracleClobのストリームから上限付きで読む。短い文字列もUnicodeの完全性を確認する。
- NLS等のOS設定・親プロセス環境は変更しない。日付・数値の書式は接続セッション内だけで設定する。
- 登録済みの接続設定を変換して使用する。接続文字列・パスワードをコマンドラインやログへ出さない。接続プールを無効化する。
- 公式プロバイダーと依存DLLはワーカーへ埋め込む。`oracle-provider/manifest.json` に版・SHA256を固定し、ビルド時に照合する。ライセンス同梱は配布候補作成までに完了する。
- 全DB検証後、ソース上でOracle制限を解除。既存RC14インストーラーは変更していない。画面確認・新候補作成は最後に行う。

追加の回帰試験1件には10種類の値パターン（各2行・NULL列・日本語と絵文字のNCLOB列を併記）を含む。VARCHAR2/NVARCHAR2、日本語と絵文字、CLOB内のNULL文字、絵文字が先頭・中央・末尾の10万文字、NCLOB、38桁整数、37桁小数、規則的な長文を完全一致で照合した。既存9件では停止、ロック中UPDATEの停止・復帰、カタログ・主キー順、トランザクションのロールバック等を確認した。

試験：`core/tests/oracle_worker_probe.ps1 -WorkerExe D:\VeqSQL-oracle-managed-worker-20261122.exe`。実DBは専用コンテナー `safesql-oracle-recovery-20261120`（Oracle 26ai Free Lite）。試験用DB以外は変更しない。実画面・新インストーラー・別PCは未確認。

公式資料：

- https://www.nuget.org/packages/Oracle.ManagedDataAccess/23.26.400
- https://docs.oracle.com/en/database/oracle/oracle-database/26/odpnt/DataReaderPublicMethods.html
- https://docs.oracle.com/en/database/oracle/oracle-database/21/odpnt/DataReaderGetChars.html

OracleのFree Distribution, Hosting, and Use Terms（取得したパッケージ内LICENSE）と各依存部品のライセンス・通知を保存する。Oracle DLL自体は改変しない。

## 全DB実行結果

`core/tests/run-all-db-matrix.ps1`：SQLite、Access、PostgreSQL 15、MySQL 8.4、MariaDB 11.4、SQL Server 2022、Oracle 26aiの専用DBを使用。全7種類同時JOINのSELECT（日本語の完全一致）1パターン、そのJOIN結果を全7接続へINSERT/UPDATE/DELETEする21パターン、21組×双方向×3操作の126パターン、合計148パターンが成功（24.60秒、Rust統合試験1件内）。全147回の更新はロールバックし、未コミットの変更を取り消す。双方向試験では更新後・ロールバック後の値も照合した。

途中でSQL ServerとOracleのキー照合が一致しない事象を検出し、Oracleの安全に整数型へ対応できるNUMBERをINTEGER affinityで取り込むよう修正後、全件再試験した。高精度NUMBERは文字列のまま保持し、SQLite数値演算との差異を警告する。元DBと同じ演算・照合規則や複数DBの分散トランザクションを保証するものではない。

Oracleの接続設定は同梱のManaged Providerを使用。Oracle Client/ODBCのインストールは不要。既存Oracle接続のDBQ、ユーザー名、パスワード、TNS解決を引き継ぐ。DSN・汎用ODBC・未対応属性は引き続き拒否する。

## 誤更新防止・追加回帰

`cross-database-dml-safety.md` の承認条件を実装。coreにprepare/applyを分け、Rustが全件の承認内容を保持する。UIからはトークンと確認件数だけを渡す。WHEREなし拒否、キャンセル、0件、承認の一度限り・5分失効、再接続検出、変更前の値との照合、全件ロールバックを追加。SQL・使用パラメーターの編集後には再確認する。反映中の停止経路も維持する。

追加試験はcore 6件・本体5件・UI8件の19件が成功。回帰はcore通常115・SQLite39・直接DML10・従来反映3・本体51・UI177件が成功（合計395件）。環境が必要なignored試験はこの通常試験件数に含めない。

全DBマトリクスを拡張し、7種類それぞれの確認後の文字変更（大小文字を同一視する照合設定も使用）の拒否、OracleのOWNER付きSELECT/UPDATE、全42方向の変更前後の比較を追加した。合計199パターンが成功（統合試験1件内、52.35秒）。Oracleのナノ秒を含むTIMESTAMP/TIMESTAMP WITH TIME ZONEも文字列で正確に保持する追加パターンを確認した。

Windows操作用computer-useのAPIで既存アプリの画面取得・選択を確認できた。既存の設定・編集中SQLは変更しない。新しい検証用ビルドで受け入れ画面試験を進める。

## Windows画面の基本受け入れ（2026-11-22）

既存アプリと別のidentifier `jp.local.safesql.validation20261122` を使ったdebugビルドを起動。既存ユーザーの接続・資格情報・編集中SQLは変更していない。ローカルにコピーした架空のSQLite/Accessを使用。

15項目成功：独立起動、SQLiteファイル選択・登録・接続、Access登録・接続・日本語SELECT、SQLite→Access UPDATEの変更前後3行表示、件数未入力の反映無効、キャンセル後の実DB未変更、3件入力後の未コミット反映と値、Accessロールバック後の復元と比較の黄色表示、SQLiteのBEGIN/UPDATE/SELECT、SQLiteロールバックと復元値、結果3行のExcel保存、WHEREなしUPDATEの実行前拒否、0件確認で反映不可・閉じるのみ、Access検索結果からSQLiteへのINSERT3行の確認・未コミット反映・ロールバック、Access検索結果に一致するSQLite1行のDELETEの確認・未コミット反映・ロールバック。

Excelは `D:\VeqSQL-ui-20261122\result.xlsx`。比較キーはCustomerIDを選択し、神奈川県→東京都・京都府→大阪府・NULL→福岡県の復元差分を表示した。1280幅ではツールバーが横スクロールするため、後半のトランザクション操作は最大化して実施した。停止ボタンは右側に独立配置されている。

未確認：確認中の外部変更/期限切れ/連打/実行中停止をWindows画面から操作するシナリオ、実ファイルドロップ、製品版の実インストール・更新・別PC。これらの自動試験・実DB試験の成功とは区別する。199パターンの実DB試験に問題なし。画面の基本受け入れを区切りとして、指示済みのOS別ビルド準備に進む。

製品用（テストフックなし）ワーカーでもOracle10試験が成功（53.99秒）。TIMESTAMP/TIMESTAMP WITH TIME ZONEを含む追加値は12パターン。依存部品のライセンス・通知は `src-tauri/worker/oracle-licenses/` に収集済み。

Excel出力はZIP破損なし、メタデータ2行＋見出し＋結果3行、日本語値の完全一致を確認した。

追加の画面試験後、SQLiteを別の読み取り専用接続から照合し、新規201～203が0行、CityUpdatesが3行、ID1が神奈川県のままであることを確認した。INSERTは緑、DELETEの変更前行は赤で表示された。


## 最終配布候補

OS別設定分離後の現行候補はRC16。`platform-build-preparation.md` にインストーラー、サンプル、同梱EXE/ワーカーのSHA-256と未実施項目を記録。RC16同梱ワーカーそのものでOracle10件、Access6件、全7DB199パターン（52.36秒）が成功。通常395件と画面15項目も成功。製品版の実インストール・更新・別PCの確認までは完了扱いにしない。
