-- 金額が2,000円以上の注文を検索します（2件）。
SELECT order_id, ordered_on, amount_yen
FROM sample_orders
WHERE amount_yen >= 2000
ORDER BY amount_yen DESC, order_id;

-- 注文と顧客名を結び付けます（3件）。
SELECT o.order_id, c.name, o.ordered_on, o.amount_yen
FROM sample_orders AS o
JOIN sample_customers AS c ON c.customer_id = o.customer_id
ORDER BY o.order_id;

-- 注文のない顧客も含めて件数と合計金額を集計します（3件）。
SELECT c.name,
       COUNT(o.order_id) AS order_count,
       COALESCE(SUM(o.amount_yen), 0) AS total_yen
FROM sample_customers AS c
LEFT JOIN sample_orders AS o ON o.customer_id = c.customer_id
GROUP BY c.customer_id, c.name
ORDER BY total_yen DESC, c.customer_id;
