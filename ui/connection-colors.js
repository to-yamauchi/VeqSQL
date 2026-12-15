"use strict";
// Visual-only settings; database connection configuration is never changed.
const VeqSqlConnectionColors = (() => {
  const defaults = Object.freeze({production:"#e45757", test:"#e3a429", development:"#4b86df"});
  let palette = {...defaults}, assignments = Object.create(null);
  const color = value => typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value) ? value.toLowerCase() : null;
  const validId = id => typeof id === "string" && id.length > 0 && id.length <= 128;
  function restore(value) {
    palette = {...defaults}; assignments = Object.create(null);
    if (!value || typeof value !== "object" || Array.isArray(value)) return;
    for (const key of Object.keys(defaults)) palette[key] = color(value.palette?.[key]) || defaults[key];
    if (!value.assignments || typeof value.assignments !== "object" || Array.isArray(value.assignments)) return;
    for (const [id, entry] of Object.entries(value.assignments).slice(0,10000)) {
      if (!validId(id) || !entry || typeof entry !== "object") continue;
      if (Object.hasOwn(defaults, entry.category)) assignments[id] = {category:entry.category};
      else if (entry.category === "custom" && color(entry.color)) assignments[id] = {category:"custom", color:color(entry.color)};
    }
  }
  function setPalette(value) {
    for (const key of Object.keys(defaults)) if (!color(value?.[key])) throw Error("Invalid connection color");
    palette = Object.fromEntries(Object.keys(defaults).map(key => [key, color(value[key])]));
  }
  function set(id, category, custom) {
    if (!validId(id)) throw Error("Invalid connection ID");
    if (!category) { delete assignments[id]; return; }
    if (Object.hasOwn(defaults, category)) assignments[id] = {category};
    else if (category === "custom" && color(custom)) assignments[id] = {category, color:color(custom)};
    else throw Error("Invalid connection color");
  }
  function get(id) {
    const item = assignments[id];
    return item ? {...item, color:item.category === "custom" ? item.color : palette[item.category]} : null;
  }
  function snapshot() { return {palette:{...palette}, assignments:{...assignments}}; }
  return {defaults, color, restore, setPalette, set, get, snapshot};
})();
if (typeof module !== "undefined") module.exports = VeqSqlConnectionColors;
