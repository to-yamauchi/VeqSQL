#![cfg(feature = "postgres")]
//! Dedicated, disposable DB only. No production connection settings or passwords.
use safesql_core::{ConnConfig, DbKind, Param, ParamType, QueryResult, Session, Value};

fn config(read_only: bool) -> ConnConfig {
    let raw = std::env::var("VEQSQL_READONLY_PG_URL").expect("Dedicated readonly fixture required");
    let url = url::Url::parse(&raw).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(url.path(), "/veqsql_readonly");
    assert!(
        url.password().is_none(),
        "This disposable fixture uses local trust auth"
    );
    ConnConfig {
        id: "readonly-review-pg".into(),
        name: "readonly-review-pg".into(),
        kind: DbKind::Postgres,
        host: "127.0.0.1".into(),
        port: url.port(),
        database: "veqsql_readonly".into(),
        user: if read_only {
            "veqsql_ro_actor".into()
        } else {
            url.username().into()
        },
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
        odbc_conn_str: String::new(),
        read_only,
    }
}

async fn query(session: &mut Session, sql: &str) -> safesql_core::Result<QueryResult> {
    let mut outcomes = session.run_script(sql, &[]).await;
    assert_eq!(outcomes.len(), 1);
    outcomes.remove(0)
}

async fn setup() -> Session {
    let mut admin = Session::open(config(false)).await.unwrap();
    query(
        &mut admin,
        "DO $fixture$ BEGIN
        PERFORM pg_advisory_xact_lock(73122461);
        IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='veqsql_ro_actor') THEN
          CREATE ROLE veqsql_ro_actor LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;
        END IF; END $fixture$",
    )
    .await
    .unwrap();
    query(
        &mut admin,
        "GRANT USAGE ON SCHEMA public TO veqsql_ro_actor",
    )
    .await
    .unwrap();
    admin
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_rejects_session_default_bypass() {
    let mut writable = setup().await;
    for result in writable
        .run_script(
            "DO $fixture$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='veqsql_ro_actor') THEN
               CREATE ROLE veqsql_ro_actor LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;
             END IF; END $fixture$;
             CREATE SEQUENCE IF NOT EXISTS public.veqsql_ro_sequence START 1;
             ALTER SEQUENCE public.veqsql_ro_sequence RESTART WITH 1;
             GRANT USAGE ON SCHEMA public TO veqsql_ro_actor;
             GRANT USAGE, SELECT, UPDATE ON SEQUENCE public.veqsql_ro_sequence TO veqsql_ro_actor;",
            &[],
        )
        .await
    {
        result.unwrap();
    }
    let mut readonly = Session::open(config(true)).await.unwrap();
    assert!(
        query(&mut readonly, "SELECT nextval('public.veqsql_ro_sequence')")
            .await
            .is_err()
    );
    let attempt = query(
        &mut readonly,
        "SELECT set_config('default_transaction_read_only','off',false)",
    )
    .await;
    if attempt.is_ok() {
        let mode = query(&mut readonly, "SHOW default_transaction_read_only")
            .await
            .unwrap();
        let changed = query(&mut readonly, "SELECT nextval('public.veqsql_ro_sequence')").await;
        eprintln!(
            "REPRO: set_config passed; mode={:?}; sequence_write_succeeded={}",
            mode.rows[0][0],
            changed.is_ok()
        );
        if let Ok(result) = changed {
            assert_eq!(result.rows[0][0], Value::Int(1));
        }
    }
    assert!(
        attempt.is_err(),
        "Read-only session accepted the setting bypass; see REPRO evidence"
    );
    assert_eq!(
        query(&mut readonly, "SHOW default_transaction_read_only")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("on".into())
    );
    assert!(
        query(&mut readonly, "SELECT nextval('public.veqsql_ro_sequence')")
            .await
            .is_err()
    );
    assert!(!readonly.in_transaction());
    assert!(!readonly.transaction_state_uncertain());
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_allows_normal_queries_and_parameters() {
    setup().await;
    let mut session = Session::open(config(true)).await.unwrap();
    for sql in [
        "SELECT 7::bigint",
        "WITH c AS (SELECT 7::bigint n) SELECT n FROM c",
        "VALUES (7::bigint)",
        "SHOW transaction_read_only",
        "EXPLAIN SELECT 7",
        "TABLE pg_catalog.pg_namespace",
        "SELECT current_setting('default_transaction_read_only')",
    ] {
        assert!(
            !query(&mut session, sql).await.unwrap().rows.is_empty(),
            "{sql}"
        );
        assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    }
    let params = [Param {
        name: "n".into(),
        ty: ParamType::Int,
        value: Some("7".into()),
    }];
    let result = session
        .run_script("SELECT :n::bigint", &params)
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(7));
    for sql in [
        "SET default_transaction_read_only=off",
        "RESET ALL",
        "BEGIN READ WRITE",
        "SET TRANSACTION READ WRITE",
        "SELECT pg_catalog.\"set_config\"('transaction_read_only','off',true)",
    ] {
        assert!(query(&mut session, sql).await.is_err(), "{sql}");
    }
}

