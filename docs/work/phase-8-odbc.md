> **要約（2026-11-22整理時点）**
>
> - ODBC／Accessのメタデータ・型・精度・Tx・停止等の実装と専用DB試験の履歴。
> - WindowsのAccessには64bit ACE等が必要。汎用ODBCの未検証制限を、この整理で解除しない。
> - 後続のOracle修正・ワーカー同梱と全DB試験は [oracle-managed-and-all-db.md](oracle-managed-and-all-db.md) を参照。
> - 以下の詳細本文は変更せず保持しています。

# フェーズ8: ODBC

## RC5同梱ワーカーのAccess高精度小数（2026-11-21）

- RC5から抽出した実際のワーカーと専用Accessファイルを用い、DECIMAL(28,4) の `12345678901234567890.1234` が取得結果とExcelの文字列セルで一致することを新しい自動試験で確認。対象1件成功。
- テスト: `core/tests/odbc_worker_bridge.rs`。製品コード・依存ライブラリーの変更なし。RC5のインストール・SafeSQL実画面・別PCや他の数値範囲は今回未検証。

- 追加検証（2026-11-21）: RC5インストーラー内のワーカーを抽出し、専用Accessで空DB・ビュー0件/1件・停止後の状態不明とロールバックの3対象試験に成功。別途ビルドした実行ファイルとはハッシュが異なるため、配布物内の実物を確認した。インストール・実画面・別PCは未検証。詳細は `release-0.1.md`。

## Accessワーカーの空DBと主キー・停止の追加回帰（2026-11-21）

- RC5と同じソースから作成した製品用ワーカーと新規の空Accessファイルで、テーブル0件・ビューなし・空の補完スキーマを正常取得できることを対象試験で確認。追加したのはテストコードのみで製品コード・依存変更なし。
- 別の試験用ビルドのワーカーと専用Accessで、複合主キー列順・同名インデックス・ビュー・スキーマ、未コミット更新中の停止・ロールバック・再利用を含む既存統合試験1件が成功。試験用ワーカーにはテスト設定が含まれるため、製品ワーカーの性能や全クエリの停止保証ではない。
- 新規の空DBは `D:\SafeSQL-access-empty-catalog-rc5-20261121.accdb` に残存。実画面・RC5インストール・別PCは未検証。停止された画面操作は再開していない。

## ビューのないAccessファイルのワーカーツリー修正開始（2026-11-21）

- 修正・実DB試験: 空のViewsを正常な0件として返すよう変更。修正前ワーカーでは専用Accessで回帰試験が失敗し、修正後はビュー0件・1件の両方の取得と後続SELECTが成功した。長時間クエリの停止要求後に状態不明とし、ロールバック後に元の値を確認するワーカー試験も成功。これは今回の専用クエリの結果であり全SQLの即時停止を保証しない。
- 試験時の失敗: 停止試験は修正前にViews取得で停止要求前に失敗。追加回帰の初回はAccess ODBCが `DROP VIEW` を拒否し失敗したため、使い捨て専用コピーを用いてビューを残す方式にして成功した。専用コピーと単独ワーカーはDドライブに残存。
- 全体回帰・ビルド: 整形、全機能コア試験、Clippy、UI148件、アプリ試験とRC5インストーラービルド成功。RC5のインストール・実画面・別PCは未検証。RC4以前は今回の修正なし。依存追加なし。

- 依頼: 配布候補ワーカーの実DB回帰で見つかったツリー取得失敗を修正し、停止試験を再実行する。
- 現象: ビュー0件の専用Accessで、ワーカーのViews取得が空の行集合を失敗と判定し、停止試験が停止要求前に中断した。作業用ファイルのみで再現。
- 完了条件: 空のメタデータ一覧を正常として扱い、ビューがないAccessとビューがあるAccessのツリー回帰、停止の実測、既存回帰と配布候補への反映を確認。実画面はユーザーが停止したため再開しない。
- 変更予定: `src-tauri/worker/SafeSqlOdbcWorker.cs`、専用ワーカー実DBテスト、作業記録、引き継ぎ、候補インストーラー。

## Access エラー・ロックと後続文停止の回帰（2026-11-21）

- 専用Accessコピーで、SQLエラー後にTx状態不明としロールバック後に再利用、ロック競合後の復旧、実行中の文の終了後に後続UPDATEを中止、読み取り専用の直接更新拒否の4対象試験が成功。
- ロック競合の再試験では、別接続のUPDATEは約2166ms後にエラーとなり、状態不明の後のロールバックと再照会で復旧を確認。実測値は保証ではない。
- 後続文停止の試験は現在のODBC呼び出しの終了を待つ方式であり、DB側の即時キャンセルや配布ワーカー・実画面での動作を証明しない。画面操作はユーザーによる停止後、再開していない。追加依存なし。

## Access 主キー・精度の実DB回帰（2026-11-21）

- 状態: 一部完了。専用Accessファイルのコピーで、複合主キーと同名インデックス、特殊名の生成DDL、スキーマ取得時の未コミット変更保持、日本語パラメータとTx、通貨型・高精度小数のJSON/Excel往復の対象6試験が成功。ODBCによるSQLとACE OLE DB補助接続を用いた自動試験で、配布ワーカー・実画面経由ではない。
- 高精度小数試験は初回、事前に必要な `safesql_precise` 表を作成しておらず `42S02` で失敗。専用コピーに DECIMAL(28,4) の表と試験値を作成し、再実行で成功した。コピーは `D:\SafeSQL-access-phase8-audit-20261121.accdb` に残存。追加依存なし。
- ユーザーが停止した画面操作は再開していない。Accessの全データ型、RC4製品インストーラー経由の実画面、他PCは未検証。

