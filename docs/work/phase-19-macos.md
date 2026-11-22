# macOS版の実装

状態：実装済み。macOSのビルド・実機検証は未完了。

Windows版と同じUIとコアを使い、macOS用の配布設定・ビルド手順・キーボード操作を追加する。Windows固有のドライバーが必要な接続はmacOS上で明示する。Apple Silicon／Intelでのビルド、専用DBへの接続・停止・ファイル操作・Excel出力までが実機受け入れ条件。

## 作業ログ

共通の設定にOS別設定を重ね、macOSでは `.app` と `.dmg` を生成する。macOS 13.3を設定上の最低版とした。この最低版での実動作はMac実機で確認する。Apple Silicon／Intelの単独ビルドおよびUniversalを選択できる。Windows版専用のNSISとAccess／Oracleワーカーをビルド手順に含めない。

- [TauriのOS別設定](https://v2.tauri.app/develop/configuration-files/)
- [TauriのmacOSアプリ](https://v2.tauri.app/distribute/macos-application-bundle/)

共通UIでCmd+O／S／Shift+S／T、Cmd+Enter、Cmd+Shift+F、Cmd+Shift+Spaceを割り当てる。WindowsではCtrlキーを維持する。パスワード保存は既存のKeyringのmacOSキーチェーンを使用する。SQL Server接続はSQL Server認証のユーザー名を指定する。

接続設定では、この版のWindowsワーカーを必要とするAccess・Oracle・ODBCを無効表示する。Appの接続・設定保存・ファイル選択の入口も判定する。SQLite／PostgreSQL／MySQL・MariaDB／SQL Serverの共通ドライバーを使用する。

Mac上での入口は `bash scripts/build-macos.sh`。ネイティブのアーキテクチャーが既定。`bash scripts/build-macos.sh universal-apple-darwin` は両方のRustターゲットが必要。Xcodeコマンドラインツール、Rust、Node.js、Cargo Tauri CLIを用意する。一般配布向けの署名・公証は別途Dev IDの環境設定が必要。

## この環境での確認

Windows上で `bash -n scripts/build-macos.sh`、macOS設定のJSON検証、既存ロゴからのICNS生成、Cmd／Ctrl割り当ての自動試験2件を確認した。Apple SiliconのRustターゲットで `cargo check --manifest-path src-tauri/Cargo.toml --target aarch64-apple-darwin --features release-safe --locked` を試行し、依存物を取得後、`objc2-exception-helper` のObjective-Cコンパイルで `cc` が見つからず停止した。このWindowsホストにApple SDK／Xcodeはない。.app／.dmgの生成、署名・公証、Mac実機の接続・停止・Keychain・Finderドロップ・Excel操作は未検証。

変更ファイルは `src-tauri/tauri.macos.conf.json`、`src-tauri/icons/icon.icns`、`scripts/build-macos.sh`、`ui/platform.js`、`ui/tests/platform.test.cjs`、共通UIとTauriの接続境界、本記録。追加依存なし。
