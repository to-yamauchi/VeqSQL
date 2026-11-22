# VeqSQL 引き継ぎ（入口）

2026-11-22: RC21を生成。アプリの日本語・英語表示を動的メニュー、反映確認、ファイル操作、Excel見出しまで拡大。独立Windows検証版で日英往復、実行計画、SELECT、英語Excelと日本語データ保持を確認。自動試験350件成功。NSISは日英同梱、日本語ようこそ画面まで確認。RC21導入と別PCは未検証。macOS版の共通UI、Cmd操作、接続制限、.app/.dmg設定とビルド入口を追加。Windows上のApple SiliconチェックはApple SDK／Objective-Cコンパイラー不足で中断。実Macでの成果物生成と検証は未完了。詳細 `docs/work/phase-18-ja-en.md`、`docs/work/phase-19-macos.md`。

2026-11-22: RC19を生成。読み取り用SELECTの実行計画に改善提案を追加。タイトルバーから無効化でき、HTMLの参照2行で切り離せる。SQLite実画面で別タブへの候補生成、計画の比較、3行一致、オフ後の計画表表示を確認。PostgreSQL／MySQL系の提案表示は自動確認まで。自動346件成功、RC19実インストール・別PC未検証。今後の試験機能も独立モジュールと個別切り替えを基本とする。詳細 `docs/work/phase-17-plan-advisor.md`。

2026-11-22: RC18を生成。Tauri内部IPCを共通CSPで許可し、負荷の高い代替経路を避ける。修正と同じCSPの独立Windows検証ビルドで、強制GCなしに10万行SELECTを13回表示、同じタブで1行に切替。625.5秒のprivate bytesはピーク417.7 MiB（RC17先行試験961.4 MiB）、1行にして約3分後262.7 MiB。Windows応答なし0。自動試験411件成功。RC18のアーカイブ・同梱物・CSPを照合。RC18実インストール、手操作のみ・別PC・業務日単位は未検証。詳細 `docs/work/memory-investigation-20261122.md`。

2026-11-22: メモリ増加の調査完了。現行RC17で10万行×5回をヒープ採取すると、旧結果は回収可能（5回目GC前181MiB→後31MiB、小結果置換後1.36MiB、旧128桁文字列10万種類→0）。Rust本体は約12〜18MiB、増加主体はWebView2 renderer。現行CSPが内部IPC fetchを拒否しTauriのpostMessageへ切り替わる不備も実行ログで確認。ソース未変更の独立release検証版で内部IPCを許可すると、同じ5回目のGC前JSヒープは約43MiB、CSP拒否0、10万行×5と再SELECT成功。製品設定・導入済みRC17・配布候補は未変更。次は共通CSPへ内部IPCのconnect-srcを反映し、強制GCなしの13回/10分以上で再計測（約961MiB問題の全面解消・長期安定性は未判定）。元profile復元・全行照合、導入EXEハッシュ一致、UI177件成功。詳細 `docs/work/memory-investigation-20261122.md`。

2026-11-22: RC17のメモリ追加調査。10万行を繰り返したときのJavaScriptヒープ181.0 MiBが診断GC後30.8 MiB、1行に切り替えて診断GC後1.4 MiB。GC後のスナップショットで旧10万行の保持は確認されなかった。前回10分試験での全体メモリ高止まりの内訳および強制GCなしの手操作対照は未確認。商用のメモリ安定性は未合格。詳細 `docs/work/rdp-stability-acceptance.md`。

2026-11-22: RDP接続中の導入済みRC17で安定性試験。coreは600秒・245サイクル、停止82回、途中失敗ロールバック25回で成功。実画面は10万行SELECTを13回、最大化/復元1往復、重いSQL停止と同接続再SELECT成功、約10分の応答なし/クラッシュは観測なし。ただしアプリ＋WebView2のprivate bytes合計が初回216.6MiB→ピーク961.4MiB→最後842.3MiBと増加し、小さい結果に替え約3分後も高止まり。メモリ安定性は未合格、次はこの原因調査と手操作の対照試験。RDP切断再接続・業務日単位/別PCは未確認。製品コード変更なし、元profile復元・全行照合済み。追加した計測スクリプトの終了コード取得不備は修正し60秒再試験で終了0確認。詳細 `docs/work/rdp-stability-acceptance.md`。

2026-11-22: GPU画面取得エラーは検証セッションの初期化・sky再接続後に復旧。導入済みRC17本体で初期プロファイル起動、更新中停止時の「全件ロールバックしました」表示、元の2行・書込ロック解除、同じ接続からの再SELECTまで実画面で確認。元の製品プロファイルへ復元して全データ照合済み。実ドラッグはツールがウィンドウ外の座標を拒否する別制約で未確認。別PCも未確認。詳細 `docs/work/rc17-remaining-acceptance.md`。


2026-11-22: 現行候補・このPCの導入版をRC17へ更新。SQLite停止時の自動ロールバック済み状態を正しく案内する修正を追加。core系169・UI177・アプリ51の計397件成功。RC16の実GUIインストール/製品プロファイル起動、RC17の標準サイレント新規フォルダー導入とRC16→RC17更新を確認。本体・ワーカー・ライセンス計17ファイル、既存接続/履歴/workspaceの全行を照合、元プロファイル復元済み。画面取得にGPUエラー0x887A0005が発生し再取得でも復旧せず、実ドラッグ・RC17停止表示/初期プロファイル起動/GUI更新完了は未確認。Hyper-Vは権限不足で別PCも未確認。詳細 `docs/work/rc17-remaining-acceptance.md`。RC17 SHA-256 `48514CD78B21F6F5F52D3ADC3AA115492A1B52E5ED9AAE79217391FBA6B09056`。


2026-11-22: 独立Windows検証ビルドで、複数DB経由のSQLite更新について別接続との競合拒否、反映の二重実行防止、5分経過した承認の拒否を確認。更新中の停止後も値は保全され書込ロックは解除されたが、画面に「ロールバックを確認できません」と出るため案内の改善が残る。読み取り専用SQLはCtrl+Oで開いて編集可能。RC16の実インストーラーは日本語画面と既存0.1.1の検出を確認。Explorerからのドロップ、実インストール・上書き更新・製品プロファイル起動・別PCは未検証。詳細は `docs/work/cross-database-dml-safety.md`。

2026-11-22: 現行候補はVeqSQL RC16。Oracleの文字・38桁数値・時刻取得を公式Managed Providerで修正し、全7種類（SQLite/Access/PostgreSQL/MySQL/MariaDB/SQL Server/Oracle）の同時JOIN・直接INSERT/UPDATE/DELETE・比較・競合拒否199パターン成功。更新前後の確認・件数入力・WHEREなし拒否・一度限りの承認・再接続検出を追加。通常395件、同梱ワーカーのOracle10/Access6件、独立アプリの画面15項目成功。共通設定とWindows NSIS/日本語設定を分離し、新しいWindows x64候補とサンプルを生成、同梱物・SHA-256照合済み。製品版の実インストール・上書き更新・製品profile起動・別PC、画面の一部シナリオは未実施。macOS/Linuxはビルドしていない。詳細 `docs/work/oracle-managed-and-all-db.md`、`docs/work/platform-build-preparation.md`。


2026-11-22: 次の作業として、進行中のOracle修正・対応DBの結合と更新の検証・誤更新防止の対応が終わった後、共通部分とWindows固有のビルド設定を分離する。Windows x64のビルド・日本語インストーラー・回帰確認まで行う。Mac・Linux版のビルドは後続課題。詳細は `docs/work/platform-build-preparation.md`。

2026-11-22: 現行候補はVeqSQL RC14。直接INSERT／UPDATE／DELETEと、接続名＋DB・スキーマ修飾を追加。6種類15組み合わせの両方向（30方向）で3種類の更新とロールバック、計90操作成功。core114・SQLite39・直接DML4・従来反映3・本体46・UI169件成功。配布SQLにも実INSERT／UPDATE／DELETEを含め、SQLite＋Accessで実行確認。Oracleの制限、新画面・インストール・別PCの未確認は継続。詳細 `docs/work/direct-federated-dml.md`。

2026-11-21: ユーザー承認。現行の複数DB結合・結果反映の検証完了後、直接UPDATE・DELETEに実行前の反映先・件数・差分の確認とWHEREなし拒否を入れる。商用前の最優先。受け入れ条件は `docs/work/cross-database-dml-safety.md`。

2026-11-21: 最終候補をVeqSQL RC13へ更新。RC12の結果反映に、DBが反映件数を返さない場合の全件取り消しを追加。core通常111・本体45・反映3件成功、Access実DB再試験成功。UI166件とSQLite39件はRC12から変更なし。新画面・インストール・別PCは未確認。Docker停止による既存一時コンテナー2件への影響は `docs/work/cross-database-apply.md` を参照。

2026-11-21: VeqSQL RC12を生成。比較・複数DB結合を有効化し、結果から1DBへのINSERT／UPDATE／DELETE反映を追加。SQLite／Access／PostgreSQL／MySQL／MariaDB／SQL Serverの全15組み合わせでJOIN・比較・UPDATE・ロールバック成功。各DBのINSERT／DELETE・途中エラー時の取り消しも成功。UI166・本体45・core通常110・SQLite39・反映3件成功。新画面・インストール・別PCは未確認。Docker本体の停止が他の一時コンテナーにも影響したため、環境の注意事項を含む `docs/work/cross-database-apply.md` を必ず参照。

2026-11-21: VeqSQL RC11を生成。SQLiteの.db/.sqlite/.sqlite3/.db3ドロップから接続名入力・登録後接続を追加。UI158件・アプリ43件成功。架空のAccessサンプルとSQL・再生成/検証スクリプトを作成し、ODBCで集計・日本語・NULL・高精度小数・更新とロールバックを確認。実画面・実ドロップ・インストール・別PCは未検証。詳細: `docs/work/sqlite-drop-and-access-sample.md`。

2026-11-21: VeqSQL RC10を生成。SQLファイルのドロップをWindowEvent経由へ修正。Accessのドロップでパス入力済みの登録画面を開き、名前入力後の保存で接続。UI156件・アプリ42件成功。実画面・実ドロップ・インストール・別PCは未検証。詳細: `docs/work/file-drag-drop.md`。

2026-11-21: 製品名をVeqSQLに変更。画面・Windows製品情報・配布EXE・同梱ワーカーを統一しRC9を生成。UI151件・アプリ41件・コア109件成功。既存設定の保存先・資格情報の識別子は維持。実インストール・更新・画面・別PCは未検証。詳細: `docs/work/rename-veqsql.md`。

2026-11-21: 接続設定保存失敗時の資格情報復元と設定ファイル更新の同一プロセス内直列化を実装。模擬失敗・20接続並行保存・実Windows資格情報ストアでの保存失敗後復元を確認。アプリ39件・UI148件成功。強制終了中の完全原子性、別プロセス、実画面・別PCは未検証。RC5未反映。詳細は `docs/work/quality-commercial-0.1.md`。

2026-11-21: 接続中に設定を変更すると実Sessionと画面の接続先・読み取り専用設定が食い違う問題を修正。接続/使用中は保存を拒否し、切断後に設定可能。SQLite対象テスト・アプリ37件・UI148件成功。RC5には修正がないため使用不可。次候補は品質確認の区切りで生成。`docs/work/quality-commercial-0.1.md` 参照。

2026-11-21: 商用品質確認として利用準備・結果上限・停止・設定保全・診断の暫定運用メモ `docs/OPERATIONS_0.1.1.md` を作成。復旧・旧版への戻しは未検証。接続設定保存時に資格情報を先に更新する失敗経路は要調査。詳細は `docs/work/quality-commercial-0.1.md`。

2026-11-21: 商用利用に必要な正確性・更新/停止の安全・配布・運用品質を優先し、完了条件と証拠・未達を `docs/work/quality-commercial-0.1.md` に整理。RC5そのものの実機・別PCは未確認。ユーザーが停止した画面操作は再開しない。

2026-11-21: 補完性能の追加3回測定は各最大10ms未満だったが、直前の2回には10ms超過があり常時達成とは判断しない。コア単体であり画面・IPC・別PCは未測定。詳細は `docs/work/phase-3-completion.md`。

2026-11-21: 現行コードのコア単体再測定でSQLite 1万テーブル一覧は0.017秒。補完は5,000テーブル・10万列の2回の測定で、逆順と日本語逆順の最大値がそれぞれ10.695ms・11.188msとなり10msを超えた。画面・IPC・別PCは未測定。詳細はフェーズ1・3の作業記録。

2026-11-21: フェーズ1〜9の仕様に対する証拠と未確認事項を `docs/work/phase-1-9-audit.md` に整理。いずれも完了宣言せず、RC5実画面・インストール・別PCなどを残件とした。画面操作再開はユーザーの回答待ち。

2026-11-21: RC5同梱AccessワーカーでDECIMAL(28,4)の大きな値を取得しExcelから完全一致で読み戻す自動試験成功。SafeSQL実画面・別PCは未検証。詳細は `docs/work/phase-8-odbc.md`。

2026-11-21: RC5インストーラーから実際のAccessワーカーを抽出し、空DB・ビュー0件/1件・停止後ロールバックの3対象実DB試験成功。インストール・実画面・別PCは未検証。詳細は `docs/work/release-0.1.md`。

2026-11-21: RC5相当の製品用Accessワーカーで空DBのテーブル0件・ビューなし・空スキーマを実DB確認。別の試験用ワーカーで複合主キー・同名インデックス・停止後ロールバックも確認。実画面・RC5インストール・別PCは未検証。詳細は `docs/work/phase-8-odbc.md`。

2026-11-21: Accessワーカーがビュー0件をエラー扱いする問題を修正。専用Accessでビュー0件・1件と停止後の状態不明・ロールバックを自動確認し、RC5を生成。RC4以前は修正なし。RC5のインストール・実画面・別PCは未検証。詳細は `docs/work/phase-8-odbc.md`。

2026-11-21: 専用Accessコピーでエラー後のTx復旧、ロック競合後の復旧、現在の文終了後の後続UPDATE中止、読み取り専用拒否の4試験成功。即時DBキャンセルや配布ワーカー・実画面の検証ではない。詳細は `docs/work/phase-8-odbc.md`。

2026-11-21: 専用Accessコピーで複合主キー・同名インデックス、生成DDL、未コミット保持、日本語、通貨・高精度小数の対象6自動試験成功。小数試験の初回は表の事前作成漏れで失敗し準備後に成功。画面操作は停止されたまま。詳細は `docs/work/phase-8-odbc.md`。

2026-11-21: 日本語の表・ビュー・列を補完用スキーマから取得する対象試験が専用MySQL・MariaDB各1件成功。RC4相当の別識別子アプリをインストール・起動したが、ユーザーのEscape操作で画面操作停止。実画面・製品版インストーラー・別PCは未検証。詳細は `docs/work/phase-5-mysql.md`。

2026-11-21: MySQL 8.4.13 でメタデータがVARBINARYと報告されツリーが失敗する問題を修正。日本語識別子を含む専用MySQL 18件・MariaDB 20件成功。修正入り配布候補 RC4 を生成し、RC3以前は使用しない。RC4の実画面・インストール・別PC未検証。詳細は `docs/work/phase-5-mysql.md` と `docs/work/release-0.1.md`。

2026-11-21: 専用 MariaDB 11.4.13・utf8mb4 で現行コードの実DB統合テスト20件成功。初回は検証DBの既定文字コードで日本語試験が1件失敗し、utf8mb4の専用DBで再試験。DBプロセス停止済み。今回のMySQL再試験・RC3実画面・別PCは未検証。詳細は `docs/work/phase-5-mysql.md`。

2026-11-21: 承認済みの専用 SQL Server 2022 Developer で現行コードの実DB統合テスト15件成功。MONEY精度、DDL、Tx、読み取り専用、大量結果を含む。専用コンテナー削除済み。RC3実画面・別PCは未検証。詳細は `docs/work/phase-7-sqlserver.md`。

2026-11-21: 専用の一時 PostgreSQL 15.15 で実DB統合テスト全20件成功。型・DDL・Tx・デッドロック・大量結果・停止後の復旧等を含む。専用コンテナー削除済み。RC3実画面・別PCは未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: SQLiteの複合主キー生成DDLの往復テストをNode.js付き環境で明示実行し1件成功。実画面・別PCは未確認。Windowsセッションは切断状態で、画面操作の再開には再接続が必要。詳細は `docs/work/phase-1-sqlite-tree.md`。

2026-11-21: Excel保存先選択中のタブ終了・接続設定編集・全タブ出力中のタブ追加に対する出力中止を自動試験で確認。実画面確認は未実施。詳細は `docs/work/release-0.1.md`。

2026-11-21: RC3 相当の別識別子インストーラーを専用フォルダーにインストール成功。実画面起動は画面操作ヘルパーの `GetCursorPos` アクセス拒否で未検証。製品版 RC3 そのもののインストールも未検証。詳細は `docs/work/release-0.1.md`。

2026-11-21: Excel保存先選択中やコピー準備中に結果・接続が変わった場合の中止処理を追加。UI 148件と回帰テストを通し、配布候補 RC3 を作成。RC3 のインストール・実画面は未検証。RC2は今回の対策を含まない。詳細は `docs/work/release-0.1.md`。

2026-11-21: 専用 Access コピーで、接続が使用中のUPDATEを拒否し元の値を維持するアプリ内部の自動試験1件成功。画面操作ヘルパーのウィンドウ取得エラーによりAccess更新・ロールバックの実画面確認は中断。詳細は `docs/work/release-0.1.md`。

