// Optional, local-only adviser. Its state follows result and tab lifetimes.
(() => {
  const plans = new WeakMap();
  const drafts = new WeakMap();
  const setting = "optional.planAdvisor";
  let enabled = true;
  const tr = (ja, en) => document.documentElement.lang === "en" ? en : ja;
  const sqlText = (s) => (s || "").trim().replace(/;$/, "").trimEnd();
  const notes = {
    scan: ["全体走査があります。絞り込み条件と既存インデックスを確認してください。小さい表や多数行を返す検索では妥当な場合があります。", "A full scan appears in the plan. Check filters and existing indexes. A scan can be appropriate for small tables or queries that return many rows."],
    sort: ["ソートまたは一時領域を使う処理があります。並べ替え・集計に使う列と既存インデックスを確認してください。", "The plan uses sorting or temporary storage. Check the sort or grouping columns and existing indexes."],
    index: ["下のインデックスはDB構造を変更する候補です。重複、更新負荷、作成時の影響を確認してください。", "The index below is a schema change proposal. Check for duplicates, write overhead, and the impact of building it."],
    date: ["この候補は、列が同一タイムゾーンの固定ISO形式（YYYY-MM-DD または YYYY-MM-DD HH:mm:ss、小数秒可）の文字列で、バイナリ順に照合される場合に限ります。混在形式、オフセット付き日時、数値には適用できません。", "Use this draft only for fixed ISO text (YYYY-MM-DD or YYYY-MM-DD HH:mm:ss, optionally fractional), in one time zone with binary collation. Mixed formats, time zone offsets, and numeric storage are unsupported."],
  };

  function nextDay(day) {
    if (!/^\d{4}-\d\d-\d\d$/.test(day)) return null;
    const date = new Date(day + "T00:00:00Z");
    if (!Number.isFinite(+date) || !date.toISOString().startsWith(day)) return null;
    date.setUTCDate(date.getUTCDate() + 1);
    const next = date.toISOString().split("T")[0];
    return next.length === 10 ? next : null;
  }

  // Keep generation confined to simple, single-table SQLite SELECTs.
  const column = "[a-z_][a-z0-9_]*";
  const projection = "(?:\\*|" + column + "(?:\\s*,\\s*" + column + ")*)";
  const query = "^(SELECT\\s+" + projection + "\\s+FROM\\s+(" + column + ")\\s+WHERE\\s+)";
  const dateFilter = new RegExp(query + "DATE\\s*\\(\\s*(" + column + ")\\s*\\)\\s*=\\s*'([0-9-]+)'$", "i");
  const equalFilter = new RegExp(query + "(" + column + ")\\s*=\\s*(?:-?\\d+|'[^'\\r\\n]*'|:[a-z_][a-z0-9_]*)$", "i");

  function makePlan(result, sql, kind) {
    const columns = result.columns.map((name) => name.toLowerCase());
    const value = (row, name) => String(row[columns.indexOf(name)]?.v ?? "").slice(0, 500);
    const lines = [];
    const findings = new Map();
    const scans = [];
    for (const row of result.rows.slice(0, 100)) {
      const type = value(row, "type");
      const extra = value(row, "extra");
      const line = kind === "sqlite" ? value(row, "detail") : kind === "postgres" ? value(row, "query plan") :
        [value(row, "table"), type, value(row, "key"), extra].filter(Boolean).join(" · ");
      if (!line) continue;
      lines.push(line);
      const sqliteScan = kind === "sqlite" && /^SCAN\s+(?:TABLE\s+)?([^\s]+)/i.exec(line);
      if ((sqliteScan && !/\bUSING\b/i.test(line)) || (kind === "postgres" && /\b(?:Parallel )?Seq Scan on\b/i.test(line)) ||
          (kind === "mysql" && /^all$/i.test(type))) {
        if (!findings.has("scan")) findings.set("scan", line);
        if (sqliteScan) scans.push(sqliteScan[1].toLowerCase());
      }
      if ((kind === "sqlite" && /^USE TEMP B-TREE\b/i.test(line)) ||
          (kind === "postgres" && /^(?:\s*->)?\s*(?:Incremental )?Sort\s+\(/i.test(line)) ||
          (kind === "mysql" && /Using (?:filesort|temporary)/i.test(extra))) {
        if (!findings.has("sort")) findings.set("sort", line);
      }
    }
    const statement = sqlText(sql);
    let rewrite = null, index = null;
    if (kind === "sqlite" && !result.truncated && statement.length <= 1500) {
      const dateMatch = dateFilter.exec(statement);
      const equalMatch = equalFilter.exec(statement);
      const match = dateMatch || equalMatch;
      if (match && scans.includes(match[2].toLowerCase()) && !match[2].toLowerCase().startsWith("sqlite_")) {
        const [, prefix, table, field, day] = match;
        const upper = nextDay(day || "");
        if (dateMatch && upper) {
          rewrite = `${prefix}${field} >= '${day}' AND ${field} < '${upper}';`;
        }
        if (equalMatch || rewrite) {
          index = `CREATE INDEX "idx_${table}_${field}" ON "${table}" ("${field}");`;
        }
      }
    }
    return { statement, lines, limited: result.truncated || result.rows.length > 100, findings, rewrite, index };
  }

  function compareRows(before, after) {
    if (before.truncated || after.truncated || before.warnings?.length || after.warnings?.length ||
        before.rows.length > 5000 || after.rows.length > 5000 ||
        JSON.stringify(before.columns) !== JSON.stringify(after.columns)) return null;
    let size = 0;
    const counts = new Map();
    for (const [rows, sign] of [[before.rows, 1], [after.rows, -1]]) {
      for (const row of rows) {
        if (row.some((v) => v.t === "Bytes" || (v.t === "Float" && !Number.isFinite(v.v)) ||
          (v.t === "Int" && typeof v.v === "number" && !Number.isSafeInteger(v.v)))) return null;
        const key = JSON.stringify(row.map((v) => [v.t, v.v]));
        size += key.length;
        if (size > 2_000_000) return null;
        counts.set(key, (counts.get(key) || 0) + sign);
      }
    }
    return [...counts.values()].every((count) => count === 0);
  }

  function append(parent, tag, text) {
    const node = document.createElement(tag);
    node.textContent = text;
    parent.append(node);
    return node;
  }

  function render(container, tab, outcome, tabs, openDraft) {
    if (!enabled) return;
    const plan = plans.get(outcome.result);
    const draft = drafts.get(tab);
    if (!plan && (!draft || draft.connection !== tab.conn || draft.sql !== sqlText(outcome.statement))) return;
    const panel = append(container, "section", "");
    panel.className = "plan-advisor";
    append(panel, "h3", tr("改善提案（試験機能）", "Plan suggestions (experimental)"));
    if (!plan) {
      const source = tabs.find((t) => t.id === draft.sourceId && t.conn === tab.conn);
      const before = source?.outcomes.find((o) => o.status === "ok" && o.connectionId === tab.conn &&
        o.result.columns.length && sqlText(o.statement) === draft.plan.statement && !plans.has(o.result));
      const same = before ? compareRows(before.result, outcome.result) : null;
      const message = same === true ? tr("取得した行と重複件数が一致しました。行順は比較対象外です。", "Returned rows and duplicate counts match. Row order was ignored.") :
        same === false ? tr("取得した結果に差があります。採用前に条件やデータを確認してください。", "The results differ. Check the conditions and data before adopting this draft.") :
        tr("元と候補の両方を同じ接続で実行すると結果を比較できます。列・精度・取得上限などにより比較できない場合があります。", "Run both queries on the same connection to compare. Column, precision, or result limits can make a comparison unavailable.");
      append(panel, "p", message);
      if (before && same !== null) append(panel, "p", tr(
        `DB報告時間（各1回） 元SQL ${before.result.elapsed_ms} ms / 候補 ${outcome.result.elapsed_ms} ms`,
        `Reported DB times (one run each): original ${before.result.elapsed_ms} ms / draft ${outcome.result.elapsed_ms} ms`));
      return;
    }
    if (plan.limited) append(panel, "p", tr("取得した計画の先頭100行までを確認しています。", "The adviser checks up to the first 100 plan rows."));
    if (draft?.sql === plan.statement && draft.connection === tab.conn) {
      const details = append(panel, "details", "");
      append(details, "summary", tr("元SQLと候補の実行計画", "Original and draft plans"));
      const columns = append(details, "div", "");
      columns.className = "plan-advisor-columns";
      for (const [label, data] of [[tr("元SQL", "Original"), draft.plan], [tr("候補", "Draft"), plan]]) {
        const box = append(columns, "div", "");
        append(box, "strong", label);
        append(box, "pre", data.lines.join("\n"));
      }
    }
    for (const [key, line] of plan.findings) {
      const item = append(panel, "p", tr(...notes[key]) + " ");
      append(item, "code", line);
    }
    if (!plan.findings.size) append(panel, "p", tr("対応するルールに該当する改善候補は見つかりませんでした。", "No suggestions matched the available rules."));
    if (plan.rewrite) {
      append(panel, "p", tr(...notes.date));
      append(panel, "pre", plan.rewrite);
      const button = append(panel, "button", tr("改善案を別タブに開く", "Open draft in a new tab"));
      button.type = "button";
      button.className = "soft";
      button.onclick = () => {
        const target = openDraft(tr("SQL改善案", "SQL draft"), plan.rewrite);
        drafts.set(target, { plan, sql: sqlText(plan.rewrite), sourceId: tab.id, connection: tab.conn });
      };
    }
    if (plan.index) {
      const details = append(panel, "details", "");
      append(details, "summary", tr("インデックス追加候補", "Index proposal"));
      append(details, "p", tr(...notes.index));
      append(details, "pre", plan.index);
    }
  }

  globalThis.VeqSqlPlanAdvisor = {
    remember(result, sql, kind) {
      if (enabled && ["sqlite", "postgres", "mysql"].includes(kind)) plans.set(result, makePlan(result, sql, kind));
    },
    render,
    install(store, refresh) {
      enabled = store.get(setting) !== "off";
      const label = document.createElement("label");
      label.className = "plan-advisor-switch";
      const input = append(label, "input", "");
      input.type = "checkbox";
      input.checked = enabled;
      append(label, "span", "改善提案").lang = "ja";
      append(label, "span", "Plan tips").lang = "en";
      document.getElementById("btnTheme").before(label);
      input.onchange = () => {
        enabled = input.checked;
        store.set(setting, enabled ? "on" : "off");
        refresh();
      };
    },
  };
})();
