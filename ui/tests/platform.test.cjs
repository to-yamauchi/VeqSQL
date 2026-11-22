const assert = require("node:assert/strict");
const test = require("node:test");
const shortcuts = require("../platform.js");

test("macOS uses Command for file operations and a separate completion shortcut", () => {
  const mac = shortcuts(true);
  assert.equal(mac.modifier({metaKey:true, ctrlKey:false}), true);
  assert.equal(mac.modifier({metaKey:false, ctrlKey:true}), false);
  assert.equal(mac.complete({code:"Space", metaKey:true, shiftKey:false}), false);
  assert.equal(mac.complete({code:"Space", metaKey:true, shiftKey:true}), true);
  assert.equal(mac.shortcut("Ctrl+O / Ctrl+Space"), "Cmd+O / Cmd+Shift+Space");
});

test("Windows keeps the existing Control shortcuts", () => {
  const windows = shortcuts(false);
  assert.equal(windows.modifier({metaKey:false, ctrlKey:true}), true);
  assert.equal(windows.modifier({metaKey:true, ctrlKey:false}), false);
  assert.equal(windows.complete({code:"Space", ctrlKey:true}), true);
  assert.equal(windows.shortcut("Ctrl+O / Ctrl+Space"), "Ctrl+O / Ctrl+Space");
});
