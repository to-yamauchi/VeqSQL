# VeqSQL

VeqSQLは、複数のデータベースに接続し、SQLの実行や更新前の確認を行うデスクトップアプリケーションです。

## ライセンス

VeqSQLのソースコードはMITライセンスで提供します。`vendor/`を含む第三者製ソフトウェアには、それぞれに付属するライセンス・通知が適用されます。外部のDBドライバーや実行環境には別のライセンスが適用されるものがあります。

## ビルド

Rust、Node.js、WindowsまたはmacOSのビルド環境が必要です。Windows版は `scripts/build-windows.ps1`、macOS版は `scripts/build-macos.sh` を参照してください。DB接続用の外部ライブラリは、必要に応じてビルド時に取得します。