2026-11-21: 別識別子の検証インストールに含まれるAccessワーカーと専用DBコピーで更新・ロールバック・元の値の再取得の自動試験1件成功。更新・ロールバックの実画面は未検証。詳細は `docs/work/release-0.1.md`。

2026-11-21: 専用 Access コピーで、日本語3万文字×16行の結果を分割転送し、Excel の最終行と全文を読み戻す自動試験1件成功。直接ODBC経由であり配布ワーカー・実画面での長文確認ではない。詳細は `docs/work/release-0.1.md`。

2026-11-21: 別識別子の検証用インストールと専用 Access ファイルで単一 SELECT の結果を画面から Excel 保存し、日時・接続名・列名・数値を XLSX から読み戻した。他の型、製品候補のインストール、別PCは未検証。詳細は `docs/work/release-0.1.md`。

2026-11-21: 別識別子の検証用インストールで SQLite の結果画面から Excel を保存し、日時・接続名・列名・数値を XLSX から読み戻した。Access 等の画面経由出力、製品インストーラー経由、別PCは未検証。詳細は `docs/work/release-0.1.md`。

2026-11-21: 現行版 0.1.1 の配布候補 RC2 を作成。別識別子の検証用インストーラーで Access SELECT と接続先切り替え時の取得元警告を実画面確認。製品候補そのもののインストール、別PC、他DBや複雑な結果の画面からのExcel保存は未検証。Oracle・汎用ODBC・複数DB結合・自動比較は安全上制限し、正式対応完了とはしない。詳細は `docs/work/release-0.1.md`、`docs/RELEASE_NOTES_0.1.1.md`。

2026-11-21: 分離Windowsアプリ・製品候補ワーカーと専用Accessで長時間集計を停止。要求後80秒以上は終了せず、結果・接続状態不明と後続中止を表示。切断・再接続後のSELECTは成功。強制終了確認は表示のみ、実行中に前回結果が残る点の検討が必要。更新・ロック待ち・インストールは今回未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 分離Windowsアプリと専用PostgreSQL 15.15で90秒SELECTを実行中に停止。処理段階・秒数、DBキャンセルエラー、接続状態不明と再接続案内を確認し、切断・再接続後のSELECTに成功。後続SELECT結果は表示されなかった。更新・ロック待ち・通信断・他DB・インストーラーは今回の実画面では未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: PostgreSQLの `E'...'` の構文色分けを修正し、分離Windows実アプリで文字列と外側キーワードを確認。UI144件ほか回帰と試用版 `dist/SafeSQL_0.1.0_x64-postgres-highlight-preview-20261121-setup.exe` ビルド成功。接続先切替の実画面・インストーラー経由・別PCは未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: 分離アプリと専用PostgreSQL 15.15のWindows実画面で、エスケープ文字列内のセミコロン・疑似パラメータを含むSQLの1文実行と全2文実行・結果を確認。専用コンテナー削除済み。実パラメータ・比較・インストーラー経由は未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: コア・アプリの既存Rust整形差分とOracle試験コード2件のClippy指摘を修正。両fmtチェック、コア全機能・全ターゲットClippy、コア全機能テストとアプリテストに成功。実DBを要する試験等は対象外、実画面・インストールは未検証。詳細は `docs/work/phase-9-ui.md`。

2026-11-21: 専用OracleのCLOB取得を変化する合成文字列で再検証し、取得境界の文字自体が別の値に置き換わることを確認。単にNULを除いても原文を復元できない。既存警告・比較拒否を維持し、取得方法の検討を継続。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracleの.NET ODBC長文CLOB取得不一致を合成データで診断。取得内容の `00` が1024バイトまたは4094バイト間隔で現れることを確認したが、元のNULとの区別や復元方法は未確認。警告・比較拒否を維持し、製品変更なし。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: PostgreSQLの `E'...'` 内のセミコロン・疑似パラメータ・ORDER BYを画面側SQL解析で誤認しないよう修正。初回再現失敗後、回帰試験と試用インストーラー `dist/SafeSQL_0.1.0_x64-postgres-ui-escape-preview-20261121-setup.exe` のビルド成功。今回の実画面・実DB・インストール・別PCは未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: 比較画面を前後交互の単一表に変更。ORDER BY の結果順を優先し、指定がない場合や相対順が確定できない場合は並べ替え列を選択する。専用 SQLite と Windows 実画面で基本表示・選択・降順を確認し、回帰試験と試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-paired-rows-preview-20261121-setup.exe` のビルドに成功。インストーラー経由・別PC・他DBの本変更の実画面、追加削除混在の実画面は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 分離デバッグアプリと専用SQLiteで、接続・テーブル一覧・SELECT・更新・ロールバック・比較前後の黄色表示をWindows実画面で確認。Excel出力の検証操作でデスクトップの既存 `result.xlsx` を上書きしたが、ユーザーは検証用で復元不要と回答。停止・他DB・インストーラー経由は未検証。詳細は `docs/work/phase-9-ui.md`。

2026-11-21: PostgreSQLの明示的 `E'...'` を通常・読み取り専用のSQL実行で扱い、専用DBで複数文・文字列内疑似パラメータ・実パラメータを確認。曖昧な通常文字列は引き続き拒否。回帰テストと試用版 `dist/SafeSQL_0.1.0_x64-postgres-escape-strings-preview-20261121-setup.exe` のビルド成功。初回実DB再試験は接続のSSLRequest応答異常で失敗後、再試験成功。実画面・インストールは未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: PostgreSQLでバックスラッシュ解釈によって文字列境界が変わるSQLを、通常・読み取り専用の両接続で文分割前に拒否。専用PostgreSQLで後続UPDATE不実行とドル引用での実行を確認。回帰テストと試用版 `dist/SafeSQL_0.1.0_x64-postgres-string-safety-preview-20261121-setup.exe` ビルド成功。安全な `E'...'` も拒否される場合がある。実画面・インストールは未検証。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: PostgreSQL文字列のバックスラッシュ解釈で結果が異なるSQLを比較再実行時に拒否。専用PostgreSQLで通常実行と比較拒否、シーケンスが余分に進まないことを確認。回帰テストと試用版 `dist/SafeSQL_0.1.0_x64-comparison-postgres-strings-preview-20261121-setup.exe` のビルド成功。通常実行・読み取り専用接続の同じ解釈差は別途調査、実画面・インストール未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: PostgreSQLのUnicodeエスケープ付き引用識別子を比較再実行から安全側で除外。専用PostgreSQLでUnicode表記の `nextval` の通常実行・比較拒否を確認。回帰テストと試用版 `dist/SafeSQL_0.1.0_x64-comparison-unicode-identifier-preview-20261121-setup.exe` のビルド成功。安全な同形式の識別子も比較時に拒否される。実画面・インストールは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 比較再実行でPostgreSQLの `nextval`・`setval` とSQL Serverの `NEXT VALUE FOR` を拒否。専用両DBで通常実行と再実行拒否を確認し、コア106件・UI136件・アプリ34件成功。試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-sequence-preview-20261121-setup.exe` を生成。任意の関数の副作用、実画面・インストール・別PCは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用OracleのCLOBを.NET ODBC `GetBytes` で比較し、1,024バイトバッファでは0始まり1,023バイト目、500,000バイトバッファでも4,093バイト目から不一致を確認。バッファ拡大だけでは解決せず、製品の文字欠落警告と比較拒否を維持。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: Oracle CLOBを製品ワーカーと同じ.NET ODBCの逐次 `GetBytes` で診断。短文・NULL・埋込みNULは一致したが、長文は取得バイト数が期待どおりでも内容が不一致。製品への適用は行わず警告・比較拒否を維持。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracle・ODBC 23.26の試験プロセス限定UTF-8設定で、CLOBバイナリ取得とNCLOB Unicode取得の混在、3行のNULL・日本語・補助平面文字・埋込みNUL、バッファ不足の検出を確認。製品統合、停止、他構成・実画面は未検証で警告と比較拒否を維持。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracle 26ai Free Lite・ODBC 23.26で試験プロセス限定UTF-8設定のCLOBバイナリ取得を5件検証し、日本語・補助平面文字・長文・埋込みNULが期待バイト列と一致。製品への統合、他構成、停止・実画面は未検証で、Oracleの文字欠落警告と比較拒否を維持。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Accessと製品候補ワーカーで生成した比較ExcelをMicrosoft Excel 16.0.20527.20196のCOMで開き、更新前後の日本語の値、変更セルの色、日時・接続情報を確認。Tauri側4件・ワーカー側2件成功。SafeSQL実画面、Excel画面の目視、インストーラー・別PCは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用Accessと製品候補ワーカーのTauri境界で、同一Txの更新前SELECT→更新→SELECTのみ再実行、比較xlsx読み戻しとロールバックを確認。専用Access境界4件・ワーカー2件成功。実画面・Excel上の色・インストーラー経由は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用Accessと通常ODBC・製品候補ワーカーでSQL整形前後の5ケースの列・行一致と冪等性を確認。ワーカー既存回帰1件とTauri境界3件も成功。実画面・インストーラー経由は未検証。詳細は `docs/work/phase-4-format.md`。

2026-11-21: 各DBのロック付きSELECTに対する比較再実行防止を含む試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-lock-safety-preview-20261121-setup.exe` を生成。コア・UI・Tauri自動試験とビルド成功。インストール・実画面・別PCは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: SQL Serverの強いロックヒントを含む可能性のあるSELECTは比較再実行を拒否。専用SQL Server 2022で6種の通常実行・再実行拒否を確認し、UI136件成功。括弧内の同名未引用識別子も安全側で拒否する場合は角括弧を案内。実画面・インストーラーは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: PostgreSQL・MySQL・MariaDBの明示ロック付きSELECTを比較再実行時に拒否。専用PostgreSQL・MySQL・MariaDBで通常実行と比較拒否を確認、UI136件成功。SQL Serverロックヒント、実画面・インストーラーは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: MySQL・MariaDBの比較再実行では実行可能コメントを含むSQLを拒否し、通常コメント・文字列は維持。専用MySQL 8.4.0とMariaDB 11.4.13の対象試験、コア106件・UI136件・Tauri34件成功。試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-comment-safety-preview-20261121-setup.exe` を生成。実画面・インストール操作は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用MySQL 8.4.0でWITH SELECTの比較、更新文拒否、ロールバック、比較xlsxの読み戻しを確認。専用サービス停止・登録削除済み。実画面・他バージョン・インストーラー経由は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用MariaDB 11.4.13でWITH SELECTの比較、更新文拒否、ロールバックと比較xlsx読み戻しを確認。専用サービス停止・登録削除済み。データディレクトリ `D:\SafeSQL-mariadb-cte-20261121` の再帰削除は自動審査に拒否され残存。MySQL・実画面・インストーラー経由は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用SQL Server 2022 DeveloperでWITH SELECTの未コミット更新前後比較、WITH UPDATE・区切りなしUPDATE拒否、ロールバック、比較xlsxの読み戻しを確認。専用コンテナー削除済み。実画面・他バージョン・インストーラー経由は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: WITH SELECT・符号付きゼロの比較修正を含む試用インストーラー `dist/SafeSQL_0.1.0_x64-comparison-cte-preview-20261121-setup.exe` を生成。コア106件・UI136件・Tauri自動試験とビルド成功。インストール・実画面・別PCは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 専用PostgreSQL 15.15でWITH SELECTの未コミット更新前後の比較、更新CTE拒否、ロールバック、比較xlsxの読み戻しを確認。専用コンテナー削除済み。実画面・他DB・インストーラー経由は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: WITHで始まる読み取りSELECTを自動比較に含め、WITH更新・複数文の再実行を拒否。UI136件、専用SQLite・Tauri境界の対象試験成功。実画面・他DB・インストーラーは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 比較キーの浮動小数点 `-0.0` と `0.0` を同一とし、重複も拒否するよう修正。コア106件と専用SQLiteの照合・Excel生成1件成功。実画面・Excelアプリ・他DB・インストーラーは未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21: 比較・Excelの固定安全エラー20件を英語化。既知のエラーのみ接頭辞付きでも翻訳し、未知のSQL・DB診断は保持。UI135件成功。実画面・アプリ全体の英語化・インストーラーは未検証。詳細は `docs/work/phase-14-i18n.md`。

2026-11-21: Excel補助平面文字の上限対応と画面通知を反映した試用インストーラー `dist/SafeSQL_0.1.0_x64-excel-utf16-preview-20261121-setup.exe` を生成。コア・UI・Tauri自動試験とビルド成功。インストール・実画面・別PCは未検証。詳細は `docs/work/phase-2-excel.md`。

2026-11-21: Excel切詰めを単一・全タブの保存後に日英で通知し、他の警告も案内。UI134件成功。専用xlsxをMicrosoft Excel 16.0.20527.20196で読み取り、補助平面文字の上限・切詰め・警告・シート名を確認。SafeSQL実画面・インストーラーは未検証。詳細は `docs/work/phase-2-excel.md`。

2026-11-21: Excel出力で値・列名の切詰めが発生する場合、単一・全タブの保存後に日英で画面通知する。UTF-16上限のUI自動テストを含む134件成功。Excel実アプリ・Windows実画面・インストーラーは未検証。詳細は `docs/work/phase-2-excel.md`。

2026-11-21: Excelのセルとシート名をUTF-16単位の上限で扱い、補助平面文字を途中で切断しないよう修正。通常出力の警告、比較エビデンス拒否、読み戻しを含むExcelテスト12件成功。Excel実アプリ・インストーラーは未検証。詳細は `docs/work/phase-2-excel.md`。

2026-11-21: Oracle文字置換・欠落警告を含む試用インストーラー `dist/SafeSQL_0.1.0_x64-oracle-text-warning-preview-20261121-setup.exe` を生成。コア104件・UI133件・Tauri34件成功。インストール操作・実画面・別PCは未検証、CLOB欠落は未解決。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracleの通常ODBCで文字欠落警告・比較拒否を実DB確認。約5万文字NCLOBは一致、CLOBの完全一致試験は失敗し未修正。試験2件成功・1件失敗、専用コンテナー削除済み。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracle実DBで通常Rust ODBCの長文CLOBも文字を保持できない事例を確認。通常Oracle ODBC結果に警告・比較拒否を追加し、警告に文字欠落を明記。単体・UI検証成功、追加後の実DB再試験は専用DB起動時間切れで未実施。文字取得の修正・実画面・インストーラー反映は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 分離設定で最新Windowsアプリを起動したが、別アプリのWindowsセキュリティ確認が画面を覆いSQLite接続操作を中断。専用DBと起動プロセスは後片付け済み。実画面検証は未完了。詳細は `docs/work/phase-9-ui.md`。

2026-11-21: 切り取りのコピー失敗・非同期待機中の編集やタブ変更でSQLを消さないよう修正し、ツリーコピーの成否表示も修正。UI自動テスト133件成功。試用インストーラー `dist/SafeSQL_0.1.0_x64-clipboard-safety-preview-20261121-setup.exe` を生成。実画面・インストール操作は未検証。詳細は `docs/work/phase-9-ui.md`。

実装の詳細は **`docs/specs/`** の機能別仕様書にあります。GPT に依頼するときの文面は **`docs/GPT_PROMPT.md`**。

| 状態 | 内容 |
|---|---|
| 一部実装 | `ui/`（画面とモック。Windows実機の全操作は未検証） |
| 一部実装 | `core` の型・trait・`Session`・`sqlutil`（文分割/読取専用判定/危険SQL警告/`:name`パラメータ変換）・`config`（資格情報保存） |
| 一部実装 | `src-tauri` のコマンド境界（WindowsでSQLiteの一部を実機確認） |
| 一部実装 | SQLite、MySQL、PostgreSQL、SQL Server、ODBCドライバー・ツリー、SQL補完、Excel出力、SQL整形（詳細と未解決事項は下記の記録を参照） |

## フェーズ状況

2026-11-21: 専用Oracleでアプリ隣接ワーカーを模した製品候補経路の停止・後続中止・明示破棄・再接続を検証。実インストーラー配置・実画面・別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Oracle 26ai Free Liteと64bit ODBCで、テストフックなし製品候補ワーカーの接続・カタログ・Tx・停止復旧9件と試作Tauri境界1件成功。専用コンテナーは削除済み。通常インストール・別PC・通信断は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: TLS有効の専用PostgreSQLでSQL接続の暗号化と停止・再接続を確認。自己署名証明書を検証しない構成であり、CA・ホスト名検証、停止ソケットのパケット検証、実画面・別PCは未確認。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 専用PostgreSQLと試験用プロキシで停止通信のタイムアウトを再現。停止連打は同じ失敗を返し、別SQLite接続のSELECTは応答した。元SQLは停止要求失敗後も動作したため試験側で終了。実画面・一般の通信断・TLSは未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: PostgreSQL停止通信中に別接続が待たされないよう修正し、SQL完了競合時の成功誤表示を防止。Tauri通常34件と専用PostgreSQL停止3件成功。実ネットワーク遅延・実画面・TLS・インストーラーは未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 複数DB結合のPostgreSQL取込へDB側停止を接続。専用PostgreSQL・SQLiteのロック待ちで対象PostgreSQLだけを不明とし、SQLite再利用・PostgreSQL再接続を確認。実画面・TLS・通信断は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 専用PostgreSQLで未コミット変更のある接続のロック待ちUPDATEをTauriから停止し、状態不明・後続中止と、切断・再接続後の専用データを確認。実画面・COMMIT競合・通信断は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 単一PostgreSQLのSQL実行にDB側停止要求を接続。専用DBとTauri境界で長時間SQL中断・後続中止・再接続を確認。停止後は接続状態不明として必ず再接続。複数DB結合・実画面・TLS・通信断は未検証または未対応。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: PostgreSQLの別接続CancelRequest基盤を同梱SQLxに追加。専用DBで長時間SQLの停止応答と同一接続再利用を確認。画面・実行経路への統合、競合防止、TLS等は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 専用PostgreSQLの結合取込を排他ロックで待機させ、停止要求後は解除まで待ち、解除後は結果破棄と同じ接続での再実行を確認。DB側の即時停止は未実装。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: PostgreSQLの有限NUMERICを文字列として複数DB結合へ取り込み、38桁の値と警告のExcel読み戻しを専用DBで確認。SQLite側の比較・並び順・演算は元DBと異なり得るため警告する。実画面・インストーラーは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21: 全機能Clippyを再実行し成功。公開API互換性のため引数数警告2件に理由付き例外を設定。コア単体101件、専用Accessの製品候補ワーカー4件成功。実画面・インストーラーは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21: PostgreSQLの対応型を既存接続から複数DB結合へ取り込む経路を追加。専用PostgreSQL・SQLiteの結合と未コミット変更を含む17件成功。NUMERIC等、DB側停止、実画面は未対応または未検証。全機能Clippyは既存6警告で失敗。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21: 現行コードを専用PostgreSQL 15.15で再検証し、接続・型・Tx・ロック競合・ツリー等16件成功。専用コンテナー削除済み。実画面・TLS・複数DB結合の取込は未検証または未対応。詳細は `docs/work/phase-6-postgres.md`。

