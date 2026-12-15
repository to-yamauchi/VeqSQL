"use strict";
(() => {
  const api=window.__TAURI__;
  if (!api?.window?.getCurrentWindow || !/Windows/i.test(navigator.userAgent)) return;
  const win=api.window.getCurrentWindow();
  const controls=document.getElementById("windowControls");
  controls.hidden=false;
  const run=promise=>Promise.resolve(promise).catch(error=>console.error("Window control failed",error));
  document.getElementById("windowMinimize").addEventListener("click",()=>run(win.minimize()));
  document.getElementById("windowMaximize").addEventListener("click",()=>run(win.toggleMaximize()));
  // close() issues the same close request handled by the existing tray and
  // transaction safeguards; destroy() would bypass those safeguards.
  document.getElementById("windowClose").addEventListener("click",()=>run(win.close()));
})();
