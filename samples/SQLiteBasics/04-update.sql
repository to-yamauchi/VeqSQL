-- 注文102の金額を更新します。VeqSQLで対象1件と変更後の見込みを確認できます。
UPDATE sample_orders
SET amount_yen = 3800
WHERE order_id = 102;