2026-11-21: 複数DB結合の強制終了で対象変更や要求失敗を英語でも表示。UI自動テスト122件成功。実画面・アプリ全体の日英切替は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21: 専用Accessのロック待ち更新中、製品候補ワーカーをTauri境界から強制終了し、Txあり・なしで結果不明と後続SQL中止を確認。実画面とインストーラーは未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21: 複数DB結合の試作ODBC取込に対象接続を明示した緊急終了を追加。専用Access・SQLiteのTauri境界と画面ロジック試験は成功。実画面、Oracle結合、通常製品とインストーラーは未検証。詳細は docs/work/phase-16-federated-query.md。

2026-11-21: 製品候補ODBCワーカーで専用Accessの接続・同一トランザクション結合・取込停止の3件が成功。実画面やインストーラー経由、強制終了の製品ワーカー実測は未検証。



2026-11-20: 複数DB結合の取込を一括トランザクション化して比較したが、小規模測定で明確な速度向上が見えず不採用。停止済み取込結果を公開しない保護は追加。結合コア9件・SQLite7件・専用Access6件成功。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 実装優先に方針変更。複数DB結合の取込INSERT文を再利用し、SQLite結合7件・専用Access結合6件成功。小規模なリリース測定は変動があり実DB高速化は未確定。画面・インストーラーは最終段階にまとめる。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 試作設定時のOracle接続をワーカーへ振り分けるよう修正。専用OracleのTauri境界と分離実画面で子ワーカー、長時間SELECT停止要求・結果不明・後続中止・切断後の再接続を確認。通常製品・DB側停止完了・通信断は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

訂正（2026-11-20）: 先に「試作WindowsアプリのOracle実画面」と記した確認は、当時Oracleが試作ワーカーへ振り分けられず通常ODBC経由だった。試作ワーカーによるOracle画面確認は未実施。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle試作ワーカーの列カタログSQLに独立したODBC停止要求を接続。専用Oracleで停止要求後の結果不明・再利用拒否・明示破棄後の新規接続を確認し、Oracle8件・Access12件成功。DB側停止完了と実画面は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 補完エラー通知を含む試用NSIS `dist/SafeSQL_0.1.0_x64-completion-errors-preview-20261120-setup.exe` を生成。インストール経由・別PCは未検証。試作ワーカー未同梱。

2026-11-20: 補完候補生成の失敗を黙殺せず日英で通知し、古い要求のエラーが新しい候補を消さないよう修正。画面自動試験116件成功。Oracle実画面で候補が出なかった原因は未特定。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 補完のフォーカス修正を含む試用NSIS `dist/SafeSQL_0.1.0_x64-completion-preview-20261120-setup.exe` を生成。インストール経由・別PCは未検証。試作ワーカー未同梱。

2026-11-20: 補完欄へ戻った後に古いフォーカス解除タイマーが候補を閉じる問題を修正。画面試験115件、専用Oracleから取得したスキーマでの補完候補生成を確認。ただしOracle試作画面での候補表示は未確認・原因未特定。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 分離した試作Windowsアプリと専用Oracleで接続、ツリーのフォルダー・専用表の列と主キー、日本語SELECTを確認。補完候補は操作時に表示を確認できず原因未特定。通常製品・インストーラーは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle試作ワーカーに表・ビュー・列・主キー・インデックスのツリーを追加。専用Oracleで特殊文字・複合主キー・別スキーマ同名表を検証、Oracle7件・Access12件成功。実画面・標準版・上限超過は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle試作ワーカーの列カタログを補完用スキーマに接続。専用Oracleの特殊文字・列順・別スキーマ同名衝突を検証し、Oracle7件・Access12件成功。試作ツリーと実画面は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 試作ODBCワーカーにOracle列カタログの専用単一取得・上限付き転送を追加し、専用Oracleで28,155列を確認。Oracle試験6件、Access試験12件成功。ツリー統合、同名衝突、上限超過と実画面は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle試作ワーカーの通常SQL結果は最大1,000行・約1 MiB。Oracleの補完用カタログ取得には、仕様の単一取得と上限を満たす専用転送・同名衝突の処理が必要で、統合は未実装。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 専用Oracleと試作ワーカーで、一重引用符を含む表名をバインドしたカタログSQLと複合主キー順を確認。試作Oracle試験5件成功。ツリーへの統合と複数スキーマは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 専用Oracleで.NET ODBCの列情報を所有者・表で制限すると `HYC00`。同じ専用表の列と主キー順はOracleカタログSQLで取得できたが、試作ワーカーへの統合・複数スキーマ・大量データは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle試作ワーカーのカタログ調査で、専用OracleのTables・Viewsは取得できたが、ColumnsのGetSchema中に専用検証プロセスが異常終了。原因と代替経路は未確認。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 障害試験の停止対象を専用ラベル・公式イメージ・コンテナーIDで確認するよう強化し、専用Oracleで再試験成功。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 専用Oracle実DB・試作ワーカーをTauri実行境界で検証。実行ID付き停止、結果不明、後続SQL中止、未コミット変更の明示ロールバックを確認。通常製品・Oracle実画面・通信断は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 専用Oracle 26ai・ODBC 23.26の実ロック待ちで試作ワーカーへ停止要求。約1.8秒で結果不明となり、双方をロールバック後、待機側の同じ接続で更新・コミットし別接続から確認。通常製品・実画面・通信断は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 専用Oracle 26ai・ODBC 23.26で試作ワーカーの重いSELECTに停止を要求し、結果不明・再接続と、未コミットINSERTの明示ロールバック・後続SQL中止を確認。通常製品・Oracle実画面・ロック待ち・通信断は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracleの異なるスキーマに同名表があると列が混ざる問題を専用実DBで再現し、現行ODBCツリーでは表一覧・対象列・補完をエラーで停止する安全策を追加。Oracle実DB11件・Access回帰27件成功。スキーマ別表示は未実装で、同名があると一覧・補完全体を使えない。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle ODBCが引用符付き表の主キーを空で返す問題を修正。接続ユーザー所有表で大小文字を区別し複合主キーの順序を取得。専用Oracle実DB10件、Access回帰27件成功。複数スキーマ同名・実画面・停止・別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Oracle ODBCの不足DLLを公式ZIPから補完し接続値・インデックス一覧を修正。専用Oracle 26ai Free Lite・ODBC 23.26 x64で接続・ツリー・Tx・読取専用・高精度数値Excelを含む通常コア8試験成功。Access回帰27件成功。特殊文字を含む一部資格情報は使用不可。実画面・比較・停止・別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 上記Oracle修正を含む試用NSIS `dist/SafeSQL_0.1.0_x64-oracle-preview-20261120-setup.exe` を生成。インストール・別PC未検証、Oracleドライバー・試作停止ワーカーは未同梱。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 専用Accessのロック競合を実画面で2回試験。停止操作前後に `HY000` の結果不明となり、ロック解除・再接続後の元の値とSELECTを確認。対照のワーカー自動試験ではロック待ちからの強制終了に成功したが、画面との挙動差は未解明。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 専用Accessと実験アプリの実画面で、未コミット更新後の停止・緊急終了、結果不明の表示と手動再接続後の値を確認。標準版・Oracle・コミット中の終了は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試作ODBCワーカーの停止要求後に、結果不明と未コミット喪失を明示して緊急終了を選べる画面を追加。専用Accessで確認・キャンセル・強制終了・手動再接続後のSELECTを実画面で確認。標準版・Oracleは未対応。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試作ODBCワーカーの緊急終了をTauri境界に接続。停止要求済みの同一実行IDに限定し、完了競合でも結果不明とする。専用Accessで自動検証。画面・Oracle・製品統合は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試作ODBCワーカーの緊急終了ハンドルを接続ロックと分離し、専用AccessでSQL待ち中の終了要求・状態不明・再接続を自動検証。画面の明示確認、Oracle、製品統合は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 複数SQL実行中に実際の文番号と固定のSQL種類を表示。専用Accessと試作Windowsアプリで重い2文目の実行中・停止要求中に「2文目: SELECT」を確認。DB内部の処理率・待機理由、通常製品・Oracleの実画面は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 上記の進捗表示を含む通常版試用NSIS `dist/SafeSQL_0.1.0_x64-progress-preview-20261120-setup.exe` を生成。インストール・別PC未検証、試作ワーカー未同梱。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 通常版の試用NSIS `dist/SafeSQL_0.1.0_x64-disconnect-preview-20261120-setup.exe` を生成。インストール・別PC未検証、試作ワーカーは未同梱。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: Accessロック待ちの専用試験で停止までの時間を変更。Tauri経路では200ms条件で停止後も待機し強制終了、1200ms条件で結果不明が早期に返った。両方とも後続SQLなし、元値を確認。原因の断定・標準製品・Oracleは未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 複数DB結合のAccess日時を専用DBで検証し、ODBCが秒未満を落とす値はAccess内の同一行で検出して取込を中止。通常日時・NULLのJOINを確認。秒未満の取込、画面、Oracleは未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合の試験経路でAccess YES/NOの真が `-1` から `1` に変わりJOIN行が欠落する問題を修正。専用AccessとSQLiteで真・偽両方を確認。画面・Oracle・ODBC停止は未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 試作ODBCワーカーでドライバー原文を渡さず妥当なSQLSTATEのみ表示し、専用Access実画面で `42S02` を確認。専用Access統合9件成功。Oracle実DBと製品統合は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 一般的な処理結果不明と停止要求後の結果不明を区別し、停止していないSQLエラーで停止要求との競合と誤表示しないよう修正。専用Access・実験アプリで確認。標準製品のDB側停止とOracle実DBは未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 状態不明を未コミットと分けて表示し、SQL実行とコミットを制限。切断・削除の確認をアプリ内ダイアログに変更。専用Access実画面で停止後の表示、終了確認、切断キャンセルと続行を確認。標準インストーラーを `dist/SafeSQL_0.1.0_x64-connection-state-preview-20261120-setup.exe` に作成し、インストール動作は未検証。標準版のAccess DB側停止とOracle実DBは未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 分離した実験版と専用Accessの実画面で停止後の状態不明・復旧案内を確認し、手動切断・再接続後のSELECTに成功。状態不明時の表示改善や実トランザクション等の検証、標準製品・Oracle対応は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 検証用feature・明示パスでAccess試作ワーカーをTauri接続・停止境界に接続し、専用Accessで停止後の後続更新中止とロールバックを自動検証。標準製品、実画面、Oracle、配布は未対応／未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: ODBC試作ワーカーのAccessツリーで既存ACE補助接続を使用し、専用実DBで複合主キーの順序と別表の同名インデックスを確認。ACE未導入・排他ロック・スキーマ反映遅延と製品統合は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: ODBC試作ワーカーの同一Access接続でテーブル・ビュー・列と補完用スキーマを取得し専用実DBで検証。主キー・インデックスは未取得と表示。大規模カタログ・Oracle・製品画面は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試作ODBCワーカーの接続開始時に、要求書込み・応答の停滞を時間制限し未成立の子プロセスを回収する処理を追加。模擬停滞と専用Accessで検証。通常製品・Oracle実DB・画面は未統合／未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 実験featureのODBCワーカーを既存Sessionから起動可能にし、専用Accessで停止後の後続SQL中止・ロールバック・再実行を検証。通常製品・Oracle・画面への統合は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: ODBC試作ワーカーの実験Driverアダプターを追加。専用Accessで停止要求・停止失敗注入・結果不明・ロールバック後の再実行を検証。通常製品への統合、Oracle、画面、配布は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試用NSISインストーラー `dist/SafeSQL_0.1.0_x64-access-staging-preview-20261120-setup.exe` を更新。ビルドと画面自動テスト106件成功。インストール操作・別PCは未検証で、複数DB結合は画面から利用できない。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 結合用Access取込を専用実DBで追加検証。日本語100,001文字と12,345バイトのバイナリ・NULLの完全な取込、文字列とバイナリの上限超過時の中止を確認。ODBC停止・高精度小数・画面は未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合の試験経路で、既存Access ODBC接続からの型付き取込を追加。専用AccessとSQLiteでJOIN、未コミット値、上限時の失敗を自動検証。高精度小数・ODBC呼出し中の停止・Oracle・画面は未完成。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合用のSQLite取込でWITHOUT ROWID表を扱い、複合主キーの列順・照合・昇降順を一時表に再現。自動テスト成功、画面・他DBは未完成。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 結合用SQLite一時表に元の暗黙rowidを引き継ぎ、別名が実列に覆われたケースも自動検証。WITHOUT ROWID表は現在拒否。画面・他DBは未完成。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合用SQLite通常表の組込み照合順序を反映し、元表との比較を自動検証。ビュー・仮想表・独自照合順序は未対応として取込を拒否。rowid、他DB、画面は未解決。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合のSQLite取込で元表の型親和性とSTRICT ANYを反映し、数値・文字列比較を自動検証。ビュー式・照合順序・他DBは未解決。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 結合処理の共通停止フラグをSQLite取込と一時SQLiteへ伝達。大量取込中の停止、未コミットTx保持、元接続での再実行を自動検証。画面・他DBの停止は未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合の試験用コア経路を追加し、2つの専用SQLiteファイルで接続名解決からパラメータ付きJOINまで自動検証。型親和性・高精度小数・取込中停止・他DB・画面が未解決のため製品から利用不可。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合で単純なJOIN等値条件のインデックス候補を抽出し、一時表に作成する基盤を追加。2つのSQLiteファイルから取込・結合を自動検証した。画面や他DBは未接続。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: SQLiteの既存セッションから複数DB結合用一時領域に値を省略せず取り込む基盤を追加。メモリ内の2接続で未コミット変更とJOIN、失敗・上限・事前停止を検証。画面や他DBには未接続。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合用にSQLから接続名付き表参照を発見する解析基盤を追加。画面や実DBの取得には未接続で、実行可能な機能ではない。コア回帰・Tauriチェック成功、実DB・実画面未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 複数DB結合に向け、一時SQLiteへの損失しない行取込と指定列のインデックス作成を実装。専用型・上限・未完了時の拒否をSQLiteテストで確認。SQL解析、各DB取得、数値演算、UIは未実装で利用不可。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20: 分離したWindows画面でOracle直接指定と `tnsnames.ora` 参照の保存・再編集、および存在しない接続名のエラー表示を確認。Oracle実DB接続・SQL・停止は未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: Access接続画面のファイル参照・接続テストと、コメント付きSELECT→UPDATE→比較を専用実DB・Windows画面で確認。Accessコメントと日時構文の処理を修正し、Access回帰21件成功。Oracle実DB・ODBC停止・Access画面からのExcel保存・別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20: 分離したWindows実アプリでタブの閉鎖・復元・再起動後保持、および専用SQLiteのSELECT→UPDATE→比較・Excel出力と読み戻しを確認。出力方式のラジオ表示を修正して実画面で再確認。複数SELECT・他DB・Excelアプリ・別PCは未検証。詳細は `docs/work/phase-9-ui.md`。

2026-11-20: 専用Accessのロック待ちUPDATEで、実験ワーカーとRust試作セッションの停止・強制終了を自動コミット／明示Txの両方で検証。操作は結果不明のまま、ロック解除後に元の値を観測。製品未統合・Oracle未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 実験用ODBCワーカーに、明示的な強制終了と結果不明のままの接続放棄を追加。専用Accessで旧接続の再利用拒否と再接続後の値を確認。製品・UIへの統合とOracle、ロック待ち・通信断の確認は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 実験用ODBCワーカーの停止要求と実行結果の競合を修正し、遅れた停止応答が次操作に混入しないことを専用Accessで検証。製品版には未統合で、Oracle・通信断・実画面も未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 複数SELECT比較の途中取消・結果変更時に一部だけが保存される問題を修正。UI106件、コア121件、Tauri24件成功。実画面・実DBでの比較は未検証。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-20: タブ自動保存・閉じたタブの復元、比較チェック、ファイルメニュー、Access／Oracle接続画面を実装中。UI104件とSQLite検証は成功、実画面・Oracle実DB・インストール操作は未検証。複数DB結合は仕様検討のみ。復元したタブは保存元ファイルとの関連を保持しない。詳細: `docs/work/phase-15-tab-workspace.md`、`docs/work/phase-16-federated-query.md`。

