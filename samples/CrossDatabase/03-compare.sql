-- Accessサンプルを選択。複数DB結合をOFF、比較実行をONにします。
-- 最初にこのSELECTを実行すると比較前を記録します。
SELECT CustomerID, CustomerName, City FROM Customers ORDER BY CustomerID;
-- 別のタブから反映後、このタブで同じSELECTを再実行すると比較します。
-- SQL・パラメータ・接続設定が同じ結果同士を比較します。
-- ロールバック後にもう一度実行すれば、元の値へ戻ったことも比較できます。