## Accessツリー更新時の反映遅延案内開始（2026-11-20）
- 依頼: `docs/specs/06-catalog-tree.md` のツリー更新について、実DBで観測した別接続の反映遅延を利用者に知らせる。
- 完了条件: Accessの更新時に遅延の可能性を案内し、接続やトランザクションを変更しない。他DBの案内は維持する。実画面は別途確認する。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessツリー更新時の反映遅延案内（2026-11-20）
- 状態: 一部完了。Accessのツリー更新時、別接続での変更が反映されるまで時間がかかる場合がある旨を表示する。自動再接続やトランザクション変更は行わない。
- 検証: UI自動テスト66件成功。更新時に親データを読み直し、Tx状態を保って案内することをDOMスタブで確認。Tauriデバッグビルド成功。実DBでの遅延自体は直前の専用ファイル試験で確認済み。
- 未検証・申し送り: 実画面の案内表示、別PC、反映時間の上限は未確認。既存インストーラー候補には未反映。コア・実DBの再テストは今回未実行。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Access別接続のスキーマ更新調査開始（2026-11-20）
- 依頼: 同じAccessファイルに別接続で作成されたテーブルが、既存接続のツリーに直後に現れない現象を調べる。
- 完了条件: 専用ファイルで取得・SQL実行・待機・再接続を比較し、必要な環境とトランザクションへの影響を記録する。
- 変更予定: 再現用スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。必要な修正は安全性を確認してから行う。

## Access別接続のスキーマ更新調査（2026-11-20）
- 状態: 一部完了。専用Accessファイルで、接続済みのODBC接続は別接続で新規作成したテーブルの列を直後には取得できず、そのテーブルのSELECTも失敗した。同接続を開き直すと取得でき、開き直さず待機した別接続でも8秒後には取得できた。
- 検証: `core/tests/access_schema_visibility.ps1` で `initial_columns=0`、`initial_select=failed`、`reopened_columns=1`、`waiting_connection_columns_after_8_seconds=1` を確認。専用ファイルは削除済み。8秒は今回の観測値であり、反映時間の保証ではない。
- 判断・申し送り: 自動再接続は未コミットのトランザクションを失わせるため実装しない。ツリー更新で見えない場合は、操作を一旦待って再更新し、それでも見えなければ未コミットの変更を処理してから手動で再接続する。Accessの他バージョン、反映上限、実画面は未検証。
- 変更: `core/tests/access_schema_visibility.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード変更・追加ライブラリなし。

## Access特殊名の複合主キーDDL対応開始（2026-11-20）
- 依頼: 二重引用符を含むAccess複合主キーについて、既存の生成中止を解消できるか `docs/specs/00-overview.md` の識別子引用規則に従い検証する。
- 完了条件: 安全に生成可能な場合はDDLを作成し、専用Access実DBと画面の文選択・パラメータ解析で確認する。未対応の識別子と実画面の状態を記録する。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access特殊名の複合主キーDDL（2026-11-20）
- 状態: 一部完了。二重引用符を含むAccess複合主キーも、テーブル作成後に主キーインデックスを追加するDDLとして生成できるようにした。Accessの角括弧内にあるセミコロン・パラメータ風文字列を、画面の文選択・解析で区切りやパラメータと誤認しない。
- 検証: 専用Access実DBで生成した2文をSession経由で実行し、二重引用符・セミコロン・予約語を含む2列の主キーを取得。列名中の削除文が別表を変更しないことを確認。Access実DBテスト10件成功・0件失敗・空DB用1件対象外（別途成功済み）。UI65件、SQLite生成DDL試験、Clippy・Tauriデバッグビルド成功。
- 失敗と改善: CREATE TABLEの複合制約では該当名をAccessが拒否。テーブル作成後の `CREATE UNIQUE INDEX ... WITH PRIMARY` は成功した。初回の結合試験では別の既存ODBC接続から直後に新規列を取得できず失敗したため、DDLを実行したSessionで取得・後片付けして再試験した。別接続でのスキーマ更新反映は引き続き要調査。
- 未検証・申し送り: 閉じ角括弧を含むAccess識別子は安全なSQLを確認できず生成を拒否。実画面、別PC、別接続によるDDL後の更新動作は未検証。既存インストーラー候補には本修正が含まれない。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Access生成DDLの実DB検証開始（2026-11-20）
- 依頼: `docs/specs/00-overview.md` の識別子引用に従い、画面のDDL生成処理を専用Accessファイルで確認する。
- 完了条件: 特殊な列名と主キーを保持し、列名内のSQLが実行されないことを実DBで確認する。実画面は別途扱う。
- 変更予定: `core/tests/odbc.rs`、必要な画面修正と試験、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。
- 作業中: 初回試験で生成DDLがAccessに拒否された。専用ファイルで比較すると、二重引用符を含む名前は角括弧引用、単一主キーは列内指定が必要な例を確認。Access以外のODBCの引用方法は変更せず、Access向けを調整する。

## Access生成DDLの実DB検証（2026-11-20）
- 状態: 一部完了。Microsoft Access ODBCドライバーを指定した接続では識別子を角括弧で引用し、単一主キーは列内、複合主キーは名前付き制約で生成する。他のODBCは従来の引用を維持する。
- 検証: 専用Access実DBで、二重引用符・セミコロンを含む単一主キー列と、セミコロン・予約語を含む複合主キーを生成DDLから作成。列と主キーを再取得し、列名中の削除文が別表を変更しないことを確認。Access実DBテスト10件成功・0件失敗・空DB用1件対象外（別途成功済み）。UI64件・SQLite生成DDL試験・コアClippy・Tauriデバッグビルド成功。
- 失敗と改善: 初回は他DB向けの二重引用と主キー句を使い、AccessでDDL実行に失敗。専用一時ファイルで引用・制約の組み合わせを比較し、Access向けに変更して再試験に成功。試験ファイルは削除済み。[MicrosoftのAccess SQL説明](https://learn.microsoft.com/en-us/office/vba/access/concepts/structured-query-language/create-and-delete-tables-and-indexes-using-access-sql)も特殊文字を含むフィールド名の角括弧引用を示す。
- 制限・申し送り: 閉じ角括弧を含むAccess識別子、および二重引用符を含む複合主キー列は、今回試した構文で安全なDDLを確認できず、生成せず理由を表示する。実画面、別PC、他のODBCドライバー実DBは未検証。既存インストーラー候補は未更新。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、`ui/tests/ddl_emit.cjs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## 主キー未取得時のDDL表示確認開始（2026-11-20）
- 依頼: `docs/specs/06-catalog-tree.md` の主キー未取得の案内に関連し、不完全なテーブル定義が完全なDDLとして示されないようにする。
- 完了条件: 主キー情報未取得時は理由を表示してDDL生成を中止し、取得できた場合は従来のDDL表示を維持する。実画面の検証状況を記録する。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 主キー未取得時のDDL表示（2026-11-20）
- 状態: 一部完了。主キーが取得できない列を含むテーブルでは、主キーを省略したDDLを完全な定義として表示せず、理由と再取得の案内を表示する。主キーを取得できた場合のDDL表示は維持する。
- 検証: UI自動テスト62件成功・0件失敗。取得不能時にDDL生成を中止し、取得後に主キーを含めることを確認。Tauriデバッグビルド成功。実画面での表示は未検証。
- 未検証・申し送り: ACE未導入・排他ロック時の実画面、他ODBCドライバー、別PCは未確認。既存インストーラー候補には本修正が含まれない。コア・実DBの再テストは今回未実行。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Access主キー取得不能からの復旧確認開始（2026-11-20）
- 依頼: `docs/specs/06-catalog-tree.md` に基づき、補助接続が失敗した場合に主キー情報が未取得と示され、復旧後に正しい主キーを取得できることを確認する。
- 完了条件: 専用Access実ファイルで失敗・復旧を確認し、実画面は別途扱う。
- 変更予定: `core/src/drivers/odbc.rs`（試験）、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access主キー取得不能からの復旧確認（2026-11-20）
- 状態: 一部完了。主キー情報が取得できない列に「主キー不明」を表示し、ツールチップにも従来の詳細を残す。取得後は通常の主キーマークを表示する。
- 検証: 専用Access実ファイルで、補助接続先を存在しないファイルに切り替えることで取得不能を再現し、接続先を戻して主キー取得が復旧した（実DBテスト1件成功）。UI自動テスト61件、コアClippy、Tauriデバッグビルド成功。
- 未検証・申し送り: ACE未導入環境・排他ロックの実画面、ツリー表示の実画面、別PCは未検証。既存インストーラー候補には修正が含まれない。通常の全件テストは今回未実行。
- 変更: `core/src/drivers/odbc.rs`（試験）、`ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Accessメタデータ取得不能時のツリー再試行開始（2026-11-20）
- 依頼: `docs/specs/06-catalog-tree.md` に従い、ACEが利用できない場合の案内と復旧後の再試行を可能にする。
- 完了条件: 取得不能の案内が検索中も消えず、案内を更新すると親DBの情報を再取得する。実画面の検証状況は別途記録する。
- 変更予定: `ui/app.js`、`ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessメタデータ取得不能時のツリー再試行（2026-11-20）
- 状態: 一部完了。インデックス取得不能の案内を検索中も表示し、案内の右クリック更新では親DBの情報を再取得するよう修正した。
- 検証: UI自動テスト60件成功。専用Accessファイルで、補助接続先を存在しないファイルに切り替えて取得不能を再現し、元に戻してインデックス取得が復旧することを確認（実DBテスト1件成功）。コア全ターゲットClippyとTauriデバッグビルド成功。
- 未検証・申し送り: ACE自体が未導入の環境、排他ロック時の実画面、検索・右クリックの実画面操作、別PCは未検証。既存インストーラー候補には本修正が含まれない。通常のコア全件テストは今回未実行。
- 変更: `ui/app.js`、`ui/tests/ui.test.cjs`、`core/src/drivers/odbc.rs`（テスト）、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Access主キーの追加接続に関する確認（2026-11-20）
- 既存ODBCだけでは主キー・インデックスを取得できず、ACE OLE DBの追加接続は取得可能だが、排他ロックやACE未導入時には利用できない。
- 2026-11-20: ユーザーが取得時のみの一時的なACE OLE DB追加接続を承認。ACE未導入・排他ロック中は未取得を表示する。`00-overview.md` と `06-catalog-tree.md` に例外を反映し、実装・実DB検証を進める。