2026-11-20: 約1MiB以上の結果は画面へ分割転送。SQLite実DBと専用Access実DBの結果を転送後にExcelへ出力・読み戻し、Tauri22件・UI96件成功。実画面・Oracle・別PCとODBCのDB側停止は未確認または未実装。検証用 `dist/SafeSQL_0.1.0_x64-result-chunks-preview-20261120-setup.exe` を作成。詳細と転送上限は `docs/work/phase-12-cancellation.md`。

2026-11-20: 複数SQLの結果が概算64MiBに達したら後続SQLを停止し、理由を通知。SQLite・Accessで後続UPDATEを防ぐ試験が成功。Accessの約46MBの専用結果はODBCの概算32MiB上限で打ち切りと警告を確認し、Access計15件成功。単一結果のピークメモリと分割転送は未解決。検証用 `dist/SafeSQL_0.1.0_x64-result-limit-preview-20261120-setup.exe` を生成。

2026-11-20: ODBC接続のDBQをExcelヘッダーへ安全に反映し、接続先変更後も実行時の情報を保持。実行・停止表示など英語化を一部追加。UI80件成功。検証用 `dist/SafeSQL_0.1.0_x64-odbc-language-preview-20261120-setup.exe` を生成。実画面・別PCは未確認。

2026-11-20: ODBCのExcelヘッダーにDBQ等を表示し、資格情報や括弧内の疑似属性を抽出しないよう修正。UI80件成功。Access・Oracle実画面とインストーラー反映は未確認。

2026-11-20: 英語表示にSQL実行・停止・状態不明、接続テスト、実行ログの一部を追加。UI79件成功。未翻訳メッセージ・実画面・最新インストーラーへの反映は残る。

2026-11-20: 日本語・英語切替を画面に部分実装し選択を保存。英語は `English (partial)` 表示。UI77件・デバッグビルド成功。動的メッセージ・エラー・一部ツールチップと実画面は未完了。検証用インストーラーは `dist/SafeSQL_0.1.0_x64-language-preview-20261120-setup.exe`。詳細は `docs/work/phase-14-i18n.md`。

2026-11-20: 専用Access実DBの重い結合で別スレッドからODBC Cancelを呼んだところ、3秒以内に呼び出しが戻らなかった。停止完了・再利用は未確認。専用一時ロックファイルの削除は自動承認審査で拒否され残存。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: Accessの専用実DB `DECIMAL(28,4)` の24桁をODBC→JSON→Excelで保持できることを確認。Access13件成功（1件対象外）。実画面・クリップボード・他バージョンは未確認。

2026-11-20: Access専用実DBでTx中のSQL失敗→状態不明→ロールバック→同じ接続で再実行を確認し、Access12件成功。停止対象ID・ODBC状態表示を含む検証用 `dist/SafeSQL_0.1.0_x64-sql-stop-preview-20261120-setup.exe` を作成。ODBCの停止・Oracle・実画面・別PCは未完了。

2026-11-20: SQLiteの停止要求に実行IDを付け、別タブのSQLを誤って停止しないよう修正。ODBCの失敗時はTx状態不明を保持し、ログイン時間制限を要求する。Access専用実DB11件成功。Oracle接続、ODBC停止、実画面は未完了。最新変更は既存の検証用インストーラーに未反映。

2026-11-20: Access・Oracle正式対応と日本語／英語切替に着手。Access x64専用ファイル11件成功。Oracle 64bitクライアント登録と専用DB起動を確認したが接続試験は応答待ちとなり中断。Dockerエンジンに接続できずコンテナー終了状態は未確認。SQLiteのみ長時間SQL停止・再実行を自動試験、ODBC停止は未対応。正式対応・言語切替は未完了。詳細は `docs/work/phase-13-access-oracle.md` と `docs/work/phase-12-cancellation.md`。

2026-11-20: PostgreSQL・MariaDB・MySQLの専用実DBでSELECTの実行計画と不正入力拒否を確認。MySQLで準備時の列情報が空になる不具合を取得行から補うよう修正。画面・パラメータ付き計画は未確認。既存の検証用インストーラーにはこの修正は未反映。

2026-11-20: 実行結果ログ集約、コメント付き結果タブ、比較の上下表示、結果エリアのExcelアイコン、ライト白・ダーク黒の背景を実装。Excelに日時・接続情報を追加し、SQLite実DBで実行計画を確認。UI71件・Tauri15件成功（5件対象外）。PostgreSQL・MySQLの実行計画、SQL Server・ODBC対応、実画面・別PCは未完了。検証用インストーラー `dist/SafeSQL_0.1.0_x64-results-preview-20261120-setup.exe`。

2026-11-20: SELECT前後の比較エビデンスを画面・Excel出力へ接続。SQLiteのSELECT→UPDATE→SELECT→Excel値を実DBで確認し、UI模擬試験・個別シートと縦配置の読み戻しに成功。色の実ファイル・Windows画面・Excelアプリ・別PCは未確認。検証用インストーラーは `dist/SafeSQL_0.1.0_x64-evidence-preview-20261120-setup.exe`。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-20: SQLite実DBの逆順複合主キーを取得し、画面と同じ処理で生成したDDLを再実行して元の列順を再現できた。専用試験1件・UI68件成功。他DBの同じ往復と実画面は未確認。

2026-11-20: SQL結果表は列名と値に合わせた幅を使い、列が少ないときに最後の列へ余白を集中させないよう修正。UI自動テスト68件成功。修正後のWindows画面・インストーラーは未確認。

2026-11-20: 複合主キーの順番を列情報に追加し、DDL生成時に順序を保持。SQLite・Access・MySQL・MariaDB・PostgreSQL・SQL Serverの実DBテストとUI自動テストで確認。コア通常90件・Tauri通常15件成功（専用環境依存はそれぞれ59件・5件対象外）、Clippy・整形検査成功。修正後のWindows画面・別PCは未確認。

2026-11-20: 画面生成DDLの特殊列名・主キーと別表の保護を専用PostgreSQL 15で確認。PostgreSQL実DB13件成功。実画面・TLS・別PCは未検証。

2026-11-20: 画面生成DDLの特殊列名・主キーをMariaDB 11.4とMySQL 8.4の専用実DBで各1件確認。列名中の削除文は別表に作用しなかった。実画面・別PCは未検証。

2026-11-20: Accessツリー更新時に別接続の変更反映が遅れる可能性を案内。再接続・Tx変更は行わない。UI66件・デバッグビルド成功。実画面・別PC・既存インストーラー候補は未検証・未更新。

2026-11-20: Accessで別接続のDDLが既存ODBC接続にすぐ反映されない現象を専用実ファイルで確認。再接続で取得でき、別の接続は8秒待機後に取得できた（時間は保証なし）。未コミットTx保護のため自動再接続はしない。実画面は未検証。

2026-11-20: 二重引用符を含むAccess複合主キーを、2文のDDLで生成可能にし、角括弧内の文選択も修正。専用Access実DB10件・UI65件成功。別接続のDDL後のスキーマ反映、実画面・別PCは未検証。

2026-11-20: Access向けDDLの引用と主キー構文を修正し、特殊列名の単一・複合主キーを専用Access実DBで確認。後続の修正で二重引用符を含む複合主キーにも対応。実画面・別PC・既存インストーラー候補は未検証・未更新。

2026-11-20: 画面生成DDLを専用SQL Server実DBで実行し、特殊列名と主キーの保持、別表への削除防止を確認。SQL Server実DB12件成功。MySQL・Accessの生成DDL、実画面・別PCは未検証。

2026-11-20: DDLの列名と主キー列名をDB別に引用するよう修正。UI63件、特殊文字を含む生成DDLのSQLite実行、デバッグビルド成功。他DB・実画面・別PCは未検証、既存候補には未反映。

2026-11-20: Access等で主キー情報を取得できない場合、不完全なDDLを生成せず再取得を案内。UI自動テスト62件・デバッグビルド成功。実画面・別PCは未検証、既存インストーラー候補には未反映。

2026-11-20: Accessで主キー情報を取得できない列に「主キー不明」を表示。専用Accessで取得失敗と復旧1件、UI61件、Clippy・デバッグビルド成功。実画面・別PCは未検証、既存インストーラー候補には未反映。

2026-11-20: Accessインデックス取得不能の案内を検索中も表示し、右クリック更新で親を再取得できるよう修正。UI60件、専用Accessで取得失敗から復旧の試験1件、Clippy・デバッグビルド成功。ACE未導入時・実画面・既存インストーラー候補は未検証・未更新。

2026-11-20: SQL Server MONEY・SMALLMONEYの正負境界値とNULLを実DBから取得し、Node.jsのJSON往復を経てExcelへ出力・読み戻し。SQL Server実DB11件成功。WebView・実画面・Excelアプリは未検証。

2026-11-20: SQL Server読み取り専用・一時テーブルの修正を含む日本語NSIS検証候補を `D:\SafeSQL-installer-candidate-20261120-v3\release\bundle\nsis\SafeSQL_0.1.0_x64-setup.exe` に再生成。前候補は同フォルダーに別名保存。実画面・実インストール・別PCは未検証、仕様確認待ちのため配布版ではない。

2026-11-20: SQL Server読み取り専用の判定で `#delete` 等の一時テーブル名を誤拒否する問題を修正。単体テストと専用SQL Server実DB11件成功、Clippy・デバッグビルド成功。実画面・既存インストーラー候補は未更新。

2026-11-20: 読み取り専用対策を含む最新コードでSQL Server 2022の専用実DB結合テスト11件成功。MONEY・Tx・ツリー等を確認。実画面、統合認証、他バージョン、別PCは未検証。

2026-11-20: SQL Serverの読み取り専用Sessionで、SELECTにセミコロンなしで続く更新系文を拒否する対策を追加。専用SQL Server実DBで通常接続の削除成功と読み取り専用での拒否・データ保持を確認。コア89件・Clippy・デバッグビルド成功。実画面は未検証、既存インストーラー候補には未反映。

2026-11-20: 最新コードの自動回帰はコア87件・UI59件・Tauri15件成功、コア51件・Tauri5件ignore。Clippy・整形検査成功。実画面・別PC・仕様確認は残件。

2026-11-20: 日本語NSISの警告文に残る製品名プレースホルダーを修正し、最新コードの検証用候補を `D:\SafeSQL-installer-candidate-20261120-v3\release\bundle\nsis\SafeSQL_0.1.0_x64-setup.exe` に生成。再設定警告については、インストーラー内の本体が既にNSIS種別に設定済みであることを静的に確認。実画面・インストール・別PCは未検証、仕様確認待ちのため配布版ではない。

2026-11-20: 現在のコードでWindowsリリース実行ファイルをビルドし、PEがWindows GUIサブシステムと確認。起動画面・別PCは未検証。仕様確認待ちを含むため配布版ではない。

2026-11-20: 画面形式のJSONからTauri Excel出力関数を直接呼び、一時Excelを読み戻して数値と数式に見える文字列を確認。Tauriテスト15件成功・5件ignore。実画面は未検証。

2026-11-20: Excel保存ダイアログ中に結果を切り替えても、出力開始時の結果とシート番号が一致するよう修正。UI自動テスト59件・Tauriデバッグビルド成功。実画面は未検証。

2026-11-20: 専用SQLite接続でUPDATE後にSELECTだけを2回実行し、UPDATEが再実行されず、両方のExcel出力を読み戻して更新値を確認。UI自動テストとは別のコア試験であり、最新コードの実画面一連操作は未確認。

2026-11-20: Accessの同名インデックスを区別する内部キーの仕様変更をユーザーが承認し、仕様書を更新。右クリックでの表示名挿入はUI自動テストで確認、実画面は未検証。

2026-11-20: PostgreSQL 15の専用実DBでデッドロック後のTx状態を含む結合テスト12件成功。画面や別PCは未検証。詳細はフェーズ6記録を参照。

2026-11-20: 専用Access実DBを作成して保存済みビュー・保護ファイルを含む回帰テスト9件成功。空DB専用試験は別途成功済み。作業ツリーには仕様確認待ちの修正案がある。詳細はフェーズ8記録を参照。

2026-11-20: 同一ODBC接続の .NET インデックス一覧取得もAccessドライバーが未実装を返し、主キー・インデックス取得は未解決。専用試験テーブルは削除済み。

2026-11-20: 承認に基づきAccess主キーとインデックス取得時にACE OLE DBへ一時接続。専用Access実DBで複合主キー、同名インデックス、0件、保護ファイルの主キー・インデックス、排他ロック時の取得失敗を確認。Windows画面とACE未導入時の画面は未検証。保護ファイル接続は未承認の仕様変更案を含む作業ツリーでの検証であり、配布版にはできない。

2026-11-20: MySQL・MariaDBの読み取り専用接続で実行可能コメントを介したファイル出力を拒否する修正を実DBで確認。通常接続の対照を含めMariaDB15件・MySQL14件成功。画面は未検証。

2026-11-20: 最新コードの検証用NSISインストーラーを `D:\SafeSQL-fileio-build-20261119\release\bundle\nsis\SafeSQL_0.1.0_x64-setup.exe` に生成。Access仕様確認待ちのため配布物ではない。画面表示・インストール・別PCは未検証。

2026-11-20: 上記より新しい検証用インストーラーを `D:\SafeSQL-installer-candidate-20261120-v2\release\bundle\nsis\SafeSQL_0.1.0_x64-setup.exe` に生成。既知の数値問題・Access仕様確認待ちのため配布版ではない。実画面・インストール・別PCは未検証。

2026-11-20: インストーラーの実画面確認は `GetCursorPos` のアクセス拒否で起動操作ができず未実施。Windows画面操作が許可されたセッションが必要。

2026-11-20: 既存の検証用インストーラーは生成NSISスクリプトで日本語を指定し、アーカイブ内にアプリ本体があることを静的に確認。実画面・実インストール・別PCは引き続き未確認。

2026-11-20: MySQL・MariaDBの `#` コメントとエスケープ文字列を画面側の1文実行・パラメータ解析で処理。UI自動テストとアプリ本体ビルド成功。修正後の実画面は未確認。先に作った検証用インストーラーはこの修正を含まない。

2026-11-20: SQL末尾の独立した空行・コメントだけの位置で直前の更新文を再実行しないよう修正。UIテスト57件・本体ビルド成功。実画面は未検証。

2026-11-20: SQL間の空行・コメント行から後続の更新文も誤実行しないよう修正。SQL行のインデントでは実行可能。UIテスト57件・本体ビルド成功。実画面は未検証。

2026-11-20: `#` コメントを含むSELECTの選択をUI自動テストで確認し、同じSQLをMySQL 8.4・MariaDB 11.4の各専用実DBで実行して更新されないことを確認。UI自動テスト52件成功。Windows画面での操作は未検証。

2026-11-20: 最新コードの実DB回帰試験はMariaDB 11.4で12件、MySQL 8.4で11件成功。MySQLではMariaDB専用1件を対象外とした。実画面、TLS、別PCは未検証。

2026-11-20: MySQL・MariaDBでSQLモードや `--` の空白により文境界が変わる場合、後続の更新が意図せず実行され得る問題を修正。曖昧なSQLは実行前に拒否する。MariaDB実DB13件・MySQL実DB12件、コア84件・UI57件・本体ビルド成功。実画面・配布版は未検証。

2026-11-20: 実行可能コメント中にセミコロン・後続UPDATEを含む2例では、専用MariaDB・MySQLで後続更新が実行されないことを確認。全構文・読み取り専用判定は未網羅。

2026-11-20: 大きな整数はJSONからJavaScriptへ渡る際に精度を失い、Excel出力も誤る問題を発見。JSON表現の変更案は公開インターフェースに関わるため承認待ち。詳細はフェーズ2記録。

2026-11-20: 大きな整数について、SQLiteのSQL結果をJSON・JavaScript経由でExcelへ出力し読み戻す再現で、正負とも1だけ異なる値になることを確認。Windows画面とExcelアプリは未検証。

2026-11-20: SQLiteの10万行・2列を取得し、Rust側のJSON往復後にExcelへ出力。読み戻しで全行の連番を確認。画面・JavaScript・Excelアプリでの10万行操作は未検証。

2026-11-20: SQLiteの10万行・1列を実JavaScriptでJSON往復させ、Excel読み戻しまで全行の連番を確認。Tauri画面・Excelアプリの操作は未検証。

2026-11-20: 大きな整数と欠落したFloatを結果画面・Excel出力後に警告する暫定対策を追加。UIテスト54件・アプリ本体ビルド成功。値の復元はできず、JSON形式の根本修正は承認待ち。実画面と配布版は未検証。

2026-11-20: 欠落したFloatを画面とコピーで「取得不可」とし、影響を受けた数値を含むコピーに注意を表示。UIテスト56件・本体ビルド成功。値の復元・実画面・実クリップボードは未確認。

2026-11-20: Excel出力対象の複数結果の合計が100万行を超える場合、生成前に拒否する制限を実装。コア83件・Clippy・本体ビルド成功。実画面・配布版は未検証。

2026-11-20: SQLiteの10万行・1列を10結果取得し、合計100万行ちょうどを10シートのExcelに出力。読み戻しで全行の連番を確認。画面・Excelアプリは未検証。

2026-11-20: Excelの100万行上限を画面側でも転送前に確認。UIテスト55件・本体ビルド成功。実画面と配布版は未検証。

2026-11-20: 現在のコードの通常回帰はコア83件・Tauri14件・UI56件成功。各Clippy・整形チェック成功。実DB用などはignoreで、実画面・別PC・仕様確認待ちは残る。

