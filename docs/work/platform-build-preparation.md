# VeqSQLのOS別ビルド準備

2026-11-22 ユーザー指示。Oracleの文字取得修正、対応DB間の結合・更新検証、直接更新の誤更新防止など、担当チャットで進行中の課題を先に完了する。その結果を記録してから、追加指示を待たず本件へ進む。

- 最新ソースと適用されるAGENTS.md、HANDOFF.md、配布候補、進捗記録、ビルド手順を確認する。
- 画面とRustのCoreは共通のままにする。NSIS、日本語セットアップ、AccessワーカーなどWindows固有のビルド設定・同梱物をOS別設定またはWindowsのビルド手順に切り出す。既存のOS条件分岐を活用する。
- Windows版の製品名、インストール先、接続・設定・資格情報の互換性、機能範囲と安全策を維持する。
- Windows x64向けの日本語インストーラーを新しい候補としてビルドし、同梱のアプリとAccessワーカー、SHA-256を照合する。Core・UI・アプリの回帰試験を実施する。検証環境で起動、SQLiteのファイル選択・検索・更新・ロールバック・Excel、Accessが利用可能ならワーカー経由の接続・検索を確認する。
- Mac・Linux版は今回ビルドしない。準備した境界と今後の設定追加箇所を記録する。実環境で確認できない項目は未実施として残す。

状態：今回のWindows設定分離・回帰・RC16生成・同梱物/SHA-256確認まで完了。未実施項目は末尾参照。


## 2026-11-22 着手：設定の分離

先行課題の結果と未確認は `oracle-managed-and-all-db.md` に記録した。7DBの199パターン、Oracle製品ワーカー10試験、通常回帰395件、Windows画面の基本15項目が成功。画面の未実施シナリオをすべて成功とは扱わない。

- 共通の `src-tauri/tauri.conf.json` は製品名・識別子・版・共通画面・CSP・PNGアイコンを保持。UI/Rust coreソースを複製しない。
- `src-tauri/tauri.windows.conf.json` にNSIS、日本語言語ファイル、WebView2導入方式、ICOを移した。Tauri 2.10.4の `config/parse.rs` は共通設定にOS別設定を自動マージするため、Windowsで従来の設定を維持する。
- ワーカーとOracleライセンスは既存の `tauri.worker.conf.json` にあるWindows配布専用の追加設定として保持。開発・通常テストには不要で、Windowsの配布スクリプトだけが明示指定する。`worker/build-worker.ps1` はWindows/.NET FrameworkのC#コンパイラーを使うWindows専用手順。
- `scripts/build-windows.ps1` にWindows x64 MSVC環境チェック、製品ワーカー生成・消去、回帰、NSIS生成、候補の非上書きコピーとSHA-256を集約した。ルートの `build-release.ps1` と `build-release-candidate.ps1` は互換入口。古いcandidateスクリプトに残っていたSafeSQLの出力名も是正。
- identifier `jp.local.safesql`、バージョン0.1.1、資格情報のサービス名、アプリ名・インストール先を変更しない。読み取り専用、更新確認、停止、未コミット保持とロールバックのコードは共通のまま。
- core/Cargo.tomlにTauri依存なし。ODBCは既にWindowsのtarget依存、各Windows実装はcfg分岐済み。現段階で他OS向けの実装や機能保証は追加しない。

## Windowsでの再現手順

Windows x64 MSVC Rust、Cargo Tauri CLI、Node.js、.NET Framework 4.7.2以降のC#コンパイラー、NSISツールが必要。Oracle依存は同梱manifestのSHA-256をビルド時照合し、Accessには64bit ACE ODBCが必要。既存のワーカー生成ファイルがある場合は上書きせず停止する。

```powershell
$env:CARGO_TARGET_DIR = 'D:\VeqSQL-build'
.\build-release-candidate.ps1 -CandidateNumber 16
# 番号なしの通常生成（既存手順の互換入口）
.\build-release.ps1
```

候補番号は未使用の値を指定する。既存のdist候補は上書きしない。生成はインストールや起動を自動実行しない。`-SkipTests` は `build-release.ps1` / `scripts/build-windows.ps1` の明示指定時だけ使用する。

## 将来macOS/Linuxを追加するとき

`tauri.macos.conf.json` / `tauri.linux.conf.json` とOS別のビルド手順を追加し、配布形式・OS用アイコン・署名/公証・依存ライブラリーを定義する。資格情報ストア、ファイル保存場所/権限、WebView、ドロップ、SQL Server認証/TLS/停止、Excel保存を実機で検証する。WindowsのACE/Accessワーカーと現在の.NET Framework Oracleワーカーは他OSでは利用不可。将来のプロバイダーを共通coreのdriver境界から追加する必要がある。Windows用ファイル・資格情報を他OSで共有しない。

