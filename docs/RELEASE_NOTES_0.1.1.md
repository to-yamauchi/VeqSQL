# VeqSQL 0.1.1 リリース候補

## VeqSQL RC17（現行配布候補）

- `dist/VeqSQL_0.1.1_x64-release-candidate-rc17-setup.exe`、SHA-256 `48514CD78B21F6F5F52D3ADC3AA115492A1B52E5ED9AAE79217391FBA6B09056`。
- SQLiteの更新中停止やRAISE(ROLLBACK)でDBが自動ロールバックした場合、確定済みのTx状態を使用して「全件ロールバックしました」と案内する。未確定状態や他DBを取り消し済みと断定しない。
- 追加2件を含む自動回帰397件成功。RC16のGUIインストール・既存プロファイル起動、RC17の空フォルダーへの標準サイレント導入・RC16からの更新とファイル照合が成功。接続・履歴・タブは保持。製品インストール先のRC17ワーカーでもAccess6件の回帰成功。
- 画面取得はセッション初期化後に復旧し、RC17の初期プロファイル起動・停止/全件ロールバック表示・停止後の再SELECTを実画面で確認。GUI更新完了・実ドラッグ・別PCは未確認。未署名候補。詳細 [受け入れ検証](work/rc17-remaining-acceptance.md)。
- DB対応とSQL例はRC16を継続し、サンプルは `VeqSQL_CrossDatabase_Samples_RC16.zip` を使用する。


## VeqSQL RC16

- Windows x64日本語インストーラー: `dist/VeqSQL_0.1.1_x64-release-candidate-rc16-setup.exe`
- SHA-256: `0CCAFE591B69364A5C12853A2A093D4496C45E41EE112E8D791BB71D4FF11ED5`
- Oracleの文字/CLOB/NCLOB、38桁数値、ナノ秒時刻を正確に取得する公式Managed Providerを同梱。Oracle Client/ODBCの追加インストールは不要。Oracle所有者を含む修飾に対応。Accessには従来どおり64bit ACE ODBCが必要。
- SQLite、Access、PostgreSQL、MySQL、MariaDB、SQL Server、Oracleの全7種類を結合し、参照結果に応じた直接INSERT/UPDATE/DELETEに対応。更新先は1回につき1DB・1テーブル、最大5,000行/概算16MiB。
- 更新前後・反映先・対象件数を確認し、件数を入力して反映する。UPDATE/DELETEはWHERE必須。承認後のSQL/パラメーター/接続の変更を拒否し、変更前値との不一致や途中失敗は今回の反映を全件取り消す。成功後は未コミット。
- 全7DB199パターン、通常395件、同梱ワーカーOracle10/Access6件、独立したWindows検証アプリの画面15項目が成功。共通UI/CoreとWindowsビルド設定を分離し、製品名・設定/資格情報の互換性を維持。
- 試験用DBと実更新SQL: `dist/VeqSQL_CrossDatabase_Samples_RC16.zip`。SHA-256: `FB80FE303F3C92D565E2EAF82B1C625995D37327DF07A796FC854ADFAD3ECB28`。
- 未署名候補。製品版の実インストール/更新/製品profile起動、別PC、画面上の競合・期限切れ・連打・実行中停止/実ドロップは未確認。macOS/Linuxは今回ビルドしていない。分散トランザクション・参照元と同一時点の整合性は保証しない。
- 詳細: [DB/画面検証](work/oracle-managed-and-all-db.md)、[ビルド/同梱物](work/platform-build-preparation.md)。RC15は整形前の中間候補で、RC16を使用する。


## VeqSQL RC14

- 配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc14-setup.exe`
- SHA-256: `98DCB062C65DA4A6D14BDFE585E00D00350F593D4192A7608B1D1A9A28D49E08`
- 複数DBモードで直接INSERT SELECT／VALUES、UPDATE FROM、DELETE USING／WHEREを実行できる。更新先の接続を選んで1文ずつ実行し、成功後に確認してコミットまたはロールバックする。
- 接続名＋DB／スキーマ＋テーブルの修飾に対応。PostgreSQLはスキーマ、MySQL／MariaDBはDB、SQL ServerはDB＋スキーマを指定する。ツリーの名前挿入・プレビューも対応。
- UPDATE／DELETEは主キーと更新前の値を照合し、不一致・重複・件数不明・途中エラーでは今回の反映を取り消す。主キーの変更、既存Txへの追加、RETURNING・UPSERT・複数文は未対応。
- 6種類15組み合わせを両方向で検証。30方向×INSERT／UPDATE／DELETE、計90操作とロールバックが成功。別スキーマ・DBの同名表、日付・真偽値・30桁DECIMALの照合も専用DBで確認。
- core114件、SQLite39件、直接DML4件、従来反映3件、本体46件、UI169件成功。新画面のWindows実操作・インストール・別PCは未確認。Oracleの利用制限は継続。
- サンプル: `dist/VeqSQL_CrossDatabase_Samples_RC14.zip`。`02-insert-source.sql`を実際のINSERTへ変更し、UPDATE／DELETEファイルも追加。配布SQLそのものをSQLite＋Accessで確認。
- 詳細・型や停止の制約: [作業記録](work/direct-federated-dml.md)。

## VeqSQL RC13

- 配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc13-setup.exe`
- SHA-256: `3953E6314F727838F34CA144BA14563045C78669EA7235608B6E360632865870`
- RC12の機能に、反映件数不明時の取り消しを追加。ODBCが件数を返さない結果を0件として扱わず、全件ロールバックする。
- UI166件、アプリ45件、core通常111件、反映3件成功。Access実DBも再試験成功。新画面の実操作・インストール・別PCは未確認。
- 下記RC12の機能・制約・15組み合わせの確認結果は継続。Docker環境への影響は [作業記録](work/cross-database-apply.md) を参照。

