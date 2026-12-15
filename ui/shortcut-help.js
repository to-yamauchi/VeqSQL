"use strict";
(() => {
  const dialog = document.getElementById("shortcutHelpDlg");
  const button = document.getElementById("btnShortcutHelp");
  if (!dialog || !button) return;
  const tabs = [...dialog.querySelectorAll('[role="tab"]')];
  function activate(index, focus = false) {
    tabs.forEach((tab, i) => {
      const selected = i === index;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      document.getElementById(tab.getAttribute("aria-controls")).hidden = !selected;
      if (selected && focus) tab.focus();
    });
  }
  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => activate(index));
    tab.addEventListener("keydown", event => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      const next = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : (index + (event.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
      activate(next, true);
    });
  });
  function openHelp() {
    if (dialog.open || document.querySelector("dialog[open]")) return;
    const menu = document.getElementById("helpMenu"); if (menu) menu.open = false;
    dialog.querySelectorAll("[data-shortcut]").forEach(key => {
      key.textContent = globalThis.VeqSqlPlatform?.shortcut(key.dataset.shortcut) ?? key.dataset.shortcut;
    });
    activate(0); dialog.showModal(); tabs[0]?.focus();
  }
  button.addEventListener("click", openHelp);
  document.addEventListener("keydown", event => {
    if (event.key !== "F1" || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    if (dialog.open) dialog.close(); else openHelp();
  });
  activate(0);
})();