2026-11-20: 画面上の有限小数を6桁で丸めないよう修正。UI自動テスト53件・アプリ本体ビルド成功。実画面と配布版は未検証。

2026-11-20: PostgreSQL 15の実DBでfloat8のNaN・正負Infinityを取得し、JSON化で3つともnullになることを確認。非有限値のJSON形式変更も承認待ち。画面・Excelアプリでの確認は未実施。

2026-11-20: Windowsの専用実ファイルで、SQLファイルの50MBちょうどの読み込み成功と1バイト超の拒否を確認。画面での大容量ファイル操作は未検証。

2026-11-20: WindowsでSQLファイルの置換を拒否させ、元ファイルの保持・一時ファイルの片付け・解除後の再保存を確認。ディスク障害や実画面は未検証。

2026-11-20: 同じ置換拒否・復旧をYドライブ上の専用実ファイルでも確認。他の共有ドライブ、切断・容量不足や実画面は未検証。

2026-11-20: YドライブとUNCの同一ID、選択済みファイルの読み書き、古い基準の保存拒否をTauri側の実ファイルテスト3件で再確認。ダイアログ・ドロップの実画面は未検証。

2026-11-20: SQL Server 2022の専用実DBで単一・複数SELECT項目など6ケースの整形前後の結果一致を確認。実画面は未検証。テスト用コンテナーは削除、Docker Desktopは再起動済み。

2026-11-20: 最新コードのSQL Server 2022実DB回帰11件成功。最初のシステムDB指定ではツリー2件が失敗したが、専用ユーザーDBで再実行し全件成功。実画面・統合認証・別PCは未検証。

2026-11-20: Tauriの接続テスト処理をAccess、MariaDB、MySQL、PostgreSQL、SQL Serverの各専用実DBで確認。ネットワークDB4種類では存在しない利用者のエラーも確認。Windows画面は未検証。

2026-11-20: SQL Server MONEY・SMALLMONEYの正負の境界とNULLを実DBから取得し、JSON往復・Excel読み戻しまで精度を確認。後の試験でNode.js経由も確認済み。実画面・Excelアプリは未検証。

| フェーズ | 状態 | 日付 | 記録 |
|---|---|---|---|
| 1 SQLite＋ツリー | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-1-sqlite-tree.md) |
| 2 Excel出力 | 一部完了 | 2026-11-20 | [作業記録](docs/work/phase-2-excel.md) |
| 3 SQL補完 | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-3-completion.md) |
| 4 SQL整形 | 一部完了 | 2026-11-19 | [作業記録](docs/work/phase-4-format.md) |
| 5 MySQL / MariaDB | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-5-mysql.md) |
| 6 PostgreSQL | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-6-postgres.md) |
| 7 SQL Server | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-7-sqlserver.md) |
| 8 ODBC | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-8-odbc.md) |
| 9 UI・配布 | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-9-ui.md)、[RC3検証](docs/work/release-0.1.md) |
| 10 SQLファイル入出力 | 一部完了 | 2026-11-19 | [作業記録](docs/work/phase-10-file-io.md) |
| 11 SELECT比較エビデンス | 一部完了 | 2026-11-21 | [作業記録](docs/work/phase-11-comparison-evidence.md) |
| 12 SQL停止・復旧 | 一部完了 | 2026-11-20 | [作業記録](docs/work/phase-12-cancellation.md) |
| 13 Access・Oracle正式対応 | 一部完了 | 2026-11-20 | [作業記録](docs/work/phase-13-access-oracle.md) |
| 14 日本語・英語切替 | 一部完了 | 2026-11-20 | [作業記録](docs/work/phase-14-i18n.md) |

## ビルド（Windows）
`build.cmd` をダブルクリック（前提のRust/VS Build Tools/WebView2は winget で自動インストール）すると、テスト → ビルド → `dist\` にインストーラ(exe)を出力します。
前提: Rust(MSVC) と Visual Studio Build Tools（C++）。WebView2 は Windows 11 に標準搭載。

## 検証コマンド
```
cargo test -p safesql-core          # SQLite受け入れテストを含む
cargo clippy -p safesql-core -- -D warnings
cargo fmt --all --check
cargo fmt --manifest-path src-tauri/Cargo.toml --check
node --test ui/tests/ui.test.cjs    # UIロジックのDOMスタブ検証
```

## 画面のプレビュー
`ui/index.html` をブラウザで開くと、モックデータで全機能の見た目と操作を確認できます（接続→ツリー→実行→Tx→整形→パラメータ）。

## 未検証の事項（正直な申告）
- PostgreSQLのドル引用、`#` 演算子、配列添字とネストしたコメントはUI・コアで扱い、PostgreSQL 15でも検証済み。Tauri実機での操作は未検証。既存リリース版インストーラーは11月19日作成で、11月20日の修正を含む配布版は未作成。
- Windows実機ではSQLiteのメモリDB接続、複数SQL実行、結果表示、10万行取得とスクロール、トランザクション開始・ロールバックを確認。全操作の結合確認と別PCでのインストール確認は未完了。
- コアの一連の処理はSQLiteの実DBで接続、ツリー、Tx、補完、整形、Excelファイル生成と読み戻しを確認済み。Tauri画面・Excelアプリでの通し操作の代わりにはならない。
- 過去のNSISインストーラーは `dist/SafeSQL_0.1.0_x64-release-setup.exe` と `dist/SafeSQL_0.1.0_x64-debug-setup.exe` に残存するが、最新修正は含まない。インストール動作は未検証。未コミット終了確認は不具合を修正したが、修正後の再検証が必要。
- リリース版アプリのウィンドウ起動は確認したが、画面取得と入力のWindowsエラーで終了確認の再試験はできなかった。起動したウィンドウが残っている可能性がある。
- MySQL 8.4、MariaDB 11.4、PostgreSQL、SQL Server 2022、Accessは専用テストDBで一部検証済み。SQL ServerのMONEY・SMALLMONEY境界値とNULL、Accessの主キー取得も実DBで確認済み。これらの最新コードの一連の実画面操作は未検証。
- SQL Serverの信頼ルート読み込み失敗はTLSエラーとして扱う。実DBで一時CAによる接続と別CAの拒否を確認済み。統合認証、他バージョン、大小文字を区別するサーバー照合順序は未検証。
- SQL Serverの後続結果セットは保持せず読み捨てる。複数結果セット後の同一接続の継続、コミット・ロールバック、一時テーブル、特殊名・主キー・コメント・ビューを実DBで確認済み。
- SQL Server一時コンテナーは削除しDocker Desktopは復帰済み。一時CA・鍵のディレクトリは自動承認審査に削除を拒否され残存。公式コンテナーイメージも残存。
- MySQL 8.4とMariaDB 11.4では日本語のテーブル・列コメント、ビューの列、空パスワード接続を実DBで確認済み。TLS・他バージョンは未検証。
- PostgreSQL 15では別スキーマ、特殊な識別子、日本語コメント、マテリアライズドビューと日時型も実DBで確認済み。TLS・他バージョンは未検証。
- PostgreSQL 15のNUMERICのNaN・正負Infinityは通常SQLとパラメータ付きSQLの両方で文字列として取得できることを確認済み。
- 共通の入れ子SELECT整形テスト変更後、PostgreSQL 15の専用DBで整形前後の結果一致を含む実DBテスト9件が成功。TLS・Windows画面は未検証。
- MySQL 8.4では日付、マイクロ秒付き日時、DECIMAL、バイナリ、TIME、ゼロ日付、NULLを通常SQLとパラメータ付きSQLの両経路で比較済み。
- MySQL 8.4の実DBで結果上限後の接続継続と、InnoDBへの変更のコミット・ロールバックを確認済み。
- Access ODBCのインデックス取得は、ユーザー承認に基づくACE OLE DBの一時接続で実装し、複合主キー・一意インデックス・別表の同名インデックスを専用Access実DBで確認した。排他ロックでは取得できないことを確認済み。ACE未導入時の実画面表示と別PCは未検証。再現用 `core/tests/access_oledb_probe.ps1` を追加。
- ODBC補完スキーマで大小文字の異なる表名を分ける修正を追加。合成メタデータの単体テストとAccess実DBの既存統合テスト1件は成功。大小文字を区別するODBC実DB、複数カタログ・スキーマの同名表は未検証。
- 専用Access実DBで、長さの異なる複数行のバイナリ・NULL・日本語文字列を取得する追加テスト1件が成功。テスト用テーブルは削除済み。
- Accessの保存済みクエリはビュー・列・補完スキーマへの表示を実DBで確認済み。パスワード付きファイルの接続修正案は実DBで成功したが、接続文字列形式の仕様例外について承認待ちで、リリース版には未反映。
- ODBCはドライバー直呼びにも読み取り専用SQL判定を適用。これはDB側の読み取り専用属性ではなく、同属性を安全に設定する方法は未確認。
- ODBCの接続・SQL・Tx・カタログ取得等をブロッキング用スレッドへ分離。Access実DB5件と実行スレッド応答性テスト1件、全機能テスト73件、Clippy・ビルド成功。強制終了時、Access以外のODBC、Windows画面は未検証。
- 明示的な切断・接続設定削除のSession破棄をブロッキング用スレッドへ移し、同一接続の再接続は完了まで待機。Access実DBで破棄時の未コミット更新ロールバックを確認。Tauriテスト8件、Clippy・ビルド成功。強制終了・他ODBC・実画面は未検証。
- 読み取り専用SQL判定は改行・コメントを挟んだ `SELECT ... INTO` / `FOR UPDATE` を拒否するよう修正済み。Accessで改行付きSELECT INTOの拒否を確認。
- SQLiteの宣言型はCREATE文とSQLiteの返す値が一致する場合に元の表記を返す。特殊な宣言で照合できない場合はSQLiteの値を返す。SQL整形のSELECT項目はユーザー回答に従い修正し、SQLite・PostgreSQL・MariaDBで整形前後の結果一致を一部確認済み。画面での実機操作は未確認。
- SQLiteの読み取り専用接続では `query_only` を有効化し、メモリDBでも更新PRAGMAと直接書き込みの拒否をテスト済み。
- 補完画面のUnicode位置と日本語途中語はDOMスタブで検証済み。Tauri実機での絵文字・日本語補完操作は未検証。
- 補完コアの5,000テーブル・10万列の測定は、逆順・日本語逆順を含む今回の各20回で最大7.569ms（`cargo run --release -p safesql-core --example completion_benchmark`）。他の入力・環境とUI通信を含む時間は未検証。
- 添付SQLite DBと引用符・コロンを含むオブジェクト名のツリーは自動テストで確認済み。1万テーブル一覧のコア単体取得は0.022秒（`cargo run -p safesql-core --example sqlite_tree_benchmark`）。UI描画を含む性能は未検証。
- Excelの危険な接頭文字、整数の精度境界、非有限値、空結果は読み戻しテストで確認済み。Excelアプリでは日本語データと文字列の危険な接頭文字の表示を一部確認済みで、全ケースの表示は未確認。

## ??????

2026-11-21: ??DB?????ODBC??????????????????????Access?SQLite?Tauri???????????????????Oracle??????????????????????? docs/work/phase-16-federated-query.md??? Windows ??????2026-11-19?

2026-11-20: 専用Oracleの重いSELECT中にサーバーを異常停止し、試作ODBCワーカーが結果不明とし接続再利用を拒否することを確認。サーバー再起動後、新規接続のSELECTに成功。通常版・実画面・ネットワークのみの断絶は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20: 試用NSIS `dist/SafeSQL_0.1.0_x64-oracle-ui-preview-20261120-setup.exe` を生成。SHA-256: FE41151846F36D951AE38ADDD8F3F67A96961B003A404C6B4C8DA06FB557AEA2。インストール経由・別PCは未検証。Oracleドライバーと試作ワーカーは未同梱。

2026-11-20: 分離した通常ODBCデバッグ版と専用Oracleで接続・主キー・日本語SELECT・更新前後比較・Excel出力と読み戻し・ロールバック後の再SELECTを確認。重いSQL停止、通信断、インストーラー経由・別PCは未検証。詳細は `docs/work/phase-13-access-oracle.md`。
SQLite???DB?????main??????????SQL????2????????????????2??Excel???????????SQL????????xlsx???XML????????????????????????????????Excel????????????PC?????????????????????????????????????9???

## Windows ?????????2026-11-19?
SQLite? `customer` ?3????????????????????????????????????????????????????????????????????????????????????????????Excel??????????????????PC??????????????????9???

## SQL ??????????2026-11-19?
?????????SQLite????????????????? `SELECT` ???????? `??` ??????Enter??????SQL?2???????Ctrl+Space???????DDL????????????????????????? SQLite???????????????????9???

## Excel ?????????2026-11-19?
SafeSQL??????2??xlsx?Windows?Excel????3????????????????????????????Excel????????PC????????????????????9???

## ??? Excel ????????2026-11-19?
SQLite???????????????? `=1+1` ?SafeSQL?????Windows Excel??????`=1+1` ?????????????????xlsx?????????????????????????9????PC???????????

## ????????????????2026-11-19?
???????Escape?????????????Ctrl+Space????????????Windows?IME?????????????????????????????????UI???????????????????????

## ??? Excel ????????2026-11-19?
2?????SQLite????????????????????xlsx?2??????????????????????????????????????Excel?????????????????9???

## ??????? Excel ?????2026-11-19?
???????????3??????????????????????????????SQL?????xlsx??????????????????????????????????????????????????????9???

## ??????????????2026-11-19?
???????2?????1???????????????????????3??????????????xlsx??????????????Excel?????????????????9???

## F5????????2026-11-19?
??????F5???WebView?????????????F5?SQL???????????????????Windows??????????????F5????????F5??????????SQLite??????UI???11????????????????????????????????????9???


## 追加修正の状況（2026-11-19）
- 2026-11-20: MySQL 8.4・MariaDB 11.4の専用DBでデッドロックによる片側の自動ロールバックとTx状態同期を各1件確認。コア79件・Clippy成功。画面は未検証。MariaDBの検証用バイナリを `D:\SafeSQL-mariadb-bin-20261120` に展開し、サーバーは停止・登録削除済み。
- 2026-11-20: 補完は通常キー入力でキーワード候補の表示と確定を実機確認。接続後のDDLで古いテーブル候補が残る問題を修正し、UI50件・Tauri14件・専用デバッグビルド成功。修正版の実画面は前面化失敗により未確認。
- 2026-11-20のWindows実機検証: 最新デバッグ版でSQLiteメモリDBの接続・ツリー・複数SQL・SELECT再実行・Tx開始/手動BEGIN/ロールバック・整形を確認。Excel出力をExcelアプリで確認。SQLの新規・上書き保存と外部変更確認・キャンセルも確認。補完候補は表示を確認できず、ファイル読込・他DB画面・別PC・配布版は未検証。
- MySQLの手動SQL・暗黙コミット後のTx状態を同一接続のサーバー応答に同期。MySQL 8.4実DB8件、MariaDB 11.4実DB9件、コア79件、Tauri14件、Clippy・デバッグビルド成功。MySQL・MariaDBは行数上限で中断した後に状態未確認の警告を出す。画面・別PCは未検証。
- SQLiteの手動SQL・自動ロールバック時のTx状態を同一接続から同期。SQLite実DB19件、コア79件、Tauri14件、Clippy・デバッグビルド成功。Windows画面と別PCは未検証。
- PostgreSQLの手動SQL・エラー中のTx状態を同一接続のサーバー応答に同期。PostgreSQL 15実DB11件、コア78件、Tauri14件、UI46件、Clippy・デバッグビルド成功。行数上限で結果を中断した後は状態未確認として警告する。画面・別PCは未検証。
- ツールバーに「選択・1文実行」を追加。SELECTだけの再実行と表示結果のExcel出力をUI自動テストで確認し、文境界で直前のUPDATEを誤選択する不具合を修正。UI46件、SQLite・Excel実ファイル試験1件、デバッグビルド成功。Windows画面・配布版は未検証。
- 読み取り専用接続で `EXPLAIN ANALYZE` 内の更新文と内容不明の準備済み文を拒否。PostgreSQL実DBで更新の実行性・拒否・SELECT計画を確認。コア78件、Clippy・デバッグビルド成功。画面と他DBは未検証。
- ODBCで指定ドライバーを検出・ロードできない場合、通常接続のエラーにインストール済み一覧を表示。Windows ODBCマネージャーで存在しないドライバーを使い、秘密情報を含まないことを確認。コア78件、Clippy・デバッグビルド成功。画面の接続テストは汎用エラーのまま、Windows画面は未検証。
- Yドライブ上で更新日時を戻した外部変更の再読み込み後、古い基準での保存拒否と新基準での連続保存を実ファイルで確認。Tauri通常テスト14件、Yドライブ試験1件、Clippy成功。画面・別PCは未検証。
- Tauri側の同一ファイル操作を直列化し、読込・保存ごとの識別子で古い保存基準を拒否。Tauri通常テスト14件、Yドライブ実ファイル1件、UI45件、Clippy・デバッグビルド成功。内部コマンド形式を変更したためUIとバックエンドは一緒に更新する。Windows画面・別PCは未検証。
- 同一ファイルの並行読み込みを直列化し、読み込み中の同一ファイルへの保存を防止。UIテスト43件、デバッグビルド成功。Windows画面とUIを経由しない並行呼び出しは未検証。
- 接続設定画面に一時接続テストを追加。SQLite・Access・MySQL 8.4・MariaDB 11.4・PostgreSQL 15・SQL Server 2022の専用実DBで一時接続・切断を確認し、既存接続を置き換えないこともテスト。SQL Serverは証明書検証付き。Windows画面は未検証。
- 存在しないユーザーの接続拒否はMySQL 8.4・MariaDB 11.4・PostgreSQL 15・SQL Server 2022で確認済み。PostgreSQLは信頼認証での確認。誤ったパスワード、およびWindows画面上の表示は未検証。
- 接続削除時に把握済みの未コミット変更があれば、破棄される旨を確認に表示。UIテスト39件とデバッグビルド成功。直接SQLで未検出のTxやWindows画面は未解決・未検証。
- 全接続共通だったセッションロックを接続単位へ変更。片方のSQLite接続の使用中に他方でSQLを実行する自動テスト、Tauriテスト7件、UIテスト35件、Tauri全ターゲットClippyとデバッグビルドが成功。画面での並行操作と低速ODBCは未検証。
- フェーズ1・9は引き続き一部完了。同一タブのSQL重複実行を防ぎ、Windows SQLiteで連続F5でも更新が1回となることを確認。別タブの独立実行、失敗・中止後の再実行はUI自動テストで確認。
- SQLiteのWITH付き更新の影響行数を修正し、通常・パラメータ付き・RETURNINGのテストとWindows画面で確認。詳細はフェーズ1・9の作業記録を参照。
- 本修正を含むインストーラーと別PCの検証は未実施。Access接続文字列変更候補は仕様確認待ちでリリースに含めない。