## 同一ODBC接続のインデックス情報調査開始（2026-11-20）
- 依頼: 追加の物理接続や独自unsafeなしにAccessの主キー・インデックス情報を取得できる可能性を調べる。
- 完了条件: 専用AccessファイルでODBCの安全なメタデータAPIを調査し、実行結果と採用上の制約を記録する。
- 変更予定: 必要に応じてODBC関連コード・テスト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 同一ODBC接続のインデックス情報調査（2026-11-20）
- 状態: 未解決。専用Accessファイルに複合主キーと別の一意インデックスを作成し、同じODBC接続の .NET `GetSchema("Indexes")` を試したが、Accessドライバーは HYC00（オプション機能未実装）を返した。作成したテーブルは削除し、残存0件を確認した。
- 作業ログ: 最初の試行で表名を4番目の制約に誤指定した。制約一覧を確認すると表名は3番目であり、正しい位置で再実行しても同じ HYC00 だった。表名を省略すると .NET 側が必須制約不足として拒否する。
- 判断・申し送り: この環境の標準ODBCメタデータ取得をそのまま使う案ではインデックス取得を実現できない。Access主キー・インデックスは引き続き未対応。OLE DB補助接続には既記録の物理接続数と排他ロックの問題がある。他ドライバー・バージョンは未検証。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・依存追加なし。

## 最新コードのAccess実DB回帰確認開始（2026-11-20）
- 依頼: 実機で利用可能な専用Accessファイルを使い、最新コードの操作を再確認する。
- 完了条件: 日本語・パラメータ・ツリー・更新・Tx・切断・長文・バイナリの既存試験を実行し、主キーなど未対応項目は完了扱いにしない。
- 変更予定: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コードの変更は必要になった場合のみ。

