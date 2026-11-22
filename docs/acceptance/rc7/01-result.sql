-- 大きな整数、精度を保った文字列、日本語、NULLを確認
SELECT
    sample_id,
    exact_integer,
    exact_text,
    label,
    nullable_note
FROM sample_values
ORDER BY sample_id;
