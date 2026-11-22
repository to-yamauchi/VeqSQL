RC15以降のOracle解除・更新前承認・最新の検証結果は `oracle-managed-and-all-db.md`、OS別ビルドと新候補は `platform-build-preparation.md` を参照。以下はRC14時点の記録。

# RC14：複数DB更新SQLとDB・スキーマ修飾

配布候補: `dist/VeqSQL_0.1.1_x64-release-candidate-rc14-setup.exe`。SHA-256: `98DCB062C65DA4A6D14BDFE585E00D00350F593D4192A7608B1D1A9A28D49E08`。

試験サンプル: `dist/VeqSQL_CrossDatabase_Samples_RC14.zip`。SHA-256: `4974FAC3415A2B90ED52873BA82C39E0D503F802BB8CC4843D05103B73A55D8B`。

## 対応内容

SELECT結果を画面で反映する方式に加え、SQLエディタから直接INSERT／UPDATE／DELETEを実行する。`複数DB結合`をONにし、更新先の接続を選択する。参照先もすべて接続しておく。

```sql
INSERT INTO "Accessサンプル".Customers (CustomerID, CustomerName, City)
SELECT CustomerID, CustomerName, City
FROM "SQLiteサンプル".NewCustomers;

UPDATE "Accessサンプル".Customers AS c
SET City = s.City
FROM "SQLiteサンプル".CityUpdates AS s
WHERE c.CustomerID = s.CustomerID;

DELETE FROM "Accessサンプル".Customers AS c
WHERE EXISTS (
    SELECT 1 FROM "SQLiteサンプル".NewCustomers AS s
    WHERE s.CustomerID = c.CustomerID
);
```

上記は1文ずつ実行し、それぞれ確認してコミットまたはロールバックする。成功後は未コミット。既存Txは先に完了させる。1回の更新先は1接続・1テーブルであり、分散Txではない。INSERTには列指定が必要。UPDATE／DELETEは取得できる主キーが必要で、主キーそのものの変更は未対応。

## 名前の指定

| DB | 複数DBモードの書き方 |
|---|---|
| PostgreSQL | `"接続名"."スキーマ名"."テーブル名"` |
| MySQL／MariaDB | `"接続名"."DB名"."テーブル名"` |
| SQL Server | `"接続名"."DB名"."スキーマ名"."テーブル名"`。DB省略なら接続先DBを使う |
| SQLite／Access | `"接続名"."テーブル名"`。SQLiteはmainの明示にも対応 |
| Oracle | 将来は `"接続名"."所有者スキーマ名"."テーブル名"`。現在は利用制限中で、今回有効化していない |

既存の2段階の名前も維持する。PostgreSQLのDBは接続設定で決まり、別DBは別の接続として登録する。PostgreSQLで `接続名.DB名.スキーマ名.表名` は受け付けない。Oracleのサービス／PDB接続も接続設定側の責務である。

```sql
SELECT p.id, m.amount
FROM "PG売上"."public"."orders" AS p
JOIN "MySQL会計"."accounting"."orders" AS m ON p.id = m.id;
```

接続名はVeqSQLの登録名であり、DB製品名や実DB名そのものではない。ツリーの名前挿入とSELECTプレビューも複数DBモードの形式を生成する。通常モードのSQLプレビューとはキーを分け、既存タブの編集内容を上書きしない。

## 実装

- `core/src/federated_names.rs`：SQLのASTから接続名と修飾名の各要素を分離。識別子内のドットは分割しない。スキーマ・DB名が異なる同名表は独立した一時表に割り当てる。各DBへ送る名前はそのDBの引用規則で組み立てる。
- `core/src/federated_dml.rs`：対応DMLを検証し、参照元と対象行を一時SQLiteで評価するSELECTへ変換。処理しない句があればASTの正規形比較で拒否し、RETURNINGや競合処理などを黙って無視しない。
- UPDATE／DELETEでは対象表の更新前の値も取得する。実際のDMLのWHEREに主キーと更新前の値をパラメータで渡し、取得後の変更・削除で一致しなければ今回の反映を全件ロールバックする。NULLにはIS NULLを使う。比較は対象DBの比較規則による。
- 既存の`result_apply`を拡張して、1つの対象接続の新規Txで反映する。読取専用・状態不明・既存Tx・主キー重複・件数不明・複数行一致・切り詰めを拒否する。失敗時にロールバックを確認できない場合は成功扱いにしない。
- MySQLの列型・主キー取得はドライバー内で行う。SHOWのメタデータ文字列がVARBINARYと報告される版でも、UTF-8文字列として検証して読む。整数・符号なし整数・DECIMALは明示CASTでパラメータを比較し、大きな値の比較をDOUBLEへ落とさない。
- ステージング後にも参照元のTx状態を同期する。MySQL／MariaDBのautocommit=0で読取により開始したTxも返す。
- Tauriの実行境界から同じcoreを使用し、更新先以外を選択している場合は書込前に拒否する。進捗に「更新先DBへ反映中」を追加し、停止・緊急終了の対象にも更新先を対応付ける。
- coreにTauri依存を追加せず、unsafeも追加していない。画面経由の従来の結果反映APIも維持する。

