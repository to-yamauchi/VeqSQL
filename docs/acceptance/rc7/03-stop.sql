-- F5ですべて実行。処理中に「停止」を押してください。
-- 止めずに完走したときも、書き込むのはこの試験用DBのマーカー1件だけです。
WITH RECURSIVE numbers(n) AS (
    VALUES (0)
    UNION ALL
    SELECT n + 1 FROM numbers WHERE n < 250000000
)
SELECT SUM(n) AS total FROM numbers;

UPDATE test_state SET state = 'stop-missed' WHERE id = 1;
