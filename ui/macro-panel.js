"use strict";
(() => {
  const panel = document.getElementById("macroPanel");
  const button = document.getElementById("macroPanelToggle");
  const app = document.querySelector(".app");
  const key = "veqsql.macroPanel.open";
  let open = true;
  try { open = localStorage.getItem(key) !== "false"; } catch {}
  function render() {
    panel.hidden = !open;
    app.classList.toggle("macro-panel-closed", !open);
    button.setAttribute("aria-expanded", String(open));
  }
  button.addEventListener("click", () => {
    open = !open;
    try { localStorage.setItem(key, String(open)); } catch {}
    render();
  });
  render();
})();
