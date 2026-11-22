-- 接続名を「Accessサンプル」「SQLiteサンプル」として両方を開き、複数DB結合をONにします。
-- 選択中の接続もSQLの参照先に含めてください。
SELECT a.CustomerID, s.City
FROM "Accessサンプル".Customers a
JOIN "SQLiteサンプル".CityUpdates s ON a.CustomerID = s.CustomerID
ORDER BY a.CustomerID;
-- 「結果をDBへ反映」→Accessサンプル→Customers→UPDATE→キーCustomerID。
-- 反映は未コミットです。Access側のSELECTで確認し、ロールバックして戻せます。