今回はmacOS/Linux向けビルド・実機試験は未実施であり、対応製品としては扱わない。


整形確認でcore/src/lib.rsのpub modの順だけをrustfmtに合わせ、最終候補はRC16として再生成する（先に生成できたRC15は中間候補）。機能差はない。Rust core/アプリの整形確認とWindowsビルドスクリプトの構文確認も実施。


## RC16同梱物の照合

Windows x64日本語NSISの生成に成功。15個のOracle/依存部品ライセンス・通知・manifestを実インストーラーから抽出し、元ファイルと全件バイト一致。カスタムJapanese.nshはTauriがBOMを付加するため、UTF-8 BOMを除く本文の一致を確認。NSIS生成設定にVeqSQL、jp.local.safesql、x64、Japanese、従来のcurrentUser/LOCALAPPDATA配下とワーカー登録を確認。

本体はビルド出力と、Tauriのバンドル種別UNK→NSSの3バイト以外が完全一致。PEはAMD64。ワーカーはビルド出力とSHA-256一致、テストフックを含まないことをAccess用回帰スクリプトで確認。

- Installer: `dist/VeqSQL_0.1.1_x64-release-candidate-rc16-setup.exe`（10,501,975 bytes）
- SHA-256: `0CCAFE591B69364A5C12853A2A093D4496C45E41EE112E8D791BB71D4FF11ED5`
- 同梱VeqSQL.exe SHA-256: `BBFAE9320FF8BA1E12A6380E324622B5012C6C864332B68C8FD6066BBAD0DF5D`
- 同梱VeqSqlOdbcWorker.exe SHA-256: `7BE7E696FFC8AEC3C24988BC29A9ACE13E4CBA4F44DD3FF6D17623D6AC6DFA2B`
- Samples: `dist/VeqSQL_CrossDatabase_Samples_RC16.zip`（15ファイル、実INSERT/UPDATE/DELETE入り）
- Samples SHA-256: `FB80FE303F3C92D565E2EAF82B1C625995D37327DF07A796FC854ADFAD3ECB28`

展開した同梱ワーカーそのものでAccess6試験・Oracle10試験が成功（Oracle34.92秒）。Accessは大量行・整形前後の一致・隣接ワーカー接続・同一トランザクションでの結合・比較Excel・停止状態を確認。最終の全7DB199パターンも同梱ワーカーで再試験し、52.36秒で全件成功。

未署名候補。画面操作は同じUI/Coreソースの別identifierのdebug版で実施し、既存インストールは更新していない。RC16本体の実インストール・上書き更新・製品profileでの起動・別PCは未実施。macOS/Linuxはビルドしていない。


## 最終結果と後片付け

設定分離後の回帰はcore115・UI177・本体51の343件成功。既存のSQLite39・直接DML10・結果反映3を含む395件の成功記録も継続。追加の同梱ワーカー回帰16件、全7DB199パターン、画面15項目とも問題なし。Rust/coreとアプリのrustfmt、PowerShell構文確認が成功。依存vendor/sqlx-postgresの既存警告は残る。

同梱の本体・ワーカー・ライセンス15ファイル、サンプル15ファイル、NSISのx64/日本語/製品識別子、SHA-256を確認。既存RC14/RC15候補は上書きしていない。RC15は整形前の中間候補、RC16が現行候補。

画面試験用アプリは未コミット変更を全件取り消してから終了。起動した専用PostgreSQL/MySQL/MariaDBとOracle/SQL ServerコンテナーはLocal Service Console経由の正常終了コマンドで後片付けし、専用5ポートに待受がないことを確認。Docker本体・ほかのサービス・既存VeqSQLアプリは停止していない。試験データと展開物はDドライブへ残す。


## RC17の追加受け入れ

現行候補はRC17へ更新。RC16の実GUIインストールと既存製品プロファイル起動、RC17の標準サイレントによる空フォルダーへの導入と既存RC16→RC17更新に成功。設定・履歴・workspace保持と導入物17ファイルの一致を確認した。SQLite自動ロールバック後の案内も修正。画面取得GPUエラーで追加のRC17画面試験と実ドラッグが未完了。別PCも未実施。詳細・SHA-256・復元結果は `rc17-remaining-acceptance.md`。
