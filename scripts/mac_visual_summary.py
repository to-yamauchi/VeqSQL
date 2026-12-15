"""Interpret exact events from the isolated macOS visual test process."""


def summarize(output, numbers, returncode):
    lines = output.splitlines()
    passed = {line[5:] for line in lines if line.startswith("PASS ")}
    results = {str(number): str(number) in passed for number in numbers}
    failed = any(line.startswith("VEQSQL_VISUAL_FAIL") for line in lines)
    complete = returncode == 0 and "VEQSQL_VISUAL_PASS" in lines and not failed and all(results.values())
    return results, complete