## タイトルバーのテーマ連動（2026-11-19）
- Windows標準タイトルバーをアプリのダーク・ライト切替に連動。Windowsデバッグ実機で両テーマと復帰を確認。色の厳密な値はWindowsに依存し、インストーラー・別PCは未検証。フェーズ9は引き続き一部完了。


## SQL文で開始したトランザクションの未検出（2026-11-19）
- SQL成功後のTx状態照会失敗時は実行結果を保持して後続文を停止し、画面で警告を選択する。コア74件・UI37件・Tauri8件、Clippy・デバッグビルド成功。実DBでの照会失敗とWindows画面は未検証。
- 入れ子Txのコミット後もTxが残る場合は画面に継続中と表示。UIテスト36件とデバッグビルド成功、実画面は未確認。MySQLの監視テーブルは通常権限では参照が拒否されることを実DBで確認し、状態同期には未採用。
- MariaDBは `@@session.in_transaction` で手動SQL・DDL後の状態を同期。MariaDB実DB9件、MySQL実DB8件（MariaDB専用試験を除外）、コア73件と全ターゲットClippy成功。MySQL・SQLite・PostgreSQLにも後に上記の同期を追加。Windows画面確認は未完了。
- 状態照会だけが失敗した場合はSQLの成功結果を保持して警告し、終了確認を安全側に維持。単体テストを追加し、コア全機能73件と全ターゲットClippy成功。SQL Server実DBでの照会失敗と警告の画面表示は未確認。
- SQL Serverについては各文・Tx操作後の `@@TRANCOUNT` をSessionとUIに同期する変更を追加し、入れ子・セーブポイント・エラー後を含む専用実DBテスト10件が成功。UI自動テスト35件とデバッグビルド成功。画面での確認は未実施。MySQLにも後に上記の同期を追加。全ターゲットClippyは当時既存テストの警告で失敗し、その後修正済み。
- 調査: SQL Serverは `@@TRANCOUNT` を同じ接続で照会し状態同期する方法が候補。入れ子・セーブポイント・エラー後・照会不能時の扱いとUI同期の実装、専用実DBでの検証は未実施。SQLiteはSQLx公開APIに実autocommit状態がない。
- ツールバーのトランザクション操作中は同一接続の別タブからSQLを実行できないよう修正。UIテスト33件とデバッグビルド成功。直接SQLによる状態不一致と実画面検証は未完了。
- ツールバーのトランザクション操作中の終了・切断・重複操作を防止。UIテスト32件とデバッグビルド成功。直接SQLでの状態不一致は別問題として未修正、Windows画面は未検証。
- 一時SQLite実DBで `BEGIN; INSERT ...` 成功後も `Session::in_transaction()` が false のままとなることを再現。エディターから直接開始したTxでは未コミット終了確認が表示されないおそれがある。修正とDB別の検証は未実施。
- ツールバーから開始したTxについてのWindows終了確認再試験は、別アプリのWindowsセキュリティ確認が前面に出たため未完了。検証用のSQLite接続と一時DBは残存。フェーズ9は一部完了のまま。


## 手動COMMIT後の状態不一致（2026-11-19）
- SQLiteでツールバー相当の `Session::begin()` 後にSQLでCOMMITすると、実DBではコミット済みだがSessionはTx中のまま、後続rollbackが失敗することを再現。手動BEGIN時の未検出とともに未修正。
- SQLiteとPostgreSQLのSQLx内部の実Tx状態は現在の公開APIでは取得できない。DBごとの状態取得とUI同期が必要。実機終了確認は前面の別アプリのセキュリティ確認画面により未実行。


## SQL実行時の接続先変更対策（2026-11-19）
- 接続待ち中に接続先を変更した場合に別DBへSQLが送られる競合を修正。実行前の変更は中止し、送信後の変更は元の接続で実行済みと表示して新しい接続先の結果として扱わない。UI自動テスト13件とデバッグビルド成功、Windows画面での競合・別PC・インストーラーは未検証。
- SQLによるトランザクション状態不一致は未修正であり、上記対応とは別の課題。


## SQL実行中の操作保護（2026-11-19）
- 実行中のタブの終了、その接続の切断・削除・接続先切替を防止。開いたままの接続先メニューにもガードを追加。UIテスト16件とdevビルド成功。Windows画面、インストーラー、別PCは未検証。
- 手動SQLのトランザクション状態不一致と終了確認の実機再試験は未完了。


## SQL実行中のウィンドウ終了保留（2026-11-19）
- SQL実行中は終了を保留し、終了後に再操作するよう通知。Windowsデバッグ実機の長時間SQLite SELECT中にAlt+F4を押して保留表示とウィンドウ継続を確認。UIテスト17件とdevビルド成功。
- SQLキャンセル機能は未実装のため、長時間・応答しないSQLでは通常終了できない。手動SQLのTx状態不一致、インストーラー・別PCは引き続き未完了。


## インストーラー日本語化（2026-11-19）
- 現在のコードで日本語デバッグ版を再生成（SHA-256 `7C38D1132ECD6721E9D29BEFA03AB1BCFDCFAD3FD308FA723841842C3B04035A`）。GUIサブシステムとUIテスト33件を確認。画面・別PCは未検証。Access接続形式の承認待ち案を含み、リリース版は未更新。
- Windowsデバッグ版のコンソール表示を無効化し、文字コード・改行欄の配色をテーマに連動。PEサブシステムを確認し、日本語デバッグ版を再生成。実画面・別PCは未確認。
- NSISに日本語を設定し、日本語リソースを含むデバッグ版を `D:\SafeSQL-fileio-build-20261119\debug\bundle\nsis\SafeSQL_0.1.0_x64-setup.exe` に生成。画面・インストール・別PCでの確認は未実行。配布用リリース版は未更新。

## フェーズ10 SQLファイル入出力（2026-11-19）
- ファイル読込・保存をブロッキング用スレッドへ移行。Tauri通常テスト10件、Yドライブ実ファイル2件、Clippy・ビルド成功。OSダイアログ・パス正規化は対象外で、Windows画面の応答性は未確認。
- 保存先の選択待ち中に編集された最新内容を保存し、書き込み中の再編集は未保存のまま保持。UI自動テスト38件とデバッグビルド成功。Windows画面は未確認。
- YドライブとUNCで同じファイルのIDが異なる問題を修正し、実ファイルで確認。UNCホスト名のASCII大小文字差に対応し、その他の別名は未解決の場合がある。Tauri通常テスト9件、Clippy・ビルド成功。実画面は未確認。
- Yドライブの日本語パスで連続保存を再現し、置換後の更新日時変化による誤検出を修正。BOM・CRLFと同日時の外部変更検出も実ファイルで確認。コア77件、Tauri8件、Clippy・ビルド成功。Windows画面と他の共有ドライブは未確認。
- 通常保存前に読み込み時のSHA-256と高精度更新日時を照合。日時・サイズが同じ外部変更と連続保存を自動テストで確認。コア76件、Tauri8件、Clippy・ビルド成功。最終照合後の競合、読み込み中に日時を戻す変更、ネットワークドライブ・Windows画面は未解決または未検証。
- 履歴保存失敗時はSQLファイルの読み書き成功を維持して通知。Tauriテスト5件、UI自動テスト31件成功。実画面は未確認。
- 読み込み前後でサイズ・高精度更新日時を照合し、変化を検出すると中止。コア全機能テスト70件成功・33件ignore、デバッグビルド成功。サイズと更新日時が同一の変更や確認後の競合は未解決。実画面は未検証。
- 読み取り専用ファイルの編集を制限し、別名保存後に解除。UI自動テスト29件、デバッグビルド成功。Windows画面は未検証。
- 終了確認中や未コミット確認中の再編集を再確認するよう修正。UI自動テスト28件とDドライブでのデバッグビルド成功。Windows画面は未検証のため一部完了。
- ファイル選択・保存・未保存確認・文字コード・履歴等を実装。UI自動テスト24件、コア全機能テスト68件（33 ignored）、Tauriテスト1件、静的検査は成功。画面・ドロップ・別PCは未検証のため一部完了。
- Cドライブ空き容量不足で最終ビルドに失敗。今回の一時ビルドキャッシュ削除は自動承認審査で拒否され、Dドライブでのデバッグビルドは後に成功。更新日時は後に高精度照合を追加、履歴保存失敗時の通知は要改善。詳細はフェーズ10作業記録を参照。


## フェーズ10 追加安全対策（2026-11-19）
- 保存中の二重操作、同一ファイルの同時オープン、履歴順変更による誤選択を防止。内部の高精度日時で同一ミリ秒内の変更も検出。UIテスト26件、Tauriテスト3件、Dドライブでのデバッグビルド成功。
- Windows画面・ドロップ・別PCは未検証。Cドライブは空き容量不足で、今回のキャッシュ削除は自動審査に拒否された。履歴書き込み失敗の通知、同一日時に戻された変更と最終確認後の競合は未解決。


## フェーズ10 自動検証の更新（2026-11-19）
- 最新コードでUIテスト26件、Tauriテスト4件、コア全機能テスト69件が成功（実DB等の33件は今回未実行）。静的検査・整形チェックとDドライブでのWindowsデバッグビルドも成功。
- 画面・ドロップ・別PCでの検証、履歴保存失敗の通知、同一日時に戻された外部変更と最終確認後の競合は未完了。Cドライブの空き容量不足と、自動審査により拒否されたキャッシュ削除も残る。

## 追加検証（2026-11-20）
- 専用Access DBで容量制限後、同じトランザクションのSELECTとロールバックが成功。実DB15件、比較テスト2件、UIテスト80件成功。
- 比較できない理由の表現を修正。Docker Engineに接続できずOracle実DBの再検証は未実施。ODBCのDB側停止と実画面、インストーラー経由、別PCは未検証。今回の変更は既存インストーラーに未反映。追加依存なし。

## トランザクション操作の待機防止（2026-11-20）
- 接続使用中の開始・コミット・ロールバックをバックエンドで即時拒否し、処理終了後に待機中の操作が実行されることを防止。画面側には同様の防止策が既存。SQLiteで接続ロック中のコミットが拒否され、元のトランザクションが残り、その後ロールバックできることを自動確認。
- Tauriテスト17件成功、5件対象外。Oracle実DB・Accessでの競合と実画面は未確認。ODBCのDB側キャンセルは未実装。インストーラー未反映。追加依存なし。

## 検証用インストーラー更新（2026-11-20）
- 最新コードで `cargo tauri build --bundles nsis -- --locked --offline` 成功。`dist/SafeSQL_0.1.0_x64-tx-guard-preview-20261120-setup.exe`、SHA-256 `9BB23BA77C976D864A548AE70A2674390404E335805743253E73B3B6AF290517`。トランザクション待機防止と比較エラーの表現を反映。Oracleドライバーは同梱しない。
- 既存のインストール版が起動中のため、既存環境を変更するインストール操作は行っていない。インストーラー経由・新ビルドの実画面・別PCは未検証。Docker Engineに接続できずOracle実DBの再検証も未実施。正式対応は未完了。追加依存なし。

## 停止状態の英語表示（2026-11-20）
- 停止未対応、停止対象なし、別SQLへの誤停止防止、接続使用中のトランザクション操作拒否などを英語表示に追加。未知のDBエラー原文は変えない。UIテスト81件成功。
- ODBCドライバーへの停止要求は未実装であり、Oracle実DB・Windows実画面は未検証。英語対応全体は部分対応。今回の表示変更は検証用インストーラーに未反映。追加依存なし。

## 実行計画の停止対象管理（2026-11-20）
- 実行計画も通常SQLと同じ実行ID・停止フラグの登録と終了処理を使うよう修正。ID不一致の拒否、要求の記録、終了後の解除、古いフラグを引き継がないことをTauriテストで確認。18件成功、5件対象外。実際の長時間実行計画と画面での停止は未検証。
- MicrosoftのSQLCancel仕様では要求の成功は処理自体の停止を保証せず、SQLが同時に成功する場合もある（https://learn.microsoft.com/en-us/sql/odbc/reference/syntax/sqlcancel-function）。Access・OracleのDB側停止は未実装。Oracle実DBはDocker Engineに接続できず未検証。インストーラー未反映。追加依存なし。

## ODBCエラーの安全な診断（2026-11-20）
- SQL実行・結果取得の失敗時、診断本文や接続情報を表示せず、英大文字と数字だけの5文字に限定したSQLSTATEを表示。診断文字列の混入を拒否する単体テスト1件成功。
- 専用Access実DBで存在しない表のエラーにSQLSTATEが含まれ表名が漏れず、トランザクション状態不明からロールバックして再利用できることを確認。Access試験15件成功、1件対象外。Oracle、通信断、SQL停止、実画面は未検証。新インストーラーには未反映。追加依存なし。

## 分離した実画面検証の試行（2026-11-20）
- 既存アプリの設定と分離するため、アプリ識別子を変更した検証用ビルドを `cargo tauri build --no-bundle --config D:\SafeSQL-fileio-build-20261119\isolated-validation-config.json -- --locked --offline` で作成。ビルド成功。製品インストーラーではない。
- Windows画面操作の起動要求は `GetCursorPos failed: アクセスが拒否されました (0x80070005)` となり、検証版プロセスは起動していないことを確認。実画面試験は未実施。既存のSafeSQLプロセスは継続中。原因は未特定であり、実画面とインストーラー経由の確認が残る。追加依存なし。

