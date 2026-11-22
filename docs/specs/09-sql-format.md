# 09. SQL整形

SQLを読みやすく整形する（キーワード大文字化・句ごとの改行・インデント）。

## 入り口
- `core/src/format.rs` の `format_sql(sql: &str) -> String`（スタブ。入力をそのまま返している）
- Tauriコマンド `format_sql(sql)`（実装済み）
- **現在は UI の `ui/app.js` の `formatSql()`（JS版の簡易実装）が動いている**。Rust版を作ったら、UIの `formatAction()` を `invoke("format_sql", { sql })` 経由に切り替える（JS版は削除してよい。ブラウザ単体のモックでは残す）。

## 依存
自前実装でも、`sqlformat` クレートの利用でもよい。ただし次の「期待する出力」と**完全一致**させること（`sqlformat` を使う場合はオプションで合わせ、合わなければ自前実装にする）。

## 整形ルール
1. **キーワードを大文字化**する（文字列・コメント・引用識別子・列名/テーブル名は変えない）。
2. 次の句は**新しい行**から始め、現在のブロックの基準インデントに置く:
   `SELECT FROM WHERE GROUP BY ORDER BY HAVING LIMIT OFFSET UNION [ALL] INSERT INTO VALUES UPDATE SET DELETE FROM WITH`、および `[NATURAL|LEFT|RIGHT|INNER|OUTER|FULL|CROSS]… JOIN`（`LEFT OUTER JOIN` のように1つの句として扱う）。
3. インデントは**空白4つ**。
4. `SELECT` の項目が1つなら `SELECT 項目` と同じ行、2つ以上なら次の行から基準+1のインデントで**1項目1行**にする。`SET` は従来どおり次の行から1項目1行にする。カンマは行末、`DISTINCT` / `ALL` / `TOP n` は `SELECT` と同じ行に残す。
5. `WHERE` / `HAVING` / `JOIN ... ON` の中の `AND` / `OR` は、**基準+1のインデントで新しい行**にする。ただし `BETWEEN a AND b` の `AND` は改行しない。`CASE ... END` の中は改行しない。
6. `JOIN` の `ON` は同じ行に続ける。
7. サブクエリ（`(` の直後が `SELECT` / `WITH`）は、`(` の後で改行し、**`(` を含む行のインデント+1** を基準にして中身を整形、`)` はその行のインデントに戻して単独の行に置く。
8. 括弧が関数呼び出し・IN リスト・`VALUES` の組などの場合は**改行しない**（1行のまま）。関数名と `(` の間に空白を入れない（`count(*)`、`coalesce(a, 0)`）。`IN (`、`VALUES (` などキーワードの後は空白を1つ入れる。
9. `,` の前に空白を入れず、後ろは空白1つ（`SELECT`/`SET` の項目区切りは改行）。`.` と `::` の前後に空白を入れない。
10. 文の区切り `;` の後は**空行を1つ**入れて次の文を始める。
11. コメント: `--` 行コメントは、元の位置（行の途中なら同じ行の末尾、行頭なら独立行）を保ち、直後に改行する。`/* */` はそのまま残す。**コメントの中身は変更しない**。
12. パラメータ（`:name`）はそのまま。`:name` を識別子として分割しない。
13. 冪等であること: `format(format(x)) == format(x)`。
14. 解析できない入力（閉じていない文字列等）でもパニックせず、**できる範囲で整形して返す**（失敗時は元の文字列を返してよい）。
15. 空白・改行の入力差（大小・空白の個数・改行の有無）で出力が変わらない。ただし**コメントの位置**は例外。

## 期待する出力（ゴールデンテスト）
`docs/specs/fixtures/format_cases.json` に `{input, expected}` の配列がある（JS版の実出力）。これをそのままテストの基準にする。
Rust版が**より良い整形を出す場合は、JSONの期待値を更新してよい**が、更新理由を書くこと（既定は一致させる）。

### ケース1
入力:
```sql
select c.id, c.name, o.total from customers c left outer join orders o on o.customer_id = c.id where o.status = :status and o.total between 10 and 20 or c.id in (select customer_id from vip where rank > 3) group by c.id, c.name having count(*) > 1 order by o.total desc limit 50;
```
期待する出力:
```sql
SELECT
    c.id,
    c.name,
    o.total
FROM customers c
LEFT OUTER JOIN orders o ON o.customer_id = c.id
WHERE o.status = :status
    AND o.total BETWEEN 10 AND 20
    OR c.id IN (
        SELECT customer_id
        FROM vip
        WHERE rank > 3
    )
GROUP BY c.id, c.name
HAVING count(*) > 1
ORDER BY o.total DESC
LIMIT 50;
```

### ケース2
入力:
```sql
-- note
select count(*), coalesce(a,0) as x, case when a > 1 and b < 2 then 'y;z' else 'n' end, e::int from t; update t set a = 1, b = :b where id = 3; delete from t where x = 1
```
期待する出力:
```sql
-- note
SELECT
    count(*),
    coalesce(a, 0) AS x,
    CASE WHEN a > 1 AND b < 2 THEN 'y;z' ELSE 'n' END,
    e::int
FROM t;

UPDATE t
SET
    a = 1,
    b = :b
WHERE id = 3;

DELETE FROM t
WHERE x = 1
```

### ケース3
入力:
```sql
insert into t (a, b) values (1, 'x'), (2, :v)
```
期待する出力:
```sql
INSERT INTO t (a, b)
VALUES (1, 'x'), (2, :v)
```

## 受け入れ条件
- `format.rs` の単体テストが、上記ゴールデン3件と次の追加ケースをすべて通す:
  1. 冪等性（ゴールデンの出力をもう一度整形しても同じ）
  2. `select 'where ; and' from t` → 文字列中の語は変わらず、`SELECT 'where ; and'\nFROM t`
  3. `select 1 -- 末尾コメント\nfrom t` → コメントが `1` の行に残る
  4. `select /* a */ 1` → ブロックコメントが残る
  5. 日本語の列名・テーブル名・コメントが壊れない
  6. 閉じていない文字列 `select 'abc` でパニックしない
  7. 10万文字のSQLを100ms以内で整形
- `cargo clippy` が通る。

## 注意
- 整形は**表示上の変換のみ**。実行されるSQLの意味を変えてはならない（特に文字列・識別子・コメント内の語、`:name`）。
- キーワード判定は、予約語でない一般的な列名（`name`, `value`, `type`, `status` 等）を大文字化しないこと。大文字化する語は仕様書の「整形ルール」2と、JS版の `KW`（`ui/app.js`）の一覧に限る。
