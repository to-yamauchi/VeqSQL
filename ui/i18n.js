"use strict";
// アプリ自身の文言だけをキーで翻訳する。SQLや結果値は渡さない。
const SafeSqlI18n = (() => {
  const sources = typeof VeqSqlLocaleCatalogs !== "undefined" ? VeqSqlLocaleCatalogs :
    (typeof require === "function" ? require("./locales/catalogs.js") : null);
  if (!sources?.ja || !sources?.en) throw new Error("Missing base translation catalogs");
  const messages = Object.fromEntries(Object.keys(sources.ja).map(key => [key, { ja: sources.ja[key], en: sources.en[key] }]));
  const legacyKeys = new Map(Object.entries(messages).filter(([key]) => /^legacy_[0-9a-f]{12}$/.test(key)).map(([key, entry]) => [entry.ja, key]));

  // Additional catalogs are registered atomically only after their complete
  // key set and interpolation variables have been checked.
  const additionalLanguages = new Set(["zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi"]);
  const catalogs = Object.create(null);
  const parametersOf = text => [...new Set(
    [...text.matchAll(/\{([A-Za-z_][A-Za-z_0-9]*)\}/g)].map(match => match[1])
  )].sort().join(",");
  function registerLocale(locale, source) {
    if (!additionalLanguages.has(locale) || Object.hasOwn(catalogs, locale)) throw new Error("Unsupported or already registered language");
    if (!source || typeof source !== "object" || Array.isArray(source)) throw new Error("Invalid translation catalog");
    const keys = Object.keys(messages);
    if (Object.keys(source).length !== keys.length || Object.keys(source).some(key => !Object.hasOwn(messages, key))) {
      throw new Error("Incomplete translation catalog");
    }
    const catalog = Object.create(null);
    for (const key of keys) {
      const value = Object.hasOwn(source, key) ? source[key] : null;
      if (typeof value !== "string" || !value.trim() || parametersOf(value) !== parametersOf(messages[key].en)) {
        throw new Error(`Invalid translation: ${locale}/${key}`);
      }
      catalog[key] = value;
    }
    catalogs[locale] = Object.freeze(catalog);
  }
  function listLanguages() { return ["ja", "en", ...Object.keys(catalogs)]; }
  function direction(locale = language) { return locale === "ar" ? "rtl" : "ltr"; }
  function fileDialogLabels() {
    return {sqlText:translate("file_filter_sql_text"), allFiles:translate("file_filter_all"), text:translate("file_filter_text")};
  }
  for (const [code, catalog] of Object.entries(sources)) {
    if (code !== "ja" && code !== "en") registerLocale(code, catalog);
  }
  let language = "ja";
  function setLanguage(value) {
    if (value !== "ja" && value !== "en" && !Object.hasOwn(catalogs, value)) throw new Error("Unsupported language");
    language = value;
  }
  function translate(key, parameters = {}) {
    const entry = Object.hasOwn(messages, key) ? messages[key] : null;
    const value = Object.hasOwn(catalogs, language) ? catalogs[language][key] : entry?.[language];
    if (typeof value !== "string" || !value.trim()) throw new Error(`Missing translation: ${key}`);
    return value.replace(/\{([A-Za-z_][A-Za-z_0-9]*)\}/g, (match, name) => {
      // These legacy row-count templates receive an English plural suffix.
      // Other catalogs use a language-appropriate invariant form instead.
      if (name === "suffix" && language !== "en" && ["row_count", "result_rows", "affected_rows", "retrieved_rows"].includes(key)) return "";
      return Object.hasOwn(parameters, name) ? String(parameters[name]) : match;
    });
  }
  function apply(root) {
    for (const el of root.querySelectorAll('[data-i18n]')) el.textContent = translate(el.dataset.i18n);
    const shortcut = globalThis.VeqSqlPlatform?.shortcut ?? ((text) => text);
    for (const el of root.querySelectorAll('[data-i18n-placeholder]')) el.setAttribute('placeholder', shortcut(translate(el.dataset.i18nPlaceholder)));
    for (const el of root.querySelectorAll('[data-i18n-title]')) {
      const value = shortcut(translate(el.dataset.i18nTitle)); el.setAttribute('title', value);
      if (el.hasAttribute('aria-label')) el.setAttribute('aria-label', value);
    }
    for (const el of root.querySelectorAll('[data-i18n-aria]')) el.setAttribute('aria-label', translate(el.dataset.i18nAria));
  }
  function translateText(text) {
    if (text === "Mutation target is not connected") return translate("federated_mutation_target_disconnected");
    if (typeof text === "string") for (const [pattern,key] of [
      [/^この種類のDBは未対応、またはビルドで無効です: PostgreSQL型 ([\s\S]+) は精度や意味を保持できないため結合用に取り込めません$/, "federated_postgres_type"],
      [/^この種類のDBは未対応、またはビルドで無効です: MySQL型 ([\s\S]+) の結合には対応していません$/, "federated_mysql_type"],
    ]) { const match=pattern.exec(text); if (match) return translate(key,{type:match[1]}); }
    // Unsupported also covers operations such as SQLite view staging. Its
    // native prefix describes a missing DB driver and is misleading here.
    // Strip it only for exact, application-owned messages; unknown details
    // must remain verbatim.
    const unsupportedPrefix = "この種類のDBは未対応、またはビルドで無効です: ";
    if (typeof text === "string" && text.startsWith(unsupportedPrefix)) {
      const detail = text.slice(unsupportedPrefix.length);
      const key = legacyKeys.get(detail);
      if (["legacy_800000000129", "legacy_800000000131", "legacy_800000000132", "legacy_800000000133", "legacy_80000000013c", "legacy_800000000142", "legacy_800000000143", "legacy_800000000146", "legacy_800000000152", "legacy_800000000155"].includes(key)) {
        return language === "ja" ? detail : translate(key);
      }
    }
    if (text === "トランザクションエラー: The transaction state is unknown; reconnect before writing.") return translate("known_error_transaction", {detail:translate("mysql_tx_state_unknown")});
    if (text === "トランザクションエラー: The transaction could not be verified; the statement was not executed.") return translate("known_error_transaction", {detail:translate("mysql_tx_start_unverified")});
    if (language === "ja" || typeof text !== "string") return text;
    if (text === "VEQSQLは保存した結果に予約された接続名です") return translate("saved_result_reserved");
    const beforeApplyPrefix = "反映前に中止: ";
    if (text.startsWith(beforeApplyPrefix)) {
      const detail=text.slice(beforeApplyPrefix.length);
      // Bound nested translation to one wrapper, including for untrusted diagnostics.
      return translate("known_error_before_apply",{detail:detail.startsWith(beforeApplyPrefix)?detail:translateText(detail)});
    }
    for (const [message,key] of [
      ["保存先のテーブル名が不正です","saved_result_invalid_name"],
      ["完全な結果セットのみ保存できます","saved_result_complete_only"],
      ["取得できなかった値を含む結果は保存できません","saved_result_incomplete"],
      ["バイナリの内容を取得していないため、この結果は保存できません","saved_result_binary"],
      ["同名のオブジェクトがあります。別の名前で保存してください","saved_result_existing_name"],
      ["生成したSQLが50MBのファイル上限を超えています","result_sql_limit"],
    ]) if (text === "SQLエラー: "+message) return translate("known_error_sql",{detail:translate(key)});
    if (text === "トランザクションエラー: 試作接続の状態を確認できません") return translate("direct_connection_state_unknown");
    for (const [prefix,key] of [
      ["SQLエラー: 反映を中止し、全件ロールバックしました: ","apply_rollback_complete"],
      ["トランザクションエラー: 反映を中止しましたがロールバックを確認できません。結果と接続状態を確認してください: ","apply_rollback_unknown"],
    ]) if (text.startsWith(prefix)) return translate(key,{detail:text.slice(prefix.length)});
    const missingApplyColumn = /^SQLエラー: 反映先に列 ([\s\S]+) がありません$/.exec(text);
    if (missingApplyColumn) return translate("apply_column_missing",{name:missingApplyColumn[1]});
    const accessStage = /^SQLエラー: (Accessの列型は精度を保って取り込めません|Accessの日時に秒未満があるか精度を確認できません|Access取込の行数または容量が上限を超えました|Access取込中に列情報が変わりました|Accessの値を正確に取り込めません)。接続状態を確認してください$/.exec(text);
    if (accessStage) return translate("access_stage_connection_unknown", {reason:translate(legacyKeys.get(accessStage[1]))});
    for (const [prefix,key] of [
      ["接続エラー: SQLiteに接続できません: ","sqlite_connect_error"],
      ["接続エラー: SQLiteの読み取り専用設定に失敗しました: ","sqlite_readonly_setup_error"],
      ["接続エラー: SQLiteの停止設定に失敗しました: ","sqlite_cancel_setup_error"],
      ["接続エラー: MySQLのバージョンを取得できません: ","mysql_version_error"],
      ["接続エラー: SQL Serverに接続できません: ","mssql_connect_error"],
      ["接続エラー: 通信設定に失敗しました: ","mssql_network_setup_error"],
      ["SQLエラー: SQL Serverの操作に失敗しました: ","mssql_operation_error"],
      ["接続エラー: 接続設定が不正です: ","sqlite_config_error"],
      ["出力エラー: Excel出力に失敗しました: ","excel_export_error"],
      ["SQLエラー: 保存した結果のSQLite操作に失敗しました: ","saved_results_db_error"],
    ]) if (text.startsWith(prefix)) return translate(key,{detail:text.slice(prefix.length)});
    const odbcExecution = /^SQLエラー: ODBCのSQL実行または結果取得に失敗しました(?: \(SQLSTATE: ([A-Z0-9]{5})\))?$/.exec(text);
    if (odbcExecution) return odbcExecution[1] ? translate("odbc_execution_error_state",{state:odbcExecution[1]}) : translate("odbc_execution_error");
    const sqliteType = /^SQLエラー: SQLite値の型 ([\s\S]+) は結合用に取り込めません$/.exec(text);
    if (sqliteType) return translate("known_error_sql", {detail:translate("federated_sqlite_type",{type:sqliteType[1]})});
    const sessionSetup = /^接続エラー: (PostgreSQL|MySQL)のセッション設定に失敗しました: ([\s\S]*)$/.exec(text);
    if (sessionSetup) return translate("db_session_setup_error", {database:sessionSetup[1],detail:sessionSetup[2]});
    const readOnlySetupPrefix = "接続エラー: 読み取り専用の設定に失敗しました: ";
    if (text.startsWith(readOnlySetupPrefix)) return translate("db_readonly_setup_error", {detail:text.slice(readOnlySetupPrefix.length)});
    const parseErrorPrefix = "SQLエラー: SQLを解析できません: ";
    if (text.startsWith(parseErrorPrefix)) return translate("sql_parse_error_detail", {detail:text.slice(parseErrorPrefix.length)});
    const chooseTarget = /^更新先の接続「([\s\S]*)」を選択して実行してください。コミット・ロールバックは更新先の接続で行います。$/.exec(text);
    if (chooseTarget) return translate("federated_choose_target", {name:chooseTarget[1]});
    const missingParameter = /^SQLエラー: パラメータ :(.+) の値が指定されていません$/s.exec(text);
    if (missingParameter) return translate("parameter_value_missing", {name:missingParameter[1]});
    const invalidParameter = /^SQLエラー: :([\s\S]+) は(整数|数値|真偽値|日付\(YYYY-MM-DD\)|日時\(YYYY-MM-DD HH:MM:SS\))として正しくありません$/.exec(text);
    if (invalidParameter) {
      const typeKeys={"整数":"legacy_67e2bb6ef67b","数値":"param_type_number","真偽値":"legacy_a2e91c68f659","日付(YYYY-MM-DD)":"legacy_666819e1782e","日時(YYYY-MM-DD HH:MM:SS)":"legacy_11b74db9d1db"};
      const format = invalidParameter[2].match(/\(YYYY[^)]*\)$/)?.[0] || "";
      return translate("known_error_sql", {detail:translate("param_invalid",{name:invalidParameter[1],type:translate(typeKeys[invalidParameter[2]])+format})});
    }
    const reviewLimit = /^SQLエラー: 対象件数は(少なくとも)?([\d,]+)件です。確認対象の上限（([\d,]+)件）を超えました。WHERE条件で絞るか、設定で上限を上げられます。$/.exec(text);
    if (reviewLimit) return translate(reviewLimit[1] ? "review_count_minimum_limit" : "review_count_exact_limit", {count:reviewLimit[2],limit:reviewLimit[3]});
    const mismatch = /^トランザクションエラー: 承認件数（(\d+)件）と実際の影響件数（(\d+)件）が一致しません。(トランザクション全体をロールバックし、後続SQLを中止しました。|ロールバックを確認できません。接続先の状態を確認してください。後続SQLは中止しました。)$/.exec(text);
    if (mismatch) return translate(mismatch[3].startsWith("トランザクション全体") ? "review_mismatch_rolled_back" : "review_mismatch_rollback_unknown", {expected:mismatch[1],actual:mismatch[2]});
    const reviewPrefix = "トランザクションエラー: ";
    if (text.startsWith(reviewPrefix)) {
      const body = text.slice(reviewPrefix.length);
      for (const [suffix, resultKey] of [["トランザクション全体をロールバックし、後続SQLを中止しました。", "review_result_rolled_back"], ["ロールバックを確認できません。接続先の状態を確認してください。後続SQLは中止しました。", "review_result_rollback_unknown"]]) {
        if (!body.endsWith(suffix)) continue;
        const reason = body.slice(0, -suffix.length);
        let localized;
        if (reason === "実際の影響件数を確認できませんでした。") localized = translate("review_reason_affected_unknown");
        else if (reason === "停止要求があったか、更新後のトランザクションを確認できませんでした。") localized = translate("review_reason_stop_or_unknown");
        else if (reason.startsWith("更新の実行に失敗しました。")) localized = translate("review_reason_execution_error", {detail:reason.slice("更新の実行に失敗しました。".length)});
        if (localized !== undefined) return translate("known_error_transaction", {detail:localized + " " + translate(resultKey)});
      }
    }
    const backupStorage = /^バックアップのファイル操作に失敗しました \(([A-Za-z][A-Za-z0-9]*)\)$/.exec(text);
    if (backupStorage) return translate("profile_backup_storage_error", {kind:backupStorage[1]});
    for (const [prefix, key] of [
      ["SQLエラー: 数値の読み取りに失敗しました: ", "postgres_numeric_read_error"],
      ["SQLエラー: バイナリの読み取りに失敗しました: ", "postgres_binary_read_error"],
      ["SQLエラー: 値の読み取りに失敗しました: ", "postgres_value_read_error"],
    ]) {
      if (text.startsWith(prefix)) return translate(key, {detail:text.slice(prefix.length)});
    }
    const sqlxPrefix = "SQLエラー: SQLの実行に失敗しました: ";
    if (text.startsWith(sqlxPrefix)) return translate("known_sqlx_execution_error", {detail:text.slice(sqlxPrefix.length)});
    const odbcConnection = "接続エラー: ODBCに接続できません。接続先と認証情報を確認してください。VeqSQLは64bit版のため、対応する64bit ODBCドライバーが必要です";
    if (text === odbcConnection) return translate("odbc_connection_error");
    const odbcDrivers = odbcConnection + "。利用可能なドライバー: ";
    if (text.startsWith(odbcDrivers)) return translate("odbc_connection_error_drivers", {drivers:text.slice(odbcDrivers.length)});
    const missingOdbcDriver = "接続エラー: 接続文字列にDriverがありません。利用可能なドライバー: ";
    if (text.startsWith(missingOdbcDriver)) return translate("odbc_missing_driver", {drivers:text.slice(missingOdbcDriver.length)});
    if (text === "更新対象は0件です。変更は行っていません。") return translate("federated_no_changes");
    const targetPrefix = "更新先: ", targetSuffix = "。この接続で確認し、コミットまたはロールバックしてください。";
    if (text.startsWith(targetPrefix) && text.endsWith(targetSuffix) && text.length >= targetPrefix.length + targetSuffix.length) {
      return translate("federated_target_warning", {name:text.slice(targetPrefix.length, -targetSuffix.length)});
    }
    for (const [prefix, key] of [
      ["接続が見つかりません: ", "known_connection_missing"],
      ["同じ名前の接続が複数あります: ", "known_connection_duplicate"],
    ]) {
      if (text.startsWith(prefix)) return translate(key, {name:text.slice(prefix.length)});
    }
    const odbcUnknown = /^処理の結果を確認できません（SQLSTATE: ([A-Z0-9]{5}(?:\/ORA-[0-9]{5})?)）。DB側の状態と接続状態を確認してください$/.exec(text);
    if (odbcUnknown) return translate("known_odbc_unknown", {state:odbcUnknown[1]});
    const oracleUnknown = /^処理の結果を確認できません（Oracleエラー: (ORA-[0-9]{5})）。DB側の状態と接続状態を確認してください$/.exec(text);
    if (oracleUnknown) return translate("known_oracle_unknown", {state:oracleUnknown[1]});
    if (legacyKeys.has(text)) return translate(legacyKeys.get(text));
    for (const [prefix, key] of [
      ["Error: ", "known_error_generic"], ["出力エラー: ", "known_error_export"], ["SQLエラー: ", "known_error_sql"],
      ["トランザクションエラー: ", "known_error_transaction"], ["自動比較できません: ", "known_error_comparison_unavailable"], ["反映前に中止: ", "known_error_before_apply"],
      ["接続エラー: ", "known_error_connection"],
      ["資格情報エラー: ", "known_error_credential"], ["設定エラー: ", "known_error_config"],
      ["この種類のDBは未対応、またはビルドで無効です: ", "known_db_unavailable"],
    ]) {
      if (text.startsWith(prefix)) {
        const message = text.slice(prefix.length);
        if (legacyKeys.has(message)) return translate(key, {detail:translate(legacyKeys.get(message))});
      }
    }
    return text;
  }
  function translateFileError(error) {
    const message = error?.message || String(error);
    if (language === "ja") return message;
    if (error?.code === "unmappable") {
      const match = /^(\d+)行(\d+)列の文字を指定の文字コードで保存できません$/.exec(message);
      if (match) return translate("file_unmappable_position", {line:match[1], column:match[2]});
    }
    const prefix = "ファイル操作に失敗しました: ";
    if (error?.code === "io" && message.startsWith(prefix)) return translate("file_io_detail", {detail:message.slice(prefix.length)});
    return translateText(message);
  }
  const commonStatusPatterns = [
    [/^(すべて|選択範囲|カーソル位置の1文)を実行しました（(\d+)件(?:・パラメータ(\d+)個をバインド)?）$/,
      (_, scope, count, params) => translate(params ? "status_sql_completed_params" : "status_sql_completed", {
        scope:translateText(scope), count, params,
        suffix:language === "en" && count !== "1" ? "s" : "",
        paramSuffix:language === "en" && params !== "1" ? "s" : "",
      })],
    [/^(.+) に接続しました$/s, (_, name) => translate("status_connected", {name})],
    [/^(.+) を開きました(。元のファイルは読み取り専用のため、編集内容は別名で保存してください)?(（履歴を保存できませんでした）)?$/s,
      (_, file, readonly, history) => translate(readonly ? (history ? "status_opened_readonly_history" : "status_opened_readonly") : (history ? "status_opened_history" : "status_opened"), {file})],
    [/^(.+) を保存しました(（履歴を保存できませんでした）)?$/s,
      (_, file, history) => translate(history ? "status_saved_history" : "status_saved", {file})],
    [/^コミットしました（トランザクションは継続中です）$/, () => translate("status_commit_active")],
    [/^比較エビデンスをExcelに出力しました: (.+)$/s, (_, path) => translate("status_excel_comparison", {path})],
    [/^Excelに出力しましたが、数値の精度を確認してください: (.+)$/s, (_, path) => translate("status_excel_precision", {path})],
    [/^Excelに出力しました: (.+)$/s, (_, path) => translate("status_excel_done", {path})],
    [/^全タブの結果をExcelに出力しました: (.+)$/s, (_, path) => translate("status_excel_all", {path})],
  ];
  const keyedStatusPatterns = [
    [/^タブの自動保存に失敗しました: (.+)$/s, "status_autosave_failed"],
    [/^タブの復元・保存に失敗しました: (.+)$/s, "status_restore_failed"],
    [/^終了できません: (.+)$/s, "status_exit_failed"],
    [/^終了時の確認を設定できません: (.+)$/s, "status_exit_setup_failed"],
    [/^ファイルのドロップを設定できません: (.+)$/s, "status_drop_setup_failed"],
  ];
  function translateStatus(text) {
    const translated = translateText(text);
    if (translated !== text || typeof text !== "string" || language === "ja") return translated;
    for (const [pattern, key] of keyedStatusPatterns) {
      const match = pattern.exec(text);
      if (match) return translate(key, { detail: translateText(match[1]) });
    }
    for (const [pattern, format] of commonStatusPatterns) {
      const match = pattern.exec(text);
      if (match) return format(...match);
    }
    return text;
  }
  return { setLanguage, translate, translateText, hasLegacyText: text => legacyKeys.has(text), translateFileError, translateStatus, apply, registerLocale, listLanguages, direction, fileDialogLabels, getLanguage: () => language, listKeys: () => Object.keys(messages) };
})();
if (typeof module !== "undefined") module.exports = SafeSqlI18n;