## 文の切れ目での停止要求（2026-11-20）
- DB側停止が未対応の接続では、現在のSQLは停止できないと画面に明記した上で、要求を受けた後の文を開始しない。結果ログにも未実行を表示し、DB側の停止完了と区別する。SQLite等の対応済みドライバーは従来どおりDB側への停止要求も行う。
- 専用Access実DBで4表結合SELECT中に要求し、SELECT完了・後続UPDATE未実行・同じ接続での確認SELECT成功を確認。個別試験1件、コア境界テスト1件、Tauri18件、UI83件成功。実画面とOracleは未検証。ODBCの実行中SQL自体のキャンセルは未実装。
- Access全体回帰は大量結果テストが通常より長くCPUを使用し続けたため中断し、今回の全体回帰は未完了。終了処理で一時ロックファイルの削除に失敗し、`C:\Users\t-yam\AppData\Local\Temp\safesql-regression-0a92cb5f7e7e48459b71461f649f0dac\regular.laccdb` が残存。自動削除を再試行していない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-deferred-stop-preview-20261120-setup.exe` を作成。SHA-256 `F9435D945A50B02E9E3F10111B2615FA3F57C989FE6B15CABA8A01D22DCE3F0C`。実インストール・別PC未検証。追加依存なし。

## 停止要求の回帰確認（2026-11-20）
- 文の切れ目で停止する変更後、コア全機能の通常テスト106件成功・70件対象外、Tauri18件成功・5件対象外。対象外には実DBを必要とする試験を含む。追加で、最初のSQL開始前に停止要求が届いた場合に更新文を実行しないテスト1件成功。
- 専用Accessの後続UPDATE防止は個別実DB試験で確認済みだが、Access全体回帰の再完了とOracle・実画面・DB側停止は未完了。大量結果試験の長時間化と残存した一時ロックファイルは前項を参照。追加依存なし。

## Access大量結果試験の改善（2026-11-20）
- 前回の長時間化を受け、同じ表へのINSERT SELECTによる増殖を、固定8行の別表の3重結合から512行を生成する方式へ変更。9万文字/行、32MiB上限による打ち切り、警告、同一トランザクション内の後続SELECTとロールバックの検証は維持し、元データが512行であることも確認。処理段階を試験出力に追加。
- 個別試験成功後、専用Access実DBの回帰16件成功・0件失敗・1件対象外。前回の長時間化の直接原因は確定していない。前回中断で残った一時ロックファイルは未削除。Oracle・実画面・DB側SQL停止は未検証または未実装。製品コード・インストーラーの変更なし。追加依存なし。

## Accessロック競合と復旧（2026-11-20）
- 専用Access DBで2接続から同じ行へ更新。片方の未コミット更新中にもう一方が更新し、約2.2秒でODBCエラーとなった。所有側のロールバック後、競合側をロールバックし、元の値を同じ接続でSELECTできた。これはロック競合時の一例であり、DB側停止・通信断・実画面を確認したものではない。
- 初回の試験は2本目に初期データが見えず、競合を再現できなかった。準備済み・未コミット変更のない接続を明示的に開き直し、両接続から対象行を確認してから試験を修正。製品で自動再接続を追加したわけではない。不可視だった直接原因は未確定。
- 個別試験成功、Access実DB回帰17件成功・0件失敗・1件対象外。Oracle実DB・Access/OracleのDB側キャンセル・実画面・別PCは未完了。製品コード・インストーラー変更なし。追加依存なし。

## Access補助接続と未コミット更新（2026-11-20）
- 専用Access DBで未コミットUPDATE中に主キーと対象テーブルのインデックスをACE補助接続から取得し、元ODBC接続の変更が残り、明示的なロールバックで元の値に戻ることを確認。個別実DB試験成功。別接続への反映遅延が発生する全条件を確認したものではない。
- 追加試験を含むAccess実DB回帰18件成功・1件対象外。その後、対象テーブルのインデックスを検証する条件を追加し個別試験に成功。Oracle実DB、Access/OracleのDB側停止、実画面と別PCは未完了。製品コード・インストーラー変更なし。追加依存なし。

## Accessロック待ち中のキャンセル調査（2026-11-20）
- 専用Accessファイル・別プロセス・System.Data.Odbcで、1接続が未コミット更新中、別接続の更新に対して別スレッドからCancelを呼んだ。約2.2秒後にCancelは戻り、SQLは `01S05` エラー、値は元の1で接続を再利用できた。
- 停止要求を送らない対照試験も、約2.2秒で `HY000` エラーとなり、値1を再取得できた。結果が異なっても停止要求がSQLを中断したとは証明できず、SQLSTATE HY008も得ていない。DB側キャンセルは未実装・未確認のまま。今回の実測だけを全クエリやOracleに一般化しない。
- 診断のみの追加: `core/tests/access_lock_cancel_probe.ps1`、`core/tests/access_lock_cancel_worker.cs`。製品コードとインストーラーの変更なし。追加依存なし。実画面・Oracle・通信断は未検証。

## Oracle ODBC接続停滞の切り分け（2026-11-20）
- Oracle Instant Client 23.26 x64の登録先が専用ディレクトリ内のSQORA32.dllであることを確認。専用子プロセスのSystem.Data.Odbcから、待受のないlocalhostポートにダミー認証情報で接続したところ、20秒で戻らず子プロセスを停止した。
- 次に一時ローカル待受を用意して同様に確認したところ、ODBC接続開始後20秒以内にTCP接続は到達せず、子プロセスを停止した。サーバーへ到達する前の停滞を示すが、ドライバー、ODBCマネージャー、設定その他の直接原因は未特定。接続文字列中のタイムアウト値がドライバーに適用されたかも未確認。
- 診断スクリプト `core/tests/oracle_driver_probe.ps1` を追加。ダミー秘密値はメモリ内だけに保持し、ドライバー診断本文を出力しない。実Oracle DB・製品UIの検証ではなく、正式対応は未完了。製品コード・インストーラー変更なし。追加依存なし。

## Oracle ODBCロード状態の追加調査（2026-11-20）
- ローカル待受へのダミー接続中、専用子プロセスでSQORA32.dll、OCI.dll、OraOCIEI.dllが読み込まれていることを確認。20秒以内にTCP接続は到達せず、接続処理は戻らなかった。
- 子プロセスだけに一時的なTNS_ADMINを設定し、EZCONNECTと認証方式NONEを指定した対照試験でも同様だった。既存のOracle・Office設定は変更していない。これらの結果は不足DLLや認証設定を直接の原因から確定的に除外するものではなく、原因は未特定。
- Oracle実DBと製品側の接続・停止は未検証。診断スクリプトと記録のみ変更し、製品・インストーラーへの変更や追加依存はない。

## Oracle SQL*PlusとODBCの比較（2026-11-20）
- Oracle公式Windows x64 SQL*Plus 23.26.4.0.0を https://www.oracle.com/database/technologies/instant-client/winx64-64-downloads.html から取得し、SHA-256 `E3600A5A56CF174232731F0874CF9F9CB4A6B0334A68FAE9B585DC40AB244B05` が公式値と一致。Basicとともに専用ディレクトリ `D:\SafeSQL-oracle-sqlplus-probe-20261120` に展開し、バージョン表示成功。既存クライアントは変更せず、製品に同梱しない。
- 同じBasic版のOCI DLL（SHA-256一致）を使い、SQL*Plusのダミー接続はlocalhostの専用待受へTCP接続が到達した。Oracle ODBC側はTNS別名を一時設定した試験でも20秒以内にTCP到達せず。ODBCドライバーまたは呼び出し環境に固有の可能性があるが、原因は未確定。実DB接続成功やSQL実行を示すものではない。
- 変更: `core/tests/oracle_driver_probe.ps1`、`core/tests/oracle_sqlplus_probe.ps1`、作業記録。SQL*Plusを検証用途で追加したが製品への依存追加なし。Oracle実DB・Windows実画面・ODBCの停止は未検証。

## Oracle ODBC最小環境の対照試験（2026-11-20）
- 子プロセスだけでPATHをWindows標準ディレクトリとOracleクライアントに限定し、追加の接続文字列属性を除き、一時TNS別名を使用。専用DLL群はロードされたが20秒以内にlocalhost待受へTCP接続せず、子プロセスを停止。グローバル環境とドライバー登録は未変更。直接原因は引き続き未特定。
- 変更: `core/tests/oracle_driver_probe.ps1` と記録。Oracle実DB接続、DB側停止、製品UIは未検証。追加依存なし。

## Accessクエリタイムアウトの対照試験（2026-11-20）
- 専用Accessファイルの35行を5重結合した有限のCOUNT（52,521,875件）をSystem.Data.Odbcで実行。CommandTimeout=1秒の試験は約1.9秒で正常完了し、その後のSELECTも成功。タイムアウト無指定の対照も約1.9秒で同じ結果だった。
- 今回の環境・クエリでは1秒設定で中断されず、DB側停止や厳密なタイムアウトを保証できない。実アプリのRust ODBC API、別バージョン、ロック待ち、Oracleでは未検証。停止機能は引き続き未完了。
- 診断スクリプト `core/tests/access_timeout_probe.ps1`、`core/tests/access_timeout_worker.cs` と記録のみ追加。製品・インストーラーの変更なし。追加依存なし。

## Oracle別バージョンの比較可否（2026-11-20）
- 既存登録を変更せず別バージョンを比較するため、現在のOracle ODBC DLLをフルパスで指定して接続する試験を行った。Windows ODBC Driver ManagerはSQLSTATE IM002を返し、登録なしでの直接指定はこの手順では利用できなかった。別バージョンの登録やOracle・Office環境の変更は行っていない。
- Dockerのdefaultとdesktop-linuxの両コンテキストはエンジンへ接続できず、Oracle実DB試験は実施できない。変更: `core/tests/oracle_driver_probe.ps1` と記録。製品・インストーラー変更なし。追加依存なし。

## 大量結果コピーの分割（2026-11-20）
- TSVコピーの行変換を256行ずつに分割し、塊の間でイベントループに制御を返すよう変更。処理中メッセージを追加し、値・行順・数値精度警告は維持。600行の試験で制御の返却2回と全文一致を確認、UIテスト84件成功。
- 最終的な文字列結合・クリップボードへの書き込み、結果データの転送自体は分割しておらず、大量データでの実画面応答性は未検証。Access/OracleのDB側停止も未完了。今回の変更は既存インストーラー未反映。追加依存なし。

## 数値精度チェックの分割（2026-11-20）
- 結果の数値精度チェックを4096セルごとに分割し、表示を妨げずに走査する。比較は検査完了を待ち、途中で結果が変わった場合は中止する。別結果に切り替えた後に古い警告を表示しない。コピーとExcel出力でも検査結果を待って警告を保持する。
- 9000セルの末尾にある精度警告、分割中の制御返却、結果変更時の安全性を含めUIテスト87件成功。実画面の応答性、データ転送分割、Access/OracleのDB側キャンセルは未検証または未実装。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-responsive-copy-preview-20261120-setup.exe` 作成。SHA-256 `5A3E8B296636E8D8DE3EBACAE344D0C06689AA6E1FB46CB407EFB3B38CA170F4`。インストール・別PC・実画面は未検証。

## Access重いSELECT中の別接続（2026-11-20）
- 専用Access DBの35行を5重結合するSELECTを開始後、別経路のスクリプト停止フラグを設定。現在のSELECTが完了し、後続UPDATEは実行されず、別接続で値が変化していないことを確認。
- 同時に同じファイルの別接続で短いSELECTを実施したところ、個別試験2回で約1809ms・1799msかかった。2回目は短いSELECTが戻った時点で重いSELECTも終了しており、別接続が即時に応答するとは確認できない。ドライバー側の直列化等は原因候補であり未確定。これは画面操作やDB側キャンセルの実証ではない。
- 個別試験成功、専用Access実DB回帰19件成功・1件対象外。Oracle実DB、実画面、DB側キャンセルは未完了。変更は `core/tests/odbc.rs` と記録のみ、製品・インストーラー変更なし、追加依存なし。

## 接続後のメタデータ待ち改善（2026-11-20）
- 接続時に補完用スキーマ全件を取得せず、最初の補完要求時に読み込む。SQL実行から自動接続した場合、ツリーの取得はSQL終了後に開始する。これにより、初回SQLの前にメタデータ取得が接続を占有する経路を減らす。補完取得失敗は従来どおり通知し、同時要求は共有する。
- UIテスト90件成功。未取得スキーマの初回取得と同時要求共有、接続がスキーマ取得を待たないこと、SQLからの自動接続でSQLがツリー取得より先に実行されることを確認。実DB・実画面の性能検証は未実施。ODBC側の実行中SQLキャンセルは未実装。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-lazy-schema-preview-20261120-setup.exe` 作成。SHA-256 `FE13AD38BCB2DF83513327094A8B0F0C8DE82E8DD53DDB860BB0C24C08D026F2`。インストール・別PC・実画面は未検証。

## 接続使用中のSQL待機防止（2026-11-20）
- ツリー・補完などが接続を占有中の場合、SQL実行と実行計画を即時拒否し、自動待機・後続実行しない。実行中表示と英語メッセージも実際の挙動に合わせた。SQLiteのTauri試験で拒否後にUPDATEが行われず、明示的な再実行では実行できることを確認。専用Access DBでも拒否後に元の値が残ることを確認。
- Tauri通常23件、UI97件、専用Access個別試験1件成功。初回のAccess個別試験スクリプトはWindows PowerShellによるUTF-8解釈でテスト名が無視され、対象外のネットワーク依存試験4件が必要環境未設定で失敗した。先頭コメントをASCIIに修正し、対象試験のみで再実行成功。調査のための環境変数未設定での直接試験も失敗した。いずれも対象外試験の成功を意味しない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-busy-guard-preview-20261120-setup.exe` を作成。SHA-256 `6C37AF0D032EFA4A49AB3F88B0AA02555623C5278A1522566726F9C71CD5A4BB`。インストール、実画面、Oracle実DB、Access/OracleのDB側停止は未検証または未実装。追加依存なし。

## ODBC安全キャンセルAPI候補の調査（2026-11-20）
- Apache-2.0の `rs-odbc`（https://github.com/mversic/rs-odbc、調査時コミット `676297bebabbc14705e501a40b667130abdc00ea`）にSQLCancelHandleの公開APIがあることを確認。ただし既存odbc-apiのステートメントを同ライブラリへ安全に移せるAPIは確認できず、公開版の生ハンドル変換はunsafeを要求する。既存Access実装を置換する場合はバインド・結果型・Tx・カタログを再実装し、実DBで検証する必要がある。
- 別ディレクトリで現行ソースのビルドを試したが、Rust 1.96環境では依存co3 0.7.4が未安定APIでコンパイル失敗。宣言下限co3 0.7.0でも同じ失敗。公開済みrs-odbc 0.2.0は現行ソースと依存構成が異なるため、同じ挙動と判断しない。実DBキャンセル試験は未実施。
- 候補は製品に追加していない。製品の追加依存なし、製品コード・インストーラー変更なし。Access/OracleのDB側停止と実画面・Oracle実DBは未完了。

