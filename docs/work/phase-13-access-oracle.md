> **要約（2026-11-22整理時点）**
>
> - Access／Oracleのワーカー・型・文字取得・停止・Txの開発履歴。失敗したODBC案も本文に残す。
> - Oracleの後続修正はManaged Providerを用いた別記録へ進んでいる。当時の制限を現行の制限と混同しない。
> - 最新の全DB試験と更新安全策は [oracle-managed-and-all-db.md](oracle-managed-and-all-db.md) と [cross-database-dml-safety.md](cross-database-dml-safety.md)。
> - 以下の詳細本文は変更せず保持しています。

# フェーズ13: Access・Oracleの正式対応

## Oracle CLOBの位置ずれ調査開始（2026-11-21）
- 依頼: `docs/specs/05-driver-odbc.md` に基づく長文の正確な取得に向け、不一致が単純なNUL混入か文字の欠落・位置ずれを伴うかを専用DBで調べる。
- 完了条件: 変化する合成文字列で異なる取得サイズのバイト列を比較し、原因の判定に必要な結果と制約を記録する。既存の安全策は維持する。
- 変更予定: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 調査継続。専用Oracle 26ai Free Lite（AL32UTF8）と Windows x64 Oracle ODBC 23.26、試験プロセス限定 UTF-8 設定で英数字の反復パターンを追加した。
- 検証: `core/tests/oracle_long_text_probe.ps1 -ManagedBinaryLobProbe` は長文不一致で失敗。1024バイト取得ではオフセット1023で本来の `I` が `x` に、500000バイト取得では4093で本来の `S` が `00` に置き換わり、いずれも直後の文字は元データと一致した。相違はそれぞれ97か所・24か所で、既存の反復 `x` の場合と同じ間隔。短文と埋込みNULは一致。専用コンテナー削除済み。
- 判断・申し送り: 少なくとも本構成では境界位置のバイトそのものが失われているため、挿入されたNULを除く方法では復元できない。`x` の値は直前の合成行と同じだが、その由来は未確定。安全な取得経路と実画面・停止・他構成は引き続き未検証。既存警告と比較拒否を維持し、製品・インストーラーを変更しない。追加依存なし。
- 変更: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle CLOBの不一致バイト調査開始（2026-11-21）
- 依頼: `docs/specs/05-driver-odbc.md` のOracle長文取得の正確性に向け、既知の .NET ODBC GetBytes 不一致を合成データで調査する。
- 完了条件: 専用Oracleで不一致前後のバイトを確認し、取得経路の改善に使える原因または未解決点を記録する。取得結果を正確と確認できるまで既存警告を維持する。
- 変更予定: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 調査継続。専用Oracle 26ai Free Lite（AL32UTF8）と Windows x64 Oracle ODBC 23.26、試験プロセス限定 UTF-8 設定で合成データを検証した。短文・NULL・埋込みNULは一致したが、長文は依然一致しない。
- 作業ログ・試験: `core/tests/oracle_long_text_probe.ps1 -ManagedBinaryLobProbe` を2回実行し、どちらも長文不一致で失敗。取得バイトの不一致前後を記録し、1024バイトバッファでは最初の不一致がオフセット1023、その後1024バイト間隔で計97か所。500000バイトバッファでは最初が4093、その後4094バイト間隔で計24か所。いずれも差異箇所は合成文字 `x` が `00` になっていた。専用コンテナーは両回とも終了・削除を確認。
- 判断・残件: バッファ境界に関係する可能性は高いが、実際のNULとの区別や欠落・位置ずれの有無、長文全般の復元方法は未確認。NULを除去する修正は適用しない。既存の警告・比較拒否を維持し、Oracleの正式対応は未完了。製品・インストーラー変更なし、追加依存なし。変更: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle CLOB取得の分割・一括比較開始（2026-11-21）
- 依頼: `docs/specs/05-driver-odbc.md` の文字列取得改善に向け、.NET ODBCのCLOB長文不一致を取得単位ごとに切り分ける。
- 完了条件: 専用Oracleの同じ長文を1,024バイトずつと大きなバッファで取得し、バイト単位で一致と最初の差異位置を比較する。試験設定はプロセス限定、製品未適用とし、専用環境を後片付けする。
- 変更予定: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 調査継続・実DB試験失敗。専用Oracle 26ai Free Lite（AL32UTF8）、Windows x64 Oracle ODBC 23.26、試験プロセス限定 `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` で実施。
- 結果: 同じ約10万文字CLOBの.NET ODBC `GetBytes` は、1,024バイトバッファで先頭から0始まり1,023バイト目、大きな500,000バイトバッファでも4,093バイト目から不一致。いずれも取得長100,006バイトは期待値と同じ。短文・NULL・埋込みNULは一致した。取得バッファの拡大だけでは解決しない。
- 試験: `core/tests/oracle_long_text_probe.ps1 -ManagedBinaryLobProbe` は失敗（長文2ケース不一致、短文・NULL・埋込みNULは一致）。専用コンテナーは識別を確認して停止・削除済み。
- 申し送り: 差異の原因は未確定。ODBCの事前バインド方式との相違、分割位置、他ドライバー・停止・同一Tx・画面を引き続き確認する。Oracle文字欠落警告と比較拒否を維持し、製品コードやインストーラーは変更していない。追加依存なし。
- 変更: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle製品ワーカーとCLOBバイナリ取得の適合調査開始（2026-11-21）
- 依頼: `docs/specs/05-driver-odbc.md` の結果取得を改善するため、製品ワーカーと同じ.NET `OdbcDataReader` でCLOBをバイナリ取得できるか調査する。
- 完了条件: 専用Oracleで日本語・補助平面文字・埋込みNUL・NULL・長文を順次取得し、厳密なUTF-8変換と元の値を比較する。失敗した場合も原因を記録し、未確認の設定を製品に適用しない。
- 変更予定: `core/tests/oracle_worker_probe.ps1`、`core/tests/oracle_long_text_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 調査継続・実DB試験失敗。専用Oracle 26ai Free Lite（AL32UTF8）とWindows x64 Oracle ODBC 23.26で、試験プロセスのみ `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` を指定し、製品ワーカーと同じ.NET `OdbcDataReader` の `SequentialAccess` と `GetBytes` を使った。
- 結果: 日本語・補助平面文字の短文、NULL、埋込みNULは一致したが、約10万文字の長文は取得した100,006バイトが期待長と同じでも内容が一致せず、試験に失敗した。取得長だけでは内容の正確さを保証できない。前回のODBC列事前バインドとは異なる経路であり、成功例を.NET逐次取得へ一般化しない。
- 試験: `core/tests/oracle_long_text_probe.ps1 -ManagedBinaryLobProbe` は3回とも失敗。初回は失敗箇所が不明で、段階と取得長を追加した再試験で長文の値の不一致を特定した。専用コンテナーは各回識別して停止・削除済み。
- 制約・申し送り: SQLGetDataの分割取得と事前バインドの違い、ドライバー設定・他構成、停止・同一Txと実画面は未解決。既存のOracle文字欠落警告・比較拒否を維持し、正式対応完了とはしない。製品コード・インストーラー変更なし、追加依存なし。
- 変更: 上記2診断スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle CLOB複数行・型混在の診断開始（2026-11-21）
- 依頼: `docs/specs/05-driver-odbc.md` のODBC結果取得について、前回のCLOBバイナリ診断を複数行・NULL・型混在・バッファ不足へ拡張する。
- 完了条件: 専用Oracleで値とNULLを行ごとに区別し、UTF-8厳密デコードと取得上限超過の検出を確認する。試験結果と製品適用の残件を記録し、専用環境を後片付けする。
- 変更予定: `core/tests/oracle_unicode_bind_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。専用Oracle 26ai Free Lite（AL32UTF8）とWindows x64 Oracle ODBC 23.26で、試験プロセスのみ `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` を使用。
- 結果: 同一結果のCLOB（バイナリ取得）とNCLOB（Unicode取得）について、順序を指定した3行の日本語・補助平面文字・NULL・埋込みNULを厳密なUTF-8変換を含め確認。5バイトバッファに10バイトを取得した場合、ODBCの情報付き成功と取得長により切詰めを検出した。前回のCLOB固定値5件と短文Unicodeも再確認。
- テスト: `core/tests/oracle_long_text_probe.ps1 -BinaryLobProbe` 成功。固定値5件、型混在・複数行1件、切詰め検出1件が成功、失敗0。診断用C#の単独コンパイル成功。専用コンテナーは識別を確認して停止・削除済み。
- 制約・申し送り: 製品コードの取得経路は未変更であり、別文字セット・ドライバー版、実際の大規模結果、停止、同一Tx、型情報の信頼性、実画面・Excelとインストーラーは未検証。Oracleの既存警告と比較拒否を維持し、正式対応完了とはしない。追加依存なし。
- 変更: `core/tests/oracle_unicode_bind_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。インストーラー更新なし。

## Oracle CLOBバイナリ取得の追加診断開始（2026-11-21）
- 依頼: 既知のOracle CLOB文字欠落を調査し、バイナリ取得が多様な文字・長さで原文を保持できるか専用DBで確認する。
- 完了条件: 試験プロセスだけにUTF-8設定を適用し、ASCII、日本語、補助平面文字、埋込みNULおよび長文の取得結果を比較する。結果は製品適用の根拠と区別し、専用環境を後片付けする。
- 変更予定: `core/tests/oracle_unicode_bind_probe.ps1`、`core/tests/oracle_long_text_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 状態: 一部完了。Oracle 26ai Free Lite（AL32UTF8）とWindows x64 Oracle ODBC 23.26で、診断プロセスのみ `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` とし、CLOBをバイナリに事前バインドして比較した。
- 結果: ASCII、日本語、補助平面文字から始まる長文、長文途中の日本語と補助平面文字、埋込みNULの5件が期待UTF-8バイト列と完全一致。短文Unicodeの既存診断も成功。専用コンテナーは識別を確認して停止・削除済み。
- 試験: `core/tests/oracle_long_text_probe.ps1 -BinaryLobProbe` 成功（5件一致、失敗0）。診断用C#の単独コンパイル成功。コンパイル確認の初回コマンドはUNCパスの変換ミスで失敗し、PowerShellのUTF-8読み込みに修正して成功した。
- 判断・申し送り: 限定設定・固定値での結果であり、別文字セット・ODBC版・NULL・多数行・型混在・上限・停止・同一Txや実画面は未検証。バイナリ取得の型識別、文字コード決定、厳密なデコードと製品ワーカー統合も未実施。既存のOracle警告と比較拒否を維持し、正式対応とはしない。
- 変更ファイル: 上記2試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。製品コードとインストーラーは変更なし。

