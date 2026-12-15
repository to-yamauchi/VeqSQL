INSERT INTO sample_customers (customer_id, name, city)
VALUES (1, '青木商店', '東京'),
       (2, '森文具店', '大阪'),
       (3, '海辺書店', '福岡')
ON CONFLICT (customer_id) DO NOTHING;

INSERT INTO sample_orders (order_id, customer_id, ordered_on, amount_yen)
VALUES (101, 1, '2026-12-01', 1200),
       (102, 1, '2026-12-03', 3500),
       (103, 2, '2026-12-05', 2200)
ON CONFLICT (order_id) DO NOTHING;
