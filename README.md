# VeqSQL

日本語 | [English](README.en.md)

VeqSQLは、複数のデータベースに接続し、SQLの実行や更新前の確認を行うデスクトップアプリケーションです。

## 画面紹介

### SQL の実行と接続先の識別

試験用の SQLite に接続して SQL を実行した画面です。接続先の環境色は、接続一覧やクエリタブ、画面の枠に表示されます。

![試験用 SQLite で SQL を実行し、接続先の環境色を表示した画面](docs/images/main-sqlite.png)

### 更新前の確認

更新対象の件数と変更前・変更後の見込みを確認できます。画像は試験用データを使った表示例です。

![更新前の値と変更後の見込みを表示した確認画面](docs/images/update-preview.png)

## ライセンス

VeqSQLのソースコードはMITライセンスで提供します。`vendor/`を含む第三者製ソフトウェアには、それぞれに付属するライセンス・通知が適用されます。Oracle接続にはOracle提供のドライバーを使用しており、Oracleの別途定めるライセンス条件が適用されます。その他の外部DBドライバーや実行環境にも、それぞれのライセンス条件が適用されます。

## ビルド

Rust、Node.js、WindowsまたはmacOSのビルド環境が必要です。Windows版は `scripts/build-windows.ps1`、macOS版は `scripts/build-macos.sh` を参照してください。DB接続用の外部ライブラリは、必要に応じてビルド時に取得します。
