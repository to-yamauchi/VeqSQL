//! Background scheduler for approved macros. Runs only while this process lives.
use super::*;
use safesql_core::{macro_run_lock, macro_schedule, macro_runner, macro_registry, macro_key, workspace};

fn seconds() -> Result<i64, String> {
    let value = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "System clock is unavailable")?.as_secs();
    i64::try_from(value).map_err(|_| "System clock is unavailable".into())
}

async fn lock(path: PathBuf, id: String) -> Result<std::fs::File, macro_run_lock::LockError> {
    tokio::task::spawn_blocking(move || macro_run_lock::acquire(&path, &id)).await
        .unwrap_or(Err(macro_run_lock::LockError::Unavailable))
}

/// A task removal uses the same lock as its execution, so a successful removal
/// cannot race with an execution that has already claimed the task.
pub async fn remove(st: &AppState, id: &str) -> Result<bool, String> {
    let path=macro_schedule_path(st).await?;
    let _guard=lock(path.clone(),format!("task:{id}")).await.map_err(|e| match e {
        macro_run_lock::LockError::Busy => "Task is running",
        _ => "Cannot check task lock",
    })?;
    macro_schedule::remove(&path,id).await
}

async fn execute(st: &AppState, task: macro_schedule::ClaimedTask) -> Result<(), String> {
    let (registry, queries) = macro_paths(st).await?;
    let parent=registry.parent().ok_or("Workspace path is unavailable")?;
    let history=parent.join("macro-history.sqlite3");
    let emergency=parent.join("macro-emergency");
    let id=&task.task.macro_id;
    let workspace_path=st.workspace_path.lock().await.clone();
    let zone=match workspace::macro_timezone(&workspace_path).await {
        Ok(zone)=>zone,
        Err(_)=>{macro_runner::record_preflight_unknown_zone(&history,&emergency,id).await?;return Err("Macro time zone is unavailable".into());}
    };
    let registration=match macro_registry::load(&registry,id).await {
        Ok(Some(value))=>value,
        Ok(None)=>{macro_runner::record_preflight_for_zone(&history,&emergency,id,"NOT_APPROVED",false,&zone).await?;return Err("Macro is not approved".into());}
        Err(_)=>{macro_runner::record_preflight_for_zone(&history,&emergency,id,"APPROVAL_UNAVAILABLE",false,&zone).await?;return Err("Macro approval is unavailable".into());}
    };
    let connections=match configured_connections(st).await {
        Ok(value)=>value,
        Err(_)=>{macro_runner::record_preflight_for_zone(&history,&emergency,id,"APPROVAL_UNAVAILABLE",false,&zone).await?;return Err("Macro approval is unavailable".into());}
    };
    let key=match macro_key::load(&registry) {
        Ok(value)=>value,
        Err(_)=>{macro_runner::record_preflight_for_zone(&history,&emergency,id,"KEY_UNAVAILABLE",false,&zone).await?;return Err("Macro approval key is unavailable".into());}
    };
    let saved = saved_results_path(st).await?;
    let stop = Arc::new(AtomicBool::new(false));
    let _active = match register_active_macro(st, id, stop.clone(), Some(task.task.id.clone())) {
        Ok(active) => active,
        Err(error) => {
            if error == "Macro is already running" {
                macro_runner::record_preflight_for_zone(&history,&emergency,id,"ALREADY_RUNNING",true,&zone).await?;
            }
            return Err(error);
        }
    };
    let result = macro_runner::run_scheduled_for_zone_with_cancel(&registry,&queries,&history,&emergency,&saved,
        id,Path::new(&registration.path),&key,&connections,&zone,&task.approval_tag,&stop).await;
    result?;
    Ok(())
}

async fn record_missed(st: &AppState, id: &str) -> Result<(), String> {
    let (registry,_) = macro_paths(st).await?;
    let parent=registry.parent().ok_or("Workspace path is unavailable")?;
    let history=parent.join("macro-history.sqlite3"); let emergency=parent.join("macro-emergency");
    let workspace_path=st.workspace_path.lock().await.clone();
    let zone=match workspace::macro_timezone(&workspace_path).await {
        Ok(zone)=>zone,
        Err(_)=>{macro_runner::record_preflight_unknown_zone(&history,&emergency,id).await?;return Err("Macro time zone is unavailable".into());}
    };
    macro_runner::record_preflight_for_zone(&history,&emergency,id,"MISSED_SCHEDULE",true,&zone).await
}