async fn functions() -> Session {
    let mut admin = setup().await;
    for result in admin.run_script("CREATE TABLE IF NOT EXISTS public.veqsql_ro_hidden(id integer);
      CREATE OR REPLACE FUNCTION public.veqsql_ro_hidden_write() RETURNS integer LANGUAGE plpgsql AS $body$
      BEGIN INSERT INTO public.veqsql_ro_hidden VALUES(1); RETURN 1; END $body$;
      CREATE OR REPLACE FUNCTION public.veqsql_ro_flip_default() RETURNS text LANGUAGE sql AS $body$
      SELECT pg_catalog.set_config('default_transaction_read_only','off',false) $body$;
      CREATE OR REPLACE FUNCTION public.veqsql_ro_hidden_lo() RETURNS bigint LANGUAGE sql AS $body$
      SELECT pg_catalog.lo_create(0)::bigint $body$;
      GRANT INSERT, SELECT ON public.veqsql_ro_hidden TO veqsql_ro_actor;",&[]).await { result.unwrap(); }
    admin
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_hidden_functions_cannot_write_or_poison_next_query() {
    let mut admin = functions().await;
    let mut session = Session::open(config(true)).await.unwrap();
    assert_eq!(
        query(&mut session, "SELECT public.veqsql_ro_flip_default()")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("off".into())
    );
    assert_eq!(
        query(&mut session, "SHOW default_transaction_read_only")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("on".into())
    );
    assert!(
        query(&mut session, "SELECT public.veqsql_ro_hidden_write()")
            .await
            .is_err()
    );
    assert!(query(&mut session, "SELECT lo_create(0)").await.is_err());
    assert_eq!(
        query(&mut admin, "SELECT count(*) FROM public.veqsql_ro_hidden")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(0)
    );
    assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    assert_eq!(
        query(&mut session, "SELECT 42::bigint").await.unwrap().rows[0][0],
        Value::Int(42)
    );
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_manual_transactions_stay_readonly_and_restore_defaults() {
    functions().await;
    let mut session = Session::open(config(true)).await.unwrap();
    for commit in [true, false] {
        session.begin().await.unwrap();
        query(&mut session, "SELECT public.veqsql_ro_flip_default()")
            .await
            .unwrap();
        assert_eq!(
            query(&mut session, "SHOW transaction_read_only")
                .await
                .unwrap()
                .rows[0][0],
            Value::Text("on".into())
        );
        assert!(session.in_transaction());
        if commit {
            session.commit().await.unwrap();
        } else {
            session.rollback().await.unwrap();
        }
        assert!(!session.in_transaction() && !session.transaction_state_uncertain());
        assert_eq!(
            query(&mut session, "SHOW default_transaction_read_only")
                .await
                .unwrap()
                .rows[0][0],
            Value::Text("on".into())
        );
    }
    session.begin().await.unwrap();
    assert!(
        query(&mut session, "SELECT public.veqsql_ro_hidden_write()")
            .await
            .is_err()
    );
    assert!(session.in_transaction());
    assert!(session.commit().await.is_err());
    assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    query(&mut session, "SELECT 42").await.unwrap();
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_errors_and_large_results_release_owned_transaction() {
    setup().await;
    let mut session = Session::open(config(true)).await.unwrap();
    assert!(query(&mut session, "SELECT 1/0").await.is_err());
    assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    let result = query(
        &mut session,
        "SELECT n::bigint FROM generate_series(1,100001) n",
    )
    .await
    .unwrap();
    assert_eq!(result.rows.len(), 100000);
    assert!(result.truncated);
    assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    query(&mut session, "SELECT 42").await.unwrap();
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_hidden_large_object_changes_are_discarded() {
    let mut admin = functions().await;
    let mut session = Session::open(config(true)).await.unwrap();
    for manual in [false, true] {
        if manual {
            session.begin().await.unwrap();
        }
        let id = query(&mut session, "SELECT public.veqsql_ro_hidden_lo()")
            .await
            .unwrap()
            .rows[0][0]
            .clone();
        let Value::Int(id) = id else {
            panic!("Expected object identifier");
        };
        if manual {
            session.commit().await.unwrap();
        }
        let found = query(
            &mut admin,
            &format!("SELECT count(*) FROM pg_largeobject_metadata WHERE oid={id}"),
        )
        .await
        .unwrap();
        assert_eq!(
            found.rows[0][0],
            Value::Int(0),
            "read-only large object side effect persisted"
        );
        assert!(!session.in_transaction() && !session.transaction_state_uncertain());
    }
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_connection_loss_fails_closed() {
    setup().await;
    let mut session = Session::open(config(true)).await.unwrap();
    assert!(query(
        &mut session,
        "SELECT pg_terminate_backend(pg_backend_pid())"
    )
    .await
    .is_err());
    assert!(session.transaction_state_uncertain());
    assert!(query(&mut session, "SELECT 42").await.is_err());
    let mut fresh = Session::open(config(true)).await.unwrap();
    query(&mut fresh, "SELECT 42").await.unwrap();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_view_staging_keeps_the_same_protection() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut admin = functions().await;
    for r in admin.run_script("CREATE OR REPLACE VIEW public.veqsql_ro_flip_view AS SELECT public.veqsql_ro_flip_default() AS value;
        CREATE OR REPLACE VIEW public.veqsql_ro_write_view AS SELECT public.veqsql_ro_hidden_write() AS value;
        GRANT SELECT ON public.veqsql_ro_flip_view,public.veqsql_ro_write_view TO veqsql_ro_actor;",&[]).await {r.unwrap();}
    let mut session = Session::open(config(true)).await.unwrap();
    let mut staging = safesql_core::federated::Staging::new(100, 100000)
        .await
        .unwrap();
    staging.add_source("PG").await.unwrap();
    session
        .stage_table_with_cancel(
            "PG",
            "veqsql_ro_flip_view",
            &mut staging,
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
    assert_eq!(
        query(&mut session, "SHOW default_transaction_read_only")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("on".into())
    );
    let mut staging = safesql_core::federated::Staging::new(100, 100000)
        .await
        .unwrap();
    staging.add_source("PG").await.unwrap();
    assert!(session
        .stage_table_with_cancel(
            "PG",
            "veqsql_ro_write_view",
            &mut staging,
            Arc::new(AtomicBool::new(false))
        )
        .await
        .is_err());
    assert!(!session.in_transaction() && !session.transaction_state_uncertain());
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL veqsql_readonly DB on loopback"]
async fn postgres_readonly_cancel_preserves_unknown_connection_policy() {
    use std::time::Duration;
    setup().await;
    let mut session = Session::open(config(true)).await.unwrap();
    let cancel = session.postgres_cancellation().unwrap();
    let task = tokio::spawn(async move {
        let result = query(&mut session, "SELECT pg_sleep(30)").await;
        (session, result)
    });
    let mut monitor = Session::open(config(false)).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if query(&mut monitor,"SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'").await.unwrap().rows[0][0]==Value::Int(1){break;}
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(cancel.request().await);
    let (mut session, result) = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert!(result.is_err());
    assert!(session.transaction_state_uncertain());
    assert!(query(&mut session, "SELECT 42").await.is_err());
}
