# VeqSQL 引き継ぎ

更新日：2026-11-22。現在のソース・Windows配布候補は **0.1.1 RC21**。RC21の生成と、インストール・商用受け入れの完了は区別する。

## TLS

TLS設定と画面のエスケープの変更・検証は [TLS作業記録](docs/work/tls-modes-20261122.md) を参照。既存接続の既定を維持し、新規のネットワークDBはTLS必須を初期値にした。配布物は未更新。

## 製品の位置づけ

DB接続・SQL実行に特化したクライアント。自作Rust coreは `unsafe` 禁止で、正確性、短いトランザクション、読み取り専用、実行停止と復旧、誤更新防止を優先する。将来のRunner／.ssapp／フォーム／Python構想は未実装であり、現在の整理で追加しない。

Windowsでの対象はSQLite、Access、PostgreSQL、MySQL／MariaDB、SQL Server、Oracle。汎用ODBCは未検証の制限を維持。Accessは64bit ACE等の環境が必要。Oracleは同梱Managed Provider経由。各DBの条件は個別の記録で確認する。

## 最初に読む記録

- [作業記録の索引](docs/work/README.md)：全ファイルの説明・状態。
- [今回の整理と検証](docs/work/cleanup-20261122.md)：段階別試験・移動一覧・復元方法。
- [整理前HANDOFF全文](docs/archive/HANDOFF-20261122-full.md)：元の内容をそのまま保全。
- [変更履歴](docs/work/CHANGELOG.md)：履歴。現状説明には日付と対象RCを併せて確認する。
- [全体仕様](docs/specs/00-overview.md)、[将来構想](docs/work/FUTURE-NOTES.md)。

## 構成とOSごとの境界

| 場所 | 役割 |
| --- | --- |
| `core/` | 共通Rustコア、ドライバー、停止・Tx、SQL処理、Excel、資格情報、試験 |
| `ui/` | 共通HTML／CSS／JS。`platform.js`はOSごとの操作差 |
| `src-tauri/src/` | 共通アプリ・IPC。`file_commands.rs`は既存の分離部分 |
| `src-tauri/tauri.conf.json` | 共通設定 |
| `src-tauri/tauri.windows.conf.json`、`nsis/`、`worker/` | Windows固有の配布設定、NSIS、Access／Oracleワーカー |
| `src-tauri/tauri.macos.conf.json` | macOS設定。成果物・実機検証は未完了 |
| `scripts/build-windows.ps1`、`scripts/build-macos.sh` | OS別のビルド入口 |
| `vendor/` | 修正した外部クレート。[fork記録](vendor/README.md)を参照 |
| `samples/` | 架空データのサンプルと生成・確認手順 |
| `dist/` | RC19〜RC21とSHA-256。今回新候補は生成しない |
| `_to_delete/` | 削除していない退避物。`INDEX.md`に元のパスとハッシュ |

コードはOS別に複製しない。今回、ファイル配置・ビルド設定・動作は変更していない。

## フェーズ状況

「実装・試験記録あり」は、現行配布候補の全環境で受け入れ完了した意味ではない。古い記録の停止条件やRCの制限は当時の履歴として読む。

| フェーズ | 状態 | 記録 |
| --- | --- | --- |
| 1 SQLite・ツリー | 実装・自動試験あり。大規模一覧の実画面・別PCは残る | [詳細](docs/work/phase-1-sqlite-tree.md) |
| 2 Excel | 読み戻し・精度・上限等の試験あり。RC21の全DB画面出力は未確認 | [詳細](docs/work/phase-2-excel.md) |
| 3 補完 | 実装・性能測定あり。常時10ms以内とは判定しない | [詳細](docs/work/phase-3-completion.md) |
| 4 SQL整形 | 自動試験・対象SQLの結果比較あり。全構文の意味保存は未保証 | [詳細](docs/work/phase-4-format.md) |
| 5 MySQL・MariaDB | 専用DB試験の記録あり。版・TLS構成・別PCの確認は残る | [詳細](docs/work/phase-5-mysql.md) |
| 6 PostgreSQL | 専用DB・停止等の試験記録あり。全構成の受け入れは未完 | [詳細](docs/work/phase-6-postgres.md) |
| 7 SQL Server | 専用DB・MONEY精度等の試験記録あり。全認証方式は未確認 | [詳細](docs/work/phase-7-sqlserver.md) |
| 8 ODBC・Access | Windows用実装・専用Access試験あり。ACE等の環境依存あり | [詳細](docs/work/phase-8-odbc.md) |
| 9 UI・配布 | 候補生成と対象画面試験あり。RC21導入・別PCは未完 | [詳細](docs/work/phase-9-ui.md) |
| 10 ファイル操作 | 実装・自動試験あり。OS間ドラッグ等の実機受け入れは残る | [詳細](docs/work/phase-10-file-io.md) |
| 11 比較エビデンス | 実装・試験記録あり。精度・順序・対象上限の制約を維持 | [詳細](docs/work/phase-11-comparison-evidence.md) |
| 12 SQL停止 | DBごとの停止・復旧を実装。即時停止の保証と強制切断を混同しない | [詳細](docs/work/phase-12-cancellation.md) |
| 13 Access・Oracle | ワーカー・Oracle文字取得等を更新。DB／ドライバー別の未確認あり | [履歴](docs/work/phase-13-access-oracle.md)、[最新の全DB確認](docs/work/oracle-managed-and-all-db.md) |
| 14 基礎的な日英切替 | 実装。追加翻訳と実画面はフェーズ18を参照 | [詳細](docs/work/phase-14-i18n.md) |
| 15 タブ保存・復元 | 実装・試験記録あり。現行候補での実機受け入れは残る | [詳細](docs/work/phase-15-tab-workspace.md) |
| 16 複数DB結合・直接更新 | 全7DBの過去の結合・DML試験と安全策あり。分散Txは未対応 | [詳細](docs/work/phase-16-federated-query.md)、[更新安全](docs/work/cross-database-dml-safety.md) |
| 17 実行計画の改善提案 | RC19で実装・SQLite画面確認。PG／MySQL系の提案画面は未確認 | [詳細](docs/work/phase-17-plan-advisor.md) |
| 18 日英表示の拡大 | RC21で実装・Windows対象画面確認。導入・一部診断の確認は残る | [詳細](docs/work/phase-18-ja-en.md) |
| 19 macOS | 設定・共通操作・ビルド入口あり。Macでのビルド・実機試験は未完 | [詳細](docs/work/phase-19-macos.md) |

