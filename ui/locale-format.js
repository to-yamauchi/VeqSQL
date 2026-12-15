"use strict";
// Locale-aware formatting for application-generated labels, never SQL or data.
const VeqSqlLocaleFormat = (() => {
  function weekdays(locale) {
    try {
      const formatter = new Intl.DateTimeFormat(locale, {weekday:"short", timeZone:"UTC"});
      return Array.from({length:7}, (_, i) => formatter.format(new Date(Date.UTC(2025, 0, 6 + i))));
    } catch {
      return ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    }
  }
  function regions(locale) {
    try { return new Intl.DisplayNames([locale], {type:"region"}); }
    catch { return null; }
  }
  function scheduledTime(seconds, locale, timeZone) {
    const date = new Date(seconds * 1000);
    const selected = locale === "en" ? "en-CA" : locale === "ja" ? "ja-JP" : locale;
    try { return new Intl.DateTimeFormat(selected, {timeZone, dateStyle:"short", timeStyle:"medium"}).format(date); }
    catch { return date.toISOString(); }
  }
  return { weekdays, regions, scheduledTime };
})();
if (typeof module !== "undefined") module.exports = VeqSqlLocaleFormat;
