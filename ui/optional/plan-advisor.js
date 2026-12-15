// Optional, local-only adviser. Its state follows result and tab lifetimes.
(() => {
  const plans = new WeakMap();
  const drafts = new WeakMap();
  const tr = (key, values) => SafeSqlI18n.translate(key, values);
  const sqlText = (s) => (s || "").trim().replace(/;$/, "").trimEnd();
  const notes = {
    scan: "advisor_note_scan",
    sort: "advisor_note_sort",
    index: "advisor_note_index",
    date: "advisor_note_date",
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
    if (tag === "pre" || tag === "code") node.dir = "ltr";
    node.textContent = text;
    parent.append(node);
    return node;
  }

  function render(container, tab, outcome, tabs, openDraft) {
    const plan = plans.get(outcome.result);
    const draft = drafts.get(tab);
    if (!plan && (!draft || draft.connection !== tab.conn || draft.sql !== sqlText(outcome.statement))) return;
    if(plan && globalThis.VeqSqlExecutionPlan && !plan.rewrite && !plan.index)return;
    const panel = append(container, "section", "");
    panel.className = "plan-advisor";
    append(panel, "h3", tr("advisor_ae16c40a85b2"));
    if (!plan) {
      const source = tabs.find((t) => t.id === draft.sourceId && t.conn === tab.conn);
      const before = source?.outcomes.find((o) => o.status === "ok" && o.connectionId === tab.conn &&
        o.result.columns.length && sqlText(o.statement) === draft.plan.statement && !plans.has(o.result));
      const same = before ? compareRows(before.result, outcome.result) : null;
      const message = same === true ? tr("advisor_130b72033711") :
        same === false ? tr("advisor_555a8c9c87f2") :
        tr("advisor_429d1de45785");
      append(panel, "p", message);
      if (before && same !== null) append(panel, "p", tr("advisor_reported_times", {original: before.result.elapsed_ms, draft: outcome.result.elapsed_ms}));
      return;
    }
    if (plan.limited) append(panel, "p", tr("advisor_d2ea3398682a"));
    if (draft?.sql === plan.statement && draft.connection === tab.conn) {
      const details = append(panel, "details", "");
      append(details, "summary", tr("advisor_c6d99eec073d"));
      const columns = append(details, "div", "");
      columns.className = "plan-advisor-columns";
      for (const [label, data] of [[tr("advisor_c341db9c940c"), draft.plan], [tr("advisor_4f9b03139942"), plan]]) {
        const box = append(columns, "div", "");
        append(box, "strong", label);
        append(box, "pre", data.lines.join("\n"));
      }
    }
    for (const [key, line] of globalThis.VeqSqlExecutionPlan ? [] : plan.findings) {
      const item = append(panel, "p", tr(notes[key]) + " ");
      append(item, "code", line);
    }
    if (!globalThis.VeqSqlExecutionPlan && !plan.findings.size) append(panel, "p", tr("advisor_1ef55da8a727"));
    if (plan.rewrite) {
      append(panel, "p", tr(notes.date));
      append(panel, "pre", plan.rewrite);
      const button = append(panel, "button", tr("advisor_8bf75d58c047"));
      button.type = "button";
      button.className = "soft";
      button.onclick = () => {
        const target = openDraft(tr("advisor_67289e09b240"), plan.rewrite);
        drafts.set(target, { plan, sql: sqlText(plan.rewrite), sourceId: tab.id, connection: tab.conn });
      };
    }
    if (plan.index) {
      const details = append(panel, "details", "");
      append(details, "summary", tr("advisor_5ff66418f807"));
      append(details, "p", tr(notes.index));
      append(details, "pre", plan.index);
    }
  }

  globalThis.VeqSqlPlanAdvisor = {
    remember(result, sql, kind) {
      if (["sqlite", "postgres", "mysql"].includes(kind)) plans.set(result, makePlan(result, sql, kind));
    },
    render,
  };
})();
