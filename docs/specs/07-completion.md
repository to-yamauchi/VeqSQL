# 07. SQL補完

エディタで入力中の語に対し、キーワード・テーブル名・列名の候補を返す。

## 入り口
- `core/src/complete.rs` の `complete(sql: &str, cursor: usize, schema: &Schema) -> Vec<Candidate>`（スタブ。`vec![]` を返している）
- Tauriコマンド `complete_sql(sql, cursor, schema)`（実装済み）。UI（`ui/app.js` の `showSuggest`）は変更不要。
  `schema` は UI が接続時に `get_schema` で取得してキャッシュしたものを毎回渡す（補完のたびにDBへ問い合わせない）。

## 入力
- `sql`: エディタ全文。
- `cursor`: カーソルの**文字**オフセット（UTF-16ではなく Unicode スカラー値単位。UIは日本語を含むため、バイト位置と混同しないこと）。
- `schema.tables`: `Vec<(テーブル名, Vec<列名>)>`。

## 出力
`Vec<Candidate { label, kind }>`。`kind` は `keyword / table / column`。最大 50 件。

## 動作仕様
### 1. 入力途中の語（prefix）
カーソル直前の `[A-Za-z0-9_$\u0080-]*` を prefix とする。`alias.` や `table.` の直後（`.` の次）は、`.` より後ろが prefix で、`.` の前が修飾子。
前方一致・大文字小文字無視。prefix と完全一致する候補は除外してよい。
**文字列リテラル・コメントの中では候補を出さない**（`sqlutil::mask` を使って判定）。

### 2. 文脈判定（カーソル位置の**現在の文**のみを対象にする。`;` で区切られた前後の文は見ない）
| 直前のキーワード | 候補 |
|---|---|
| `FROM`, `JOIN`, `INTO`, `UPDATE`, `TABLE` の直後（カンマ区切りの `FROM a, b` の `b` も） | テーブル |
| `修飾子.` の直後 | その修飾子（エイリアスまたはテーブル名）の列 |
| `SELECT`, `WHERE`, `ON`, `AND`, `OR`, `HAVING`, `GROUP BY`, `ORDER BY`, `SET`, `BY`, 演算子の後 | 列（文中に出てくるテーブルの列を優先）→ キーワード |
| 上記以外 / 行頭 | キーワード → テーブル |

### 3. エイリアス解決
`FROM customers c` / `FROM customers AS c` / `JOIN orders o ON ...` から `c → customers`, `o → orders` を作る。
- スキーマ修飾（`public.customers c`）や引用符（`` `customers` `` `"customers"` `[customers]`）は外して照合する。
- サブクエリ内のエイリアスはそのサブクエリ内でのみ有効（簡易でよい。難しければ文全体で一括解決してよい）。
- 解決できない修飾子は、列候補を出さない（全テーブルの列は出さない）。

### 4. 並び順
1. 文脈に合った種別を先頭、その中で**文に既に出てくるテーブルの列**を先頭、残りは名前の昇順。
2. キーワードは `SELECT FROM WHERE JOIN ... ` の使用頻度順の固定リスト（下記）の並び。

### 5. キーワード一覧（固定）
`SELECT FROM WHERE AND OR NOT IN IS NULL LIKE BETWEEN JOIN LEFT RIGHT INNER OUTER FULL CROSS ON AS GROUP BY ORDER HAVING LIMIT OFFSET TOP DISTINCT UNION ALL INSERT INTO VALUES UPDATE SET DELETE CREATE ALTER DROP TABLE VIEW INDEX BEGIN COMMIT ROLLBACK CASE WHEN THEN ELSE END EXISTS ASC DESC WITH COUNT SUM AVG MIN MAX`
（`GROUP BY` `ORDER BY` は2語1候補として出す。`label` は大文字。）

## 受け入れ条件（`complete.rs` の単体テストとして書く）
`schema` に `customers(id,name,email)`, `orders(id,customer_id,total)` を入れて、`|` をカーソルとして:
1. `sel|` → 先頭が `SELECT`
2. `SELECT * FROM cu|` → 先頭が `customers`（kind=table）
3. `SELECT c.| FROM customers c` → `id, name, email`（kind=column）のみ
4. `SELECT * FROM customers c JOIN orders o ON o.|` → `id, customer_id, total`
5. `SELECT * FROM customers WHERE na|` → 先頭が `name`
6. `SELECT 'cu|'` → 空（文字列内）
7. `-- cu|` → 空（コメント内）
8. `select 1; select * from cu|` → `customers`（前の文に影響されない）
9. 日本語を含む `SELECT '日本語', c.| FROM customers c` でもカーソル位置が正しい
10. 修飾子が不明（`SELECT x.| FROM customers c`）→ 空
11. 候補は50件を超えない

## 注意
- 補完は**1キー入力ごと**に呼ばれうる。テーブル数 5,000 件でも 10ms 以内に返ること（不要なアロケーションを避ける）。
- `schema.tables` が空でもキーワードは返す。
