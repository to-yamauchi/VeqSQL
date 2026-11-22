use safesql_core::{format::format_sql, Param, ParamType, Session};

pub async fn verify(session: &mut Session) {
    let setup = session.run_script(
        "CREATE TEMPORARY TABLE safesql_format_test (id INTEGER, name VARCHAR(40)); INSERT INTO safesql_format_test VALUES (1, '日本語'), (2, 'two')",
        &[],
    ).await;
    for result in setup {
        result.expect("一時テーブルを準備できること");
    }
    let parameter = Param {
        name: "minimum".into(),
        ty: ParamType::Int,
        value: Some("1".into()),
    };
    for sql in [
        "select 'where ; and' as val from safesql_format_test where id=:minimum",
        "select id,name from safesql_format_test where id>=:minimum order by id",
        "select coalesce(name, 'a,b') as val from safesql_format_test order by id",
        "select case when id in (1,2) then name else 'x,y' end as val from safesql_format_test order by id",
        "select (select max(id) from (select 1 as id union all select 2 as id) s) as max_id, name from safesql_format_test order by id",
        "select name -- 注釈\nfrom safesql_format_test where id=:minimum",
    ] {
        let formatted = format_sql(sql);
        let original = session.run_script(sql, std::slice::from_ref(&parameter)).await.remove(0).unwrap();
        let result = session.run_script(&formatted, std::slice::from_ref(&parameter)).await.remove(0).unwrap();
        assert_eq!(result.columns, original.columns, "{sql} -> {formatted}");
        assert_eq!(result.rows, original.rows, "{sql} -> {formatted}");
        assert_eq!(format_sql(&formatted), formatted, "{sql}");
    }
}
