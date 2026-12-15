"use strict";
(() => {
  const dialog=$("#businessCalendarDlg"), status=$("#businessCalendarStatus");
  const tr=key=>SafeSqlI18n.translate(key);
  let snapshot=null,busy=false,statusKey=null;
  function setStatus(key){statusKey=key;status.textContent=key?tr(key):"";}
  const countries="JP AD AL AT BE BG BR BY CH CZ DE EE ES FR HR HU IE IT LI LT LU LV MC MD MT MX NL PL PT RO RS SE SI SK SM VA ZA".split(" ");
  const names=()=>VeqSqlLocaleFormat.weekdays(document.documentElement.lang);
  function button(text,action) {const b=document.createElement("button");b.type="button";b.textContent=text;b.onclick=()=>void action();return b;}
  async function refresh() {
    snapshot=await invoke("load_business_calendar");
    render();
  }
  function render(preserveInputs=false) {
    if(!snapshot)return;
    const oldCountry=$("#businessCountry").value,oldDay=$("#businessWeekDay").value;
    const oldWeekdays=preserveInputs?[...$("#businessWeekdays").querySelectorAll("input")].map(input=>input.checked):[];
    const days=names(),calendar=snapshot.calendar;
    const country=$("#businessCountry");country.replaceChildren();
    const display=VeqSqlLocaleFormat.regions(document.documentElement.lang);
    for(const code of ["",...countries]) {const option=document.createElement("option");option.value=code;option.textContent=code?(display?.of(code)||code):tr("business_country_manual");country.append(option);}
    country.value=preserveInputs?oldCountry:(snapshot.selected_country||"");
    $("#businessRefresh").disabled=!country.value;
    $("#businessSourceStatus").textContent=snapshot.updated_at ? `${snapshot.country} · ${snapshot.holidays.length} · ${new Date(Number(snapshot.updated_at)*1000).toLocaleString(document.documentElement.lang)}` : tr("business_no_feed");
    const weekdays=$("#businessWeekdays");weekdays.replaceChildren();
    days.forEach((name,i)=>{const label=document.createElement("label"),input=document.createElement("input");input.type="checkbox";input.checked=oldWeekdays.length===7?oldWeekdays[i]:calendar.business_weekdays[i];input.dataset.day=String(i);label.append(input,document.createTextNode(name));weekdays.append(label);});
    const select=$("#businessWeekDay");select.replaceChildren();days.forEach((name,i)=>{const option=document.createElement("option");option.value=String(i);option.textContent=name;select.append(option);});
    if(preserveInputs)select.value=oldDay;
    const weeks=$("#businessWeekList");weeks.replaceChildren();
    for(const [key,value] of Object.entries(calendar.week_overrides)) {const n=Number(key),line=document.createElement("div");line.textContent=`${days[Math.floor(n/5)]} · ${Math.floor(n%5)+1} · ${tr(value?"business_open":"business_closed")} `;line.append(button("×",async()=>{const copy={...snapshot.calendar.week_overrides};delete copy[key];await invoke("save_business_rules",{weekdays:snapshot.calendar.business_weekdays,overrides:copy});await refresh();}));weeks.append(line);}
    const manual=$("#businessManualList");manual.replaceChildren();
    for(const [date,business] of Object.entries(calendar.manual_dates)) {
      const line=document.createElement("div"),overlap=calendar.public_holidays.includes(date) && !calendar.manual_owns_overlap.includes(date);
      const dateLabel=document.createElement("bdi");dateLabel.dir="ltr";dateLabel.textContent=date;
      line.append(dateLabel,document.createTextNode(` · ${tr(business?"business_open":"business_closed")}${overlap?` · ${tr("business_overlap")}`:""} `));
      if(overlap) line.append(button(tr("business_use_public"),()=>choose(date,"public",business)),button(tr("business_use_manual"),()=>choose(date,"manual",business)));
      line.append(button("×",async()=>{await invoke("remove_business_manual",{date});await refresh();}));manual.append(line);
    }
  }
  async function choose(date,owner,business) {try{await invoke("save_business_manual",{date,business,owner});await refresh();}catch{setStatus("business_error");}}
  $("#businessCalendarOpen").onclick=async()=>{if(!T)return;setStatus(null);try{await workspaceReady;await refresh();dialog.showModal();}catch{setStatus("business_error");if(!dialog.open)dialog.showModal();}};
  $("#businessCalendarClose").onclick=()=>dialog.close();
  $("#businessCountry").onchange=async()=>{
    if(busy)return;busy=true;$("#businessCountry").disabled=true;const country=$("#businessCountry").value;
    try{await invoke("set_business_country",{country});await refresh();if(country){await invoke("refresh_business_holidays");await refresh();setStatus("business_updated");}}
    catch{setStatus("business_error");try{await refresh();}catch{}}
    finally{busy=false;$("#businessCountry").disabled=false;}
  };
  $("#businessRefresh").onclick=async()=>{if(busy)return;busy=true;try{await invoke("refresh_business_holidays");await refresh();setStatus("business_updated");}catch{setStatus("business_error");}finally{busy=false;}};
  $("#businessSaveRules").onclick=async()=>{try{const weekdays=[...$("#businessWeekdays").querySelectorAll("input")].map(x=>x.checked);await invoke("save_business_rules",{weekdays,overrides:snapshot.calendar.week_overrides});await refresh();}catch{setStatus("business_error");}};
  $("#businessSetWeek").onclick=async()=>{try{const day=Number($("#businessWeekDay").value),week=Number($("#businessWeekNumber").value),mode=$("#businessWeekMode").value,key=String(day*5+week-1),overrides={...snapshot.calendar.week_overrides};if(mode==="default")delete overrides[key];else overrides[key]=mode==="open";await invoke("save_business_rules",{weekdays:snapshot.calendar.business_weekdays,overrides});await refresh();}catch{setStatus("business_error");}};
  $("#businessManualAdd").onclick=async()=>{const date=$("#businessManualDate").value,business=$("#businessManualMode").value==="open";if(!date)return;try{await invoke("save_business_manual",{date,business,owner:null});await refresh();}catch(error){if(String(error).includes("Holiday overlap requires a choice")){const owner=await fileChoice(tr("business_overlap_title"),tr("business_overlap_help"),[[null,tr("cancel")],["public",tr("business_use_public")],["manual",tr("business_use_manual")]]);if(owner)await choose(date,owner,business);}else setStatus("business_error");}};
  $("#languageSelect").addEventListener("change",()=>{if(dialog.open){render(true);setStatus(statusKey);}});
})();