## 最新コードのAccess実DB回帰確認（2026-11-20）
- 状態: 一部完了。専用Accessファイルを用い、日本語とパラメータ、ツリー、更新・コミット・ロールバック、切断時のロールバック、長文、複数行のバイナリ・NULL、読み取り専用判定の6件を実行し、すべて成功。
- 作業ログ: 読み取り専用試験の名前を最初に誤指定したため、テスト0件で終了した。実行件数を確認し、正しい名前で再実行して1件成功した。
- 未実施・既知の問題: 今回は保存済みクエリ、パスワード付きファイル、主キーの3試験は実行していない。主キー・インデックス取得とパスワード接続の仕様上の確認は未解決。Windows画面と別PCは未検証。
- 変更: 本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。製品コード・依存ライブラリの追加なし。

## 接続破棄の非同期処理開始（2026-11-19）
- 対象: ODBCの切断時にドライバーの同期的な切断・ロールバックが非同期ランタイムの実行スレッドを占有する問題。
- 完了条件: 明示的な接続解除・設定削除時のSession破棄をブロッキング用スレッドで待ち、同じ接続の再接続は破棄の完了まで待機する。
- 変更予定: `src-tauri/src/main.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 接続破棄の非同期処理（2026-11-19）
- 状態: 一部完了。接続解除・接続設定削除では、Sessionの破棄をブロッキング用スレッドで待機する。破棄完了まで同一接続のロックを保持し、別接続の操作は妨げない。破棄処理が失敗した場合はエラーを返す。
- 検証: Tauriテスト8件成功。接続破棄が別スレッドで実行されるテストと、専用Access実DBで未コミット更新が接続破棄時にロールバックされるテスト1件が成功。Tauri全ターゲットClippy、コア全ターゲットClippyとデバッグビルド成功。
- 未検証・申し送り: アプリ強制終了・異常終了時の接続破棄、低速なAccess以外のODBCドライバー、Windows画面での切断操作は未確認。Access主キー・インデックス取得は未解決。
- 変更: `src-tauri/src/main.rs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## ODBC同期処理の分離開始（2026-11-19）
- 対象: ODBCの接続、SQL、トランザクション、カタログ取得が非同期ランタイムの実行スレッドを直接占有する問題。
- 完了条件: 同期ODBC操作をブロッキング用スレッドへ移し、物理接続1本の操作は排他的に保つ。Access実DBと自動テストで検証し、残る制約を記録する。
- 変更予定: `core/Cargo.toml`、`core/src/drivers/odbc.rs`、必要なテスト・ロックファイル、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## ODBC同期処理の分離（2026-11-19）
- 状態: 一部完了。ODBCの接続、SQL、Tx、ツリー、補完スキーマ、生存確認をTokioのブロッキング用スレッドで実行し、物理接続はMutexで排他制御する。SQLやバインド値は処理用に所有し、独自の `unsafe` は追加していない。
- 検証: 専用Access実DBで通常のSQL・日本語・トランザクション・長文・バイナリ・読み取り専用の5テストが成功。Access接続の処理を待機させても単一スレッドの非同期実行が進むテスト1件も成功。コア全機能テスト73件成功・37件ignore、全ターゲットClippy、ODBC単独の `cargo check`、Tauriデバッグビルド成功。
- 未検証・申し送り: Windows画面での低速ドライバー操作、Access以外のODBCドライバー、接続破棄時の待機は未検証。Access主キー・インデックス取得とパスワード付きファイルの仕様例外は引き続き未解決。配布用リリース版は未更新。
- 変更: `core/Cargo.toml`、`core/src/drivers/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。新しい依存ライブラリはなく、既存TokioをODBC機能で有効化した。

## Access複数行のバイナリとNULLの実DB確認開始（2026-11-19）
- 依頼内容: Access ODBCのバイナリ長取得が複数行・NULL・日本語文字列の混在時も正しく動くか検証する。
- 完了条件: 専用Accessファイルに長さの異なる値を一時的に作成し、各行の値とNULLを独立に確認する。失敗時は記録して修正する。
- 変更予定: `core/tests/odbc.rs`、必要に応じてODBCドライバー、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access複数行のバイナリとNULLの実DB確認（2026-11-19）
- 状態: 一部完了。専用Accessファイルにバイナリ長1・12,345・512バイトとNULL、日本語文字列を含む4行を一時作成し、各行の長さ・文字列・NULLを正しく取得できた。テスト用テーブルは削除済み。
- 検証: `cargo test -p safesql-core --features odbc --test odbc access_binary_lengths_and_nulls_across_rows --offline -- --ignored --test-threads=1` は1件成功、7件対象外。`cargo fmt --all --check` 成功。製品コードは変更していない。
- 残件: Access主キー・インデックス取得、他のODBCドライバー・バージョン、Windows画面での一連の操作は未検証または未対応。
- 変更: `core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## Access主キーのOLE DB案の追加検証開始（2026-11-19）
- 依頼内容: `docs/specs/05-driver-odbc.md`、`06-catalog-tree.md`、共通の接続ルールに基づき、Accessの複合主キーと一意インデックスをOLE DBで区別する案を評価する。
- 完了条件: 専用の一時Accessファイルで複合主キー、一意インデックス、日本語・特殊文字の名前、ODBC接続中の挙動を確認し、採用上の制約と必要な判断を記録する。
- 変更予定: 必要に応じて `core/src/drivers/odbc/`、`core/tests/odbc.rs`、`core/tests/access_oledb_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。独自の `unsafe` は追加しない。

## Accessのビュー・保護ファイル検証開始（2026-11-19）
- 依頼内容: `docs/specs/05-driver-odbc.md` と `06-catalog-tree.md` のAccess接続・ビュー取得の受け入れ条件を検証する。
- 完了条件: 専用Accessファイルでビューのツリー・列・補完スキーマと、パスワードを別項目で渡す接続を確認し、不具合があれば修正する。主キーの代替方法も引き続き検討する。
- 変更予定: `core/tests/odbc.rs`、必要な `core/src/drivers/odbc/`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。パスワードは記録やコマンド出力に書かない。

## 依頼内容・完了条件
`docs/specs/05-driver-odbc.md` と `06-catalog-tree.md` に従い、Windows向けODBCドライバーとツリーを実装する。WindowsでのAccess実DBテストと、ODBC無効・Windows以外のビルド確認が完了条件。

## 変更予定ファイル
`core/Cargo.toml`、`Cargo.lock`、`core/src/drivers/`、`core/tests/odbc.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。

