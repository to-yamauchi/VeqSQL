-- 更新先「Accessサンプル」を選択し、両DBを接続して「複数DB結合」をONにします。
-- NewCustomersに載っている顧客だけを削除します（サンプルでは101番）。
DELETE FROM "Accessサンプル".Customers AS c
WHERE EXISTS (
    SELECT 1 FROM "SQLiteサンプル".NewCustomers AS s
    WHERE s.CustomerID = c.CustomerID
);
-- 成功後は未コミットです。確認してコミットかロールバックを選びます。
