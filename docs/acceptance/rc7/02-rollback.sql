-- F5ですべて実行。結果1は temporary、結果2は before。
BEGIN;
UPDATE test_state SET state = 'temporary' WHERE id = 1;
SELECT state AS before_rollback FROM test_state WHERE id = 1;
ROLLBACK;
SELECT state AS after_rollback FROM test_state WHERE id = 1;
