"use strict";
(() => {
  const section=$("#macroTaskSection"), list=$("#macroTaskList"), status=$("#macroTaskStatus");
  const dialog=$("#macroTaskDlg"), form=$("#macroTaskForm"), formStatus=$("#macroTaskFormStatus");
  const tr=(key,values)=>SafeSqlI18n.translate(key,values);
  let enabled=false, pending=null, saving=false, revision=0, formStatusKey=null;
  function setFormStatus(key) { formStatusKey=key; formStatus.textContent=key ? tr(key) : ""; }

  function showTaskNotification(key,name,warning) {
    const marker='\uFDD0', template=tr(key,{name:marker}), position=template.indexOf(marker);
    if(position<0 || template.indexOf(marker,position+marker.length)>=0) {
      status.textContent=tr(key,{name})+warning;return;
    }
    const taskName=document.createElement('bdi');taskName.dir='auto';taskName.textContent=name;
    status.replaceChildren(document.createTextNode(template.slice(0,position)),taskName,document.createTextNode(template.slice(position+marker.length)+warning));
  }

  async function refresh() {
    if (!enabled || !T) return;
    const request=++revision;
    try {
      await workspaceReady;
      const [tasks,calendars,plans]=await Promise.all([invoke("list_macro_tasks"),invoke("list_macro_calendars"),invoke("list_macro_business_plans")]);
      if (!enabled || request!==revision) return;
      list.replaceChildren(...tasks.map(task=>{
        const button=document.createElement("button");
        button.type="button"; button.textContent=task.id;
        const calendar=calendars[task.id];
        button.title=calendar ? `${task.macro_id} / ${tr(`macro_schedule_${calendar.frequency}`)} / ${calendar.start_date} ${calendar.time} (${calendar.zone})` : `${task.macro_id} / ${tr("macro_task_interval_display",{count:task.interval_seconds / 60})}`;
        const plan=plans[task.id];
        if(plan) {
          const format=seconds=>VeqSqlLocaleFormat.scheduledTime(seconds,document.documentElement.lang,plan.zone);
          let detail=tr(plan.completed?"macro_business_completed":plan.available?"macro_business_next":"macro_business_unavailable");
          if(plan.available && !plan.completed) {
            detail+=` ${format(plan.next_at)} (${plan.zone})`;
            if(plan.base_at!==plan.next_at) detail+=` · ${tr("macro_business_shifted")} ${format(plan.base_at)}`;
          }
          button.textContent+=`\n${detail}`;button.title+=`\n${detail}`;button.classList.add("business-task-plan");
        }
        button.oncontextmenu=event=>{
          event.preventDefault(); event.stopPropagation();
          showMenu(event.clientX,event.clientY,[
            {menuKey:"stop",fn:async()=>{try{await invoke("cancel_scheduled_macro",{id:task.id});status.textContent=tr("pending_stop");}catch{status.textContent=tr("macro_task_list_error");}}},
            {menuKey:"macro_task_delete",danger:true,fn:()=>remove(task)}]);
        };
        return button;
      }));
      status.textContent=tr("macro_task_count_standard",{count:tasks.length})+(tasks.length ? "" : ` · ${tr("macro_task_empty")}`);
    } catch { if (request===revision) { list.replaceChildren();status.textContent=tr("macro_task_list_error"); } }
  }
  async function remove(task) {
    const choice=await fileChoice(tr("macro_task_delete"),tr("macro_task_delete_confirm",{name:task.id}),[[null,tr("cancel")],["remove",tr("macro_task_delete")]]);
    if (choice!=="remove") return;
    try { await invoke("remove_macro_task",{id:task.id});await refresh(); }
    catch { status.textContent=tr("macro_task_delete_error"); }
  }
  async function start() {
    const tab=curTab(), file=tab?.file, text=editor.value;
    if (!enabled || !T || saving || dialog.open || tab?.kind!=="macro" || !file || text!==tab.savedText) {
      status.textContent=tr("macro_task_need_macro");return;
    }
    try {
      const parsed=await invoke("validate_macro_syntax",{source:text});
      if(curTab()!==tab || tab.file!==file || editor.value!==text || tab.savedText!==text) return;
      pending={tab,file,text,name:parsed.name};
      $("#macroTaskName").value=parsed.name;
      $("#macroTaskMinutes").value="60";
      $("#macroScheduleType").value="interval";
      $("#macroNextBusinessDay").checked=false;
      $("#macroTaskMinutesRow").hidden=false;$("#macroCalendarFields").hidden=true;
      $("#macroScheduleZone").textContent="";
      try { const settings=await invoke("get_macro_timezone_settings");$("#macroScheduleZone").textContent=`${tr("macro_schedule_zone")}: ${settings.timezone}`; } catch { /* submission reports an unavailable setting */ }
      if(curTab()!==tab || tab.file!==file || editor.value!==text || tab.savedText!==text) return;
      setFormStatus(null);dialog.showModal();$("#macroTaskName").focus();
    } catch { status.textContent=tr("macro_task_need_macro"); }
  }
  $("#macroTaskNew").onclick=e=>{e.preventDefault();e.stopPropagation();void start();};
  $("#macroTaskRefresh").onclick=()=>void refresh();
  $("#macroTaskCancel").onclick=()=>{if(!saving){pending=null;dialog.close();}};
  $("#macroScheduleType").onchange=()=>{const interval=$("#macroScheduleType").value==="interval";$("#macroTaskMinutesRow").hidden=!interval;$("#macroCalendarFields").hidden=interval;};
  dialog.oncancel=e=>{if(saving)e.preventDefault();else pending=null;};
  form.onsubmit=async event=>{
    event.preventDefault();if(!pending || saving)return;
    const p=pending, name=$("#macroTaskName").value, minutes=Number($("#macroTaskMinutes").value);
    const frequency=$("#macroScheduleType").value || "interval";
    if(!name.trim() || name!==name.trim() || (frequency==="interval" && (!Number.isSafeInteger(minutes) || minutes<1 || minutes>525600))) return;
    if(frequency!=="interval" && (!$("#macroScheduleDate").value || !$("#macroScheduleTime").value)) {setFormStatus("macro_schedule_required");return;}
    if(curTab()!==p.tab || p.tab.file!==p.file || editor.value!==p.text || p.tab.savedText!==p.text) {setFormStatus("macro_task_need_macro");return;}
    saving=true;$("#macroTaskSave").disabled=$("#macroTaskCancel").disabled=true;
    try {
      let calendar=null;
      if(frequency!=="interval") {
        const settings=await invoke("get_macro_timezone_settings");
        calendar={frequency,start_date:$("#macroScheduleDate").value,time:$("#macroScheduleTime").value,zone:settings.timezone};
      }
      await invoke("create_macro_task",{fileId:p.file.id,macroName:p.name,taskName:name,intervalSeconds:frequency==="interval"?minutes*60:60,calendar,nextBusinessDay:$("#macroNextBusinessDay").checked});
      pending=null;dialog.close();await refresh();
    } catch(error) {const message=String(error);setFormStatus(message.includes("Scheduled date is in the past")?"macro_schedule_past":"macro_task_error");}
    finally {saving=false;$("#macroTaskSave").disabled=$("#macroTaskCancel").disabled=false;}
  };
  $("#languageSelect").addEventListener("change",()=>{if(enabled)status.textContent=tr("legacy_6dc96d99ab72");void refresh();if(dialog.open) {if(formStatusKey) setFormStatus(formStatusKey);void invoke("get_macro_timezone_settings").then(settings=>{$("#macroScheduleZone").textContent=`${tr("macro_schedule_zone")}: ${settings.timezone}`;}).catch(()=>{});}});
  if (T?.event?.listen) {
    T.event.listen("macro-task-finished",async ({payload})=>{
      if(!enabled || !payload || typeof payload.id!=="string") return;
      let warning="";
      try { await refreshSavedResultTree(); } catch { warning=` ${tr("macro_task_saved_refresh_error")}`; }
      await refresh();
      showTaskNotification(payload.unknown===true?"macro_task_unknown":payload.skipped===true?"macro_task_skipped":payload.ok===true?"macro_task_finished":"macro_task_failed",payload.id,warning);
    }).catch(()=>{});
    T.event.listen("macro-scheduler-error",()=>{if(enabled)status.textContent=tr("macro_task_scheduler_error");}).catch(()=>{});
  }
  if(T) invoke("macro_feature_enabled").then(value=>{enabled=value===true;section.hidden=!enabled;if(enabled)void refresh();}).catch(()=>{});
})();
