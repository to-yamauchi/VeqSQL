const assert = require("node:assert/strict");
const test = require("node:test");
const tls = require("../tls-ui.js");
const i18n = require("../i18n.js");

test("new connections require TLS and editing a legacy entry preserves its fields", () => {
  const legacyOption = {};
  const form = {kind:{value:"postgres"}, ssl_mode:{querySelector:() => legacyOption}, ssl_root_cert:{}};
  tls.configure(form, null);
  assert.deepEqual(tls.fields(form), {ssl_mode:"require"});
  assert.equal(legacyOption.hidden, true);
  tls.configure(form, {kind:"postgres"});
  assert.deepEqual(tls.fields(form), {});
  assert.equal(legacyOption.hidden, false);
  assert.equal(tls.effectiveMode("mssql"), "verify_full");
  tls.configure(form, {ssl_mode:"verify_full", ssl_root_cert:"D:/CA/test.pem"});
  assert.deepEqual(tls.fields(form), {ssl_mode:"verify_full", ssl_root_cert:"D:/CA/test.pem"});
});

test("plaintext warning requires an actual unencrypted remote session in an optional TLS mode", () => {
  const server = {kind:"postgres", host:"db.example.test", ssl_mode:"prefer"};
  assert.deepEqual(tls.details(server, true, false, "unencrypted"), {state:"unencrypted", warning:true});
  for (const host of ["", "localhost.", "127.0.0.2", "::1", "[0:0:0:0:0:0:0:1]", "::ffff:127.0.0.1"]) {
    assert.equal(tls.details({...server, host}, true, false, "unencrypted").warning, false, host);
  }
  assert.deepEqual(tls.details(server, true, true, "unencrypted"), {state:"unknown", warning:false});
  assert.deepEqual(tls.details(server, false, false, "verified"), {state:"unknown", warning:false});
  assert.equal(tls.details({...server, ssl_mode:"require"}, true, false, "unencrypted").warning, false);
  assert.equal(tls.details({kind:"sqlite"}, false, false).state, "not_applicable");
  assert.equal(tls.details({kind:"odbc"}, true, false).state, "driver_dependent");
});

test("both languages explain that require encrypts without verifying the server", () => {
  try {
    i18n.setLanguage("ja");
    assert.match(i18n.translate("tls_help_require"), /接続先を検証しません/);
    i18n.setLanguage("en");
    assert.match(i18n.translate("tls_help_require"), /without verifying/);
    assert.match(i18n.translate("tls_state_unknown"), /unknown/);
  } finally { i18n.setLanguage("ja"); }
});