## Oracle長文警告の試用版反映開始（2026-11-21）
- 依頼: 通常Oracle ODBCとワーカーの文字置換・欠落警告を最新の試用インストーラーへ反映する。
- 完了条件: コア・UI・Tauriの回帰試験とインストーラービルドを行い、成果物と未検証事項を記録する。CLOBの正確な取得が未解決であることは明記する。
- 変更予定: 試用インストーラー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 試用インストーラー `dist/SafeSQL_0.1.0_x64-oracle-text-warning-preview-20261121-setup.exe` を生成。SHA-256 `6090EAB2F0D3C3133B8379666B65F82384B603D68530B77D79E3D9D38071D804`、ビルド元とコピー先が一致。読取専用のアーカイブ一覧でアプリとODBCワーカーの同梱を確認した。Oracleドライバーは同梱していない。
- 検証: コア単体104件成功・4件環境依存対象外、UI133件成功、Tauri34件成功・23件環境依存対象外、NSISビルド成功。依存側SQLxに非推奨・未使用の警告が残る。追加依存なし。
- 未検証・申し送り: この試用版のインストール操作、Windows実画面、別PCは未実施。CLOBの文字欠落は未修正で、Oracle全結果の警告と比較拒否は暫定対策。正式対応版ではない。[OracleのUnicodeサポート](https://docs.oracle.com/en/database/oracle/oracle-database/26/odbcd/unicode-support.html)を確認し、未検証のクライアント設定は製品へ適用していない。
- 変更: 上記試用インストーラー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle長文保護の実DB再検証開始（2026-11-21）
- 依頼: 前回の起動時間切れを踏まえ、専用Oracleの起動待ちを調整して、通常ODBCの警告と比較拒否を実DBで確認する。
- 完了条件: 専用Oracle実DBで警告・比較拒否を検証し、文字欠落の既知の失敗と結果を区別して記録する。専用環境は後片付けする。
- 変更予定: `core/tests/oracle_long_text_probe.ps1`、必要な試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部検証。専用Oracle 26ai Free Lite / Oracle ODBC 23.26 x64で、通常Rust ODBC経路のCLOB結果に警告が付き、比較エビデンスを拒否することを確認した。約5万文字の日本語・補助平面文字を含むNCLOBは完全一致し、警告付きで後続SELECTも成功した。
- 試験結果: 3件中2件成功、1件失敗。残した完全性試験では同じ規模のCLOBが再び不一致となり、文字取得の問題は未解決。NCLOBの成功は今回の値・構成に限定される。Oracle製品ワーカー、他のOracle環境、Windows画面・インストーラーは今回未検証。
- 起動改善: 前回の4分程度の固定回数制限を経過時間による最大600秒に変更し、今回の遅い起動を待って試験できた。専用コンテナーは削除済み。追加依存・製品コード・インストーラー更新なし。
- 変更: `core/tests/oracle.rs`、`core/tests/oracle_long_text_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Rust ODBC経路の長文Unicode確認開始（2026-11-21）
- 依頼: Unicode列バインドを用いる既存Rust ODBC経路について、短文だけでなく上限内のCLOB・NCLOBと補助平面文字を専用Oracle実DBで確認する。
- 完了条件: NULL・複数行・長文の完全一致と切詰め警告、後続SELECTを確認し、失敗時はそのまま記録する。製品ワーカーとは分けて評価する。
- 変更予定: `core/tests/oracle.rs`、専用試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 作業中: 専用Oracle 26ai Free Lite / ODBC 23.26の既定設定で、Rust ODBCの約5万文字CLOBが完全一致せず試験失敗。試作を安全な取得経路として扱えない。通常ODBC経路でもOracle結果に警告を付けて比較を拒否する保護を追加する。文字欠落も警告文に含める。
- 結果: 一部実装。通常Rust ODBCのOracleクエリ結果にも警告を付け、既存の比較拒否・画面・Excel警告へ接続。日本語・英語の警告に欠落の可能性を追加した。文字取得そのものは未修正。
- 検証: 専用Oracle 26ai Free Lite / ODBC 23.26 x64で長文CLOBの完全一致試験が失敗。後続のNCLOB・NULL・接続再利用の確認は失敗により未実施。新しい保護の単体テスト1件、UI133件、Oracleテストのコンパイルが成功。保護追加前のコア全機能単体103件成功・4件対象外、その後は対象単体1件のみ再実行。
- 再試験の失敗: 保護追加後の実DB再試験では専用Oracleコンテナーが起動制限時間内にhealthyにならず、テスト未実行。専用コンテナーは削除済み。実DB上での警告・比較拒否、Windows画面・インストーラーは未検証。初回の文字列一括更新スクリプトは入力エンコーディングの不一致で失敗し、ファイル変更前に停止したためパッチで更新した。
- 変更: `core/src/drivers/odbc.rs`、`core/src/types.rs`、`core/tests/oracle.rs`、`core/tests/oracle_worker_probe.ps1`、`core/tests/oracle_long_text_probe.ps1`、`ui/app.js`、`ui/i18n.js`、UIテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。依存追加なし、インストーラー未更新。

## 現行Oracleワーカーの専用DB回帰開始（2026-11-21）

作業開始（2026-11-21）: Oracleの製品候補ワーカー経由で大きな整数・高精度小数・NULL・日本語を取得し、JSONとExcel読み戻しまで検証する。専用Oracle DBのみを使用し、必要に応じて修正する。予定: `src-tauri/src/main.rs` の試験、`core/tests/oracle_worker_probe.ps1`、本記録と引継ぎ。

作業開始（2026-11-21）: 製品候補の隣接ワーカー選択経路でOracleへ接続し、長時間SQLの停止、後続SQL中止、結果不明、未コミット変更の明示的破棄と再接続を専用DBで検証する。予定: `src-tauri/src/main.rs` の試験、`core/tests/oracle_worker_probe.ps1`、本記録と引継ぎ。

作業結果（2026-11-21）: 一部検証。専用Oracle 26ai Free Lite（23.26.0）とOracle ODBC 23.26 x64で、製品候補ワーカーを模擬アプリの隣に配置し、製品候補のワーカー選択経路から接続。未コミットINSERT後の長時間SELECTへ停止を要求し、後続INSERTを実行せず結果不明とすることを確認。接続を明示的に破棄して再接続し、専用表が空であることを確認した。すべてのSQLの停止やロールバックを保証するものではない。
- テスト: `oracle_worker_probe.ps1 -WorkerExe <製品候補ワーカー> -ConnectOnly -PackagedBoundary` は接続試験1件と製品候補Tauri境界1件成功・失敗0。Tauri全機能Clippy成功。試験用コンテナーとワーカーは削除済み。
- 未検証: 実際のインストーラーによるワーカー配置・起動、Windows実画面、通信断、別PC。手動ロールバックやロック待ちの製品候補経路は今回未実施。Oracleドライバーは同梱せず、インストーラー未更新、追加依存なし。
- 変更: `src-tauri/src/main.rs`（試験のみ）、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 依頼: Access・Oracle正式対応の残件として、現行コードのOracle接続・SQL・トランザクション・停止と復旧を専用DBで再確認する。
- 完了条件: 取得済みOracle公式Free Liteの一時コンテナーと既存64bit ODBCを使い、試験結果と未検証項目を記録する。業務DBは使わず、専用コンテナーと一時資格情報を試験後に削除する。
- 変更予定: 必要な試験または修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

### 結果（2026-11-21）
- 状態: 一部検証。専用Oracle 26ai Free Lite（23.26.0）とOracle Instant Client ODBC 23.26 x64で、テスト用フックを含まないx64製品候補ワーカーを使用。接続・大量結果・カタログ・別スキーマ・トランザクション・停止と復旧を再検証した。
- テスト: `core/tests/oracle_worker_probe.ps1 -WorkerExe <製品候補ワーカー> -TauriBoundary -TwoSchemas` はOracleワーカー9件と試作Tauri境界1件成功・失敗0。サーバー停止専用試験1件は対象外。ロック待ち更新の停止要求後、結果不明まで約4.5秒、長時間SQLでは約8msだったが、DB側の停止完了時間を保証しない。
- 後片付けの失敗と改善: コンテナー削除時のDockerテンプレート引用がPowerShellで解釈され、初回の削除確認に失敗。Docker inspectのJSONで専用ID・名前・ラベルを照合してから削除し、一時ワーカーも残っていないことを確認した。
- 未検証: インストーラーに同梱された製品構成・別PC・Windows実画面、通信断、DB側停止完了の保証。Tauri境界は試作機能で明示したワーカーを使用し、正式対応完了とはしない。Oracleドライバーは同梱せず、製品コード・インストーラー変更なし、追加依存なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 停止・強制終了エラーの日英対応開始（2026-11-21）
- 依頼: 日英切替時、複数DB結合の停止・強制終了に必要な案内を選択言語で表示する。接続名・SQL・未知のDB原文は翻訳しない。
- 完了条件: 停止対象変更、実行ID違い、要求失敗などの既知のアプリ文言を日英で検証する。変更予定: `ui/i18n.js`、画面テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

- 状態: 一部完了。停止対象の変更、別の実行との競合、要求失敗・結果不明など8種類の既知の強制終了エラーを英語へ翻訳。日本語では原文を保ち、接続名を含む未知のDBエラーは変更しない。
- テスト: `node --test ui/tests/*.test.cjs` は122件成功、失敗0、対象外0。実画面での日英切替とインストーラー経由は未実行。英語対応はアプリ全体で未完了。依存追加なし、インストーラー更新なし。
- 変更: `ui/i18n.js`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。申し送り: 他の動的メッセージの英語化と実画面確認を継続する。

## 開始（2026-11-20）
- 依頼: AccessとOracleの接続、SQL、カタログ、トランザクション、型、Excel、停止と復旧を専用環境で検証・改善し、実機・インストーラーも確認する。言語切り替えにも対応する。
- 完了条件: 各DBの対象バージョン・ドライバー・配布条件を明示し、依頼された機能・重いSQL・停止・復旧・Windows画面・Excel・インストーラーを検証する。実DB、実機、別PC等で未確認なら正式対応完了にしない。
- 変更予定: ODBCドライバー・共通型・画面・Tauri・Excel・テスト・仕様書・インストーラー、作業記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。不要な機能は追加しない。

## 専用Accessの接続画面検証開始（2026-11-20）
- 依頼: Accessファイルを指定する接続画面から、専用Accessファイルへの接続とSQL実行をWindows実アプリで確認する。
- 完了条件: 分離設定のアプリでファイル選択・接続テスト・保存・接続・SELECT結果を確認し、失敗や未検証項目を記録する。変更予定: 専用の一時Accessファイル、検証用ビルド、必要に応じてUI・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。業務DBは使用しない。
- 作業中: 接続テストは成功したが、先頭の `--` コメント付きSELECTをAccess ODBCがSQLSTATE 42000で拒否。Accessの `#日付#` と文字列・識別子を保ちながらコメントを除去し、文分割とパラメータ判定もAccessに合わせる。変更予定: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/odbc.rs`、専用Accessテスト、記録。既存DBへの影響を回帰確認する。

## Accessコメント付きSQLと接続画面（2026-11-20）
- 状態: 一部完了。Access ODBCに渡す際のみ `--` と `/* */` コメントを空白化し、文字列・引用識別子・`#日時#` 内は保持する。Access専用の文分割とパラメータ判定を追加し、他DBと公開Driverインターフェースは変更しない。結果タブの表示用SQLは元のコメントを保持する。
- 実画面: 分離したWindowsアプリで専用 `.accdb` を参照して選択し、接続テスト・保存・接続を確認。初回はコメントによるSQLSTATE 42000を確認し、修正後はコメント付きSELECT→UPDATE→比較で変更前後と色分けを確認。画面からのAccess比較Excel出力は、保存ダイアログの入力要素を操作ツールが取得できずキャンセルしたため未検証。
- 実DB: `core/tests/access_full_probe.ps1` は21件成功・失敗0・1件対象外。追加したテストでコメント、文字列中のコメント記号、日時とバインドパラメータ、複数文を検証。`cargo test -p safesql-core --all-features --locked --offline` は122件成功・82件対象外・失敗0。UI106件成功。Clippy成功（依存側の警告あり）。
- 試験用 `.accdb` は削除済み。対応する64バイトのロックファイル `C:\Users\t-yam\AppData\Local\Temp\safesql-ui-access-3131bbde67bf483c88254611330b8e6c.laccdb` は残存しており削除していない。
- 未検証・残件: Access画面からのExcel保存、Oracle実DB、ODBCのドライバー側停止、通信断、別PCとインストール操作。Oracle環境のDockerエンジンは応答せず、今回実DB試験を実行できなかった。正式対応完了とはしない。依存追加なし。
- 変更: `core/src/sqlutil.rs`、`core/src/conn.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/odbc.rs`、`core/tests/odbc.rs`、`docs/specs/05-driver-odbc.md`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 試用インストーラー: `dist/SafeSQL_0.1.0_x64-access-comments-preview-20261120-setup.exe`。NSISビルド成功、SHA-256 `A87D264F0F7A5ECDB1A99EE85E635CC52479859DEDC02EF0D2E070BD2CA0D35E`。インストール・別PCは未検証。

## Oracle接続画面の分離検証開始（2026-11-20）
- 依頼: Oracle接続画面で直接指定と `tnsnames.ora` 指定の入力・保存・再編集を確認する。公式ODBCドライバーは登録済みだが、専用Oracle実DBは現在利用できないため接続成功とは扱わない。
- 完了条件: 分離アプリで各入力項目と保存・再編集を確認し、接続テストなしと未確認環境を記録する。変更予定: 専用の検証用 `tnsnames.ora`、必要に応じてUI・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Oracle接続画面の分離検証（2026-11-20）
- 状態: 一部完了。分離したWindowsアプリで、登録済み64bit Oracle ODBCドライバーの候補表示を確認。直接指定のホスト・既定ポート・サービス名を保存して再編集し、値が保持されていることを確認した。
- 専用 `tnsnames.ora` を参照操作で選択し、接続名を保存・再編集して保持を確認。存在しない接続名の接続テストは、Oracle接続前に「指定した接続名が見つかりません」と表示された。専用ファイルと空フォルダーは削除済み。
- 制限: 専用Oracle DBは利用できず、直接指定・実在する別名での接続、SQL・Tx・停止・復旧は未実施。画面は分離ビルドでの確認であり、インストーラー経由・別PCは未確認。今回、製品コードとインストーラーに変更なし、追加依存なし。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 環境調査（2026-11-20）
- 作業開始（2026-11-20）: Dockerエンジン復旧と以前の専用コンテナー不在を確認。取得済みOracle公式Free Liteイメージを専用の一時コンテナーで起動し、ローカルDBの準備とODBC接続を再検証する。ログや記録に資格情報を出さず、停止・結果不明は分離して扱う。予定: 専用コンテナーと試験コード、本記録と引継ぎ。
- 状態: 一部検証。Docker Engine 29.2.1で取得済みOracle公式AI Database 26ai Free Liteイメージ（`23.26.0`）を専用コンテナーで起動し、健康状態とWindowsからlocalhostのリスナーポートへの到達を確認。コンテナー内に専用ユーザーを準備した。
- Oracle Instant Client SQL*Plus 23.26.4.0.0 x64は、Windowsから同じ専用DBに接続し、SELECTを実行できた。Oracle ODBC 23.26.4.0.0 x64は分離ワーカー経由で2回試行し、ともに20秒の接続制限時間を超過。ワーカーを終了し、Oracle ODBC経由の接続・SQL成功とは扱わない。ポート到達とSQL*Plus成功から、DB側と一般的なネットワーク到達性は確認できたが、ODBC固有の設定・ドライバー・呼び出し環境を含む原因は未特定。
- 失敗と改善: 最初のPowerShell試験はUTF-8の先頭コメントがWindows PowerShellで誤読され、SQL*Plus用引数が認識されずODBC試験が再実行された。コメントをASCIIに変更。次にSQL*Plus実行ファイルの位置を誤ったため失敗し、既存の専用SQL*Plus配置へ修正して成功。認証情報やSQL*Plus原文は出力・記録していない。
- コンテナーとワーカーの終了・コンテナー自動削除を確認。Oracle公式 [Database Free](https://www.oracle.com/database/free/) と[公式レジストリのFree Lite](https://container-registry.oracle.com/ords/ocr/ba/database/free) の試用・開発向け案内を参照し、配布物には同梱しない。Oracle ODBCによる製品接続・SQL・停止・実画面・インストーラーは未検証で、正式対応ではない。Access・既存Office・Oracle登録は変更していない。
- 変更: `core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存・製品コード・インストーラー変更なし。
- 作業開始（2026-11-20）: Oracle公式ODBC ZIPに存在する英語リソース `sqresus.dll` が、登録済みの専用Instant Clientフォルダーに存在しないことを発見。公式ZIPと取得済みハッシュを確認して不足分のみ復元し、既存の登録・Officeは変更せず、専用Oracle DBで再試験する。停止の原因とは断定しない。
- 状態: 専用Oracle環境で接続の二つの障害を確認・修正。公式ODBC ZIP（SHA-256 `621ED172606C2C1E6AF9B5D13F0567E536D0960EA47AADBEF8208A0E86D81548`）から不足していた `sqresus.dll` のみを専用Instant Client 23.26.4.0.0 x64へ追加したところ、以前の接続時間切れが解消。追加DLLのSHA-256は `BD6411CA998FB67F84E67FA6E82AA41451ED16870C4A8D1DF5D224B4EB225D2B`。既存のOracle登録やOfficeは変更せず、製品にドライバーを同梱していない。
- さらに、このOracle ODBCドライバーは接続先、ユーザー名、パスワードの値を波括弧で囲むとそれぞれ接続に失敗した。Oracleドライバーの設定だけ、値を安全に検証したうえで波括弧なしに変換するよう修正。セミコロン・波括弧・前後の空白・改行等を安全に扱えない資格情報は値を表示せず拒否する。Oracleの接続テスト用SQLを `SELECT 1 FROM DUAL` にした。
- 検証: Oracle AI Database 26ai Free Lite（イメージ23.26.0）とOracle ODBC 23.26.4.0.0 x64の専用環境で、通常コア経由の接続・接続テスト・再接続、直接指定・tnsnames指定、日本語パラメータINSERTとロールバック、大きな整数・38桁小数・NULLを含む6試験成功。試作ワーカーの接続・SELECT・終了も成功。Access専用実DB回帰27件成功、ODBC関連単体8件成功・2件対象外、標準Tauriチェック成功。専用Oracleコンテナーは終了・自動削除した。
- 失敗と改善: 資格情報と接続先をそれぞれ波括弧で囲む対照3件は接続失敗、囲まない対照は成功。最初の高精度テストはOracleが末尾の小数ゼロを表示しないことを値の欠損と誤判定したため、末尾が非ゼロの38桁値に変更して正確な値を確認。テストは無効化していない。
- 制限: セミコロン等を含むOracle資格情報は現状使用不可。Oracle SQL実行の全型、更新・削除・コミット、ツリー、実画面・コピー・Excel・停止・ロック待ち・通信断・別PC・インストーラーは未検証。小数末尾ゼロの書式は保持されない。正式対応完了とはしない。追加依存なし。今回インストーラー未更新。
- 変更: `core/src/drivers/odbc.rs`、`core/tests/oracle.rs`、`core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、`src-tauri/src/main.rs`、本記録と引継ぎ。
- 作業開始（2026-11-20）: 専用Oracle実DBでツリーのテーブル・ビュー・列・複合主キー・インデックス、更新・コミット・削除、読取専用、高精度数値のExcel読み戻しを検証し、結果と取得できない機能を明確にする。予定: `core/tests/oracle.rs`、必要なODBC実装と本記録。
- 途中記録: Oracle実DBのテーブル・ビュー・列・複合主キーは取得できたが、インデックスフォルダーが存在せずテスト失敗。接続ユーザーの `USER_INDEXES` を使う一覧を追加し、取得不能時はツリーに表示するよう修正。専用Oracle実DB8件、専用Access回帰27件、UI自動114件が成功。通常版の試用インストーラーを更新する。
- 状態: Oracleのインデックス一覧を追加。接続ユーザーが所有するインデックスの名称とテーブル名を取得し、取得失敗や上限超過を空一覧として扱わず通知する。表名とインデックス名の組で内部キーを区別する。
- 検証: 専用Oracle AI Database 26ai Free Lite・Oracle ODBC 23.26 x64で、接続・接続テスト・直接／tnsnames・再接続、日本語バインドとロールバック、更新・コミット・削除、読取専用、テーブル・ビュー・列・複合主キー・インデックス、高精度整数と38桁小数のJSON／Excel読み戻しを含む8試験成功。Access専用実DB27件とUI自動114件成功。初回はインデックス未表示で1件失敗し、修正後に8件全て成功。専用コンテナーの終了・削除を確認。
- 試用NSIS `dist/SafeSQL_0.1.0_x64-oracle-preview-20261120-setup.exe` を通常版構成でビルド。5,622,033バイト、SHA-256 `EB8F42D7BB4B9870EA695F6531B6B55702B3CA6BE7E51C39A565E5E59E15D4D6`。Oracleドライバーと試作停止ワーカーは同梱しない。
- 制限: Oracleのインデックスは接続ユーザー所有分のみ。Oracle実画面、Windowsクリップボード・比較エビデンス、複数スキーマ同名・特殊識別子、通信断・ロック待ち・DB側停止、インストール・別PCは未検証。セミコロン等を含む資格情報は使用不可。正式対応完了ではない。追加依存なし。
- 変更: `core/src/drivers/odbc.rs`、`core/src/drivers/odbc/catalog.rs`、`core/tests/oracle.rs`、試用NSIS、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 作業開始（2026-11-20）: Oracleの引用符付き表と、大文字・小文字だけが異なる列を含む複合主キーを専用実DBで検証する。列を混同する場合はOracleの識別子比較を修正し、Accessの回帰も確認する。予定: `core/tests/oracle.rs`、必要なODBCカタログ処理、本記録。
- 状態: Oracle ODBCのSQLPrimaryKeysは引用符付き混在大小文字の表で空結果を返し、主キーなしと誤表示する問題を再現。接続ユーザー所有表の主キーを `USER_TABLES`・`USER_CONSTRAINTS`・`USER_CONS_COLUMNS` から表名をバインドして取得し、大小文字を厳密に比較するよう変更。所有表で主キーがない場合と、所有表として確認できず取得不能の場合を区別する。
- 検証: 専用Oracle 26ai Free Lite・ODBC 23.26 x64で、引用符付き表の `a` と `A` を区別し、複合主キー `(B, a)` の列順を確認。主キーなし表も確認し、Oracle実DB10試験成功。初回と診断再試行は主キーが全列で未表示となって失敗し、修正後は成功。Access専用実DB27件成功、標準Tauriチェック成功。専用Oracleコンテナーを終了・自動削除。
- 制限: 主キーのOracle専用照会は接続ユーザー所有表に限定。複数スキーマに同名の表がある場合の列の分離、他ユーザーの表、Oracle実画面・DDL・比較・停止・通信断・別PCは未検証。今回インストーラー未更新、依存追加なし。正式対応完了ではない。
- 変更: `core/src/drivers/odbc/catalog.rs`、`core/tests/oracle.rs`、本記録と引継ぎ。
- 作業開始（2026-11-20）: 現行ODBCツリー仕様はスキーマ階層を持たないため、専用Oracle内で2ユーザーに同名表を作り、表・列・主キー・補完が混ざらないか検証する。曖昧な場合に別スキーマの情報を誤表示しないようにし、未対応範囲は通知する。予定: `core/src/drivers/odbc/catalog.rs`、`core/tests/oracle.rs`、専用試験スクリプト、作業記録。
- 状態: 2ユーザーが各自同名表を持ち、一方から他方にSELECT権限がある専用Oracle環境で、他スキーマの列が混ざる問題を再現。現行のスキーマ階層なしODBC仕様を維持し、同名表が異なるスキーマにある場合、Oracleの表一覧・該当列・補完情報を混ぜずに、スキーマを区別できないエラーを返す。ODBCメタデータからスキーマを取得できない場合と、10万件超も明示的に中止する。
- 検証: 修正前の専用Oracle実DB試験は別スキーマ列の混入で失敗。修正後、2スキーマ同名表の一覧・列・補完を含む11試験が2回成功。Access実DB回帰27件成功、標準Tauriチェック成功。専用Oracleコンテナーは終了・自動削除。試験で一時認証情報は記録していない。
- 制限: これはスキーマ別表示の実装ではない。同名が1組でもあれば表一覧・補完全体を表示できず、対象列も開けない。スキーマ別操作・他ユーザー所有表の主キー、Oracle実画面・停止・通信断・別PCは未完了。今回インストーラー未更新、依存追加なし。
- 変更: `core/src/drivers/odbc.rs`、`core/src/drivers/odbc/catalog.rs`、`core/tests/oracle.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、引継ぎ。
- 作業開始（2026-11-20）: 専用Oracleと分離ODBCワーカーで長時間SELECTへの停止要求、待機中の応答、結果不明、手動破棄・再接続後のSELECTを確認する。DB側停止を即時保証せず、応答しない場合は専用ワーカーの緊急終了を行う。予定: `core/tests/oracle_worker_connect.rs`、試験スクリプト、本記録、引継ぎ。
- 状態: Oracle 26ai Free Lite・Oracle ODBC 23.26 x64の専用環境で、試作分離ワーカーの長時間SELECTに停止を要求。2回の試行では要求後それぞれ約16ms・7msで結果不明の応答が返り、明示的な停止失敗の通知はなかった。未確定の接続は再利用を拒否し、破棄後に新規接続してSELECTできた。停止完了や今後の即時応答を保証するものではない。
- 未コミットINSERT後の長時間SELECTと後続INSERTを含む試作Session試験では、停止後に後続SQLが実行されず、明示的ロールバック後に両INSERTが残っていないことを確認。停止に応答しない場合は専用ワーカーを15秒後に強制終了する監視を試験に設けた。専用Oracleワーカー関連3試験成功。試験後、専用コンテナーとワーカーが終了したことを確認。
- 制限: 分離ワーカーは試作で、通常製品・Oracle実画面には未統合。Oracleのロック待ち、通信断、更新・コミット中の停止、別PC・インストーラーは未検証。プロセス終了前に接続結果を確定せず、ユーザーが判断して手動復旧する必要がある。追加依存・製品コード・インストーラー変更なし。
- 変更: `core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 作業開始（2026-11-20）: 専用Oracleで別接続が未コミット更新を保持し、同じ行の更新待ちを発生させる。試作ワーカーから停止を要求し、結果不明・ロック解除・ロールバック・後続更新を検証する。停止しない場合は専用ワーカーを時間制限後に終了する。予定: `core/tests/oracle_worker_connect.rs`、本記録、引継ぎ。
- 状態: Oracle 26ai Free Lite・Oracle ODBC 23.26 x64で、別接続の未コミット更新が保持する行ロックを作成し、試作ワーカーで同じ行のUPDATEが1秒以上待機することを確認した。停止要求後約1,779msで結果不明の応答が返り、明示的な停止失敗の通知はなかった。
- ロック所有側と待機側をそれぞれ明示的にロールバック後、値が元に戻ったことを確認。待機側の同じ接続で次のUPDATEとコミットを行い、所有側の接続から更新後の値を確認した。長時間SELECTやトランザクションの既存試験と合わせ、試作ワーカー実DB4件成功。
- 制限: 1環境・1試行であり、すべてのロック待ちや即時停止を保証しない。SQL結果は停止時に不明として扱う。通常製品・Oracle実画面・通信断・コミット中停止・別PC・インストーラーは未検証。専用コンテナーとワーカーの終了・削除を確認。追加依存・製品コード・インストーラー変更なし。
- 変更: `core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 専用Accessファイルで長文取得の切詰め警告と比較拒否を検証し、既存のAccess回帰も確認する。予定: `core/tests/odbc.rs`、必要な修正、本記録と引継ぎ。

- 状態: 一部検証。専用 `.accdb` の10万文字を超える長文をODBCで取得し、切詰め・警告・比較エビデンスの拒否を確認した。追加依存なし。
- 検証: 64bit Access ODBCとACE OLE DBを使う専用ファイルで、長文、主キー、Tx、精度、ロック、複数DB結合取込を含むAccess実DB回帰27件成功・0件失敗・1件対象外。専用ファイルは試験後に削除。
- 未検証: 画面操作・Excel出力までの長文の一連操作、Oracleで同じ長文条件、別PCとインストーラー。Accessのすべてのドライバーやファイル形式を保証しない。インストーラーは今回未更新。
- 変更: `core/tests/odbc.rs`、本記録、`docs/work/phase-16-federated-query.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 既存のOracle Database Free専用コンテナーとODBCドライバーで長い文字列の取得を検証し、切詰めの警告と比較拒否、取得不能な場合の安全なエラーを確認する。専用環境のみ使用し、検証後に削除する。予定: `core/tests/oracle.rs`、必要な修正、専用試験スクリプト、本記録と引継ぎ。

- 状態: 一部検証。専用Oracle Database 26ai Free Lite・Oracle ODBC 23.26 x64の標準経路で100,001文字のCLOBを取得し、切詰め・警告・比較エビデンスの拒否、同一接続での後続SELECTを確認。
- 検証: 専用Oracle実DBの接続、複合主キー、2スキーマ、Tx、精度、読取専用を含む12件成功・0件失敗。検証専用コンテナーは識別情報を照合し停止・削除済み。追加依存なし。
- 利用条件: 使用済みの公式FreeイメージはOracle Free Use Terms and Conditionsが適用される。公式リポジトリ: https://container-registry.oracle.com/ords/ocr/ba/database/free 。
- 未検証: OracleのすべてのCLOB文字種・長さ・クライアント版、実画面とExcel出力までの一連操作、別PC・インストーラー。標準Oracleの重いSQLでの停止は未完了。インストーラーは今回未更新。
- 変更: `core/tests/oracle.rs`、`core/tests/oracle_long_text_probe.ps1`、本記録、`docs/work/phase-16-federated-query.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: Oracle試作ワーカーのツリー・補完を統合するため、ODBCカタログと転送上限を再確認する。仕様06はODBCカタログAPIの使用と補完用スキーマの1回の取得を求める。変更予定: 試作ワーカー、試験、記録。
- 調査: 現在の試作ワーカーの通常SQL結果は最大1,000行・約1 MiBであり、カタログSQLを通常SQLとして使うだけでは仕様の最大100,000列を取得できない。黙って切り詰める実装は追加しない。列カタログ専用の単一取得・容量上限と、所有スキーマを含めた衝突検出を設計する必要がある。実装・テスト・インストーラー更新は未実施。

作業開始（2026-11-20）: 試作ODBCワーカーにOracle列カタログ専用の単一SQL・上限付き転送を追加し、1000行を超える結果と通常SQL制限の維持を専用Oracleで検証する。ツリー統合と同名衝突処理は別途必要。予定: ワーカー、転送、専用試験、作業記録。
- 状態: 一部実装。試作ワーカーに `OracleColumns` を追加し、Oracleの `ALL_TAB_COLUMNS` を単一SQLで取得して所有者、表、列、型、列順を転送する。通常SQLの1000行制限とは別に最大100,000行・文字データ16 MiB・シリアライズ64 MiBの上限を設け、超過時は成功として返さず接続状態を不明とする。受信行は最大96 MiBに制限する。
- 専用Oracle 26ai Free Lite・ODBC 23.26 x64で28,155列の取得に成功。試作Oracle試験6件成功・サーバー停止試験1件対象外。コア回帰85件成功・4件対象外、専用Access試作ワーカー統合12件成功。ワーカーは専用試験スクリプトでソースから一時ビルドするよう変更。追加依存なし。
- 失敗と改善: Access試験の初回は共有ドライブ上の既定ビルド先でアーカイブ作成に失敗。`CARGO_TARGET_DIR` をローカルに指定して再実行し成功。テストは無効化していない。
- 制限: ツリー・補完との統合と同名衝突の検出は未実装。100,000行・16 MiB超過の実DB試験、権限不足、メタデータ停止時のDB側キャンセル、実画面、通常版、別PCは未検証。カタログ取得中の停止は結果不明となりうる。専用Oracleは停止・ID照合後に削除。標準インストーラーは試作ワーカーを含まず、今回更新していない。
- 変更: `core/tests/odbc_worker_prototype.cs`、`core/src/experimental_odbc_worker.rs`、`core/src/experimental_odbc_session.rs`、`core/tests/oracle_worker_connect.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 試作Oracleワーカーの列カタログを補完用スキーマに接続する。所有者が異なる同名表は混ぜずにエラーとし、識別子の大文字小文字・列順・既存上限を維持する。予定: 試作ドライバー、設定判定、専用試験、記録。
- 状態: 一部実装。Oracle接続の判定を既存ODBC判定と共用し、試作ワーカーの列カタログから補完用スキーマを構築する。所有者の異なる同名表は混在させずエラーにし、列順・大文字小文字・最大5000表を維持。Accessと汎用ODBCの経路にはOracle SQLを送らない。
- 検証: 2スキーマを用意した専用Oracle 26ai Free Lite・ODBC 23.26 x64で、特殊文字を含む表の補完用列と、同名表の検出を確認。試作Oracle実DB試験7件成功・サーバー停止試験1件対象外。専用Access試作ワーカー12件成功。コア単体86件成功・4件対象外。標準コアの `cargo check --locked --offline` 成功。
- 制限: Oracle試作ワーカーのツリー、主キー・インデックス表示、カタログ取得中のDB側停止、容量超過、実画面、標準製品、別PCは未検証または未実装。同名がある場合、現行のフラットな補完一覧全体が利用不可になる。試作ワーカーは標準インストーラーに未採用で、今回は更新していない。追加依存なし。専用Oracleコンテナーは停止・ID照合後に削除。
- 変更: `core/src/experimental_odbc_driver.rs`、`core/src/conn.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/odbc.rs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。Rust整形により変更ファイルの既存部分にも整形差分が含まれる。

作業開始（2026-11-20）: Oracle試作ワーカーにテーブル・ビュー・列・主キー・インデックスのツリーを実装する。複数スキーマの同名表を混在させず、取得できない情報は明示する。専用OracleとAccess回帰で確認する。予定: 試作ドライバー、ワーカー、専用試験、作業記録。
- 状態: 一部実装。試作Oracleワーカーに表・ビュー一覧、列、主キー順とインデックスのツリーを追加。別スキーマの同名表は一覧や列を混ぜずエラーにする。接続ユーザー所有ではない表の主キーは取得不可と表示し、インデックスや主キーの結果が1000行の通常SQL上限を超えた場合はエラーにする。
- 検証: Oracle 26ai Free Lite・ODBC 23.26 x64の専用DBで、特殊文字付き表・ビュー・インデックス、複合主キーの逆順、別スキーマ同名表の拒否を確認。Oracle試作実DB試験7件成功・停止試験1件対象外。専用Accessワーカー回帰12件成功。コア単体86件成功・4件対象外。専用Oracleは停止・ID照合後に削除。
- 失敗と改善: 初回パッチは既存の整形後コードと照合位置が一致せず適用に失敗。該当箇所を読み直して適用し、試験を実行した。
- 未検証・制限: Windows実画面、1000件超のインデックス、権限不足、列カタログ上限、メタデータ取得中のDB側停止、通常版と別PC。異なるスキーマの同名表があると一覧全体を表示できず、スキーマ別表示は未実装。試作ワーカーは標準インストーラー未採用。依存追加・インストーラー更新なし。
- 変更: `core/src/experimental_odbc_driver.rs`、`core/src/experimental_odbc_worker.rs`、`core/tests/odbc_worker_prototype.cs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 識別子を分離した試作Windowsアプリと専用Oracleで、試作ワーカー経由の接続、ツリー、主キー、SELECTおよび補完を実画面で確認する。専用資格情報と接続設定は検証後に削除する。予定: 専用ビルドと検証用DB、本記録、引継ぎ。
- 訂正（2026-11-20）: 当時の `open_application_session` はAccessのみ試作ワーカーに振り分けていたため、以下の実画面のOracle接続は通常ODBC経路だった。試作ワーカー経由で実画面確認したという解釈は誤り。補完候補を確認できなかった後続の画面試験も通常ODBC経路だった。Oracle試作ワーカーの画面確認は未実施。
- 状態: 一部検証。`experimental-odbc-worker` を有効にした分離Windowsデバッグ版とOracle 26ai Free Lite・ODBC 23.26 x64で接続し、表・ビュー・インデックスのフォルダー、専用表の列と主キー、SELECT結果の日本語を実画面で確認した。
- 補完は `SELECT * FROM SAFESQL_UI_` でCtrl+Spaceを試したが候補の表示を確認できなかった。キー入力・フォーカス・候補取得のいずれが原因かは特定しておらず、実画面の補完は未検証として残す。先行する専用DB自動試験では補完用スキーマの取得を確認している。
- `cargo tauri build --no-bundle --debug --features experimental-odbc-worker -- --locked --offline` は分離設定で成功。専用フィクスチャ作成・資格情報削除の各試験1件成功。試作アプリとワーカープロセスの終了を確認し、専用Oracleは停止・ID照合後に削除。専用設定とWindows資格情報も削除した。
- 制限: 通常製品・インストーラー・別PC、Oracle試作アプリの停止と復旧、画面でのインデックス内容・ビューの展開、補完候補は今回未検証。追加依存・製品インストーラー更新なし。変更は本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 補完候補が実画面で確認できなかった件を切り分ける。画面の非同期処理とフォーカス遷移を確認し、再現可能な不具合は修正・回帰試験する。予定: `ui/app.js`、`ui/tests/ui.test.cjs`、作業記録。
- 状態: 一部実装。エディタのフォーカス解除から120ms以内に再び入力欄へ戻った場合、古い解除タイマーが新しい補完を閉じていた問題を修正。フォーカスが別の場所にある場合は従来どおり閉じる。新規回帰試験を含む画面テスト115件成功。
- 専用Oracle 26ai Free Lite・ODBC 23.26 x64と試作ワーカーで、実DBから取得したスキーマを補完エンジンに渡し、特殊文字を含む対象表が候補に入ることを確認。Oracle試作実DB試験7件成功・サーバー停止試験1件対象外。
- 修正後の分離Windows試作画面でもCtrl+Spaceによる候補表示は確認できなかった。検証中に別アプリが前面になる場面があり、キー入力・フォーカス・画面側処理のどこが原因かは未特定。今回のタイマー修正がこの症状を解決したとは断定できず、Oracle画面の補完は未完了。
- 分離デバッグビルド成功。専用フィクスチャ作成・資格情報削除の各試験1件成功。試作アプリとワーカーの終了、専用Oracleの停止・ID照合後の削除を確認。依存追加なし。標準版・別PC・停止復旧の実画面は未検証。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、`core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 通常版の試用NSIS `dist/SafeSQL_0.1.0_x64-completion-preview-20261120-setup.exe` を生成。SHA-256: 8C03025DA98151EEA265ED5A1CD38EEDAF77152BF9451957C5C01104A6C73311。インストール経由・別PCは未検証。Oracleドライバーと試作ワーカーは未同梱。

作業開始（2026-11-20）: 試作アプリ接続の振り分けを確認したところOracleは通常ODBCへ送られていた。明示的に試作ワーカーパスがある場合のみOracleも試作経路に振り分け、実際の接続境界でワーカー停止ハンドルを確認する。通常版は既存経路を維持する。予定: `core/src/drivers/mod.rs`、`src-tauri/src/main.rs`、専用Oracle試験と作業記録。
- 状態: 一部実装。試作機能を有効にしワーカーパスを明示した場合、Accessに加えOracle ODBCも試作ワーカーへ振り分ける。通常ビルド、ワーカーパス未指定および対象外DBは従来の接続経路を使う。パス指定時の起動失敗を通常経路へ隠れて切り替えない。
- 検証: 実際のアプリ接続関数を通す専用Oracle Tauri境界試験で試作停止ハンドル、長時間SQL停止・結果不明・後続SQL中止・明示ロールバックを確認。Oracle試作実DB8件成功・サーバー停止試験1件対象外、Access試作ワーカー12件・Tauri境界2件成功。試作機能付きと通常のTauri `cargo check --locked --offline`、分離デバッグビルド成功。
- 今回は専用Oracle 26ai Free Lite・ODBC 23.26 x64の分離Windows実画面で、接続後にアプリの子プロセスとして試作ワーカーが動作していることをOSプロセス情報で確認。ツリーのフォルダーと日本語SELECTを表示し、長時間SELECTに停止要求を出した。画面は結果・接続状態不明を示し後続SQLを中止。確認付き切断、手動再接続後のSELECTを確認した。
- 制限: 1構成・1試行であり、DB側の停止完了や全SQLの即時停止は証明しない。未コミット更新中のOracle実画面停止、ロック待ち、通信断、比較・Excel、補完候補、通常製品・インストーラー・別PCは今回未検証。試作ワーカーは通常インストーラー未同梱。依存追加・インストーラー更新なし。専用資格情報と設定を削除し、試作アプリとワーカーの終了、専用Oracleの停止・ID照合後の削除を確認。
- 変更: `core/src/drivers/mod.rs`、`src-tauri/src/main.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`docs/work/phase-12-cancellation.md`、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

作業開始（2026-11-20）: 補完候補生成の失敗を空候補として黙殺しないよう、最新の要求に限って日英のエラー表示を追加する。古い応答・別タブ・編集後の失敗が現在の候補を消さないことを試験する。予定: `ui/app.js`、`ui/i18n.js`、画面試験、作業記録。
- 状態: 一部実装。補完候補生成の失敗を空候補として扱わず、最新の要求に「補完候補を取得できませんでした」と表示する。エラー原文を表示せず、古い要求・別タブ・編集後の失敗は新しい候補や状態に反映しない。補完スキーマ更新失敗も含め英語文言を追加した。
- 検証: `node --test ui/tests/*.test.cjs` 116件成功。編集後に遅れて失敗する場合を追加して `node --test ui/tests/ui.test.cjs` 87件成功。最新エラー、古いエラー、新しい候補の維持、日英表示を確認。追加依存なし。
- 制限: この変更はOracle画面の候補未表示の原因を特定・解決したものではない。Windows実画面、実DBでのエラー再現、別PCは未検証。変更: `ui/app.js`、`ui/i18n.js`、`ui/tests/ui.test.cjs`、`ui/tests/i18n.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 試用NSIS `dist/SafeSQL_0.1.0_x64-completion-errors-preview-20261120-setup.exe` を生成。SHA-256: A94829B52F105ACFF24CAC9ACC7CAE3AD4E5D174CA6ACA022265F8BDE17F28F1。インストール経由・別PCは未検証。Oracleドライバー・試作ワーカーは未同梱。
- 作業開始（2026-11-20）: Oracle試作ワーカーを専用DB・Tauriコマンド境界で検証し、未コミット更新後の長時間SQL、実行ID付き停止、後続SQL中止、状態不明、明示ロールバックと再実行を確認する。通常版とOracle実画面への組み込みは行わず、試験の範囲を明記する。予定: `src-tauri/src/main.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、引継ぎ。
- 状態: Oracle 26ai Free Lite・ODBC 23.26 x64と試作ワーカーを使い、Tauri実行経路で未コミットINSERT後の長時間SELECTを停止。古い実行IDの停止を拒否し、実行中の文番号、結果不明、後続INSERTの未実行、明示ロールバック後に元の状態でSELECTできることを確認した。Oracleワーカーの長時間SELECT・ロック待ちを含む4試験と、Tauri境界1試験が成功。
- 起動中のDBヘルスチェックは一時的にunhealthyとなったが、同じコンテナーがその後healthyになり試験を実施。専用コンテナーは停止・自動削除し、試作ワーカーの終了を確認した。追加依存なし。
- 制限: Oracle試作ワーカーは通常製品およびアプリ接続選択に未統合。Oracle実画面、更新・コミット中停止、通信断、別PC・インストーラーは未検証。今回の変更は試験コードのみで、インストーラー更新なし。Oracle停止の正式対応とはしない。
- 変更: `src-tauri/src/main.rs`、`core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 作業開始（2026-11-20）: 通常ODBC経路を使う識別子を分けたWindows試作アプリと専用Oracle DBで、接続・ツリー・SQL・更新・結果表示を実画面で検証する。専用の一時資格情報はOS資格情報ストアにのみ保存し、検証終了後に削除する。既存アプリの設定や業務DBは変更しない。予定: 専用テスト構成と試験コード、本記録、引継ぎ。
- Windows 11 Pro x64、PowerShell x64。Microsoft 365 Click-to-Run x64、バージョン 16.0.20527.20196。64bitの `Microsoft Access Driver (*.mdb, *.accdb)` と `Microsoft.ACE.OLEDB.16.0` 登録を確認。Office付属のAccessドライバーがあるため再導入は行わない。
- 64bit Oracle ODBCドライバーは未検出。32bitの古いMicrosoft ODBC for Oracleは検出されたが、64bitアプリ用として扱わない。Visual C++ x64ランタイム 14.50.35719.00 が登録されている。
- Microsoft公式の [Microsoft 365 Access Runtime](https://support.microsoft.com/en-us/access/download-and-install-microsoft-365-access-runtime) は既存Click-to-Run Officeと同じアーキテクチャになると説明する。既存のOfficeを変更・強制上書きしない。
- [Oracle公式Instant Client Windows x64](https://www.oracle.com/database/technologies/instant-client/winx64-64-downloads.html) には 23.26.4.0.0 のBasicとODBCが掲載され、対応Visual C++再頒布可能パッケージが必要。[Oracleの導入手順](https://docs.oracle.com/en/database/oracle/oracle-database/26/odbcd/getting-started.html) は両ZIPを同一ディレクトリに展開してODBCを構成するよう案内する。[Oracleライセンス](https://www.oracle.com/downloads/licenses/instant-client-lic.html) に従い、開発PCでの利用と製品同梱を分ける。現時点で同梱しない。
- Access専用実ファイルの既存検証記録がある。Oracleの専用サーバーは未確認。接続先・ドライバーバージョンと実DB検証の証拠を揃えるまで正式対応としない。
- SafeSQLの検証用リリース実行ファイルはPE Machine `0x8664`（x64）。Access ODBC DLLのファイルバージョンは 16.0.20527.20196。言語切り替えはユーザー回答により日本語・英語を対象とする。
- Oracle Instant Client 23.26.4.0.0 x64のBasic・ODBCを公式から `D:\SafeSQL-oracle-client-20261120` に取得。SHA-256は公式掲載値と一致（Basic `09e9b81cd492f5ce6f671317c23a0e1f5dee5e786258149d216321c3dad3023f`、ODBC `621ed172606c2c1e6af9b5d13f0567e536d0960ea47aadbef8208a0e86d81548`）。同一の専用ディレクトリに展開した。
- 公式の `odbc_install.exe JA` は既存名があると表示して終了したが、64bitドライバー一覧にOracleは追加されていない。実行ユーザーは管理者権限なし。登録できたとは扱わない。既存登録を削除・強制上書きしない。実DB検証には専用プロセスのPATHとドライバーDLL直接指定を試す。
- 専用Oracle実DB候補として、Oracle公式 `container-registry.oracle.com/database/free:latest-lite` を取得（digest `sha256:0d714311690f0481b49819ff6f35f756441ca165ad3d757c90a8e351fbf567da`）。DBの起動・接続は未確認。
- ユーザーが管理者のコマンドプロンプトで `odbc_install.exe JA` を再実行し、正常終了を報告。64bitの `Oracle in instantclient_23_26` が登録されていることを確認した。初回は未登録状態で、ユーザー権限だけでは同名がある旨の誤解を招くメッセージが返っていた。
- 専用Oracleコンテナーは起動した。初回のDLL直接指定はODBC接続失敗、次の一時ユーザー準備は存在しない `USERS` 表領域の指定で失敗したため、専用DB内で一般的な権限付与へ修正して再試験中。パスワードは都度生成し、ファイルや記録に保存しない。前回の一時DSNとコンテナーは削除済み。
- Accessの専用 `.accdb` を使う `core/tests/access_full_probe.ps1` を再実行し、10件成功・0件失敗・1件対象外。対象外の空DB試験と画面・別PCは今回未実行。
- 大きな整数のUI転送はJavaScriptの安全整数範囲外を文字列で送り、Excelでは15桁を超える整数を文字列として保存する変更を実装中。MicrosoftはExcelの数値精度を15桁と説明する（[公式資料](https://support.microsoft.com/en-us/excel/change-formula-recalculation-iteration-or-precision-in-excel)）。実DBから画面・コピー・Excelまでの通し確認は未完了。

## 進捗（2026-11-20）
- 状態: 一部実装。Access専用ファイル試験は Currency の `1234.1234` をJSON経由でExcelに保存し、文字列として読み戻す試験を含め11件成功・0件失敗・1件対象外。Windows画面と別PCは未検証。
- 大きな整数はJSONで桁落ちしない形式にし、画面・コピーの自動テストと通常／比較Excelの読み戻しで `9007199254740993` の保持を確認した。Access・Oracle実DBから画面・コピーまでの一連の実機操作は未確認。
- ODBCの単一結果について値の概算容量を32MiBで制限し、超過時は打ち切りと警告を表示する処理を追加。結果の分割転送や複数結果の総量制限は未実装。
- Oracle公式専用コンテナーのDB起動後、Oracle ODBCによる接続試験が応答せず中断。個別にODBC経由の接続を試しても応答がなく、テストプロセスを終了した。その後Dockerエンジンに接続できず、専用コンテナーの終了・自動削除は未確認。復旧後に専用名 `safesql-oracle-probe-20261120` を確認する。接続成功・Oracle正式対応とは扱わない。
- 応答待ち中のOracle試験プロセスが生存し、接続先ポートへの通信が成立していないことを確認した後、専用サービスと試験プロセスを停止した。Dockerエンジンへのアクセスができないため、コンテナーの状態は推測しない。ユーザーへDocker Desktopの復旧を依頼済み。
- 残件: Access・Oracleのドライバー側停止、Oracle実DB全機能、通信断・ロック・多数列・実画面、言語切替、インストーラー経由と別PC検証。追加依存なし。
- 検証用インストーラー: `cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-work-in-progress-20261120-setup.exe`、SHA-256 `B42226EBB81EFFC996AAD3431F30BC77CEE5EB999EEAA79445BE86B342B01D59`。インストール操作と別PCは未確認で、正式対応版ではない。Oracleドライバーは同梱しない。
- ODBCにログインタイムアウト15秒を要求する設定を追加。ドライバーが従うことは保証できず、Oracleの停止した接続での再確認は未実施。Access専用実DB11件は設定後も成功した。
- ODBCのSQL・Tx操作が失敗した場合、Tx状態を不明として保守的に扱い、後続SQLを同じスクリプト内で停止する。状態取得不可が続く場合も不明を維持し、明示的なロールバック成功時に解除する。モック試験1件成功。Access・Oracleの通信断と実画面の復旧操作は未検証。
- 以降の停止対象ID・ODBCタイムアウト・状態不明の変更は、上記インストーラーには未反映。
- 追加の専用Access実DB試験で、Tx中にSQLが失敗した後は状態不明を維持し、ロールバック後に同じ接続で再実行でき、未コミットのINSERTが消えていることを確認した。Access試験は12件成功・0件失敗・1件対象外。通信断・ODBC停止後の復旧とは区別する。
- 上記改善を含む検証用インストーラーを `dist/SafeSQL_0.1.0_x64-sql-stop-preview-20261120-setup.exe` に別名で生成。SHA-256 `215FDECE21C49AAA22A9221A0DCCE8EA5EF56FC461D219B4E72135B0EDFED432`。実インストール・画面・別PCは未検証、ODBC停止とOracle接続は未完了。
- 高精度小数の追加試験: 専用 `.accdb` の `DECIMAL(28,4)` に `12345678901234567890.1234` を格納し、ODBC取得→JSON→Excel読み戻しまで文字列の全桁を確認。Access全13件成功・0件失敗・1件対象外。初回は `CDec(...)` 式がAccess側でエラーとなったため、ACE OLE DBで確認できた実テーブルのDECIMAL列を使う試験に修正した。画面操作・クリップボード・別バージョンは未確認。変更: `core/tests/access_full_probe.ps1`、`core/tests/access_decimal_probe.ps1`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 回帰検証: `cargo test -p safesql-core --all-features --locked --offline --quiet` は103件成功・0件失敗・67件対象外。`cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --quiet` は16件成功・0件失敗・5件対象外。UI73件成功。対象外の実DB・共有ドライブ等は通常テストだけでは検証されない。
- Excel接続情報の改善開始: ODBCのDB名欄は空の場合があるため、DBQ・DATABASE・DSNだけを接続文字列から取得し、パスワード等をExcelに出さない。波括弧内のセミコロンや疑似属性も安全に区別する。変更予定: `ui/app.js`、UIテスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 結果: 一部完了。ODBCのDBQ・DATABASE・DSNから表示名を取得し、SQL実行時の接続情報としてExcelヘッダーへ渡す。資格情報と波括弧内に見せかけた属性を除く試験、壊れた波括弧を拒否する試験を追加。UI80件成功。Access・Oracleの実画面とExcelアプリは未確認。既存検証用インストーラーには未反映。追加依存なし。
- SQL実行後に接続先を切り替えても、元のDBQがExcel出力に残り、資格情報が含まれないこともUIテストで確認。更新版の検証用インストーラーは `dist/SafeSQL_0.1.0_x64-odbc-language-preview-20261120-setup.exe`、SHA-256 `0247915CA886E2B34D3A57421E22A7E83DA23182CA52670C4B49C665E1BA3EEC`。実インストール・別PCは未実施。

## 追加検証（2026-11-20）
- 専用Access DBで容量制限後、同じトランザクションのSELECTとロールバックが成功。実DB15件、比較テスト2件、UIテスト80件成功。
- 比較できない理由の表現を修正。Docker Engineに接続できずOracle実DBの再検証は未実施。ODBCのDB側停止と実画面、インストーラー経由、別PCは未検証。今回の変更は既存インストーラーに未反映。追加依存なし。

- 作業開始: ODBCの実行エラーで、接続文字列や診断本文を出さずに規格のSQLSTATEだけを表示する。専用Access DBでエラーとロールバック後の再利用を確認する。変更予定: core/src/drivers/odbc/query.rs、core/tests/odbc.rs、作業記録、HANDOFF、CHANGELOG。

## ODBCエラーの安全な診断（2026-11-20）
- SQL実行・結果取得の失敗時、診断本文や接続情報を表示せず、英大文字と数字だけの5文字に限定したSQLSTATEを表示。診断文字列の混入を拒否する単体テスト1件成功。
- 専用Access実DBで存在しない表のエラーにSQLSTATEが含まれ表名が漏れず、トランザクション状態不明からロールバックして再利用できることを確認。Access試験15件成功、1件対象外。Oracle、通信断、SQL停止、実画面は未検証。新インストーラーには未反映。追加依存なし。

- 作業開始: 既存アプリと設定を共有しない別識別子の検証用ビルドを作り、Windows実画面で起動と基本操作を確認する。正規インストール版の上書きはしない。変更予定: 一時検証ビルド、作業記録、HANDOFF、CHANGELOG。

## 分離した実画面検証の試行（2026-11-20）
- 既存アプリの設定と分離するため、アプリ識別子を変更した検証用ビルドを `cargo tauri build --no-bundle --config D:\SafeSQL-fileio-build-20261119\isolated-validation-config.json -- --locked --offline` で作成。ビルド成功。製品インストーラーではない。
- Windows画面操作の起動要求は `GetCursorPos failed: アクセスが拒否されました (0x80070005)` となり、検証版プロセスは起動していないことを確認。実画面試験は未実施。既存のSafeSQLプロセスは継続中。原因は未特定であり、実画面とインストーラー経由の確認が残る。追加依存なし。

- 作業開始: 大量結果試験の長時間化を切り分ける。同一表へのINSERT SELECTを固定サイズの別表からのINSERT SELECTに置き換え、従来どおり512行・セル長9万文字・32MiB上限・中断後の同一Tx再利用を検証する。変更予定: core/tests/odbc.rs、core/tests/access_full_probe.ps1、作業記録。

## Access大量結果試験の改善（2026-11-20）
- 前回の長時間化を受け、同じ表へのINSERT SELECTによる増殖を、固定8行の別表の3重結合から512行を生成する方式へ変更。9万文字/行、32MiB上限による打ち切り、警告、同一トランザクション内の後続SELECTとロールバックの検証は維持し、元データが512行であることも確認。処理段階を試験出力に追加。
- 個別試験成功後、専用Access実DBの回帰16件成功・0件失敗・1件対象外。前回の長時間化の直接原因は確定していない。前回中断で残った一時ロックファイルは未削除。Oracle・実画面・DB側SQL停止は未検証または未実装。製品コード・インストーラーの変更なし。追加依存なし。

- 作業開始: 専用Accessファイルの2接続で未コミット更新のロック競合を再現し、ロック解除後の成否・不明状態・再利用を確認する。変更予定: core/tests/odbc.rs、作業記録、HANDOFF、CHANGELOG。停止APIの実装確認とは区別する。

## Accessロック競合と復旧（2026-11-20）
- 専用Access DBで2接続から同じ行へ更新。片方の未コミット更新中にもう一方が更新し、約2.2秒でODBCエラーとなった。所有側のロールバック後、競合側をロールバックし、元の値を同じ接続でSELECTできた。これはロック競合時の一例であり、DB側停止・通信断・実画面を確認したものではない。
- 初回の試験は2本目に初期データが見えず、競合を再現できなかった。準備済み・未コミット変更のない接続を明示的に開き直し、両接続から対象行を確認してから試験を修正。製品で自動再接続を追加したわけではない。不可視だった直接原因は未確定。
- 個別試験成功、Access実DB回帰17件成功・0件失敗・1件対象外。Oracle実DB・Access/OracleのDB側キャンセル・実画面・別PCは未完了。製品コード・インストーラー変更なし。追加依存なし。

- 作業開始: Access ODBCで未コミット更新がある間にACE補助接続から主キー・インデックス情報を取得し、元接続の変更が残ってロールバックできるか専用DBで確認する。変更予定: core/tests/odbc.rs、作業記録。

## Access補助接続と未コミット更新（2026-11-20）
- 専用Access DBで未コミットUPDATE中に主キーと対象テーブルのインデックスをACE補助接続から取得し、元ODBC接続の変更が残り、明示的なロールバックで元の値に戻ることを確認。個別実DB試験成功。別接続への反映遅延が発生する全条件を確認したものではない。
- 追加試験を含むAccess実DB回帰18件成功・1件対象外。その後、対象テーブルのインデックスを検証する条件を追加し個別試験に成功。Oracle実DB、Access/OracleのDB側停止、実画面と別PCは未完了。製品コード・インストーラー変更なし。追加依存なし。

- 作業開始: Oracle ODBCドライバーの接続停滞を切り分けるため、待ち受けのないlocalhostポートへのダミー接続を別プロセスで時間制限付き実施する。実DB接続試験には数えない。認証情報は記録しない。変更予定: core/tests/oracle_driver_probe.ps1、作業記録。

## Oracle ODBC接続停滞の切り分け（2026-11-20）
- Oracle Instant Client 23.26 x64の登録先が専用ディレクトリ内のSQORA32.dllであることを確認。専用子プロセスのSystem.Data.Odbcから、待受のないlocalhostポートにダミー認証情報で接続したところ、20秒で戻らず子プロセスを停止した。
- 次に一時ローカル待受を用意して同様に確認したところ、ODBC接続開始後20秒以内にTCP接続は到達せず、子プロセスを停止した。サーバーへ到達する前の停滞を示すが、ドライバー、ODBCマネージャー、設定その他の直接原因は未特定。接続文字列中のタイムアウト値がドライバーに適用されたかも未確認。
- 診断スクリプト `core/tests/oracle_driver_probe.ps1` を追加。ダミー秘密値はメモリ内だけに保持し、ドライバー診断本文を出力しない。実Oracle DB・製品UIの検証ではなく、正式対応は未完了。製品コード・インストーラー変更なし。追加依存なし。

- 作業開始: Oracle ODBC接続試験中に読み込まれた専用クライアントDLLのファイル名だけを観測し、ネットワーク到達前の停滞を切り分ける。資格情報・プロセス環境変数の値は出力しない。変更予定: core/tests/oracle_driver_probe.ps1、作業記録。

## Oracle ODBCロード状態の追加調査（2026-11-20）
- ローカル待受へのダミー接続中、専用子プロセスでSQORA32.dll、OCI.dll、OraOCIEI.dllが読み込まれていることを確認。20秒以内にTCP接続は到達せず、接続処理は戻らなかった。
- 子プロセスだけに一時的なTNS_ADMINを設定し、EZCONNECTと認証方式NONEを指定した対照試験でも同様だった。既存のOracle・Office設定は変更していない。これらの結果は不足DLLや認証設定を直接の原因から確定的に除外するものではなく、原因は未特定。
- Oracle実DBと製品側の接続・停止は未検証。診断スクリプトと記録のみ変更し、製品・インストーラーへの変更や追加依存はない。

- 作業開始: Oracle公式 SQL*Plus 23.26.4.0.0 x64を検証用に別ディレクトリへ取得し、SHA-256を公式値と照合してOCI経由の接続をODBCと比較する。既存クライアントやインストーラーには同梱しない。

## Oracle SQL*PlusとODBCの比較（2026-11-20）
- Oracle公式Windows x64 SQL*Plus 23.26.4.0.0を https://www.oracle.com/database/technologies/instant-client/winx64-64-downloads.html から取得し、SHA-256 `E3600A5A56CF174232731F0874CF9F9CB4A6B0334A68FAE9B585DC40AB244B05` が公式値と一致。Basicとともに専用ディレクトリ `D:\SafeSQL-oracle-sqlplus-probe-20261120` に展開し、バージョン表示成功。既存クライアントは変更せず、製品に同梱しない。
- 同じBasic版のOCI DLL（SHA-256一致）を使い、SQL*Plusのダミー接続はlocalhostの専用待受へTCP接続が到達した。Oracle ODBC側はTNS別名を一時設定した試験でも20秒以内にTCP到達せず。ODBCドライバーまたは呼び出し環境に固有の可能性があるが、原因は未確定。実DB接続成功やSQL実行を示すものではない。
- 変更: `core/tests/oracle_driver_probe.ps1`、`core/tests/oracle_sqlplus_probe.ps1`、作業記録。SQL*Plusを検証用途で追加したが製品への依存追加なし。Oracle実DB・Windows実画面・ODBCの停止は未検証。

- 作業開始: Oracle ODBC接続の子プロセスだけPATHを最小化し、追加属性を除いた接続文字列とTNS別名を使ってTCP到達を再確認する。既存システム環境は変更しない。変更予定: core/tests/oracle_driver_probe.ps1、作業記録。

## Oracle ODBC最小環境の対照試験（2026-11-20）
- 子プロセスだけでPATHをWindows標準ディレクトリとOracleクライアントに限定し、追加の接続文字列属性を除き、一時TNS別名を使用。専用DLL群はロードされたが20秒以内にlocalhost待受へTCP接続せず、子プロセスを停止。グローバル環境とドライバー登録は未変更。直接原因は引き続き未特定。
- 変更: `core/tests/oracle_driver_probe.ps1` と記録。Oracle実DB接続、DB側停止、製品UIは未検証。追加依存なし。

## Oracle別バージョンの比較可否（2026-11-20）
- 既存登録を変更せず別バージョンを比較するため、現在のOracle ODBC DLLをフルパスで指定して接続する試験を行った。Windows ODBC Driver ManagerはSQLSTATE IM002を返し、登録なしでの直接指定はこの手順では利用できなかった。別バージョンの登録やOracle・Office環境の変更は行っていない。
- Dockerのdefaultとdesktop-linuxの両コンテキストはエンジンへ接続できず、Oracle実DB試験は実施できない。変更: `core/tests/oracle_driver_probe.ps1` と記録。製品・インストーラー変更なし。追加依存なし。

- 作業開始: ODBCが影響行数を返さない場合に0行と誤表示しない。完了条件: 取得不能を結果ログで日英表示し、実際の0行を区別して回帰試験する。変更予定: core/src/types.rs、core/src/drivers/odbc/query.rs、ui/app.js、ui/i18n.js、関連テスト、作業記録。

## ODBC の影響行数が不明な場合の表示（2026-11-20）
- 状態: 一部完了。ODBCの行数取得が None の場合、取得不能を結果に記録し、実行結果ログで「影響行数を取得できません」と表示。実際の0行とは区別する。英語でも表示する。トランザクション状態を確かめず自動コミット済みと表示する別経路の文言も除去した。
- 検証: core全機能の通常回帰110件成功（実DB等を要するものは対象外）。影響行数不明と0行を単体テストで比較。画面自動テスト97件成功、日本語・英語の結果ログを追加確認。専用Access実DB回帰19件成功、空DB専用1件は対象外。Accessで不明行数を返すケース自体は再現していない。cargo fmt --check、NSISビルド成功。
- 制約: Oracle実DB、実画面・インストーラーからの動作は未検証。停止と結果受信の競合を含むAccess／OracleのDB側キャンセルは未実装。今回の変更はキャンセルを実現しない。
- 変更: core/src/types.rs、core/src/drivers/odbc/query.rs、ui/app.js、ui/i18n.js、ui/tests/evidence.test.cjs、および作業記録。追加依存なし。
- 試用インストーラー: dist/SafeSQL_0.1.0_x64-odbc-affected-preview-20261120-setup.exe。SHA-256: 409B92545B907045306C0F899714883B226E0A67C19ACDBDCDE31ED2D7DB48BC。

- 作業開始: ODBCのコミット・ロールバックでエラー応答を受けた際、結果が不明なこととDB側確認が必要なことを通知し、応答後の自動コミット復帰失敗も区別する。完了条件: メッセージと既存の状態不明・再実行防止の回帰を確認。変更予定: core/src/drivers/odbc.rs、関連試験、作業記録。

## ODBC トランザクション応答不明時の案内（2026-11-20）
- 状態: 一部完了。コミット／ロールバック呼び出しがエラーを返した場合は成否不明としてDB側の確認を案内する。呼び出しが成功応答し、その後の自動コミット設定復元に失敗した場合は両者を区別する。
- 検証: ODBC状態不明に関するコア単体テスト1件、専用Access実DBのSQLエラー・ロールバック・接続再利用テスト1件成功。今回コミット自体の通信断や設定復元エラーは再現しておらず、実画面およびOracle実DBは未検証。NSISビルド成功。
- 制約: 状態不明時の同一スクリプトの後続SQLは止まるが、明示的に新たな実行を要求した場合は今回の変更で制限しない。Access／OracleのDB側キャンセルは未実装。
- 変更: core/src/drivers/odbc.rs と作業記録。依存追加なし。初回のパッチ適用は既存文言の取り違えで失敗し、実ファイルを再確認して適用した。
- 試用インストーラー: dist/SafeSQL_0.1.0_x64-odbc-transaction-preview-20261120-setup.exe。SHA-256: 6F13787F876F1BF1445E850E522612230FD93DC2AF0635E86851812CFA8CF0D8。

- 作業開始: 接続切断・削除時の未コミット確認と、停止競合・ODBCトランザクション結果不明の案内を日英切替に対応させる。完了条件: 既存の確認を維持し、日本語の接続名や未知のDB原文を変更せず英語表示を自動試験する。変更予定: ui/app.js、ui/i18n.js、ui/tests/i18n.test.cjs、作業記録。

## 未コミット確認・停止結果の英語表示（2026-11-20）
- 状態: 一部完了。未コミット接続の切断・削除確認、接続削除確認、停止要求とSQL完了の競合、ODBCコミット／ロールバック結果不明および自動コミット復元失敗の案内を英語で表示。接続名や未知のDBエラー本文は翻訳・改変しない。
- 検証: UI自動テスト98件成功。英語の未コミット確認で拒否した場合に切断・削除されないこと、日本語の接続名を保持することを確認。NSISビルド成功。
- 制約: 他にも翻訳未対応の動的文言があり、画面全体の英語対応は未完了。今回の変更のWindows実画面・インストーラー経由は未検証。Access／OracleのDB側キャンセルとOracle実DB検証は未完了。追加依存なし。
- 変更: ui/app.js、ui/i18n.js、ui/tests/i18n.test.cjs、作業記録。
- 試用インストーラー: dist/SafeSQL_0.1.0_x64-transaction-language-preview-20261120-setup.exe。SHA-256: 6646E55DA35B015F7DD9DEC4533234C4A365D7B46F1383A7E0FC7414A297A9B5。

- 作業開始: 接続設定でAccessファイルの参照選択と、Oracleの直接指定／tnsnames.oraと接続名の指定を追加する。完了条件: 保存済み汎用ODBCを保持し、接続情報と資格情報を安全に扱い、専用Access実DB・画面自動・Oracle用構築／構文解析を検証する。Oracle実DB・実画面がなければ未検証とする。変更予定: core/src/drivers/odbc.rs、core/src/drivers/odbc/oracle_tns.rs、src-tauri/src/main.rs、ui/index.html、ui/app.js、ui/i18n.js、各テスト、作業記録。

## Oracle通常ODBCの実画面確認（2026-11-20）
- 状態: 一部完了。識別子を分離したWindowsデバッグ版でOracle 26ai Free Lite、Instant Client ODBC 23.26 x64の専用DBへ接続し、テーブル列と主キー、日本語SELECTを確認。
- 明示TxでSELECT後UPDATEし、IDを比較キーに変更前「初期値」と変更後「変更後」の上下表示・変更セルの色分けを確認。比較Excelの構造・値・変更セルの書式を読み戻し、ロールバック後の再SELECTで元の値を確認。
- UI専用フィクスチャの作成・資格情報削除テスト成功。openpyxl未導入のため標準ライブラリのZIP/XML解析で確認。専用資格情報と接続設定を削除し、専用Oracleを停止。
- 未検証: 通常版のOracle重いSQL停止、ロック待ち停止、通信断、インストーラー経由・別PC。比較Excelは1 SELECT・シート分割方式のみ。追加依存なし。
- 変更: `core/tests/oracle_ui_fixture.rs`、`core/tests/oracle_worker_probe.ps1`、作業記録。
- `cargo fmt --all -- --check` は既存ファイルの整形差分で失敗。無関係な一括整形は行っていない。
- 試用NSIS: `dist/SafeSQL_0.1.0_x64-oracle-ui-preview-20261120-setup.exe`。SHA-256: FE41151846F36D951AE38ADDD8F3F67A96961B003A404C6B4C8DA06FB557AEA2。インストール経由・別PCは未検証。Oracleドライバーと試作ワーカーは未同梱。

作業開始（2026-11-20）: Oracle試作ワーカーのカタログ対応に向け、専用DBで .NET ODBCのGetSchemaが提供するフィールドを確認する。結果に応じ、既存の所有者識別と同名衝突の安全条件を維持できる実装を検討する。予定: 専用試験、作業記録。
- 状態: 一部検証。専用Oracle 26ai Free LiteとODBC 23.26 x64で、TablesとViewsは `TABLE_SCHEM` を含む5列を返した。一方、Columnsの取得中に検証用PowerShellプロセスが異常終了（終了コード -1073740791）し、フィールドや原因を確認できなかった。製品プロセスではなく別プロセスで試行した。
- 試作ワーカーのOracleツリーは未実装のまま。列情報を安全に取得できる代替経路と原因の切り分けが必要。通常ODBC経路の既存Oracleツリーには変更なし。試験後の専用コンテナーはIDと状態を確認して削除。追加依存・インストーラー更新なし。
- 変更: `core/tests/oracle_worker_probe.ps1`、本記録と引継ぎ。PowerShell経由で直近の作業記録と試験メッセージの一部が `?` に変換されたことを発見し、当該部分をUTF-8で復元した。

作業開始（2026-11-20）: GetSchemaの列情報を所有者・表名で絞り込んだ場合に取得できるか、専用Oracleと別プロセスで切り分ける。停止試験は明示した場合にのみ実行するよう専用スクリプトの対象を修正する。予定: 専用試験、作業記録、引継ぎ。
- 状態: 一部検証。Oracle 26ai Free Lite・Oracle ODBC 23.26 x64でGetSchemaの制限項目はカタログ・所有者・表・列と確認できたが、専用表に対する所有者＋表、表のみ、所有者のみの列情報取得はいずれも `HYC00`（未実装）で失敗した。対象を制限しない取得で以前に起きたプロセス異常終了の原因は未特定。
- 同じ専用表について、値をバインドしたOracleカタログSQLから2列の名前・型と主キー名・順序を取得できた。1表での検証であり、スキーマ間同名・権限・大量カタログやワーカー経路への統合は未検証。既存仕様のODBCカタログ取得との整合を確認してから実装する。
- 専用試験スクリプトはサーバー停止試験を明示指定時だけ実行する。通常の試作Oracle統合試験は4件成功、停止試験1件を対象外にした。専用コンテナーは試験後に停止しID照合のうえ削除。製品コード変更・依存追加・インストーラー更新なし。
- 変更: `core/tests/oracle_worker_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。実画面、正式版、ネットワーク断、別PCは未検証。

作業開始（2026-11-20）: OracleカタログSQLを試作ワーカー自身で実行し、特殊文字を含む識別子をパラメータで扱った列情報と複合主キーの順序を専用DBで検証する。予定: `core/tests/oracle_worker_connect.rs`、作業記録、引継ぎ。
- 状態: 一部検証。試作ワーカーと専用Oracle 26ai Free Lite・ODBC 23.26 x64で、一重引用符を含む表名をバインドし、列 `a`, `b` と複合主キー `(b, a)` の順序をカタログSQLから取得できた。試験表を削除後、専用コンテナーを停止しIDを照合して削除。
- 検証: `oracle_worker_probe.ps1` の試作Oracle試験5件成功・明示的なサーバー停止試験1件対象外。コンパイル確認 `cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test oracle_worker_connect --no-run` 成功。追加依存なし。
- 制限: 試作ワーカーのOracleツリー・補完への統合、複数スキーマ同名、権限不足、大量データ、実画面と標準版は未検証。試験コードのみの変更のためインストーラー更新なし。
- 変更: `core/tests/oracle_worker_connect.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
## 製品用 Oracle ワーカーの数値・文字列検証（2026-11-21）
- 状態: 一部実装・未完了。専用 Oracle 26ai Free Lite、Instant Client ODBC 23.26 x64 の実DBで、製品用ワーカーを Tauri の実行経路から試験した。長時間 SELECT の停止、後続 SQL の抑止、接続の破棄と再接続は成功した。実画面・インストーラー経由の確認ではない。
- `Int64` のパラメータが Oracle ODBC で失敗したため、ワーカーの `L:` を精度19・小数桁0の `OdbcType.Numeric` としてバインドするよう修正した。専用 Oracle DB の 9007199254740993 を条件にした SELECT は成功し、製品用 Access ワーカーの回帰試験は4件成功した。両端値・高精度小数の Excel 読み戻しを含む総合試験は後述の文字化けで途中失敗しており、成功扱いにしない。
- `VARCHAR2(40)` の日本語がワーカー経由で `???` と取得されることを発見した。SQLリテラル、`UNISTR`、文字列パラメータのいずれでも DB 内の AL32UTF8 バイト列は正しい。Oracle の [Unicode サポート](https://docs.oracle.com/en/database/oracle/oracle-database/26/odbcd/unicode-support.html) と [ODBC 接続属性](https://docs.oracle.com/en/database/oracle/oracle-database/26/odbcd/basic-programming-oracle-odbc.html) を参照して `FWC=T` も試したが改善しなかったため製品設定へ採用していない。原因と安全な修正は未確定。
- `packaged_oracle_precision_through_excel` は失敗を保持した専用実DB試験で、文字取得を修正した後に再実行が必要。停止、異常系、数値・日本語・NULL・Excel 全体、実画面と配布インストーラーは引き続き検証する。Oracle 正式対応は未完了。専用コンテナーと一時ワーカーを削除済み。依存ライブラリ追加なし、インストーラー未更新。
- 変更ファイル: `src-tauri/worker/SafeSqlOdbcWorker.cs`, `src-tauri/src/main.rs`, `core/tests/oracle_worker_probe.ps1`, 本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: Oracle ワーカーの VARCHAR2 日本語文字化けについて、文字列の NULL 判定と Unicode 取得の順序を専用DBで検証する。完了条件は日本語・NULL・長文と既存 Access の回帰確認、高精度数値と Excel 読み戻しの結果を記録すること。変更予定: `src-tauri/worker/SafeSqlOdbcWorker.cs`、専用実DB試験、作業記録。

## Oracle 文字化けの切り分け（2026-11-21）
- 状態: 調査継続・未完了。専用 Oracle 26ai Free Lite、Oracle ODBC 23.26 x64、Windows 日本語コードページ932で製品用ワーカーを検証。文字列の NULL 確認より前に Unicode で読み出す試案は `日本語` が `???` のままだったため取り消した。Access 回帰は4件成功した。
- 試験プロセスだけに `NLS_LANG=JAPANESE_JAPAN.JA16SJISTILDE` を設定した場合、通常の日本語、38桁数値、64bit整数の両端、NULL、Excel 読み戻しを含む総合試験が通った。ただし追加した補助平面文字の試験では `😀` が `？` に置換され失敗したため、文字列を一般に正しく保持できるとは言えない。設定を製品やシステムへ自動適用していない。
- Oracle の [Unicode 変換の説明](https://docs.oracle.com/en/database/oracle/oracle-database/26/nlspg/programming-with-unicode.html) および [Windows の NLS_LANG 設定に関する説明](https://docs.oracle.com/en/database/oracle/oracle-database/19/nlspg/database-globalization-support-guide.pdf) を参照。Unicode 全体を保持できる取得経路と、文字欠落を検出する方法が要調査。総合試験には補助平面文字の検証を残した。専用コンテナーと一時ワーカーは削除済み。
- 変更: `src-tauri/src/main.rs` の実DB試験と作業記録のみ。追加依存なし。Windows 実画面、配布インストーラー、他の Oracle 構成は未検証。インストーラー未更新。

作業開始（2026-11-21）: Oracle ODBC の SQLBindCol を用いた Unicode 列の事前バインドを専用DBで検証する。完了条件: 日本語と補助平面文字を既定 NLS 設定で取得できるか検証し、製品へ安全に適用できるか調査結果を記録する。変更予定: 専用診断スクリプトと作業記録。

## Oracle Unicode 列の事前バインド診断（2026-11-21）
- 状態: 専用診断で検証、製品への統合は未完了。Oracle 26ai Free Lite、Instant Client ODBC 23.26 x64、Windows 64bit、NLS_LANG 未設定で、`VARCHAR2(40 BYTE)` に変換した日本語と補助平面文字の式、および NULL を `SQLBindCol(SQL_C_WCHAR)` でフェッチ前にバインドして正確に取得できた。専用コンテナーは停止・削除済み。
- 根拠: [Oracle の SQLGetData と Unicode の説明](https://docs.oracle.com/en/database/oracle/oracle-database/21/adfns/odbc-driver.html)。`SQLGetData` のみの現在の製品用ワーカーでは、前述の通り一部の文字が置換される。診断は短い固定式の1行であり、長文・複数行・バインド引数・停止・Tx・Excel・製品実画面を保証しない。
- 既存 Rust 通常 ODBC 経路には安全な `odbc-api` の Unicode バッファによる列バインドがある。停止可能なワーカーと同じ接続・トランザクションを保持して統合し、NULL、長い列、切詰め検出、数値精度、キャンセルを確認する設計が必要。別接続で SELECT を実行すると未コミット値を正しく扱えないため採用しない。
- 変更: `core/tests/oracle_unicode_bind_probe.ps1`、`core/tests/oracle_worker_probe.ps1`、本記録と引継ぎ。製品コード変更・依存追加・インストーラー更新なし。Oracle 正式対応、実画面、配布インストーラーは未完了。

作業開始（2026-11-21）: 既存の安全な Rust ODBC Unicode バインド経路が、Oracle の BYTE 列と同一トランザクションの未コミット値を扱えるか実DBで検証する。完了条件: 日本語、補助平面文字、NULL、ロールバック後の状態を検証し、ワーカー統合への条件を記録する。変更予定: Oracle 実DB試験と作業記録。

## 通常 ODBC 経路の Unicode とトランザクション（2026-11-21）
- 状態: 専用実DB試験で一部検証。Oracle 26ai Free Lite、Instant Client ODBC 23.26 x64、Windows 64bit、NLS_LANG 未設定で、既存の安全な Rust `odbc-api` のワイド文字バインド経路を使用。`VARCHAR2(100 BYTE)` への `UNISTR` と文字列パラメータによる日本語・補助平面文字の登録、同じ接続での未コミット値と NULL の取得、ロールバック後に行がないことを確認した。専用 DB テスト1件成功、コンテナー削除済み。
- 変更は `core/tests/oracle.rs` と `core/tests/oracle_worker_probe.ps1`、作業記録のみ。実際の停止可能な製品ワーカーは .NET ODBC の別実装であり、今回の試験はその文字化けを修正しない。ワーカーへの統合、長文・多数行・停止・接続状態・Excel・実画面・インストーラーの検証は未完了。依存追加・インストーラー更新なし。

作業開始（2026-11-21）: Oracle 製品用ワーカーで実証された文字置換を利用者に通知し、正確さを保証できない結果から比較エビデンスを生成しない。完了条件: Oracle クエリ結果と Excel に警告、比較を拒否、日本語・英語表示、Access と通常 ODBC は変更せず回帰確認。変更予定: ワーカードライバー、比較、翻訳、テスト、作業記録。

## Oracle ワーカー結果の文字置換警告（2026-11-21）
- 状態: 一部実装。製品用 Oracle ワーカーの全クエリ結果に、文字が置換される可能性と比較エビデンスに使えない旨を表示する。値が数値だけの場合も列名や型の詳細を確実に区別できないため警告する。通常 Excel 出力にも警告が記載され、該当結果の比較および比較 Excel を拒否する。日本語・英語の結果画面と実行ログ、比較時のエラーに対応。
- 検証: 警告付き結果の比較拒否と Excel 読み戻し各1件、日英 UI 翻訳10件成功。専用 Oracle 26ai Free Lite / ODBC 23.26 x64 の製品用ワーカーと Tauri 実行境界で停止後の再接続と警告を確認。専用 Access の大量結果と Tauri 実行境界3件を含む回帰4件成功し、Access 結果には警告が付かないことを確認。専用 Oracle コンテナーと一時ワーカーは削除済み。
- 文字化け自体の修正ではなく、Oracle ワーカーの比較機能は暫定利用不可。Unicode の安全なバインドを同一接続・同一 Tx・停止可能なワーカーへ統合し、実画面、Excel、インストーラー、追加構成を検証する必要がある。実画面・インストーラー経由は未検証。追加依存なし、インストーラー未更新。
- 変更: `core/src/types.rs`, `core/src/experimental_odbc_driver.rs`, `core/src/comparison.rs`, `core/src/excel.rs`, `src-tauri/src/main.rs`, `core/tests/oracle_worker_probe.ps1`, `ui/app.js`, `ui/i18n.js`, `ui/tests/i18n.test.cjs`, 本記録と引継ぎ。

作業開始（2026-11-21）: Oracle 製品用ワーカーから SQL リテラルとパラメータで日本語・補助平面文字を書き込んだ際、DB 内の値が正しいか専用 DB で確認する。完了条件: Oracle 側で値を比較し、読み出し時の文字化けとは独立して登録、未コミット、ロールバックを検証し結果を記録する。変更予定: 専用実 DB 試験と作業記録。

## Oracle 製品用ワーカーの Unicode 書き込み診断（2026-11-21）
- 状態: 指定構成で一部検証。専用 Oracle 26ai Free Lite、Instant Client ODBC 23.26 x64、Windows 64bit、NLS_LANG 未設定で、製品用ワーカーから `VARCHAR2(100 BYTE)` に日本語と補助平面文字を SQL リテラルと文字列パラメータの両方で登録した。DB 内の `UNISTR` 値と比較する数値結果で、両方が正確に格納されたことを確認した。未コミット値を同一接続で確認し、ロールバック後に行が存在しないことも確認。専用接続試験1件と Tauri 実行境界試験1件成功、専用コンテナーと一時ワーカーは削除済み。
- これは限定された文字と構成の入力側検証であり、すべての文字、長文、他のドライバーバージョンや実画面を保証しない。既知の製品用ワーカーの文字列取得時の置換は残るため、警告と比較拒否を継続する。製品コード・追加依存・インストーラー更新なし。
- 変更: `src-tauri/src/main.rs`, `core/tests/oracle_worker_probe.ps1`, 本記録と引継ぎ。

作業開始（2026-11-21）: 既存 Rust ODBC を独立した試験プロセスで使い、Unicode、同一接続のトランザクションと IPC で結果を保持できるか検証する。停止機能のない試験用で製品には組み込まない。完了条件: 専用 Oracle DB で日本語・補助平面文字・NULL・未コミット値・ロールバックを子プロセス経由で確認、残る停止・配布の課題を記録する。変更予定: 試験用 example、Oracle 実 DB 試験、作業記録。

## 安全な Rust ODBC の別プロセス試作（2026-11-21）
- 状態: 試験用試作、一部検証。`#![forbid(unsafe_code)]` の example で既存 `Session` を別プロセスに保持し、接続情報は標準入力のみで渡す。専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit / NLS_LANG 未設定で、プロセス間通信を通した `VARCHAR2 BYTE` の日本語・補助平面文字のパラメータ挿入、同一接続での未コミット値と NULL の読み出し、ロールバック後に行がないことを確認。実DB試験1件、example ビルド成功。専用コンテナーと試験用一時ワーカーは削除済み。
- この試作は SQL 停止、通信断、サイズ制限の堅牢な実装、結果の分割送信、メタデータ、製品ワーカープロトコル、未コミット終了時の確認を実装していない。DB のキャンセル手段を備えず、製品へ接続・配布してはいけない。製品用ワーカーの Unicode 置換問題・警告・比較拒否は継続。実画面とインストーラーは未検証。
- 変更: `core/examples/oracle_wide_process_probe.rs`, `core/tests/oracle.rs`, `core/tests/oracle_worker_probe.ps1`, 本記録と引継ぎ。追加依存・製品コード・インストーラー更新なし。

作業開始（2026-11-21）: Unicode 列の事前バインドを用いるネイティブ ODBC 診断で、同じ接続の重い SQL に別スレッドから SQLCancel を送り、その後も接続できるかを専用 Oracle DB で確認する。タイムアウト時は試験プロセスを終了し、結果は不明として記録する。変更予定: 専用診断と作業記録。

## Oracle Unicode バインドと停止・Tx の診断（2026-11-21）
- 状態: 専用診断で一部検証。Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit / NLS_LANG 未設定で、同一 ODBC 接続上の Unicode 列事前バインドによる日本語・補助平面文字・NULL 取得後、未コミット行を挿入し、重い SELECT に別スレッドから `SQLCancel` を送った。対象文はキャンセルを示す SQLSTATE または Oracle エラーで終了し、同じ接続で未コミット行を確認、ロールバック後に行がないことを確認した。専用コンテナーは削除済み。
- この診断は C# の管理された P/Invoke と一時確保バッファを使う独立の試験プロセスであり、製品の Rust 試作や .NET ワーカーには統合していない。停止対象は SELECT の1ケース、時間超過時は結果不明として試験プロセスを終了する。ロック待ち、更新やコミットの途中停止、通信断、大量結果、実画面、インストーラー、他のドライバー構成は未検証。キャンセル要求が成功しただけでは完了と扱わない（[Microsoft SQLCancel](https://learn.microsoft.com/en-us/sql/odbc/reference/syntax/sqlcancel-function)）。
- 製品ワーカーの文字置換警告と比較拒否は継続。依存追加・製品コード・インストーラー更新なし。変更: `core/tests/oracle_unicode_bind_probe.ps1`, `core/tests/oracle_worker_probe.ps1`, 本記録と引継ぎ。

作業開始（2026-11-21）: Unicode 事前バインドを複数列・複数行に拡張する試作用リーダーを実装し、Oracle 実 DB の NULL・日本語・補助平面文字・高精度数値と切詰め拒否を検証する。製品ワーカーにはまだ統合しない。変更予定: 試作用ネイティブ ODBC リーダー、専用診断、作業記録。

## Oracle 複数列 Unicode バインドリーダー試作（2026-11-21）
- 状態: 試験用実装・実DBで一部検証。ネイティブ ODBC の試作用リーダーで列名・型を取得し、複数列を `SQL_C_WCHAR` に事前バインド、行ごとに NULL と UTF-16 を検証する。バイナリ列、列・行・容量の上限超過、切詰めまたは長さ不明の値は明示的に拒否し、切詰めデータを完全な結果として返さない。ステートメントを解放してからバッファを解放する。
- 専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit で、2行3列の日本語・補助平面文字・NULL・38桁数値と列名を確認。5,000文字 CLOB が試作用バッファを超えた場合に拒否することを確認。単体コンパイルと実 DB 診断成功、専用コンテナーは削除済み。
- 試作は4,096 UTF-16 単位程度の固定バッファであり、長文を正常取得できない。パラメータ、型に応じた結果変換、バイナリ、分割送信、停止・競合時のライフサイクル、Tx・エラー処理、製品プロトコルへの統合が必要。別診断で SQLCancel は確認済みだが、このリーダーとの組合せは未検証。現行製品の警告・比較拒否は継続。実画面・インストーラー未検証。
- 変更: `core/tests/oracle_bound_reader.cs`, `core/tests/oracle_unicode_bind_probe.ps1`, `core/tests/oracle_worker_probe.ps1`, 本記録と引継ぎ。追加依存・製品コード・インストーラー更新なし。

作業開始（2026-11-21）: Oracle 試作リーダーの長文取得を改善し、文字数・メモリ上限内の CLOB と補助平面文字を保持し、上限超過を拒否する。完了条件: 専用 Oracle DB で短文、長文、補助平面文字、境界超過と既存 NULL・精度を検証する。変更予定: 試作用リーダー、実DB診断、作業記録。

## Oracle 試作リーダーの長文検証（2026-11-21）
- 状態: 実装途中・実DB試験失敗。列の宣言サイズに応じてバッファを確保し、合計確保量、文字数、結果容量の上限と UTF-16 検証を試作に追加。専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 では5,000文字の ASCII CLOB 取得、短い日本語・補助平面文字、NULL、38桁数値までは成功した。
- 補助平面文字を含む長文 CLOB は不一致。最初の繰返し文字試験に続き、補助平面文字1個と `x` 99,999個の明確なケースでも、期待 100,001 UTF-16 単位に対し取得は 100,000、先頭も一致しなかった。Oracle 側の CLOB 先頭を `DUMP` で確認し、AL32UTF8 の `f0 9f 98 80` と正しく保持されていた。取得経路での置換が疑われ、原因は未確定。上限超過の後続検証はこの失敗により未実行。
- 試作には不完全な CLOB が正常と見える場合があるため、製品に統合しない。CLOB を含む Unicode の安全な取得方法、停止・パラメータ・分割送信、実画面、Excel、インストーラーは引き続き未完了。現行製品の警告・比較拒否を維持する。専用コンテナーは毎回削除済み。追加依存・製品コード・インストーラー更新なし。
- 変更: `core/tests/oracle_bound_reader.cs`, `core/tests/oracle_unicode_bind_probe.ps1`, 本記録と引継ぎ。

作業開始（2026-11-21）: Oracle ODBC の CLOB・NCLOB の文字取得を比較し、既定環境と試験プロセス限定の文字セット指定で補助平面文字と上限処理を確認する。失敗条件は残し、システム設定や製品設定は変更しない。変更予定: 専用診断、作業記録。

## Oracle CLOB / NCLOB と文字セットの比較（2026-11-21）
- 状態: 実装途中・CLOB は実DB試験失敗。専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit で、同じ10万文字の値を比較。既定設定では CLOB（ODBC 型 -1）の補助平面文字が一致せず、NCLOB（型 -10）は完全一致した。100,001文字 ASCII の上限超過は拒否できた。Oracle の [TO_NCLOB](https://docs.oracle.com/en/database/oracle/oracle-database/26/sqlrf/TO_NCLOB.html) は DB と国別文字セットの変換を伴うため、任意 SQL の自動書換えに採用していない。
- 試験プロセス限定で `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` も調査したが、CLOB は先頭文字を保持した一方で全長が一致せず、総合試験は失敗。NCLOB は一致。Oracle は Windows クライアントの文字セットについて [NLS_LANG の設定に注意を求めている](https://docs.oracle.com/en/database/oracle/oracle-database/19/nlspg/database-globalization-support-guide.pdf) ため、この設定はシステムにも製品にも適用していない。
- 試作リーダーは未検証の CLOB / ODBC 長文を既定で拒否し、診断専用の明示オーバーライドで失敗例を再現する。型番号とネイティブ型名を確認し、型情報が確認できなければ拒否する。専用実DBで既定拒否、NCLOB の値、上限超過の拒否を確認したが、明示オーバーライドでの CLOB 一致試験は失敗のまま。対象外のドライバー設定・型名、CLOB の安全な取得、停止・製品統合・実画面・インストーラーは未検証。製品の警告と比較拒否は継続。専用コンテナーは削除済み。
- 変更: `core/tests/oracle_bound_reader.cs`, `core/tests/oracle_unicode_bind_probe.ps1`, 本記録と引継ぎ。追加依存・製品コード・インストーラー更新なし。

作業開始（2026-11-21）: 依頼された定期的なインストーラー反映として、現行ソースと Oracle 文字置換警告を含むワーカー同梱の試用 NSIS を、自動テスト後に生成する。導入操作や別PC検証は行わず、未確認の機能を完了扱いにしない。変更予定: 試用インストーラー、作業記録。

## ワーカー同梱の試用インストーラー更新（2026-11-21）
- 状態: 試用 NSIS を生成。`build-worker-preview.ps1` で現行 ODBC ワーカーをビルドし、`packaged-odbc-worker` を有効にしたアプリとともに同梱。`dist/SafeSQL_0.1.0_x64-odbc-unicode-warning-preview-20261121-setup.exe`、7,384,683 bytes、SHA-256 `3973FD3ECC5F29DED7A2DCBC42DCB296B9FFA03AA7BAAEC525AEDF034E4C4852`。ビルド元とコピー先のハッシュは一致。一時ワーカーのビルドファイルはスクリプトが削除した。
- 検証: コア単体 103件成功・4件対象外、UI 127件成功、Tauri 34件成功・23件対象外、NSIS ビルド成功。7-Zip の読取専用一覧で `safesql-app.exe` と `SafeSqlOdbcWorker.exe` を確認。ビルドされたアプリ本体の PE subsystem は 2（Windows GUI）。最初の共有パス直接での一覧取得は失敗したため、同一ハッシュのローカル出力を使って成功した。展開と個別ファイル照合のコマンドは自動実行審査により拒否され、表示理由は「ポリシーによりブロック」のみ。展開照合は未実施。
- Oracle の文字置換は未修正で、ワーカー経由の結果には警告が付き、比較エビデンスは暫定拒否。試用版のインストール操作、実画面、別PC、Oracle CLOB の完全性は未検証であり正式対応ではない。Oracle ドライバーは同梱していない。追加依存なし。
- 変更: 上記 `dist` の試用インストーラー、本記録、`HANDOFF.md`, `docs/work/CHANGELOG.md`。

作業開始（2026-11-21）: CLOB を SQL 文の変更なしにバイナリとして取得した場合、実際のバイト列が DB の文字セットと一致するか専用 Oracle DB で検証する。プロセス限定の設定比較であり、結果が正確と保証できない限り製品へ適用しない。変更予定: 専用診断と作業記録。

## Oracle CLOB のバイナリ取得診断（2026-11-21）
- 状態: 調査継続。専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit、DB AL32UTF8 で、補助平面文字1個と ASCII 99,999文字の CLOB を `SQL_C_BINARY` に事前バインドした。既定 NLS 設定では 100,000 bytes となり、DB の UTF-8 期待値 100,003 bytes と不一致。試験プロセスに限り `NLS_LANG=AMERICAN_AMERICA.AL32UTF8` を指定すると同じ固定値は 100,003 bytes で完全一致した。
- 既定構成で欠落するうえ、Oracle の [Windows クライアント文字セットに関する案内](https://docs.oracle.com/en/database/oracle/oracle-database/19/nlspg/database-globalization-support-guide.pdf) との適合性、他の DB 文字セット、他の文字、NULL・複数行・長さ不明・停止・Tx は未検証。このため設定も方式も製品へ適用しない。診断全体は既定設定側の失敗により失敗、専用コンテナーは削除済み。
- 初回は C# の変数名重複で診断のコンパイルに失敗し、修正後に結合ソースの単体コンパイルを確認して再試験した。製品の Oracle 警告・比較拒否は継続。追加依存・製品コード・インストーラー更新なし。
- 変更: `core/tests/oracle_unicode_bind_probe.ps1`, `core/tests/oracle_worker_probe.ps1`, 本記録と引継ぎ。

作業開始（2026-11-21）: Oracle ODBC の `FWC=T` と Unicode 列事前バインドを組み合わせ、CLOB・NCLOB と切詰め防止の挙動を専用実DBで検証する。製品設定は変更しない。変更予定: 診断スクリプト、作業記録。

## Oracle FWC と事前バインドの組合せ（2026-11-21）
- 状態: 専用実DB試験失敗。Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit で `FWC=T` と `SQL_C_WCHAR` 列事前バインドを併用しても、補助平面文字を含む CLOB は DB 内の AL32UTF8 バイトが正常な一方、取得結果は不一致だった。NCLOB は同じ試験値で一致し、100,001文字の上限超過は拒否した。
- `FWC=T` により CLOB の ODBC 型番号は既定の -1 から -10 に変わり、NCLOB と同じになった。試作リーダーはネイティブ型名も確認するため、通常経路で未検証の CLOB を拒否できた。型番号だけで CLOB と NCLOB を安全に識別してはならない。調査用の明示オーバーライドでは CLOB の失敗を再現した。
- 設定の製品への適用は行わない。CLOB の安全な取得、他バージョン・ドライバー、停止と Tx の統合、実画面・インストーラーは未完了。現行製品の警告・比較拒否は継続。専用コンテナーは削除済み。依存追加・製品コード・インストーラー更新なし。
- 変更: `core/tests/oracle_worker_probe.ps1`, 本記録、引継ぎ。

作業開始（2026-11-21）: Oracle CLOB の補助平面文字で、ODBC が返す長さとバッファ終端の位置を専用固定データで比較する。製品設定やユーザーデータは変更しない。変更予定: 試作リーダーの診断、作業記録。

## Oracle CLOB のバッファ長診断（2026-11-21）
- 状態: 調査継続・実DB試験失敗。専用 Oracle 26ai Free Lite / Instant Client ODBC 23.26 x64 / Windows 64bit で、10万文字の試験 CLOB の ODBC 報告長と Unicode バッファ終端を確認した。既定 NLS と試験プロセス限定 AL32UTF8 の両方で、報告された 100,000 UTF-16 単位の位置が終端だった。期待は補助平面文字を含む 100,001 UTF-16 単位であり、単に報告長より先の1単位を読み足す方法では復元できない。
- DB 内の補助平面文字の UTF-8 バイトは正常。既定 NLS では先頭文字も不一致、試験用 AL32UTF8 では先頭は一致したが全長が不一致。NCLOB は一致、上限超過は拒否。総合試験は両設定とも失敗し、試験専用コンテナーは削除済み。バッファ終端の観測は固定データに限り、任意データでの欠落検出には使えない。
- 試作リーダーの CLOB 既定拒否と製品の警告・比較拒否は継続。CLOB の安全な取得、製品統合、停止・Tx・実画面・インストーラーは未完了。依存追加・製品コード・インストーラー更新なし。
- 変更: `core/tests/oracle_bound_reader.cs`, 本記録と引継ぎ。