## 作業ログ・判断
- 2026-11-19: 仕様と既存の接続設定・ドライバーインターフェースを確認し作業を開始。
- ODBCは既定無効とし、Windows以外では明示的に未対応を返す。パスワードと接続文字列の秘密情報をログに出さない。

## 作業ログ（2026-11-19）
- Windows向けの接続、パラメータ、UTF-16のバッチ取得、トランザクション、SQLTables／SQLColumnsによるツリーとスキーマを実装した。ODBC接続文字列にパスワード属性がある場合、設定ファイルへの保存を拒否するようにした。
- 一時Accessファイルでテストし、Accessドライバーが64bit整数パラメータを拒否することを確認。32bit範囲内は値を保って渡し、範囲外はエラーとした。長い文字列は長文型パラメータとして渡す。
- `odbc-api` 10.2から30.1へ更新し、安全なSQLPrimaryKeys APIを使用。Accessドライバーは同APIにIM001を返すため、列一覧は表示し、主キー情報未取得をツールチップに明記する。主キーの受け入れ条件は未達。

## 状態
一部完了。Accessで基本の接続・SQL・ツリーは確認できたが、主キーとパスワード付きファイル等の受け入れ条件が未達。ODBC featureは既定無効。

## テスト結果
- 一時Accessファイルで `cargo test -p safesql-core --features odbc --test odbc -- --ignored --skip access_primary_key_is_reported`: 3 passed、0 failed、1 filtered。日本語、CRUD、commit／rollback、行数制限、長文、バイナリ長、テーブル・列・スキーマ、読取専用Sessionを確認。
- `cargo test -p safesql-core --features odbc --test odbc access_primary_key_is_reported -- --ignored`: 0 passed、1 failed。Access ODBCドライバーがSQLPrimaryKeysをサポートしない。
- `cargo test -p safesql-core --all-features`: 33 passed、0 failed、19 ignored。通常実行では実DBテストを無視する。
- `cargo check -p safesql-core --no-default-features --features odbc`: Windowsで成功。
- `cargo clippy -p safesql-core --all-features --all-targets -- -D warnings`: 成功。
- Windows以外でのfeature有効時のコンパイル: 未実行（対象ツールチェーン未導入）。

## 未実装・既知の問題・動作確認
- Accessの主キーはドライバーがSQLPrimaryKeysをサポートせず取得できない。その他のODBCドライバーのSQLPrimaryKeysは未検証。
- パスワード付きAccessファイル、ビュー、Oracle等、複数カタログ／スキーマの同名テーブル、ODBCドライバーによるread-only属性は未検証。現在のライブラリに安全なread-only属性設定APIがなく、Session側で更新を拒否する。
- 巨大なバイナリ長をドライバーが `SQL_NO_TOTAL` と返した場合は、長さを推測せずエラーにする。列数が多い結果で取得バッファを超える文字列もエラーにする。
- ODBCの呼び出しは同期処理であり、遅いドライバーでは実行スレッドをブロックする。ドライバー診断に秘密情報が含まれる可能性があるため、接続・SQLエラーの原文は表示していない。
- 一時Accessファイル `C:\Users\t-yam\AppData\Local\Temp\safesql-odbc-test-20261119.accdb` は残存。削除コマンドは実行環境のポリシーに拒否された。

## 変更ファイル・申し送り
`core/Cargo.toml`、`Cargo.lock`、`core/src/config.rs`、`core/src/drivers/mod.rs`、`core/src/drivers/odbc.rs`、`core/src/drivers/odbc/query.rs`、`core/src/drivers/odbc/catalog.rs`、`core/tests/odbc.rs`、`HANDOFF.md`、`docs/work/CHANGELOG.md`、本記録。主キーを安全に取得する方法と残りの実DB条件を検証する。

## 追加依存
Windows限定 `odbc-api` 30.1.0（ODBC接続とカタログAPI）。同クレートの依存に `odbc-sys` 0.31.3を含む。

## 主キーの代替取得調査（2026-11-19）
- 対象: 既存の一時Accessファイル。作業予定は主キー取得方法の調査、必要なら `core/src/drivers/odbc/catalog.rs`、`core/tests/odbc.rs`、本記録、引き継ぎ、変更履歴。主キー・代替一意インデックスを持つ一時テーブルを作成し、調査後にテーブルを削除した。
- .NET の `System.Data.Odbc.OdbcConnection.GetSchema("Indexes", ...)` は Access ODBC ドライバーから `HYC00`（未実装）を返した。システムテーブル `MSysIndexes` は存在せず、`MSysObjects` と `MSysRelationships` は読み取り権限がなかった。
- 同ファイルを ACE OLE DB で開いた `ADODB.Connection.OpenSchema(12)` では、一時テーブルの主キー列を `PRIMARY_KEY=True`、別の一意インデックス列を `False` と区別できた。本アプリとの連携は未検証。OLE DB は別の接続方式であり、ODBC-only環境でも使える方法とは限らない。
- `odbc-api` 30.1.0 の公開コードにインデックス統計取得APIは見当たらず、2026-11-19時点の `cargo search` でも同版が最新。直接のFFI呼び出しには安全性の検討が必要なため、`unsafe` 禁止を維持して実装を変更しなかった。
- 状態: 一部完了、Accessの主キー取得は未解決。今回コード・依存ライブラリの追加なし。実行したのは上記の一時DB調査であり、ODBC結合テストの再実行は未実施。

## 読み取り専用の追加検証開始（2026-11-19）
- `odbc-api` 30.1.0 では安全に `SQL_ATTR_ACCESS_MODE` を設定する公開APIが確認できず、現在はSessionの判定に依存している。ドライバーを直接呼ぶ場合も同じSQL判定で更新を拒否する防御を追加し、専用Accessファイルで検証する。変更予定は `core/src/drivers/odbc.rs`、`core/tests/odbc.rs`、本記録、引き継ぎ、変更履歴。DB側の読み取り専用属性とは区別して記録する。

