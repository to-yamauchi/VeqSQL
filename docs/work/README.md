# 作業記録の入口

現在の位置づけ・RC21・構成・検証コマンドは [HANDOFF](../../HANDOFF.md) を参照してください。以下の状態は2026-11-22整理時点の読み方です。履歴内の成功件数や制限は対象RCの日付とともに確認します。整理によって未検証を完了へ変更していません。

[原文アーカイブ](../archive/README.md) ／ [整理と復元](cleanup-20261122.md) ／ [forkの記録](../../vendor/README.md)

| ファイル | 1行説明 | 状態 |
| --- | --- | --- |
| [tls-modes-20261122.md](tls-modes-20261122.md) | TLS設定・実通信の表示・HTMLエスケープ | ソースのみ |
| [CHANGELOG.md](CHANGELOG.md) | 変更の時系列履歴（全項目が直近2週間内） | 本文変更なし・古い対象0件 |
| [FUTURE-NOTES.md](FUTURE-NOTES.md) | Runner／.ssapp／業務アプリ構想と設計上の懸念 | 将来構想・未実装 |
| [IMPLEMENTATION-PRIORITY.md](IMPLEMENTATION-PRIORITY.md) | 重要実装を優先し画面確認を最後とする過去の指示 | 指示の履歴 |
| [README.md](README.md) | 全作業記録の入口と状態一覧 | この索引 |
| [cleanup-20261122-moves.json](cleanup-20261122-moves.json) | 退避58ファイルの移動元・移動先・理由・ハッシュ | 全移動後の照合済み |
| [cleanup-20261122.md](cleanup-20261122.md) | 整理の段階別検証・復元・コード分割計画 | 整理作業の記録 |
| [cross-database-apply.md](cross-database-apply.md) | 複数DB結合・比較とSELECT結果からの反映 | 過去の実装・制約・試験履歴 |
| [cross-database-dml-safety.md](cross-database-dml-safety.md) | 直接更新の承認・件数・競合・二重実行防止 | 実装と試験履歴・受け入れ残 |
| [direct-federated-dml.md](direct-federated-dml.md) | RC14の直接DMLとDB／スキーマ修飾の導入 | 過去の専用DB試験・後続記録あり |
| [file-drag-drop.md](file-drag-drop.md) | SQL／TXT／Accessのドロップ対応と検証範囲 | 実装あり・実ドラッグ未確認あり |
| [memory-investigation-20261122.md](memory-investigation-20261122.md) | メモリ増加のヒープ調査・内部IPC修正とRC18測定 | 10分の記録あり・長期は未確認 |
| [oracle-managed-and-all-db.md](oracle-managed-and-all-db.md) | Oracle取得修正・全7DB結合とDML・199パターン | 専用環境の試験履歴／全構成未確認 |
| [phase-1-9-audit.md](phase-1-9-audit.md) | RC5時点のフェーズ1〜9の証拠と残件 | 当時の監査履歴 |
| [phase-1-sqlite-tree.md](phase-1-sqlite-tree.md) | フェーズ1: SQLiteとツリーの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-10-file-io.md](phase-10-file-io.md) | フェーズ10: SQLファイルの読み込み・保存の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-11-comparison-evidence.md](phase-11-comparison-evidence.md) | フェーズ11: SELECT結果の比較エビデンスの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-12-cancellation.md](phase-12-cancellation.md) | フェーズ12: SQL実行の停止と復旧の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-13-access-oracle.md](phase-13-access-oracle.md) | フェーズ13: Access・Oracleの正式対応の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-14-i18n.md](phase-14-i18n.md) | フェーズ14: 日本語・英語の切り替えの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-15-tab-workspace.md](phase-15-tab-workspace.md) | Phase 15: タブの自動保存と復元の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-16-federated-query.md](phase-16-federated-query.md) | Phase 16: 複数DBのSELECT結合の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-17-plan-advisor.md](phase-17-plan-advisor.md) | 実行計画の改善提案と比較を扱う試験機能 | 実装・対象画面確認／残件あり |
| [phase-18-ja-en.md](phase-18-ja-en.md) | RC21の日英画面・Excel・NSISと確認範囲 | 対象画面確認・導入／別PC未完 |
| [phase-19-macos.md](phase-19-macos.md) | Mac共通操作・設定・ビルド入口と不足環境 | 実装あり・Mac成果物／実機未完 |
| [phase-2-excel.md](phase-2-excel.md) | フェーズ2: Excel出力の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-3-completion.md](phase-3-completion.md) | フェーズ3: SQL補完の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-4-format.md](phase-4-format.md) | フェーズ4: SQL整形の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-5-mysql.md](phase-5-mysql.md) | フェーズ5: MySQL / MariaDBの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-6-postgres.md](phase-6-postgres.md) | フェーズ6: PostgreSQLの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-7-sqlserver.md](phase-7-sqlserver.md) | フェーズ7: SQL Serverの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-8-odbc.md](phase-8-odbc.md) | フェーズ8: ODBCの実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [phase-9-ui.md](phase-9-ui.md) | フェーズ9: 画面連携と配布の実装・検証経緯 | 実装・試験履歴／現行候補の受け入れ残 |
| [platform-build-preparation.md](platform-build-preparation.md) | 共通部分とWindows固有のビルド境界 | Windows実績あり・Macはphase-19参照 |
| [quality-commercial-0.1.md](quality-commercial-0.1.md) | 商用受け入れの条件・資格情報・更新の整合性 | 受け入れ未達あり |
| [rc17-remaining-acceptance.md](rc17-remaining-acceptance.md) | RC17の導入・設定保持・追加画面試験の証拠 | 部分確認・未確認項目あり |
| [rdp-stability-acceptance.md](rdp-stability-acceptance.md) | RDP接続中の反復負荷と停止・メモリ測定 | 切断再接続・業務日単位は未確認 |
| [release-0.1.md](release-0.1.md) | 過去の配布候補・実DB・画面のリリース確認 | 履歴・現行候補の完了とは別 |
| [rename-veqsql.md](rename-veqsql.md) | 製品名・表示・インストーラーのVeqSQLへの変更 | 名称変更の履歴 |
| [sqlite-drop-and-access-sample.md](sqlite-drop-and-access-sample.md) | SQLiteドロップと架空Accessサンプルの作成 | 実装とサンプル試験の履歴 |