## 試験結果

- 通常試験：coreライブラリ114件、SQLite39件、直接DML4件、従来反映3件、アプリ46件、UI169件成功。
- 専用実DB：PostgreSQL 15.15、MySQL 8.4.0、MariaDB 11.4.13、SQL Server 2022 Developer、Access ACE x64 ODBC。SQLiteも通常試験と全組み合わせ試験で確認。
- 6種類全15組み合わせの両方向、計30方向で直接INSERT／UPDATE／DELETEとロールバックを確認。合計90回の更新操作で参照元を変更せず、取り消し後の値も一致。
- 各外部DBでスキーマ・DB名を含む参照、INSERT SELECT／VALUES、UPDATE FROM、DELETE USING、主キー違反時の全件取り消しを確認。
- PostgreSQLの別スキーマ、MySQL／MariaDBの別DB、SQL Serverの別スキーマにある同名表が混同されないことを確認。
- 日本語、NULL、真偽値、日付、30桁DECIMAL（MySQL／MariaDBはUNSIGNEDも）を含む表の更新前照合を確認。数値末尾の変更を検知して取り消すことを確認。
- Accessの配布サンプルCustomers（MEMO・NULL・YESNOを含む）もUPDATEしてロールバック。配布するINSERT／UPDATE／DELETEの3つのSQLファイル自体も実行して確認。
- 読取専用、主キーなし、重複するJOIN、主キーの変更、複数文、未対応句、SQLパラメータへの引用符入りデータ、更新前と不一致の行を確認。

専用試験は`core/tests/federated_dml.rs`のignore付きテスト。接続先JSONと試験プロセスだけのパスワードを環境変数で指定する。SQL Serverはプロセス単位のCA指定で証明書検証を維持した。

RC14のNSISを展開し、VeqSQL.exeとVeqSqlOdbcWorker.exeを確認。実行ファイルはNSIS種別マーカーの3バイトを除きビルド出力と一致し、直接SQLエンジンの収録も確認した。コンパイル済みJS・CSS・翻訳辞書は現行ソースと一致。HTMLにはTauriのCSP加工後も必要な操作部品と新しい説明が含まれる。展開した同梱ワーカーで配布サンプルSQLの実DB試験を再実行し成功。インストーラーとサンプルZIPの整合性検査も成功した。

## 制約・残作業

- 単一DML、1つの更新先、1～5,000行・概算16MiB以内。対象0件ではTxを開始しない。複数文の一括実行、CTE、MERGE、UPSERT、RETURNING、主キー変更、複数表への書込は未対応。
- 検索・JOIN・SETの式の評価はSQLiteの型・照合・関数規則に従う。各DBのネイティブ方言全体を実行する機能ではない。対象DBへの型変換・制約・トリガーはそのDBの規則が適用される。
- 高精度数値を含む参照から浮動小数点結果を反映するSQLは精度保持のため拒否する。高精度数値の文字列によるコピーは可能。バイナリや、Access Currency／Decimal等の安全に取り込めない型を含む表は拒否する。
- 全DBの同一時点、分散Tx、外部I/Oを行うトリガーまで含めた取り消しは保証しない。更新前照合はDBの比較規則であり、版番号による業務アプリの楽観ロックとは異なる。
- MySQL／MariaDBの反映先はInnoDB限定。SQLiteの結合用取込はmainのみ。SQL Serverの特殊なSET設定の持続性は今回の対応範囲に含めない。
- 停止は既存のDB別機構を使う。MySQL／MariaDB／SQL Serverは現在のSQL文終了後の停止になる。SQL Serverの即時キャンセルを追加したものではない。
- Oracleの文字取得問題・利用制限は継続。Oracleのスキーマを扱う際は、ODBCのAccess／Oracle判別と引用方法も実装・検証する必要がある。
- Windows実画面、新版の実インストール、別PCは未確認。RCは未署名の検証候補である。

## 試験環境

PostgreSQLとMySQLには新しい専用データディレクトリを用意し、MariaDBは既存の専用試験サーバー上の専用DBを使用した。SQL Serverは専用名の一時コンテナーで、Dockerの公開ポートの共有PIDはサービス管理対象にしない。終了時はコンテナー名と各専用DBの停止コマンドを使い、他のサーバーを操作しない。
