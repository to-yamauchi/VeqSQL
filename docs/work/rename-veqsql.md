# VeqSQLへの製品名変更（2026-11-21）

## 依頼と変更範囲

ユーザー決定により、製品名をSafeSQLからVeqSQLへ変更する。

- HTMLタイトル、画面左上の製品名、Windowsウィンドウ名をVeqSQLへ変更。
- TauriのproductNameとmainBinaryNameをVeqSQLに設定。配布本体はVeqSQL.exe。
- 同梱ODBCワーカーをVeqSqlOdbcWorker.exeへ変更し、リソース設定と実行時の探索先を一致させる。C#アセンブリの製品名もVeqSQL。
- PostgreSQL・SQL Serverの接続アプリケーション名、ODBCエラー中の製品名を変更。
- ビルド画面と配布ファイルの出力名、現行の運用文書を変更。
- build-release.ps1で、ワーカー同梱かつrelease-safeの配布候補を再生成できる。

新機能の追加や、従来のリリース制限の解除は行わない。過去のSafeSQL名の配布物と試験記録は履歴として保持し、改名済みの成果物と混同しない。

## 設定互換性

アプリ識別子jp.local.safesqlと資格情報サービス名safesqlは互換性のため維持する。既存のconnections.json、workspace.db、recent_files.jsonとWindows資格情報を別の保存先へ移動・複製する処理は追加しない。

Rustクレート名は2026-12-15にveqsql-app/veqsql-coreへ変更。既存のIPC名・環境変数・試験用IDは内部互換性のため維持する。これらは新しい配布EXEやインストーラーの表示名ではない。ワーカーのC#ソースファイル・クラス名も内部名として維持する。

Windowsのインストール先・ショートカット・アンインストール表示は新しい製品名を使う。NSISのアンインストールキーは製品名に依存するため、旧SafeSQLを自動的に置き換える移行は実装・検証していない。既存環境のアンインストールやインストール操作は今回行わない。設定を共有するため、旧版と新版を同時使用しない。

## 検証結果

- UI自動試験151件成功、失敗0件。
- release-safeのアプリ自動試験41件成功、失敗0件、環境依存25件対象外。
- コア全機能の単体試験109件成功、失敗0件、5件対象外。
- 依存先vendor/sqlx-postgresには従来の警告がある。
- Windows画面操作、既存環境へのインストール・旧版からの更新、別PCは今回実施しない。



## 配布候補 RC9

- 成果物: `dist/VeqSQL_0.1.1_x64-release-candidate-rc9-setup.exe`
- SHA-256: `51EEB8046D227940FF17D2AC599F40322C2A9979F41876B5621A0350E8A41F58`
- release-safe + tauri.worker.conf.jsonでNSISビルド成功。コピー元とdistのハッシュ一致を確認。
- 生成NSISのPRODUCTNAME、MAINBINARYNAME、DisplayNameがVeqSQLを使うことを確認。
- 7-Zipで実際のインストーラーからVeqSQL.exeとVeqSqlOdbcWorker.exeを専用フォルダーへ抽出。両者のWindows製品名がVeqSQLであることを確認。
- 未署名。インストール・旧版からの更新・実画面・別PCは未検証。正式リリース完了とは扱わない。
