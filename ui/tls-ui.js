"use strict";

const VeqSqlTls = (() => {
  const network = (kind) => ["postgres", "mysql", "mssql"].includes(kind);
  const verifies = (mode) => mode === "verify_ca" || mode === "verify_full";
  const effectiveMode = (kind, mode) => mode || (kind === "mssql" ? "verify_full" : "prefer");
  const locale = (key) => SafeSqlI18n.translate(key);
  const states = ["verified", "unverified", "unencrypted", "unknown", "not_applicable", "driver_dependent"];
  const reports = new Map();
  const safeDiagnostics = new Set([
    "CA証明書を読み込めません。PEMファイルのパス、形式、読み取り権限を確認してください。",
    "TLS接続または証明書検証に失敗しました。サーバーのTLS設定、CA証明書、ホスト名、有効期限を確認してください。",
  ]);

  function loopback(host) {
    const value = (host || "localhost").split("\\", 1)[0].toLowerCase().replace(/\.$/, "");
    if (value === "localhost") return true;
    if (/^127(?:\.\d{1,3}){3}$/.test(value)) return value.split(".").every((part) => Number(part) < 256);
    if (!value.includes(":")) return false;
    try {
      const normalized = new URL("http://" + (value.startsWith("[") ? value : "[" + value + "]")).hostname;
      return normalized === "[::1]" || /^\[::ffff:7f[0-9a-f]{2}:[0-9a-f]{1,4}\]$/.test(normalized);
    } catch { return false; }
  }

  function details(config, connected, uncertain, observed) {
    const {kind, host, ssl_mode} = config || {};
    const state = !config ? null : kind === "sqlite" ? "not_applicable" : kind === "odbc" ? "driver_dependent" :
      connected && !uncertain && states.includes(observed) ? observed : "unknown";
    const mode = effectiveMode(kind, ssl_mode);
    return {state, warning: state === "unencrypted" && ["disable", "prefer"].includes(mode) && !loopback(host)};
  }

  function configure(form, config) {
    form.ssl_mode.value = config ? (config.ssl_mode ?? "") : "require";
    form.ssl_root_cert.value = config?.ssl_root_cert ?? "";
    form.ssl_mode.querySelector('option[value=""]').hidden = !config;
  }

  function refreshForm(form) {
    const kind = form.kind.value;
    document.getElementById("tlsSettings").hidden = !network(kind);
    const mode = effectiveMode(kind, form.ssl_mode.value);
    document.getElementById("tlsCa").hidden = !verifies(mode);
    const suffix = kind === "mssql" && ["prefer", "disable"].includes(mode) ? "_mssql" : "";
    document.getElementById("tlsModeHint").textContent =
      (form.ssl_mode.value ? "" : locale("tls_legacy") + " ") + locale("tls_help_" + mode + suffix);
  }

  function fields(form) {
    if (!network(form.kind.value)) return {};
    const mode = form.ssl_mode.value;
    const ca = form.ssl_root_cert.value.trim();
    return {
      ...(mode ? {ssl_mode: mode} : {}),
      ...(ca && verifies(effectiveMode(form.kind.value, mode)) ? {ssl_root_cert: ca} : {}),
    };
  }

  return {
    configure, refreshForm, fields, details, effectiveMode,
    safeDiagnostic: (error) => typeof error === "string" && safeDiagnostics.has(error),
    connected: (id, state) => reports.set(id, state),
    disconnected: (id) => reports.delete(id),
    show(config, connected, uncertain) {
      const {state, warning} = details(config, connected, uncertain, reports.get(config?.id));
      const display = document.getElementById("tlsStatus");
      display.hidden = !state;
      display.textContent = state ? locale("tls_state_" + state) : "";
      const banner = document.getElementById("tlsWarning");
      banner.hidden = !warning;
      banner.textContent = warning ? locale("tls_plaintext_warning") : "";
      banner.title = banner.textContent;
    },
  };
})();
if (typeof module !== "undefined") module.exports = VeqSqlTls;