## VeqSQL RC12

- 配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc12-setup.exe`
- SHA-256: `43D2A8BE7F609FFE5A2680087DD1D64E184D842ACC39523B261E7B8B08D437EE`
- 比較実行・複数DB結合を有効化。比較は前回と今回の明示的なSQL実行結果を比較し、裏でSELECTを再実行しない。
- 結果をDBへ反映する確認画面を追加。INSERT／UPDATE／DELETEを1DBの新規Txで実行し、成功後は未コミット、途中失敗は全件ロールバックする。
- SQLite・Access・PostgreSQL・MySQL・MariaDB・SQL Serverの全15組み合わせでJOIN・比較・UPDATE・ロールバックを確認。各DBへのINSERT／DELETEと途中エラー時の取り消しも確認。
- 試験用DBとSQL: `dist/VeqSQL_CrossDatabase_Samples.zip`。接続名の付け方と操作例は `samples/CrossDatabase/README.md`。
- UI166件、アプリ45件、core通常110件、SQLite結合39件、反映3件成功。専用実DB試験は別途実行。新画面のWindows実操作・インストール・別PCは未確認。未署名の候補版。
- 制限: 1回1DB・1テーブル、最大5,000行・概算16MiB。クロスDB直接UPDATE構文と分散Txは未対応。MySQL／MariaDB反映先はInnoDB限定。Oracle・汎用ODBCの制限は継続。
- 型・停止方法・試験環境で起きたDocker停止の詳細: [作業記録](work/cross-database-apply.md)。

## VeqSQL RC11

- 現行配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc11-setup.exe`
- SHA-256: `EBFAAC9D553E966A0560301F4EA5FBA901209B663A1D9057372E8B95053B19F9`
- SQLite（.db/.sqlite/.sqlite3/.db3）のドロップから接続登録・接続を追加。SQL/TXTは編集、Access/SQLiteはDB登録へ振り分ける。
- UI158件・アプリ43件成功。実画面・実ドロップ・インストール・別PCは未検証。
- サンプル: `dist/VeqSQL_Access_Sample.zip`（架空の受注管理DBと確認用SQL）。本体に自動登録しない。
- 未署名の配布候補。既存SafeSQLの自動置換は未対応で、設定共有のため旧版と同時使用しない。従来の安全制限は維持。

## VeqSQL RC10

- 現行配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc10-setup.exe`
- SHA-256: `CD9254F236819C679BB026182A20D851693C4CACDE239FB5D95FC5AF638C2AEC`
- SQLファイルのドロップ受信を修正。Accessファイルは登録画面にパスを設定し、名前入力後「保存して接続」で接続。
- UI156件・アプリ42件成功。実ドロップ・画面・インストール・別PCは未検証。未署名の配布候補。
- 旧SafeSQLの自動置換は未対応。設定を共有するため旧版と同時使用しない。従来の安全上の利用制限は維持。
- 詳細: `work/file-drag-drop.md`

## VeqSQL RC9

- 製品名をSafeSQLからVeqSQLへ変更。配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc9-setup.exe`
- SHA-256: `51EEB8046D227940FF17D2AC599F40322C2A9979F41876B5621A0350E8A41F58`
- 同梱ファイル: `VeqSQL.exe`、`VeqSqlOdbcWorker.exe`。両者の製品情報と生成NSISの新名称を確認。
- 設定・資格情報の互換性のため内部識別子と保存先は維持。旧SafeSQLの自動置換は未対応で、旧版と同時使用しない。
- 未署名・未インストール。RC9の実画面・旧版からの更新・別PCは未検証。従来の安全上の利用制限は維持。
- 詳細: `work/rename-veqsql.md`

## 改名前の候補と検証記録

この文書は検証中の候補の記録です。最終的なインストール・実機検証が終わるまで、正式リリース済みとは扱いません。

