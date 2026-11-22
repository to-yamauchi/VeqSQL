"use strict";

function desktopShortcuts(mac) {
  return {
    mac,
    modifier: (event) => !event.altKey && (mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey),
    complete: (event) => event.code === "Space" && !event.altKey &&
      (mac ? event.metaKey && event.shiftKey && !event.ctrlKey : event.ctrlKey && !event.metaKey),
    shortcut: (text) => mac ? text.replaceAll("Ctrl+Space", "Cmd+Shift+Space").replaceAll("Ctrl+", "Cmd+") : text,
  };
}

if (typeof module !== "undefined") module.exports = desktopShortcuts;
else globalThis.VeqSqlPlatform = desktopShortcuts(!!window.__TAURI__ && /^Mac/i.test(navigator.platform));