## SQLite単一結果の容量制限（2026-11-20）
- SQLiteの単一結果にもODBCと同じ概算32MiB上限を適用し、容量超過時は行を追加せず警告と打ち切り状態を返す。バインド付きSELECTと未バインドSQLの両経路に適用。
- 専用SQLite DBで大量SELECTの打ち切り後に同じ接続を再利用できること、UPDATE RETURNINGの打ち切り後に512行の更新をTx内で確認しロールバックできることを検証。新規2件成功、コア全機能通常109件成功・73件対象外。実画面・SQLite以外の新たな単一結果上限は未確認または未実装。1行の変換中のピークや巨大バイナリを含むプロセス全体の厳密なメモリ上限ではない。追加依存なし。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-sqlite-result-limit-preview-20261120-setup.exe` を作成。SHA-256 `B8980A704668FDD8C8E1F8EA202A70CB136B77C5E423DE8CC7417FBBDF2AD36A`。実インストール・別PCは未検証。Access/OracleのDB側停止とOracle実DBは未完了。

## MariaDB/MySQL単一結果の容量制限（2026-11-20）
- MySQL/MariaDBの単一結果に概算32MiB上限を適用。バインドあり・なしで取得を打ち切り、警告を返し、トランザクション状態を不明として明示的なロールバックを要求する。1行の変換やDBからの受信中のピークを厳密に制限するものではない。
- 専用MariaDB 11.4.13 x64で容量上限、Tx状態不明、ロールバック後の再実行を確認。実DB回帰19件成功。初回回帰は認証用の試験設定が不足し1件失敗したため設定を補って全件再実行した。コア通常109件成功、対象外74件。MySQL実DB・Oracle・実画面は今回未検証。追加依存なし。
- 専用MariaDBサーバーは停止・サービス登録解除済み。試験用 `D:\SafeSQL-mariadb-limit-test-20261120` の削除は自動承認審査により「ポリシーによりブロック」と拒否され、データディレクトリが残存。再試行していない。
- 検証用インストーラー `dist/SafeSQL_0.1.0_x64-mariadb-result-limit-preview-20261120-setup.exe` を作成。SHA-256 `A54C7130CEA1CE05A3B6986AB9009174D2D05AC1354FBADC7DD4C68E275AE3B3`。実インストール・別PCは未検証。Access/OracleのDB側停止は未完了。

## MySQL容量制限の実DB検証（2026-11-20）
- 専用MySQL 8.4.0 x64で概算32MiBの単一結果制限を、バインドあり・なし、Tx状態不明、明示的ロールバック後の再実行まで確認。MySQL実DB回帰18件成功・MariaDB専用1件対象外。
- 初回の全体回帰は専用ファイル出力テストのサーバー設定不足で1件失敗。サーバーの出力先を専用ディレクトリに限定し、試験プロセスのTEMPとTMPも同ディレクトリに設定して再実行し成功。試験サーバーは停止・登録解除済み。既存の専用MySQLデータは削除していない。
- 製品コード・インストーラーへの追加変更なし。先行の `dist/SafeSQL_0.1.0_x64-mariadb-result-limit-preview-20261120-setup.exe` に対象変更を収録済み。Oracle実DB・実画面・Access/OracleのDB側キャンセルは未完了。追加依存なし。

- 2026-11-20: PostgreSQL の単一結果に概算32 MiB上限と警告を追加。専用 PostgreSQL 15 実DB回帰16件、core通常回帰109件成功。実画面・インストーラー検証と Access／Oracle のDB側キャンセルは未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: Access の重い SELECT で System.Data.Odbc Cancel を対照試験。停止要求後に成功扱いで不正確な結果0が3回返ったため、製品実装にそのまま採用しない。詳細は phase-12-cancellation.md。Access／Oracle のDB側キャンセルは未完了。

- 2026-11-20: ODBCの影響行数取得不能を0行と区別して日英表示。core通常110件、UI97件、専用Access実DB19件成功。Oracle実DB・実画面およびDB側キャンセルは未完了。詳細は phase-13-access-oracle.md。

- 2026-11-20: ODBCのコミット／ロールバック応答不明と設定復元失敗を区別して案内。Access実DBでSQLエラー後の復旧を確認。コミット時通信断、Oracle実DB、DB側キャンセルは未検証または未実装。詳細は phase-13-access-oracle.md。

- 2026-11-20: 公開版 rs-odbc 0.2.0 はビルドできるが文ハンドルが Sync でなく、unsafeなしの別スレッド停止にはそのまま使えないことを型検査で確認。詳細は phase-12-cancellation.md。DB側停止は未完了。

- 2026-11-20: 専用Accessで未コミット更新中の重いSELECTにCancelを要求し、要求あり・なし各3回でロールバックと値復元を確認。ただし要求後のSELECTは不完全な0を成功として返す。製品のDB側停止は未実装。詳細は phase-12-cancellation.md。

- 2026-11-20: 専用Access実DBでodbc-api非同期ポーリングを試したが、ドライバーがHYC00を返し未対応。Oracle実DBとDB側キャンセルは未検証・未実装。詳細は phase-12-cancellation.md。

- 2026-11-20: DB側停止要求とSQL成功応答が競合した場合に結果を不明扱いして後続文を停止。模擬ドライバーと通常回帰111件、Access既存停止試験1件成功。Access／OracleのDB側停止自体は未実装。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBC専用ワーカーを試作。専用Accessで停止要求連打、後続SQL拒否、Txロールバックと値復元を3回確認。製品未接続、DB側停止完了・Oracle・実画面は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作で位置バインドと複数行取得を追加し、専用Accessで日本語・NULL・高精度小数・1000行上限・停止後の復旧を確認。製品未統合、Oracle等は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作に影響行数付き更新・コミットを追加。専用AccessでNULL・小数バインド、再接続後のコミット値、停止後ロールバックを確認。製品未統合、Oracleとブロック中コミットは未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作のTx操作を入力受付と分離し、擬似遅延中の停止要求応答と別SQL・切断の拒否を専用Accessで確認。実ロック待ち・Oracle・製品統合は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作でCancelの人工遅延中も停止待ちを通知し接続再利用を拒否することを専用Accessで確認。実際の無期限停止・Oracle・製品統合は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作の長文を分割取得し、専用Accessで10万文字上限とバイナリ元長を確認。厳密なメモリ上限、Oracle、製品統合は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: RustとODBCワーカー試作の結合試験で、専用Accessの停止要求・ロールバック・再利用と高精度小数のExcel読み戻しを確認。製品未統合、Oracle・実画面は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作で未コミット・状態不明時の通常切断／終了を拒否。専用Accessで接続継続と明示破棄後の再接続を確認。製品統合・Oracleは未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作で.NET小数バインドの丸めを検出して実行前に拒否。専用Accessでデータ不変とDECIMAL(28,4)保持を確認。Oracle 38桁対応と製品統合は未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作で小数を.NET Decimalへ丸めず文字列取得し、専用AccessでDECIMAL(28,4)・NULL・Excelを確認。Oracle 38桁・製品統合は未検証。失敗試験の一時ロックファイル5件は残存。詳細は phase-12-cancellation.md。

- 2026-11-20: 未コミットの切断・削除確認と停止／ODBC結果不明の案内を英語化。UI自動98件成功。画面全体の英語化、実画面、OracleとDB側停止は未完了。詳細は phase-13-access-oracle.md。

- 2026-11-20: 専用Accessの実ロック待ちでワーカー試作に停止要求。3回とも結果不明を返した後、切断後の新規接続でUPDATEが残存。停止要求だけで取消を断定できない。Oracle・製品統合は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: 専用Accessの明示Tx・ロック競合で、停止要求後の明示ロールバックで元値、対照コミットで更新値を新規接続から各3回確認。Oracle・製品統合は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカーのRust通信を無効初期値の実験用featureへ切り出し、専用Accessの停止・復旧・Excel結合試験と通常回帰111件を確認。製品ドライバー未統合、Oracle・実画面は未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: 実験用ODBCワーカー応答を検証してQueryResultに変換。専用Access→Excelと模擬大数・不正応答を確認、通常回帰113件成功。Oracle実DB・製品統合は未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: 実験用ODBCワーカーへの型付きバインド要求をRustで構築。専用AccessでSQLと値の分離、停止・復旧・Excel結合を確認。Oracle実DB・製品統合は未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: ODBCワーカー試作に停止要求失敗通知とRust側状態追跡を追加。専用Accessで人工失敗と復旧を確認。製品統合・Oracle実DBは未検証。詳細は phase-12-cancellation.md。

- 2026-11-20: 実験用ODBCワーカーにRustの実行調停を追加。専用Accessで待機継続・別スレッド停止・ロールバック・Excelを確認、通常回帰115件成功。Session／UI統合・Oracleは未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: 専用Accessの試作ワーカーで停止失敗を人工注入し、Rust実行オブジェクトが停止失敗と結果不明を保持することを対照試験で確認。製品統合・Oracleは未完了。詳細は phase-12-cancellation.md。

- 2026-11-20: 実験版のWindows実画面と専用Accessで停止要求と後続UPDATEの抑止を確認。停止後は状態不明となり、ロールバックで復旧できなかった。正式対応は未完了。詳細は docs/work/phase-12-cancellation.md。

2026-11-20 追記: 複数DB結合のTauri実行境界を追加。SQLiteで結合・競合拒否・停止後のトランザクション維持を検証し、Tauri自動試験27件成功・7件環境依存で対象外。画面統合、ODBC取込中のDB側停止、未対応DB・型、実画面とインストーラー・別PC検証は未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追記: 複数DB結合のSQLから保存済み接続IDを解決する境界を追加。同名・ID重複・未登録を拒否。Tauri自動試験28件成功・7件環境依存で対象外。画面未統合、実DBでの停止と最終版の実画面・インストーラーは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追記: 複数DB結合のチェックボックスと実行・停止・結果表示を接続。接続済みの参照先と単一SELECTが必要。SQLiteの型・照合順序が適用され、Access高精度小数などとOracle取込は未対応。UI自動試験118件成功、Tauri check成功。実画面・Excel・インストーラー・別PCは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追記: 複数DB結合の進捗に取込・インデックス作成・SQLite検索の段階を追加し、ODBCの停止待ちを明示。UI120件、Tauri28件、コア92件の自動試験成功。実画面とODBC取込中の停止、インストーラーは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追記: 複数DB結合に時点のずれ・SQLiteの比較規則の警告を追加。通常Excel出力の各シートへ警告と取得上限による打切りを記載し、分割シートを読み戻して確認。SQLite結合7件、コア93件、UI120件成功。実画面・インストーラーは未検証。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追記: 長いセルの取得時の切詰めを不完全な結果として警告し比較を拒否。Excelのセル上限超過も通常出力で警告し比較エビデンスでは拒否。SQL Serverに結果容量上限を適用したが実DBでの検証は未実施。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-20 追検証: SQL Server 2022専用実DBで結果容量上限・警告と、同一接続・トランザクションでの後続SELECT・ロールバックを確認。SQL Server回帰14件成功、専用コンテナー削除済み。実画面・停止・インストーラーは未検証。詳細は `docs/work/phase-7-sqlserver.md`。

2026-11-20 追検証: 専用Access実DBで長文の切詰め警告と比較拒否を確認。Access実DB回帰27件成功・1件対象外。Oracle長文の同条件と実画面・インストーラーは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20 追検証: 専用Oracle 26ai Free Lite・ODBC 23.26で100,001文字CLOBの切詰め・警告・比較拒否と後続SELECTを確認。Oracle実DB回帰12件成功、専用コンテナー削除済み。実画面・停止・インストーラーは未検証。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-20 追記: 試作ODBCワーカーで長文が切り詰められた際、結果を不完全として警告・比較拒否するよう修正。専用Access実DBの試作回帰13件成功。標準版統合、Oracle試作ワーカーの同条件と実画面は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20 追記: 試作ODBCワーカーの結果を分割受信する検証基盤を追加。順序・列・件数・総容量を検査し、不正な途中結果を返さない。単体試験3件成功。送信側と実行経路には未接続で、既存の1,000行・約1 MiB上限は変わらない。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20 追記: 試作ODBCワーカーへ分割送受信を統合。専用Accessで1,225行・約2.6 MBの長文と受信中の停止を確認し、実DB試作回帰15件・試作Tauri境界2件が成功。上限は10万行・概算32 MiB。Oracle実DB、標準版統合、実画面・インストーラーは未検証または未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20 追検証: 専用Oracle 26ai Free Lite・ODBC 23.26の試作ワーカーで1,500行・約1.5 MBのCLOBとチャンク受信後の停止を確認。Oracle試作回帰9件成功・1件対象外、専用コンテナー削除済み。標準版統合・実画面・インストーラーは未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20 追記: 試作ODBCワーカーへ呼出元の結果行数上限を伝えるよう修正。専用Access・Oracleで0行、上限ちょうど、超過の区別を確認。試作実DB回帰はAccess15件、Oracle9件成功。標準版統合と実画面は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-20 追記: ODBCワーカーのソースを製品側へ移し、試験用フックを除いたx64ビルド手順を追加。通常ビルドのワーカーで専用Accessの大量結果試験成功、試作回帰15件成功。ACEインデックス取得が1回失敗し再実行成功、原因未確定。アプリ既定経路・インストーラーへの統合とOracle通常ビルドの検証は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21 追検証: 診断フックなしx64ワーカーで専用Oracle 26ai Free Lite・ODBC 23.26の分割受信・停止・Tx等9件成功・1件対象外。専用コンテナーと一時ワーカーを削除。アプリ既定経路・インストーラーへの統合とACE取得失敗の原因は未完了。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21 追記: 配布候補機能でアプリ横の固定名ODBCワーカーを起動し、不在時はエラーにする構成と候補NSIS用設定を追加。専用Accessで候補経路の更新・ロールバックを確認、候補Tauri自動試験30件成功・13件対象外。候補ではAccess複数DB結合の取込が未対応のため標準版へ切替不可。NSIS生成・実画面・Oracle候補経路は未検証。詳細は `docs/work/phase-12-cancellation.md`。

2026-11-21 追記: 配布候補でのAccess結合取込に向け、専用AccessでODBC型を確認し、長文・バイナリを保持する受信検証基盤を追加。コア単体99件成功・4件対象外。送信・SQLite取込・日時精度検査・未コミット値の実DB検証は未完了で、候補版のAccess複数DB結合はまだ利用不可。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21 追記: 試作ワーカーの同一Access接続からの結合用分割送信を追加。未コミット値・真偽値・日時・長文・バイナリ保持と秒未満日時・小数の拒否を専用実DBで確認し、試作回帰17件成功。Rust実行・SQLite取込・停止との統合は未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21 追記: 試作ワーカーのAccess結合取込をRust・一時SQLite・候補Tauri境界へ統合。専用AccessとSQLiteで未コミット値を使うJOIN、ロールバック、停止、未対応型の理由を確認。試作実DB回帰20件、候補Tauri境界3件成功。実画面・インストーラー・通信断、Oracle結合取込、結合中の強制終了は未完了。詳細は `docs/work/phase-16-federated-query.md`。

2026-11-21 追記: 複数DB結合中の取込先を世代付きで追跡し、古い確認の拒否と操作中の接続切替防止をコアへ追加。コア単体101件・SQLite停止1件成功。Tauri・確認画面・Access実DBとの統合は未完了。詳細は `docs/work/phase-16-federated-query.md`。
2026-11-21 追記: 製品用 Oracle ODBC ワーカーの大きな整数パラメータを Numeric でバインドするよう修正し、専用 Oracle DB と Access 回帰で確認。Oracle `VARCHAR2` の日本語が DB 内では正常でもワーカーで文字化けする問題を発見し、`FWC=T` では改善しなかった。高精度数値と日本語の Excel 読み戻し総合試験は失敗のまま、原因調査が必要。Oracle 正式対応・実画面・インストーラーは未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 製品用ワーカーの文字化けを切り分け。試験プロセスの日本語 NLS 設定で日本語・高精度数値・Excel 読み戻しは通るが、補助平面文字は置換されるため製品へ設定を適用していない。総合試験に失敗例を追加し、Unicode 全体の取得方法を引き続き調査する。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: 専用 Oracle 実DBで `SQLBindCol(SQL_C_WCHAR)` の事前バインドを診断し、NLS_LANG 未設定でも短い式の日本語・補助平面文字・NULL を取得できた。製品用停止ワーカーへの統合、同一 Tx・長文・数値・停止・Excel の確認は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 専用実DBで通常 Rust ODBC 経路の `VARCHAR2 BYTE` に日本語・補助平面文字を SQL とパラメータで登録し、同一 Tx 内の取得・NULL・ロールバックを確認。製品用の停止可能ワーカーには未統合で文字化けは残る。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 製品用ワーカーのクエリ結果に文字置換の可能性を警告し、Excel にも記載、比較エビデンスを暫定拒否。専用 Oracle / Access と比較・Excel・日英翻訳の自動試験を確認。文字化けの根本修正、実画面・インストーラーは未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 製品用ワーカーの専用実DB試験で、日本語・補助平面文字の SQL リテラルとパラメータの格納、同一 Tx 内確認とロールバックを DB 側で検証。読み出し時の文字置換と比較拒否は残る。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: 安全な Rust ODBC を別の試験プロセスで動かし、専用 Oracle 実DBで日本語・補助平面文字・NULL・同一 Tx の未コミット値とロールバックを IPC 越しに確認。停止・通信断・製品統合は未実装で、現行製品ワーカーの文字置換問題は残る。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: 専用 Oracle 実DBの独立診断で Unicode 列の事前バインドと同一接続の SQLCancel を確認し、停止後に未コミット行を確認してロールバックできた。製品ワーカーへの統合、ロック待ち・更新停止・通信断・実画面は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 用の試験的な複数列 Unicode バインドリーダーを追加。専用実DBで2行3列の日本語・補助平面文字・NULL・38桁数値と上限超過時の拒否を確認。長文取得・停止との統合・製品プロトコルは未対応で現行製品の文字置換は残る。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 試作バインドリーダーの 5,000文字 ASCII CLOB は取得できたが、補助平面文字を含む長文 CLOB は置換され実DB試験失敗。DB 内の UTF-8 バイトは正常で、試作は不完全な値を返し得るため製品統合禁止。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 専用実DBで試作バインドリーダーの NCLOB は補助平面文字を保持、CLOB は既定・試験用 UTF-8 の両設定で不一致。試作は未検証 CLOB を既定拒否し、製品統合は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: 現行コードと ODBC ワーカーを含む試用 NSIS `dist/SafeSQL_0.1.0_x64-odbc-unicode-warning-preview-20261121-setup.exe` を生成。コア・UI・Tauri 自動試験と同梱一覧を確認。Oracle 文字置換は未修正、インストール・実画面・別PCは未検証。詳細と SHA-256 は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle CLOB のバイナリ取得は専用 DB の既定 NLS では UTF-8 原文と不一致。試験プロセス限定 AL32UTF8 では固定値が一致したが、Windows での適合条件と他の構成は未検証のため製品には適用しない。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle 実DBで `FWC=T` と Unicode 事前バインドを併用しても CLOB は不一致。FWC で CLOB と NCLOB が同じ ODBC 型 -10 になるが、試作のネイティブ型名確認は CLOB を拒否した。製品統合は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle CLOB 試作の報告長位置を検証し、既定 NLS と試験用 AL32UTF8 の両方で、短い取得長の位置に実際の終端があることを確認。単にバッファを余分に読む方法では復元できず、製品統合は未完了。詳細は `docs/work/phase-13-access-oracle.md`。

2026-11-21 追記: Oracle の文字置換警告がある SELECT 結果は比較用に再実行せず中止し、再実行後の警告も全結果をキー選択前に検査。UI自動試験129件成功。実画面・今回のインストーラーは未検証・未更新。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21 追記: 分離アプリと専用 Oracle で比較警告の画面試験を準備し、アプリ起動と専用接続表示を確認。別アプリの Windows セキュリティ確認が重なり操作を中断し、比較は実画面未検証。専用 DB と資格情報は削除、専用 WebView キャッシュの再帰削除は自動審査で拒否され残置。詳細は `docs/work/phase-11-comparison-evidence.md`。

2026-11-21 追記: 警告付き結果のコピー・Excel 出力後に注意を表示し、クリップボード失敗を成功通知で上書きしないよう修正。UI自動試験131件成功、実画面・今回のインストーラーは未検証・未更新。詳細は `docs/work/phase-2-excel.md`。


2026-11-21 追記: 接続削除時に資格情報の削除失敗を通知し、設定ファイル保存失敗時は旧資格情報を復元する修正を追加。強制終了時の整合性と別プロセス間排他は未保証。RC5には含まれない。画面操作・実機通し確認は改修後にまとめて実施する。

2026-11-21 追記: 接続設定の読込でNotFound以外のエラーを空設定として扱わない修正を追加。回帰試験1件成功。実際のアクセス拒否と共有先障害の検証、製品版と画面確認は未実施。RC5には未反映。

2026-11-21 追記: 画面確認前の区切りとして、接続設定と資格情報の修正を含むRC6を作成。専用PostgreSQL、MySQL、MariaDB、SQL Server、Accessを再試験し、RC6同梱Accessワーカーでも停止・ロールバックとExcel精度を確認。RC6のインストール・Windows実画面・別PC確認は未実施。詳細は `docs/RELEASE_NOTES_0.1.1.md` と `docs/work/quality-commercial-0.1.md`。

2026-11-21 追記。RC6の日本語セットアップと既存版検出を確認。抽出したRC6の実画面でSQLite接続・ツリー・SELECT・更新とROLLBACK・停止・同じ接続での再実行・Excel保存と読み戻しを確認。起動時幅で停止ボタンの右側が切れる。現PCには0.1.0があり上書きは未実施。別PCへのインストール、他DBの実画面は未検証。詳細は docs/work/quality-commercial-0.1.md。

2026-11-21 追記。RC7を固定し停止ボタンの見切れを修正。SQLite、Access、PostgreSQL、MySQL、MariaDB、SQL ServerのWindows画面・TSV・Excel精度を確認。SQLiteとMySQL/MariaDB/SQL Serverの停止後の後続更新抑止、専用PostgreSQLのCOMMIT応答消失時の結果不明を確認。RC7の日本語セットアップは既存版検出まで。別PC実インストールと復旧・切り戻しは未実施。詳細は docs/work/quality-commercial-0.1.md と docs/RELEASE_NOTES_0.1.1.md。

2026-11-21 追記。ユーザーからRC7の実機確認はすべて正常との報告を受領。テーブルタブ再利用、SQLのドロップと読み取り専用ファイルの編集、SQLite・Accessの参照ボタンを実装しRC8を生成。ビルド、UI151件、アプリ41件、Edgeのドロップイベントと編集・保存・参照の連携確認が成功。RC8の実インストールとExplorerのドラッグは未実施。詳細は docs/work/phase-10-file-io.md。