## 読み取り専用の追加検証結果（2026-11-19）
- ODBCドライバーにもSessionと同じ読み取り専用SQL判定を追加。直接のDELETEを拒否し、SELECTできることを専用Accessファイルで確認。これはアプリ内の判定であり、DB側の読み取り専用属性ではない。
- 初回テストは同時に開いた別接続から作成直後の行が見えず失敗。書き込み接続を閉じてから確認するテストに変更し、個別再実行は1件成功。
- `cargo test -p safesql-core --features odbc --test odbc -- --ignored --test-threads=1`: 4件成功、1件失敗（既知のAccess主キー取得）。`cargo test -p safesql-core --all-features`: 49件成功、0件失敗、17件ignore。`cargo clippy -p safesql-core --all-features --all-targets -- -D warnings`: 成功。
- 状態は一部完了。Access主キー取得と、ODBCドライバーに読み取り専用属性を設定する方法は未解決。追加依存なし。変更は `core/src/drivers/odbc.rs`、`core/tests/odbc.rs`、本記録、引き継ぎ、変更履歴。

## 読み取り専用SQL判定の再検証開始（2026-11-19）
- 共通の `SELECT ... INTO` / `FOR UPDATE` 判定が固定の空白に依存しているため、改行やコメントを挟んだ場合の拒否を検証する。変更予定は `core/src/sqlutil.rs`、`core/tests/odbc.rs`、本記録、引き継ぎ、変更履歴。

## 読み取り専用SQL判定の修正結果（2026-11-19）
- 初回の単体テストで `SELECT *` と `INTO` の間に改行がある場合に拒否されないことを再現。空白文字列ではなくマスク後の語単位で `INTO`、`FOR UPDATE`、WITH内の更新語を判定するよう修正した。文字列リテラルの `into` や `updated_at` のような識別子は誤検知しないことも検証。
- 専用Accessファイルでドライバー直呼びの改行付き `SELECT ... INTO` が拒否され、テーブルが作られないことを確認。
- `cargo test -p safesql-core --all-features`: 49件成功、0件失敗、17件ignore。`cargo clippy -p safesql-core --all-features --all-targets -- -D warnings`: 成功。Accessの追加実DBテストは1件成功。
- 状態は一部完了。この判定はアプリ側の防御でありDB側の読み取り専用属性ではない。Access主キー取得も未解決。依存追加なし。変更ファイルは `core/src/sqlutil.rs`、`core/tests/odbc.rs`、本記録、引き継ぎ、変更履歴。