pub async fn run(handle: tauri::AppHandle) {
    loop {
        let path=match macro_schedule_path(&handle.state::<AppState>()).await {
            Ok(path)=>path, Err(_)=>{tokio::time::sleep(Duration::from_secs(5)).await;continue;}
        };
        let guard=match lock(path.clone(),"scheduler".into()).await {
            Ok(guard)=>guard,
            Err(_)=>{tokio::time::sleep(Duration::from_secs(5)).await;continue;}
        };
        // For business-day tasks, make one bounded initial attempt to fetch
        // the selected country's holidays before claiming any task. Failure
        // falls back to weekly/manual rules as requested; ordinary tasks do
        // not wait for the network.
        if handle.state::<AppState>().demo.is_none() && macro_schedule::business_plans(&path,None).await.is_ok_and(|plans|!plans.is_empty()) {
            if let Ok(calendar_path)=business_calendar_path(&handle.state::<AppState>()).await {
                let country=safesql_core::business_calendar::system_country().unwrap_or("");
                if safesql_core::business_calendar::select_country(&calendar_path,country,true).await.is_ok() {
                    if let Ok(snapshot)=safesql_core::business_calendar::load(&calendar_path).await {
                        if snapshot.holidays.is_empty() {
                            if let Some(country)=snapshot.selected_country.as_deref().filter(|value|super::holiday_fetch::supported(value)) {
                                let _=super::holiday_fetch::refresh(&calendar_path,country).await;
                            }
                        }
                    }
                }
            }
        }
        // Only the exclusive scheduler resets deadlines, skipping runs missed
        // during shutdown rather than replaying them at login.
        if macro_schedule::reset_deadlines(&path).await.is_err() { drop(guard);tokio::time::sleep(Duration::from_secs(5)).await;continue; }
        loop {
            let tasks=match macro_schedule::list(&path).await {
                Ok(tasks)=>tasks,
                Err(_)=>{let _=handle.emit("macro-scheduler-error", "TASK_STORE_UNAVAILABLE");tokio::time::sleep(Duration::from_secs(5)).await;continue;}
            };
            let business=match business_calendar_path(&handle.state::<AppState>()).await {
                Ok(path)=>{
                    let country=safesql_core::business_calendar::system_country().unwrap_or("");
                    if safesql_core::business_calendar::select_country(&path,country,true).await.is_ok() {
                        safesql_core::business_calendar::load(&path).await.ok().map(|snapshot|snapshot.calendar)
                    } else {None}
                },
                Err(_)=>None,
            };
            for task in tasks {
                let _task_guard=match lock(path.clone(),format!("task:{}",task.id)).await {
                    Ok(guard)=>guard, Err(_)=>continue,
                };
                let now=match seconds() {Ok(now)=>now,Err(_)=>{let _=handle.emit("macro-scheduler-error", "CLOCK_UNAVAILABLE");break;}};
                {
                    let state=handle.state::<AppState>();
                    let mut exit=state.scheduler_exit.lock().await;
                    if !exit.begin() { break; }
                }
                match macro_schedule::claim_due_with_business(&path,&task.id,now,macro_task_limit(),business.as_ref()).await {
                    Ok(Some(claim))=>{
                        let runner_handle=handle.clone();
                        let task_id=task.id.clone();
                        // Keep the per-task OS lock until execution completes.
                        // A separate monitor always releases the exit guard,
                        // even if the worker panics.
                        let worker=tauri::async_runtime::spawn(async move {
                            let _guard=_task_guard;
                            let missed=claim.missed;
                            let result=if missed { record_missed(&runner_handle.state::<AppState>(),&claim.task.macro_id).await }
                                else { execute(&runner_handle.state::<AppState>(),claim).await };
                            (result.is_ok(),missed)
                        });
                        let monitor=handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let outcome=worker.await;
                            let unknown=outcome.is_err();
                            let (ok,missed)=outcome.unwrap_or((false,false));
                            let _=monitor.emit("macro-task-finished",serde_json::json!({"id":task_id,"ok":ok,"skipped":missed && ok,"unknown":unknown}));
                            monitor.state::<AppState>().scheduler_exit.lock().await.finish();
                        });
                    },
                    Ok(None)=>{handle.state::<AppState>().scheduler_exit.lock().await.finish();},
                    Err(_)=>{let _=handle.emit("macro-scheduler-error", "TASK_STORE_UNAVAILABLE");handle.state::<AppState>().scheduler_exit.lock().await.finish();}
                }
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{BufRead,BufReader,Write},process::{Child,Command,Stdio},sync::mpsc};
    struct ChildCleanup(Child);
    impl Drop for ChildCleanup {
        fn drop(&mut self) { if self.0.try_wait().ok().flatten().is_none() { let _=self.0.kill(); let _=self.0.wait(); } }
    }

    #[test]
    fn task_lock_holder() {
        let Some(path)=std::env::var_os("VEQSQL_TEST_SCHEDULE_LOCK") else { return; };
        let _guard=macro_run_lock::acquire(Path::new(&path),"task:daily").unwrap();
        println!("VEQSQL_TEST_TASK_LOCK_READY");std::io::stdout().flush().unwrap();
        let mut line=String::new();std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line,"release\n");
    }

    #[test]
    fn removal_waits_for_a_task_locked_by_another_process() { tauri::async_runtime::block_on(async {
        let dir=tempfile::tempdir().unwrap();let state=AppState::default();
        *state.workspace_path.lock().await=dir.path().join("workspace.db");
        let path=macro_schedule_path(&state).await.unwrap();
        let task=macro_schedule::Task{id:"daily".into(),macro_id:"m".into(),interval_seconds:60};
        macro_schedule::add(&path,&task,macro_schedule::TaskLimit::Free,&[1;32]).await.unwrap();
        let mut child=ChildCleanup(Command::new(std::env::current_exe().unwrap())
            .args(["--exact","scheduler::tests::task_lock_holder","--nocapture"])
            .env("VEQSQL_TEST_SCHEDULE_LOCK",&path)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
        let stdout=child.0.stdout.take().unwrap();let (sender,receiver)=mpsc::channel();
        let reader=std::thread::spawn(move||{let mut reported=false;for line in BufReader::new(stdout).lines().map_while(Result::ok){
            if !reported && line.contains("VEQSQL_TEST_TASK_LOCK_READY") {let _=sender.send(());reported=true;}
        }});
        receiver.recv_timeout(Duration::from_secs(30)).expect("child did not lock task");
        assert_eq!(remove(&state,"daily").await.unwrap_err(),"Task is running");
        assert_eq!(macro_schedule::list(&path).await.unwrap().len(),1);
        child.0.stdin.take().unwrap().write_all(b"release\n").unwrap();
        assert!(child.0.wait().unwrap().success());reader.join().unwrap();
        assert!(remove(&state,"daily").await.unwrap());
    }); }

    #[test]
    fn removal_does_not_interrupt_a_claimed_task() { tauri::async_runtime::block_on(async {
        let dir=tempfile::tempdir().unwrap();
        let state=AppState::default();
        *state.workspace_path.lock().await=dir.path().join("workspace.db");
        let path=macro_schedule_path(&state).await.unwrap();
        let task=macro_schedule::Task{id:"daily".into(),macro_id:"m".into(),interval_seconds:60};
        macro_schedule::add(&path,&task,macro_schedule::TaskLimit::Free,&[1;32]).await.unwrap();
        let guard=lock(path.clone(),"task:daily".into()).await.unwrap();
        assert_eq!(remove(&state,"daily").await.unwrap_err(),"Task is running");
        assert_eq!(macro_schedule::list(&path).await.unwrap().len(),1);
        drop(guard);
        assert!(remove(&state,"daily").await.unwrap());
        assert!(macro_schedule::list(&path).await.unwrap().is_empty());
    }); }
}
