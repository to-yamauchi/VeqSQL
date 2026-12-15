// Validate the private before/after results before exposing them to the UI.
// The backend appends exactly two outcomes per comparison, after normal results.
(function (root) {
  function split(result) {
    const refs = result.automatic_comparisons || [];
    if (!Array.isArray(refs) || !Array.isArray(result.outcomes)) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
    if (!refs.length) return { outcomes: result.outcomes, pairs: [] };
    if (!result.in_transaction || result.transaction_state_uncertain || result.cancel_requested || result.outcomes.some(o => o.status === "err")) {
      throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
    }
    const normalCount = result.outcomes.length - refs.length * 2;
    if (normalCount < 0) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
    const pairs = refs.map((ref, index) => {
      const beforeIndex = normalCount + index * 2;
      if (ref.before_index !== beforeIndex || ref.after_index !== beforeIndex + 1 || typeof ref.statement !== "string") throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      const first = result.outcomes[beforeIndex], second = result.outcomes[beforeIndex + 1];
      if (first?.status !== "ok" || second?.status !== "ok" || first.statement !== ref.statement || second.statement !== ref.statement) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      const before = first.result, after = second.result, comparison = ref.comparison;
      if (!Array.isArray(before?.columns) || !before.columns.length || JSON.stringify(before.columns) !== JSON.stringify(after?.columns) || !Array.isArray(before.rows) || !Array.isArray(after.rows) || before.truncated || after.truncated || !Array.isArray(ref.keys) || !ref.keys.length || new Set(ref.keys).size !== ref.keys.length || ref.keys.some(k => !Number.isInteger(k) || k < 0 || k >= before.columns.length)) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      function validate(marks, own, other) {
        if (!Array.isArray(marks) || marks.length !== own.length) return false;
        return marks.every(mark => mark && Array.isArray(mark.changed) && mark.changed.length === before.columns.length && mark.changed.every(v => typeof v === "boolean") && (mark.counterpart === null || (Number.isInteger(mark.counterpart) && mark.counterpart >= 0 && mark.counterpart < other.length)));
      }
      if (!comparison || !validate(comparison.before, before.rows, after.rows) || !validate(comparison.after, after.rows, before.rows)) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      for (let i = 0; i < comparison.before.length; i++) {
        const other = comparison.before[i].counterpart;
        if (other !== null && comparison.after[other].counterpart !== i) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      }
      for (let i = 0; i < comparison.after.length; i++) {
        const other = comparison.after[i].counterpart;
        if (other !== null && comparison.before[other].counterpart !== i) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
      }
      return { statement: ref.statement, before, after, keys: ref.keys, comparison };
    });
    return { outcomes: result.outcomes.slice(0, normalCount), pairs };
  }
  root.VeqSqlAutomaticWriteResults = { split };
  if (typeof module !== "undefined") module.exports = { split };
})(globalThis);