## Accessのビュー・保護ファイル検証結果（2026-11-19）
- 状態: 一部完了。ACE OLE DBで専用ファイルに保存済みクエリを用意し、ODBCでビュー一覧、列一覧、補完スキーマが取得できることを確認。テスト後にクエリと元テーブルは削除した。
- Access ODBCから `CREATE VIEW` を試した初回テストは失敗。仕様が対象とする既存のAccessクエリをOLE DBで作成する方式にテスト準備を変更した。
- パスワード付きファイルの初回作成はADOXが設定を拒否し、次の試行は接続が残り排他オープンに失敗。接続を閉じてDAOで設定し直し、ODBCの接続形式を比較した。Accessドライバーは `PWD={...}` では失敗し、`PWD=...` で接続できた。
- Microsoftの [AccessドライバーのSQLDriverConnect説明](https://learn.microsoft.com/en-us/SQL/odbc/microsoft/sqldriverconnect-access-driver?view=aps-pdw-2016) もPWDの特殊文字に制限があると記載している。
- 修正案としてAccessに限り波括弧なしで渡し、セミコロン・波括弧・前後空白を含むパスワードをエラーにする処理を作成。専用の保護ファイルで正しいパスワードの接続成功と誤ったパスワードの拒否を確認し、一時ファイルを削除した。パスワードは記録していない。
- 要確認: `docs/specs/05-driver-odbc.md` は `PWD={...}` を明記しており、Access向け例外と利用可能な文字の制限は仕様と異なる。ユーザーの承認待ち。承認前の修正案は作業ツリーにあり、配布用インストーラーには未反映。
- `cargo test -p safesql-core --all-features`: 52件成功・0件失敗・24件ignore。全機能Clippy成功。ビュー・保護ファイルの実DBテストは各1件成功。Access主キー取得は未解決。追加依存なし。
- 変更: `core/src/drivers/odbc.rs`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access主キーのOLE DB案の追加検証結果（2026-11-19）
- 状態: 一部完了。専用Accessファイルで、日本語・セミコロンを含むテーブル名の複合主キー2列と、別の一意インデックス1列を `OpenSchema(12)` で区別できた。ODBCでトランザクションを開き、未コミットの行変更がある間にもOLE DB側でメタデータを読めた。
- 排他オープン中はOLE DBの補助接続が失敗することを確認。ODBC以外のACE OLE DB・DAOの導入やビット数にも依存する。Microsoftの [OpenSchema説明](https://learn.microsoft.com/en-us/office/client-developer/access/desktop-database-reference/openschema-method-ado) は、すべてのプロバイダーにインデックスのスキーマ取得を要求していない。
- 判断: 現時点では製品に採用しない。OLE DBは別の物理接続を必要とし、共通仕様の接続数・トランザクション方針との整合、排他時の扱い、プロバイダー不在時の扱いが未解決。仕様変更の承認なしに追加接続を組み込まず、主キー取得は未完了のままにする。
- 再現用 `core/tests/access_oledb_probe.ps1` を追加し、専用一時ファイルの生成・検証・削除を自動化。Windows PowerShell 5.1で日本語を正しく読めるようスクリプトはUTF-8 BOM付き。最初の実行はUNCのプロバイダー修飾パスを.NETに渡して失敗し、実ファイルのフルパスに直して2回成功した。
- 製品コード変更なし。パスワード付きAccess、他のACEバージョン、ユーザーの運用DBでの連携は未検証。変更は上記の検証スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。
# 指定ODBCドライバー未検出時の案内開始（2026-11-19）
- 対象: `docs/specs/05-driver-odbc.md` のドライバーが見つからない場合の一覧表示。
- 完了条件: ODBCマネージャーのドライバー未検出エラーで、利用可能なドライバーを示し、接続情報やパスワードを表示しない。実環境のODBCマネージャーで確認する。
- 変更予定: `core/src/drivers/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 指定ODBCドライバー未検出時の案内（2026-11-19）
- 状態: 一部完了。ODBCマネージャーがドライバー未検出・ロード失敗を示す場合、通常の接続エラーにインストール済みドライバー名を追加する。診断文や接続文字列は出力しない。一覧取得失敗時は通常の接続エラーを返す。
- 検証: WindowsのODBCマネージャーに存在しないドライバーを指定し、一覧表示と接続先・パスワードを含まないことを確認。コア全機能テスト78件成功・39件ignore、全ターゲットClippy・整形検査・Tauriデバッグビルド成功。
- 未検証・申し送り: Windows画面の通常接続操作は未実施。接続設定の「接続テスト」は意図的に汎用エラーを表示するため一覧は表示しない。Accessの主キー・インデックス、配布版、別PCでの確認は引き続き未完了。
- 変更: `core/src/drivers/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

# ODBC補完スキーマのテーブル名整理開始（2026-11-19）
- 対象: 大文字・小文字を区別するODBC接続で、名前の大小文字だけが異なるテーブルの列をグループ化する処理。
- 完了条件: 同名扱いで並べ替える場合も元のテーブル名ごとに列をまとめ、列順と既存の上限を維持する。
- 変更予定: `core/src/drivers/odbc/catalog.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## ODBC補完スキーマのテーブル名整理（2026-11-19）
- 状態: 一部完了。ODBCの補完用スキーマで、大小文字を区別する表名が混在しても元の表名ごとに列をまとめ、列順を維持するよう修正した。
- 検証: 大小文字だけが異なる表名と列順は合成メタデータを使った単体テストで確認。コア全機能テスト71件成功・33件ignore。専用Accessファイルで日本語・パラメータ・補完スキーマ・トランザクションの既存統合テスト1件成功。DドライブでTauriデバッグビルド成功。
- 未検証・申し送り: 大小文字を区別するODBC接続の実DBは未検証。Access主キー・インデックス取得、複数カタログやスキーマの同名表の扱いは未解決。配布用インストーラーは未更新。
- 変更ファイル: `core/src/drivers/odbc/catalog.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加依存なし。

## ACE一時接続によるAccess主キー取得（2026-11-20）
- 状態: 一部完了。ユーザー承認に従い、Access ODBCがSQLPrimaryKeysを実装しない場合に限り、主キー情報取得のためACE OLE DBに短時間接続する。通常のSQLとTxは既存のODBC接続を使う。取得不能時は既存の警告を表示する。
- 実装: Windows PowerShell 5.1とACE OLE DBを利用し、補助プロセスはコンソールを表示しない。資格情報は標準入力で渡し、コマンドライン・記録には含めない。10秒でタイムアウトする。追加ライブラリなし。Windows PowerShellとACEが必要。
- 検証: 専用Access実DBで複合主キー2列と別の一意インデックスを区別できた。一般的なAccess SQL・Tx・日本語を含む回帰も成功。存在しないファイルは未取得として扱う単体テストを追加。コア全機能86件成功・49件ignore、Clippy・Tauriデバッグビルド成功。実アプリ画面は未検証。
- 失敗の記録: 全Access結合テストを専用ファイルで一括実行した際、保護ファイル用の環境変数が未設定、ビュー用の保存済みクエリが未準備のため2件失敗、7件成功。先行する別条件でのビュー・保護ファイル検証結果は本変更後の主キー取得の検証には該当しない。共有ドライブ上のcargoビルドはOSエラー1006となり、ローカルディスクのビルド先に切り替え成功。
- 未実装・要確認: インデックス一覧の表示、パスワード付きAccessでの主キー取得、実アプリ画面、今回の実装でのACE未導入・排他ロック状態の画面表示。別途未承認のAccessパスワード接続仕様の修正案が作業ツリーにあり、配布版にはできない。
- 変更: `core/src/drivers/odbc.rs`、`core/src/drivers/odbc/catalog.rs`、`core/src/drivers/odbc/access_metadata.rs`、`core/src/drivers/odbc/access_metadata.ps1`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessインデックス取得の着手（2026-11-20）
- 依頼: `docs/specs/06-catalog-tree.md` とユーザーが承認したACE OLE DBの一時接続に基づき、Accessインデックスをツリーに表示する。
- 完了条件: 専用Access実DBでインデックス一覧、同名インデックス、0件、取得不能時の表示を確認し、主キーや既存ODBCの動作を損なわない。実画面未確認の項目は完了としない。
- 変更予定: `core/src/drivers/odbc/`、`core/tests/odbc.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessインデックス一覧（2026-11-20）
- 状態: 一部完了。承認されたACE OLE DBの一時接続でインデックスを取得し、テーブル名を添えてツリーに表示する。表ごとに同じインデックス名がある場合も別ノードとする。0件ではフォルダを省き、取得不能時はその旨を表示する。右クリックで名前を挿入する際は表示名を使う。
- 検証: 専用Access実DBで複合主キー、一意インデックス、異なる表の同名インデックスを確認（1件成功）。新規の空Access実DBで0件を確認（1件成功）。存在しないDBでは取得失敗を返す単体テスト1件成功。`cargo test -p safesql-core --all-features --offline --quiet`: 86件成功、49件ignore（0件試験追加前）。`node --test --test-reporter=dot ui/tests/ui.test.cjs`: 57件成功。Clippy、整形検査、Tauriデバッグビルド成功。
- 未検証: 実アプリ画面でのインデックス表示・名前挿入、ACE未導入または排他ロック時の画面表示、保護されたAccessファイルのインデックス取得。別PCインストーラー確認。配布には別途未承認のAccessパスワード接続仕様の整理が必要。
- 変更: `core/src/drivers/odbc/access_metadata.rs`、`core/src/drivers/odbc/access_metadata.ps1`、`core/src/drivers/odbc/catalog.rs`、`core/tests/odbc.rs`、`ui/app.js`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## 保護されたAccessファイルのメタデータ検証開始（2026-11-20）
- 依頼: `docs/specs/05-driver-odbc.md` と `06-catalog-tree.md` に従い、パスワード保護された専用Accessファイルで主キーとインデックスを取得できるか確認する。
- 完了条件: 専用一時ファイルで接続、主キーとインデックスを実際に確認し、パスワードを記録せず一時ファイルを削除する。画面未検証は別途残す。
- 変更予定: `core/tests/odbc.rs`、必要な修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## 保護Accessファイルと排他ロック（2026-11-20）
- 状態: 一部完了。パスワードを別項目で渡す専用Accessファイルで、ODBC接続後にACE一時接続で主キー・インデックスを取得できた。専用AccessファイルをDAOで排他ロックし、主キーとインデックスの取得が失敗として扱われることも確認した。
- テスト: `cargo test -p safesql-core --features odbc --test odbc access_password_is_supplied_separately --offline -- --ignored` は1件成功。`cargo test -p safesql-core --features odbc exclusively_locked_database_is_unavailable --offline -- --ignored` は1件成功。いずれも一時ファイルは削除済み。
- 失敗と改善: 初回は試験用パスワードの設定が拒否され、クリーンアップもファイル使用中で失敗。プロセス終了後に残った専用ファイルを削除し、短い試験用パスワードとCOMオブジェクト解放の確実な後処理に変更して再実行した。
- 制限・申し送り: これは未承認のAccessパスワード接続仕様の修正案を含む作業ツリーでの検証であり、承認前の配布は不可。実アプリ画面、ACE未導入時の画面、別PCは未検証。パスワードを記録していない。追加ライブラリなし。
- 変更: `core/tests/odbc.rs`、`core/src/drivers/odbc/access_metadata.rs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessインデックスの画面側検証開始（2026-11-20）
- 依頼: インデックスの同名識別と右クリック時の名前挿入を確認し、仕様上の課題を明確にする。
- 完了条件: 実際の表示名を挿入する自動テストが成功し、画面操作が未確認ならその旨を記録する。
- 変更予定: `ui/tests/ui.test.cjs`、必要な画面側修正、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Accessインデックス名の画面側検証（2026-11-20）
- 状態: 一部完了。`node --test --test-reporter=dot ui/tests/ui.test.cjs` は58件成功・0件失敗。区切り文字を含むAccessインデックスで、右クリックメニューが内部キーではなく表示名をエディタに挿入することをDOMスタブで確認した。実画面は未確認。
- 仕様との不一致・要確認: `docs/specs/06-catalog-tree.md` はノードのキーを `index:<名前>` と規定する。Accessでは別表に同名インデックスを作れるため、直近の実装は衝突を避ける目的で表名・インデックス名の組を内部キーに使用しており、この規定と異なる。ユーザーに仕様変更の可否を確認中であり、承認までは本実装を配布版に含めない。表示名と挿入名は元のインデックス名。
- 変更: `ui/tests/ui.test.cjs`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## Accessインデックス内部キーの仕様変更承認（2026-11-20）
- ユーザーが、別テーブルに同名インデックスがある場合に区別できるよう、表名とインデックス名の組を内部キーに使用する仕様変更を承認した。表示・挿入する名前は従来どおりインデックス名。`docs/specs/06-catalog-tree.md` に例外を明記した。
- 同名インデックスの実Access DB試験と挿入名のUI自動テストは既に成功。Windows画面での操作は未検証。追加ライブラリなし。

## Access回帰テストの一括再実行開始（2026-11-20）
- 依頼: `docs/specs/05-driver-odbc.md` の専用Accessファイル受け入れ試験を、保存済みクエリと別の保護ファイルを用意して再実行する。
- 完了条件: 空ファイル専用の試験を除く一括試験の結果を記録し、作成した一時DBを削除する。パスワードは出力・保存しない。
- 変更予定: 再現用試験スクリプト、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。

## Access回帰テストの一括再実行結果（2026-11-20）
- 状態: 一部完了。`core/tests/access_full_probe.ps1` で専用Accessファイル2件、ビュー、保護ファイルを用意し、`cargo test -p safesql-core --features odbc --test odbc --offline -- --ignored --test-threads=1 --skip access_empty_database_omits_indexes_folder` を実行。9件成功・0件失敗・1件対象外。対象外の1件は空DBを必要とするため別途実行して成功済みで、テスト自体は無効化していない。
- 通常のSQL・Tx、日本語、バイナリ、ビュー、保護ファイル、複合主キー・同名インデックス、読み取り専用を専用実DBで確認。専用ファイルは削除済み。整形検査成功。実画面・別PCは未検証。
- 制限: 保護ファイル接続の仕様変更案、および同名インデックスの内部キーについてユーザー確認待ち。修正案を含む作業ツリーでの検証であり、配布版にはできない。
- 変更: `core/tests/access_full_probe.ps1`、本記録、`HANDOFF.md`、`docs/work/CHANGELOG.md`。追加ライブラリなし。

## 引き継ぎ記載の整合（2026-11-20）
- 状態: 一部完了。ユーザー承認後にAccessの主キー・インデックスを実装して実DBで確認済みにもかかわらず、`HANDOFF.md` の未検証事項に旧状況が残っていたため更新した。画面・別PCの未検証は維持し、完了にはしていない。
- 検証: フェーズ8作業記録、専用Access実DB試験結果、ユーザーの追加接続・内部キー承認と引き継ぎ内容を照合。プログラムの変更・追加テストはなし。変更: `HANDOFF.md`、本記録、`docs/work/CHANGELOG.md`。追加ライブラリなし。

