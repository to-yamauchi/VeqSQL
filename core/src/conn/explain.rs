//! DB-specific estimated plans. No ANALYZE or execution of the user's SELECT.
use super::*;

impl Session {
    pub async fn run_explain_with_progress(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
    ) -> Vec<Result<QueryResult>> {
        let plan = match self.explain_statement(sql) {
            Ok(plan) => plan,
            Err(error) => return vec![Err(error)],
        };
        if !matches!(
            self.config.kind,
            crate::DbKind::Mssql | crate::DbKind::Postgres
        ) && !drivers::uses_oracle_sql(&self.config)
        {
            return self.run_script_with_progress(&plan, params, progress).await;
        }
        if drivers::uses_oracle_sql(&self.config) && self.config.read_only {
            return vec![Err(Error::Unsupported("Oracleの推定計画はPLAN_TABLEへの一時書き込みが必要です。読み取り専用設定は解除しません。".into()))];
        }
        if self.tx_state_uncertain {
            return vec![Err(Error::OutcomeUnknown)];
        }
        if self.script_stop.load(Ordering::Acquire)
            || self
                .cancellation_flag()
                .is_some_and(|f| f.load(Ordering::Acquire))
        {
            return vec![Err(Error::Cancelled)];
        }
        if let Some(progress) = progress {
            progress.store(1, Ordering::Release);
        }
        let (bound, order) = if self.config.kind == crate::DbKind::Mssql {
            sqlutil::rewrite_mssql_params(&plan)
        } else if self.config.kind == crate::DbKind::Postgres {
            sqlutil::rewrite_postgres_params(&plan)
        } else {
            sqlutil::rewrite_params(&plan, self.driver.placeholder_style())
        };
        let args = order
            .iter()
            .map(|name| {
                params
                    .iter()
                    .find(|p| p.name == *name)
                    .ok_or_else(|| {
                        Error::Sql(format!("パラメータ :{name} の値が指定されていません"))
                    })?
                    .to_bind()
                    .map_err(Error::Sql)
            })
            .collect::<Result<Vec<_>>>();
        let args = match args {
            Ok(args) => args,
            Err(error) => return vec![Err(error)],
        };
        let started = Instant::now();
        let isolated = drivers::uses_oracle_sql(&self.config);
        let result = self
            .driver
            .estimated_plan(&bound, &args, self.max_rows)
            .await;
        if !isolated
            && matches!(
                result,
                Err(Error::OutcomeUnknown
                    | Error::CancellationOutcomeUnknown
                    | Error::CancellationFailedOutcomeUnknown
                    | Error::OdbcOutcomeUnknown(_)
                    | Error::OracleOutcomeUnknown(_))
            )
        {
            self.in_tx = true;
            self.tx_state_uncertain = true;
        }
        vec![result.map(|mut r| {
            r.elapsed_ms = started.elapsed().as_millis();
            r
        })]
    }
    pub fn explain_uses_isolated_connection(&self) -> bool {
        drivers::uses_oracle_sql(&self.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    struct Probe {
        log: Arc<Mutex<Vec<String>>>,
        tx: bool,
        fail_plan: bool,
        fail_cleanup: bool,
    }
    #[async_trait]
    impl Driver for Probe {
        async fn execute(
            &mut self,
            sql: &str,
            args: &[BindValue],
            _: usize,
        ) -> Result<QueryResult> {
            self.log
                .lock()
                .unwrap()
                .push(format!("{sql} [args={}]", args.len()));
            if self.fail_plan && sql.starts_with("EXPLAIN PLAN") {
                return Err(Error::Sql("plan denied".into()));
            }
            Ok(QueryResult {
                columns: if sql.contains("DBMS_XPLAN") {
                    vec!["PLAN_TABLE_OUTPUT".into()]
                } else {
                    vec![]
                },
                ..Default::default()
            })
        }
        async fn estimated_plan(
            &mut self,
            sql: &str,
            args: &[BindValue],
            _: usize,
        ) -> Result<QueryResult> {
            if self.fail_plan || self.fail_cleanup {
                return Err(Error::Sql(
                    "isolated plan failed; original untouched".into(),
                ));
            }
            self.log
                .lock()
                .unwrap()
                .push(format!("ESTIMATE {sql} [args={}]", args.len()));
            Ok(QueryResult::default())
        }
        fn placeholder_style(&self) -> sqlutil::Placeholder {
            sqlutil::Placeholder::Question
        }
        async fn begin(&mut self) -> Result<()> {
            self.tx = true;
            self.log.lock().unwrap().push("BEGIN".into());
            Ok(())
        }
        async fn commit(&mut self) -> Result<()> {
            panic!("No commit during plan retrieval")
        }
        async fn rollback(&mut self) -> Result<()> {
            self.tx = false;
            self.log.lock().unwrap().push("ROLLBACK".into());
            Ok(())
        }
        async fn transaction_state(&mut self) -> Result<Option<bool>> {
            Ok(Some(self.tx))
        }
        async fn list_children(&mut self, _: &[String]) -> Result<Vec<Node>> {
            Ok(vec![])
        }
        async fn schema(&mut self) -> Result<Schema> {
            Ok(Schema::default())
        }
        async fn ping(&mut self) -> Result<()> {
            Ok(())
        }
    }
    fn probe(
        existing: bool,
        read_only: bool,
        fail_plan: bool,
        fail_cleanup: bool,
    ) -> (Session, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(vec![]));
        let config=serde_json::from_value(serde_json::json!({"id":"plan-probe","name":"plan","kind":"odbc","read_only":read_only,"odbc_conn_str":"Driver={VeqSQL Oracle Direct};DBQ={//localhost:1521/FREEPDB1};SAFESQL_MODE={oracle-direct};"})).unwrap();
        (
            Session {
                instance_id: next_session_instance().unwrap(),
                config,
                driver: Box::new(Probe {
                    log: log.clone(),
                    tx: existing,
                    fail_plan,
                    fail_cleanup,
                }),
                in_tx: existing,
                tx_state_uncertain: false,
                review_rollback_required: false,
                pending_comparison: None,
                recent_comparison_ack: None,
                #[cfg(feature = "sqlite")]
                delivery_checkpoint: None,
                script_stop: Arc::new(AtomicBool::new(false)),
                max_rows: 100,
                max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
            },
            log,
        )
    }
    #[tokio::test]
    async fn oracle_plan_routes_without_touching_business_transaction() {
        for existing in [false, true] {
            let (mut session, log) = probe(existing, false, false, false);
            let result = session
                .run_explain_with_progress(
                    "SELECT * FROM demo WHERE id=:id",
                    &[Param {
                        name: "id".into(),
                        ty: crate::ParamType::Int,
                        value: Some("9".into()),
                    }],
                    None,
                )
                .await;
            assert!(result[0].is_ok(), "{:?}", result);
            assert_eq!(session.in_transaction(), existing);
            assert!(!session.transaction_state_uncertain());
            let log = log.lock().unwrap();
            assert!(log.iter().any(|s| s.starts_with("ESTIMATE SELECT")
                && s.contains("id=?")
                && s.contains("args=1")));
            assert!(!log.iter().any(|s| s == "ROLLBACK"));
            assert!(!log.iter().any(|s| s == "COMMIT"));
        }
    }
    #[tokio::test]
    async fn oracle_failure_preserves_business_transaction() {
        let (mut s, log) = probe(true, false, true, false);
        assert!(s
            .run_explain_with_progress("SELECT * FROM demo", &[], None)
            .await[0]
            .is_err());
        assert!(s.in_transaction());
        assert!(!s.transaction_state_uncertain());
        let log = log.lock().unwrap();
        assert!(!log
            .iter()
            .any(|s| s == "ROLLBACK" || s.contains("DBMS_XPLAN")));
    }
    #[tokio::test]
    async fn isolated_cleanup_failure_keeps_original_certain_and_readonly_or_cancelled_plans_do_not_write(
    ) {
        let (mut s, _) = probe(true, false, false, true);
        assert!(s
            .run_explain_with_progress("SELECT * FROM demo", &[], None)
            .await[0]
            .is_err());
        assert!(!s.transaction_state_uncertain());
        let (mut s, log) = probe(false, true, false, false);
        assert!(s
            .run_explain_with_progress("SELECT * FROM demo", &[], None)
            .await[0]
            .is_err());
        assert!(log.lock().unwrap().is_empty());
        let (mut s, log) = probe(false, false, false, false);
        s.script_stop.store(true, Ordering::Release);
        assert!(matches!(
            s.run_explain_with_progress("SELECT * FROM demo", &[], None)
                .await[0],
            Err(Error::Cancelled)
        ));
        assert!(log.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn plans_reject_mutations_multiple_statements_and_unbound_values_before_execution() {
        for sql in [
            "UPDATE demo SET id=1",
            "SELECT 1; DELETE FROM demo",
            "SELECT * INTO x FROM demo",
            "SELECT * FROM demo WHERE id=:missing",
        ] {
            let (mut s, log) = probe(false, false, false, false);
            assert!(s.run_explain_with_progress(sql, &[], None).await[0].is_err());
            assert!(log.lock().unwrap().is_empty());
        }
    }
    #[tokio::test]
    async fn mssql_routes_to_estimated_plan_instead_of_executing_select() {
        let (mut s, log) = probe(false, true, false, false);
        s.config.kind = crate::DbKind::Mssql;
        assert!(s
            .run_explain_with_progress(
                "SELECT id FROM demo WHERE id=:id",
                &[Param {
                    name: "id".into(),
                    ty: crate::ParamType::Int,
                    value: Some("9".into())
                }],
                None
            )
            .await[0]
            .is_ok());
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert!(log[0].starts_with("ESTIMATE SELECT"));
        assert!(log[0].contains("args=1"));
    }
}