## ビルド・検証コマンド

プロジェクト直下から実行する。Windowsはx64 MSVC Rust、Node.js、Cargo Tauri CLI、ビルドに必要な.NET等を用意する。ビルド詳細は [Windows設定分離](docs/work/platform-build-preparation.md)、[macOS](docs/work/phase-19-macos.md) を参照。

```powershell
cargo fmt --all --check
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy -p safesql-core --all-features --all-targets --locked --offline
cargo clippy --manifest-path src-tauri/Cargo.toml --features release-safe --all-targets --locked --offline
cargo test -p safesql-core --all-features --locked --offline
node --test ui/tests/*.test.cjs
cargo test --manifest-path src-tauri/Cargo.toml --features release-safe --locked --offline
```

今回の整理の基準はcore184・UI183・アプリ51の計418件成功、失敗0、ignore180。Clippyの既存警告はcore7・アプリ4。各段階の実行結果は整理記録を参照。外部DB・ワーカー・長時間負荷のignore試験はこの成功件数に含めない。専用環境を用意して個別に実行する。

```powershell
# Windowsビルド。候補番号を指定するときは既存番号を上書きしない。
.\scripts\build-windows.ps1
```

```bash
# macOSホストとXcodeコマンドラインツールが必要。
bash scripts/build-macos.sh
# Universalを選ぶ場合は両アーキテクチャーのRustターゲットも必要。
bash scripts/build-macos.sh universal-apple-darwin
```

`vendor/`はforkのため追跡する。TLS試験用の秘密鍵3ファイルと関連passphraseだけはGitから除外し、現物は保持。新しいチェックアウトでvendorのDocker TLS試験を行うときは、fork記録の資材準備手順も読む。

## 未検証・未達

| 項目 | 必要な環境 | 根拠 |
| --- | --- | --- |
| RC21新規導入・上書き・設定保持、英語インストーラー | 別Windows x64、空／既存プロファイル、日英セットアップ | [日英とRC21](docs/work/phase-18-ja-en.md) |
| SQL／TXT／SQLite／Accessの実ドラッグ | ウィンドウ間ドラッグを実行できるWindows環境。Accessは64bit ACE | [配布受け入れ](docs/work/rc17-remaining-acceptance.md)、[ドロップ](docs/work/file-drag-drop.md) |
| RDP切断・再接続、DPI・解像度変更 | 別の操作経路を確保できるRDP試験環境 | [RDP試験](docs/work/rdp-stability-acceptance.md) |
| 数時間〜1業務日のメモリ・停止安定性 | 専用DB、複数PC／GPU／WebView2構成、無介入の負荷計測 | [メモリ調査](docs/work/memory-investigation-20261122.md) |
| RC21の全DB画面・各版／TLS／認証方式 | 7種類の専用DBと必要なドライバー。実運用DBを使わない | [全DB記録](docs/work/oracle-managed-and-all-db.md)、[安全策](docs/work/cross-database-dml-safety.md) |
| 未翻訳のまれな内部診断等 | 日英表示・対象エラーを再現する試験環境 | [日英](docs/work/phase-18-ja-en.md) |
| Mac成果物・接続・停止・Keychain・Finder操作 | Mac、Apple SDK／Xcode、対象CPU、専用DB | [macOS](docs/work/phase-19-macos.md) |
| 一般配布の署名・Mac公証・復旧手順の受け入れ | 署名用の環境と別PC／Mac。秘密鍵をリポジトリに入れない | [運用](docs/OPERATIONS_0.1.1.md)、[商用品質](docs/work/quality-commercial-0.1.md)、[macOS](docs/work/phase-19-macos.md) |

## 次にやること

1. 今回は整理のみ。整理記録の全段階・試験・復元情報を確認する。
2. 上表の現行配布候補の受け入れを専用環境で進め、結果と対象RCを明記する。
3. コード分割は整理記録に計画だけを残す。ユーザーの承認後に小さな単位で実施し、停止・Tx・権限・ファイル操作の検証を維持する。

過去の判断と検証結果を探すときは全文アーカイブと個別記録を使う。未確認項目を過去の成功件数だけで完了扱いにしない。
