-- 更新先「Accessサンプル」を選択し、両DBを接続して「複数DB結合」をONにします。
-- SQLite側のCityUpdatesに一致する顧客の住所を更新します。
UPDATE "Accessサンプル".Customers AS c
SET City = s.City
FROM "SQLiteサンプル".CityUpdates AS s
WHERE c.CustomerID = s.CustomerID;
-- 成功後は未コミットです。確認してコミットかロールバックを選びます。
