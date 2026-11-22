const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../optional/plan-advisor.js"), "utf8");
function element(tag) {
  return {
    tag, children: [], textContent: "",
    append(child) { this.children.push(child); },
    text() { return this.textContent + this.children.map((child) => child.text()).join(" "); },
    find(name) { return this.tag === name ? this : this.children.map((child) => child.find(name)).find(Boolean); },
  };
}
function setup(lang = "ja") {
  const theme = { before(label) { this.label = label; } };
  const document = { documentElement: { lang }, createElement: element, getElementById: () => theme };
  const context = vm.createContext({ document });
  vm.runInContext(source, context);
  return { advisor: context.VeqSqlPlanAdvisor, theme };
}
const value = (v) => ({ t: typeof v === "number" ? "Int" : "Text", v });
const result = (columns, rows, extra = {}) => ({ columns, rows: rows.map((row) => row.map(value)), ...extra });
const outcome = (result, statement) => ({ result, statement, status: "ok", connectionId: "local" });
const original = "SELECT id FROM orders WHERE date(created_at) = '2024-02-29';";

test("SQLite scan opens a conditional range draft and compares its actual plan", () => {
  const { advisor } = setup();
  const sourceTab = { id: 1, conn: "local", outcomes: [] };
  const draftTab = { id: 2, conn: "local" };
  const scan = result(["detail"], [["SCAN orders"]]);
  const first = element("div");
  let candidate;
  advisor.remember(scan, original, "sqlite");
  advisor.render(first, sourceTab, outcome(scan, original), [sourceTab], (_title, sql) => {
    candidate = sql;
    return draftTab;
  });
  assert.match(first.text(), /全体走査.*SCAN orders/);
  assert.match(first.text(), /固定ISO形式/);
  assert.match(first.text(), /CREATE INDEX "idx_orders_created_at"/);
  assert.equal(candidate, undefined);
  first.find("button").onclick();
  assert.equal(candidate, "SELECT id FROM orders WHERE created_at >= '2024-02-29' AND created_at < '2024-03-01';");

  const plan = result(["detail"], [["SEARCH orders USING INDEX idx_created (created_at>? AND created_at<?)"]]);
  advisor.remember(plan, candidate, "sqlite");
  const second = element("div");
  advisor.render(second, draftTab, outcome(plan, candidate), [sourceTab, draftTab], () => assert.fail("unexpected draft"));
  assert.match(second.text(), /元SQLと候補の実行計画.*SCAN orders.*SEARCH orders/);

  const data = result(["id"], [[2], [1], [2]], { elapsed_ms: 12 });
  sourceTab.outcomes = [outcome(result(["id"], [[1], [2], [2]], { elapsed_ms: 30 }), original)];
  const matching = element("div");
  advisor.render(matching, draftTab, outcome(data, candidate), [sourceTab, draftTab]);
  assert.match(matching.text(), /重複件数が一致.*行順.*30 ms.*12 ms/);

  const different = element("div");
  advisor.render(different, draftTab, outcome(result(["id"], [[1], [1], [2]]), candidate), [sourceTab, draftTab]);
  assert.match(different.text(), /結果に差/);
  const truncated = element("div");
  advisor.render(truncated, draftTab, outcome({ ...data, truncated: true }, candidate), [sourceTab, draftTab]);
  assert.doesNotMatch(truncated.text(), /一致/);
});

test("generates drafts only for supported SQLite queries and explains non-SQLite plan nodes", () => {
  const { advisor } = setup("en");
  const fixtures = [
    ["sqlite", result(["detail"], [["SCAN orders"]]), original.replace("2024-02-29", "2023-02-29"), /full scan/i],
    ["sqlite", result(["detail"], [["SEARCH orders USING INDEX i"], ["USE TEMP B-TREE FOR ORDER BY"]]), original, /temporary storage/i],
    ["postgres", result(["QUERY PLAN"], [["Seq Scan on orders  (cost=0.00..53.00 rows=10 width=4)"]]), original, /full scan/i],
    ["mysql", result(["table", "type", "Extra"], [["orders", "ALL", "Using filesort"]]), original, /temporary storage/i],
  ];
  for (const [kind, plan, sql, expected] of fixtures) {
    const panel = element("div");
    advisor.remember(plan, sql, kind);
    advisor.render(panel, {}, outcome(plan, sql), []);
    assert.match(panel.text(), expected);
    assert.equal(panel.find("button"), undefined);
  }
});

test("the stored switch hides the panel and leaves the execution plan untouched", () => {
  const { advisor, theme } = setup();
  const plan = result(["detail"], [["SCAN orders"]]);
  const settings = new Map([["optional.planAdvisor", "off"]]);
  let refreshed = 0;
  advisor.install(settings, () => refreshed++);
  const checkbox = theme.label.find("input");
  assert.equal(checkbox.checked, false);
  advisor.remember(plan, original, "sqlite");
  const panel = element("div");
  advisor.render(panel, {}, outcome(plan, original), []);
  assert.equal(panel.children.length, 0);
  checkbox.checked = true;
  checkbox.onchange();
  advisor.remember(plan, original, "sqlite");
  advisor.render(panel, {}, outcome(plan, original), []);
  assert.match(panel.text(), /改善提案/);
  assert.equal(refreshed, 1);
  assert.equal(settings.get("optional.planAdvisor"), "on");
  assert.equal(plan.rows[0][0].v, "SCAN orders");
});
