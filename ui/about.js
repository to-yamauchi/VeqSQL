"use strict";
(() => {
  const $ = id => document.getElementById(id);
  const tr = key => SafeSqlI18n.translate(key);
  const menu = $("helpMenu");
  const app = window.__TAURI__;
  const version = $("appVersion");
  if (app) app.core.invoke("app_edition").then(edition => {
    if (edition === "Free") {
      const badge = $("headerFreeBadge");
      if (badge) badge.hidden = false;
      document.title = "VeqSQL Free";
      const logo = $("aboutFreeLogo");
      if (logo) logo.hidden = false;
      const name = $("aboutEdition");
      if (name) name.textContent = "VeqSQL Free";
    }
  }).catch(() => {});
  const licenses = $("licensesDlg");
  const status = $("licenseStatus");
  const content = $("licenseContent");
  const search = $("licenseSearch");
  const categories = $("licenseCategories");
  const componentList = $("licenseComponents");
  const documentList = $("licenseDocuments");
  const detail = $("licenseDetail");
  const empty = $("licenseEmpty");
  const categoryOrder = ["java", "rust", "windows"];
  let catalog;
  let loading;
  let entries = [];
  let category;
  let current;
  function setMessage(element,key) {
    if(key){element.dataset.i18n=key;element.textContent=tr(key);}
    else {delete element.dataset.i18n;element.textContent="";}
  }

  function addOption(list, entry, value) {
    const option = document.createElement("option");
    option.textContent = entry;
    option.value = value;
    list.append(option);
  }
  function showText() {
    const pre = $("licenseText");
    if(documentList.value === "") setMessage(pre,"license_no_text");
    else {delete pre.dataset.i18n;pre.textContent=catalog.files[Number(documentList.value)];}
    pre.scrollTop = 0;
  }
  function showComponent(entry) {
    current = entry;
    detail.hidden = !entry;
    if (!entry) return;
    $("licenseName").textContent = entry.name;
    $("licenseVersion").textContent = entry.version;
    $("licenseExpression").textContent = entry.license || "";
    const source = $("licenseSource");
    source.textContent = source.title = entry.source || "";
    documentList.replaceChildren();
    for (const doc of entry.documents || []) addOption(documentList, doc.name, doc.index);
    $("licenseDocumentField").hidden = documentList.options.length <= 1;
    for (const button of componentList.querySelectorAll("button")) {
      button.setAttribute("aria-pressed", entries[button.dataset.entry] === entry);
    }
    showText();
  }

  function filterComponents() {
    componentList.replaceChildren();
    const filter = search.value.trim().toLowerCase();
    const matching = entries.filter(entry => entry.group === category &&
      [entry.name, entry.version, entry.license].join(" ").toLowerCase().includes(filter));
    for (const entry of matching) {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.entry = entries.indexOf(entry);
      button.textContent = entry.name;
      button.onclick = () => showComponent(entry);
      item.append(button);
      componentList.append(item);
    }
    empty.hidden = !!matching.length;
    componentList.hidden = !matching.length;
    showComponent(matching.includes(current) ? current : matching[0]);
  }

  function showCategories() {
    categories.replaceChildren();
    const available = categoryOrder.filter(group => entries.some(entry => entry.group === group));
    category = available[0];
    for (const group of available) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.i18n = "license_group_" + group;
      button.textContent = tr(button.dataset.i18n);
      button.setAttribute("aria-pressed", group === category);
      button.onclick = () => {
        if (category === group) return;
        category = group;
        search.value = "";
        for (const sibling of categories.children) sibling.setAttribute("aria-pressed", sibling === button);
        filterComponents();
      };
      categories.append(button);
    }
    filterComponents();
  }
  let ddlExamples, ddlLoading;
  const ddlDatabase = $("ddlHelpDatabase");
  const ddlRows = $("ddlHelpRows");
  const ddlStatus = $("ddlHelpStatus");
  function showDdlExamples() {
    ddlRows.replaceChildren();
    for (const [db, sql, target] of ddlExamples) {
      if (db !== ddlDatabase.value) continue;
      const row = document.createElement("tr");
      const example = document.createElement("th");
      example.scope = "row";
      const code = document.createElement("code");
      code.textContent = sql;
      example.append(code);
      const result = document.createElement("td");
      result.dataset.i18n = target === null ? "ddl_help_rejected" : "ddl_help_review";
      result.textContent = tr(result.dataset.i18n);
      const expected = document.createElement("td");
      expected.textContent = target ?? "";
      row.append(example, result, expected);
      ddlRows.append(row);
    }
  }
  ddlDatabase.onchange = showDdlExamples;
  $("btnDdlHelp").onclick = async () => {
    menu.open = false;
    $("ddlHelpDlg").showModal();
    ddlStatus.hidden = false;
    setMessage(ddlStatus,"license_loading");
    ddlDatabase.disabled = true;
    try {
      ddlLoading ||= app.core.invoke("ddl_compatibility").then(JSON.parse);
      ddlExamples = await ddlLoading;
      if (!ddlDatabase.options.length) {
        for (const db of new Set(ddlExamples.map(([db]) => db))) {
          ddlDatabase.add(new Option(db, db));
        }
      }
      showDdlExamples();
      ddlDatabase.disabled = false;
      ddlStatus.hidden = true;
    } catch {
      ddlLoading = null;
      setMessage(ddlStatus,"ddl_help_unavailable");
    }
  };

  $("btnAbout").onclick = async () => {
    menu.open = false;
    $("aboutDlg").showModal();
    setMessage(version,"license_loading");
    try { const value=await app.core.invoke("app_version");delete version.dataset.i18n;version.textContent=value; }
    catch { setMessage(version,"about_unknown_version"); }
    const target=$("supportInformation"), copy=$("copySupportInformation");
    target.textContent=tr("license_loading"); copy.disabled=true; $("supportInformationStatus").textContent="";
    try {
      const info=await app.core.invoke("support_information");
      target.textContent=JSON.stringify(info,null,2); copy.disabled=false;
    } catch { target.textContent=tr("support_info_unavailable"); }
  };
  $("copySupportInformation").onclick = async () => {
    try { await navigator.clipboard.writeText($("supportInformation").textContent); $("supportInformationStatus").textContent=tr("support_info_copied"); }
    catch { $("supportInformationStatus").textContent=tr("support_info_copy_failed"); }
  };
  $("btnLicenses").onclick = async () => {
    menu.open = false;
    licenses.showModal();
    setMessage(status,"license_loading");
    content.hidden = true;
    try {
      loading ||= app.core.invoke("third_party_licenses").then(value => JSON.parse(value));
      catalog = await loading;
      entries = catalog.components.filter(entry => entry.showInHelp !== false);
      const oracle = entries.findIndex(entry => entry.name === "Oracle JDBC Thin");
      if (oracle > 0) entries.unshift(...entries.splice(oracle, 1));
      current = null;
      content.hidden = false;
      setMessage(status,null);
      search.value = "";
      showCategories();
    } catch {
      loading = null;
      setMessage(status,"license_unavailable");
    }
  };
  search.oninput = filterComponents;
  documentList.onchange = showText;
  document.addEventListener("pointerdown", event => {
    if (menu.open && !menu.contains(event.target)) menu.open = false;
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape") menu.open = false;
  });
})();
