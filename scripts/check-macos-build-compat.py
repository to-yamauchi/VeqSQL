#!/usr/bin/env python3
"""Check the source-level Mac prerequisites formerly carried by a stale patch."""
from pathlib import Path
import re
import sys

root = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent


def require(path, pattern, description):
    text = (root / path).read_text(encoding="utf-8")
    if not re.search(pattern, text, re.MULTILINE):
        raise SystemExit(f"Mac compatibility check failed: {description} ({path})")


require("core/src/sqlutil.rs", r'#\[cfg\(any\(test,\s*feature\s*=\s*"direct-worker",\s*all\(feature\s*=\s*"odbc",\s*windows\)\)\)\]\s*pub\(crate\) fn strip_access_comments', "Access scanner must be available to the direct worker")
require("core/tests/result_apply.rs", r'#\[cfg\(all\(windows,\s*feature\s*=\s*"odbc-worker-experimental"\)\)\]\s*let target = if config\.kind == DbKind::Odbc', "Windows ODBC worker test guard")
require("core/tests/result_apply.rs", r'#\[cfg\(not\(all\(windows,\s*feature\s*=\s*"odbc-worker-experimental"\)\)\)\]\s*let target = Session::open\(config\)', "non-Windows result-apply test path")
for name in ("experimental_federated_force_checks_target_and_marks_unknown", "experimental_access_discard_on_disconnect", "experimental_access_lock_force_tauri", "experimental_force_termination_requires_matching_stopped_execution", "experimental_access_stop_through_tauri_boundary"):
    require("src-tauri/src/main.rs", r'#\[cfg\(all\(windows,\s*feature\s*=\s*"experimental-odbc-worker"\)\)\]\s*#\[test\]\s*#\[ignore[^\n]*\]\s*fn ' + re.escape(name) + r'\(', f"Windows-only test guard for {name}")

cargo = (root / "src-tauri/Cargo.toml").read_text(encoding="utf-8")
section = re.search(r'^\[dependencies\]\s*$(.*?)(?=^\[|\Z)', cargo, re.MULTILINE | re.DOTALL)
if section is None:
    raise SystemExit("Mac compatibility check failed: missing application dependencies")
dependencies = section.group(1)
for dependency in ("chrono", "reqwest", "tempfile"):
    if not re.search(r'^' + dependency + r'\s*=', dependencies, re.MULTILINE):
        raise SystemExit(f"Mac compatibility check failed: missing application dependency {dependency}")
if not re.search(r'^pro-macros\s*=\s*\[[^\n]*"dep:reqwest"', cargo, re.MULTILINE):
    raise SystemExit("Mac compatibility check failed: pro-macros must enable reqwest")
print("Mac source compatibility prerequisites verified; actual Mac build and tests are still required.")
