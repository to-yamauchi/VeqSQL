-- 更新先「Accessサンプル」を選択し、両DBを接続して「複数DB結合」をONにします。
-- このファイルはSQLを実行すると実際にINSERTします。成功後は未コミットです。
INSERT INTO "Accessサンプル".Customers (CustomerID, CustomerName, City)
SELECT CustomerID, CustomerName, City
FROM "SQLiteサンプル".NewCustomers ORDER BY CustomerID;
-- 内容を確認してコミット、またはロールバックしてください。
-- 重複キーなどで失敗した場合は今回のINSERTを全件ロールバックします。