後続候補のRC8は、テーブルタブの再利用、SQLファイルのドロップ・編集、SQLite・Accessのファイル選択を反映しています。`dist/SafeSQL_0.1.1_x64-release-candidate-rc8-setup.exe` のSHA-256は `9E48087DAD483F2F52D851E5C2B8C2C5793F6AFE1A44FC32E55FE548F77A7D24` です。以下はRC7の検証記録です。

- 配布候補 `dist/SafeSQL_0.1.1_x64-release-candidate-rc7-setup.exe`
- SHA-256 `651FF8E091D6C8DB56F85F3E47E317EC21D1AAAFF5F2E437EA47CE163F7003FE`
- RC7では停止ボタンをツールバーのスクロール範囲の外に配置しました。接続中の設定変更防止、設定保存・削除時の資格情報の復元、設定読み込みエラーの扱いも収録しています。
- RC7の日本語セットアップ画面と既存版検出を確認しました。抽出したRC7本体のWindows画面で、SQLite、Access、PostgreSQL、MySQL、MariaDB、SQL Serverの専用DBへの接続、SELECT、TSVコピー、Excelへの保存と読み戻しを確認済みです。実インストールと別PC確認は未実施です。
- インストーラーにはデジタル署名がありません。

## 今回の範囲

- Windows x64向け。SQLiteのファイル接続、SQL実行、ツリー、トランザクション、結果確認、Excel出力を提供します。
- PostgreSQL、MySQL / MariaDB、SQL Server、Accessも接続先として提供します。以下に検証した構成を記載します。インストール済みの製品としての通し確認は残っています。
- 専用環境では、PostgreSQL 15.15、MySQL 8.4.13、MariaDB 11.4.13、SQL Server 2022 Developer CU28、Access `.accdb` と Microsoft 365 x64 16.0.20527.20196 のODBC / ACEで個別の実DB試験を実施しました。過去のAccessのWindows実画面確認では、長時間集計の停止要求後に80秒以上待つケースがありました。
- SQL実行中に前回の結果が表示されている場合は注意を表示し、その間は現在の結果のコピー・Excel出力と全タブ出力を無効にします。

## 今回は利用できない機能

- Oracle と汎用ODBC接続: Oracleの一部文字データに欠落が確認され、汎用ODBCも同等の安全性を確認できないため延期します。既存の接続設定は削除しません。
- 複数DB結合: DBとSQLiteの比較・照合の違い、および実画面での検証不足のため延期します。
- 自動比較エビデンス: SELECTに含まれる任意の関数を再実行した際の副作用を完全には判定できないため延期します。通常の結果表示とExcel出力は利用できます。
- これらは試験用ビルドに残る場合があります。通常版と試験用ビルドを混同しないでください。

## 利用者PCの準備

- 結果上限、停止時の扱い、設定保全と未検証の復旧手順は `OPERATIONS_0.1.1.md` を参照してください。
- Windows x64とMicrosoft Edge WebView2 Runtimeが必要です。インストーラーは必要に応じてWebView2ブートストラッパーを取得する設定です。[MicrosoftのWebView2配布ガイド](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)を参照してください。別PCやクリーン環境は未検証です。
- Accessを使う場合は、アプリと同じ64bitのMicrosoft Access ODBCドライバーおよび主キー・インデックス取得用のACE OLE DBが必要です。既に適合するOfficeがある場合、再導入は不要です。[Microsoft 365 Access Runtimeの公式案内](https://support.microsoft.com/en-us/access/download-and-install-microsoft-365-access-runtime)でOfficeの導入方式・ビット数との互換性を確認してください。既存Officeとの競合を無視した強制導入はしないでください。ドライバーは本インストーラーに同梱していません。
- PostgreSQL、MySQL / MariaDB、SQL Serverの接続先・認証情報と必要なDB権限は利用者が準備してください。読み取り専用の用途にはDB側でも読み取り専用権限を設定してください。

## 制約と未検証事項

- 停止要求は即時の停止を保証しません。結果や接続状態が不明な場合は成功・ロールバック済みと判断せず、DB側を確認してから切断・再接続してください。Accessでは処理が長く続くことがあります。
- 結果の行数・容量、セル文字数、Excel出力には上限があります。画面に切り詰め等の警告が出た結果は完全なデータとして扱わないでください。非有限浮動小数点数は取得不可となる場合があります。
- PostgreSQLの専用DBでは、ロック待ちの更新停止、停止要求のタイムアウト、コミット中のTCP切断を確認しました。応答が失われた試験では、アプリは成否不明として扱い、別接続から更新が確定していたことを確認しました。Accessのロック待ち後の復旧は専用DBで確認済みです。
- MySQL、MariaDB、SQL Serverは、実行中の文の終了を待ち、後続SQLを止めます。実行中の文をDB側で中断する経路には対応していません。専用DBで後続UPDATEが実行されないことを確認しました。
- 他のDBでのコミット中の通信断、別PCへの実インストール、インストール後の全工程と旧版への切り戻しは未検証です。
- 署名済み配布は未対応です。インストーラー経由の最終確認は実施中です。
