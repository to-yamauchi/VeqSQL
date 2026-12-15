# ODBC不要のAccess／Oracle接続部品

利用者のODBC・ACE・Oracle Client・Javaの別途インストールは不要。ビルド時に固定版のライブラリと実行環境を用意し、アプリに同梱する。Rust Coreからのみ起動する1接続1プロセスの部品であり、UIは直接呼び出さない。

- Access: UCanAccess 5.3.0（同梱Jackcess 5.2.0／HSQLDB 2.7.4）。Oracle: Oracle JDBC Thin 23.26.0.0.0。JSON: Gson 2.13.2。
- Java: Temurin 21。`runtimes.json` にOS・CPU別の配布URLとSHA-256を固定。ホストJDKがなければビルド用JDKも取得する。実行時は同梱JREだけを使用する。
- `dependencies.json` は同梱する外部JARのURL・SHA-256。`bundle-manifest.json` は生成した部品の照合用。ライセンスとNOTICEは `licenses/` とJREの `legal/` に保持する。
- `runtime/`、生成した `lib/veqsql-direct.jar`、`bundle-manifest.json` は生成物としてGit対象外。元JAR・Java/Rustのソース・ハッシュ固定情報・ライセンスは保持する。

## ビルド

プロジェクト直下から `node scripts/prepare-direct-db.mjs`。通常のWindows／Macビルド入口も自動で実行する。初回は公式配布元からダウンロードするためネット接続が必要。Windowsは `runtime/bin/java.exe`、Macは `runtime/aarch64/bin/java`／`runtime/x64/bin/java` を使用する。

Mac Universalでは `node scripts/prepare-direct-db.mjs --target=universal-apple-darwin` により両CPUのJREを同梱する。Intel専用・Apple Silicon専用のクロスビルドは対応する `--target` を指定する。Windows上ではMac用ビルドを行わない。

## 互換性の境界

Accessの新方式は、検証済みの単独・ローカル・非暗号化データファイルを対象とする。リンクテーブルは拒否。パスワード付き・暗号化ファイルは未対応。既知のマクロ格納表・リソース・フォーム等のアプリオブジェクトがあるファイルは更新を拒否し、読み取り中心で利用する。すべての埋め込みロジックを検出する保証はなく、実業務ファイルのコピーで受け入れ確認が必要。更新はopenExclusiveで排他取得する。ACEと同一の同時編集やSQL互換を保証しない。既存Windows方式は維持する。

Oracleはホスト・ポート・サービス名のThin接続。TNSファイル・Wallet・TCPS・外部認証はこの新経路では未対応。汎用ODBCを未知のDBまで一括置換するものではない。

試験と既知の制限は [作業記録](../../docs/work/direct-database-20261122.md) を参照。
