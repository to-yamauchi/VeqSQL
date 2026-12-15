"""Launch the supplied Windows build in a private demo profile for UI tests."""

import argparse
import ctypes
import hashlib
from ctypes import wintypes
import importlib.util
import json
import os
import re
import secrets
import shutil
import socket
import sqlite3
import subprocess
import sys
import time
import uuid
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True


def process_memory(pid):
    """Measure the VeqSQL process only, not its separate WebView processes."""
    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (name, ctypes.c_size_t) for name in (
                "peak_working_set", "working_set", "peak_paged_pool", "paged_pool",
                "peak_nonpaged_pool", "nonpaged_pool", "pagefile", "peak_pagefile", "private_bytes")]

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    psapi.GetProcessMemoryInfo.argtypes = (wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD)
    psapi.GetProcessMemoryInfo.restype = wintypes.BOOL
    handle = kernel.OpenProcess(0x1010, False, pid)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        data = Counters()
        data.cb = ctypes.sizeof(data)
        if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(data), data.cb):
            raise ctypes.WinError(ctypes.get_last_error())
        return {"workingSetBytes": data.working_set, "peakWorkingSetBytes": data.peak_working_set,
                "privateBytes": data.private_bytes}
    finally:
        kernel.CloseHandle(handle)


def package_full_name(pid):
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel.GetPackageFullName.argtypes = (wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD), wintypes.LPWSTR)
    kernel.GetPackageFullName.restype = wintypes.LONG
    process = kernel.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not process:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        length = wintypes.DWORD()
        status = kernel.GetPackageFullName(process, ctypes.byref(length), None)
        if status != 122:  # ERROR_INSUFFICIENT_BUFFER
            raise ctypes.WinError(status)
        name = ctypes.create_unicode_buffer(length.value)
        status = kernel.GetPackageFullName(process, ctypes.byref(length), name)
        if status:
            raise ctypes.WinError(status)
        return name.value
    finally:
        kernel.CloseHandle(process)


def lab_request(source, fixture, procedure_checks=False):
    lab_path = Path(__file__).resolve().parents[1] / "docs/acceptance/windows-db-lab/lab.py"
    spec = importlib.util.spec_from_file_location("veqsql_db_lab", lab_path)
    lab = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(lab)
    manifest = json.loads((source / "manifest.json").read_text("utf-8"))
    if not (source / "setup-complete").is_file():
        raise ValueError("Complete the demo setup before running the seven-DB suite")
    project = manifest["project"]
    if not re.fullmatch(r"veqsql-lab-[a-f0-9]{12}", project):
        raise ValueError("Invalid demo project identifier")
    required = set(lab.ENGINES) - ({"access"} if procedure_checks else set())
    if set(manifest["engines"]) != required or set(manifest["servers"]) != set(lab.SERVER):
        raise ValueError("All seven database engines must be present in the demo")
    rows = manifest["rows"]
    if not isinstance(rows, int) or not 1000 <= rows <= 100000:
        raise ValueError("Invalid expected row count in the demo")
    for name in (("LabSQLite.sqlite",) if procedure_checks else ("LabSQLite.sqlite", "LabAccess.accdb")):
        shutil.copyfile(source / name, fixture / name)
    docker = lab.docker_local()
    compose = lab.compose_args(docker, source, manifest)
    servers = {}
    postgres_cli = []
    for engine, settings in manifest["servers"].items():
        identity = lab.call([*compose, "ps", "--status", "running", "-q", engine]).stdout.decode().strip()
        if not re.fullmatch(r"[a-f0-9]{12,64}", identity):
            raise ValueError(f"The dedicated {engine} demo container is not running")
        observed = lab.call([*docker, "inspect", "--format", "{{json .Config.Labels}}", identity])
        labels = json.loads(observed.stdout)
        if labels.get("com.docker.compose.project") != project or labels.get("com.docker.compose.service") != engine:
            raise ValueError(f"The {engine} container is outside the demo project")
        port = settings["port"]
        mapping = lab.call([*docker, "port", identity, f"{lab.SERVER[engine][1]}/tcp"])
        if mapping.returncode or mapping.stdout.decode().strip() != f"127.0.0.1:{port}":
            raise ValueError(f"The {engine} server does not match the demo's loopback port")
        servers[engine] = {"port": port, "password": lab.container_password(docker, compose, engine)}
        if engine == "postgres":
            postgres_cli = [*docker, "exec", "-i", identity, "sh", "-c",
                'PGPASSWORD="$POSTGRES_PASSWORD" exec psql -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -X -qAt -v ON_ERROR_STOP=1']
    return [e for e in lab.ENGINES if e in required], servers, rows, postgres_cli


def stop(child):
    if child.poll() is not None:
        return
    command = f"$p=Get-Process -Id {child.pid} -ErrorAction SilentlyContinue; if ($p) {{ [void]$p.CloseMainWindow() }}"
    try:
        subprocess.run(["powershell.exe", "-NoProfile", "-Command", command],
                       capture_output=True, timeout=5)
        child.wait(timeout=10)
    except subprocess.TimeoutExpired:
        if child.poll() is None:
            subprocess.run(["taskkill.exe", "/PID", str(child.pid), "/T", "/F"],
                           capture_output=True, timeout=5)
            child.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lab", type=Path)
    parser.add_argument("--rounds", type=int, default=3, choices=range(1, 101))
    parser.add_argument("--max-webview-mib", type=int)
    parser.add_argument("--review-limit-checks", action="store_true")
    parser.add_argument("--review-limit-stress", action="store_true")
    parser.add_argument("--site-screenshots", action="store_true")
    parser.add_argument("--manual-screenshots", action="store_true")
    parser.add_argument("--toolbar-layout-checks", action="store_true")
    parser.add_argument("--procedure-checks", action="store_true")
    parser.add_argument("--multi-comparison-checks", action="store_true")
    parser.add_argument("--write-policy-checks", action="store_true")
    parser.add_argument("--review-layout", action="store_true")
    parser.add_argument("--macro-editor-smoke", action="store_true")
    parser.add_argument("--macro-execution-smoke", action="store_true")
    parser.add_argument("--macro-lab-smoke", action="store_true")
    parser.add_argument("--macro-advanced-smoke", action="store_true")
    parser.add_argument("--macro-emergency-restart", action="store_true")
    parser.add_argument("--macro-crash-restart", action="store_true")
    parser.add_argument("--macro-save-crash-restart", action="store_true")
    parser.add_argument("--macro-connection-smoke", action="store_true")
    parser.add_argument("--macro-restore-smoke", action="store_true")
    parser.add_argument("--macro-dialog-handoff", action="store_true")
    parser.add_argument("--macro-standard-smoke", action="store_true")
    parser.add_argument("--macro-concurrent-smoke", action="store_true")
    parser.add_argument("--macro-concurrent-failure", action="store_true")
    parser.add_argument("--macro-timeout-smoke", action="store_true")
    parser.add_argument("--i18n-smoke", action="store_true")
    parser.add_argument("--i18n-param-smoke", action="store_true")
    parser.add_argument("--i18n-comparison-smoke", action="store_true")
    parser.add_argument("--i18n-layout-smoke", action="store_true")
    parser.add_argument("--i18n-workspace-restart", action="store_true")
    parser.add_argument("--i18n-budget-smoke", action="store_true")
    parser.add_argument("--i18n-worker-budget", action="store_true")
    parser.add_argument("--i18n-access-smoke", action="store_true")
    parser.add_argument("--i18n-db-smoke", action="store_true")
    parser.add_argument("--i18n-db-engine", choices=['postgres', 'mysql', 'mariadb', 'sqlserver', 'oracle'])
    parser.add_argument("--i18n-db-type-smoke", action="store_true")
    parser.add_argument("--i18n-sqlite-connect-smoke", action="store_true")
    parser.add_argument("--i18n-export-smoke", action="store_true")
    parser.add_argument("--i18n-tns-smoke", action="store_true")
    parser.add_argument("--i18n-write-warning-smoke", action="store_true")
    parser.add_argument("--i18n-federated-smoke", action="store_true")
    parser.add_argument("--i18n-startup-language-smoke", action="store_true")
    parser.add_argument("--i18n-review-limit-smoke", action="store_true")
    parser.add_argument("--package-full-name")
    parser.add_argument("--msix-profile-mode", choices=["msix-profile-seed", "msix-profile-reopen", "msix-profile-drivers"])
    parser.add_argument("--msix-profile-record", type=Path)
    args = parser.parse_args()
    if args.i18n_db_smoke and not args.lab:
        parser.error("The multilingual database smoke test requires a dedicated lab")
    if args.i18n_db_engine and not args.lab:
        parser.error("The multilingual database engine smoke test requires a dedicated lab")
    if args.i18n_worker_budget and args.i18n_db_engine != 'oracle':
        parser.error("The worker budget smoke test requires the dedicated Oracle lab")
    if args.i18n_db_type_smoke and not args.lab:
        parser.error("The database type smoke test requires a dedicated lab")
    if args.i18n_tns_smoke and args.lab:
        parser.error("The TNS smoke test uses its own isolated fixture")
    if args.i18n_write_warning_smoke and args.lab:
        parser.error("The write warning smoke test uses its own isolated fixture")
    if args.macro_emergency_restart:
        args.macro_advanced_smoke = True
    if args.macro_crash_restart or args.macro_save_crash_restart:
        args.macro_timeout_smoke = True
    if os.name != "nt":
        parser.error("This suite requires Windows")
    app = args.app.resolve(strict=True)
    if app.name.lower() != "veqsql.exe":
        parser.error("Use the VeqSQL.exe from an extracted release bundle")
    if b"--veqsql-connect-demo-v1" not in app.read_bytes():
        parser.error("This build does not advertise the isolated demo profile")
    output = args.output.resolve(strict=True)
    fixture = output / "demo-fixture"
    fixture.mkdir()
    postgres_cli = []
    if args.lab:
        comparison_lab = args.multi_comparison_checks and bool(os.environ.get('VEQSQL_COMPARISON_ENGINE'))
        engines, servers, rows, postgres_cli = lab_request(args.lab.resolve(strict=True), fixture, args.procedure_checks or comparison_lab)
        if args.i18n_db_type_smoke:
            engines = ['postgres']
            servers = {'postgres': servers['postgres']}
        elif args.i18n_db_engine:
            engines = [args.i18n_db_engine]
            servers = {args.i18n_db_engine: servers[args.i18n_db_engine]}
    else:
        engines, servers, rows = ["sqlite"], {}, 0
        with sqlite3.connect(fixture / "LabSQLite.sqlite") as db:
            db.executescript("""
                CREATE TABLE smoke_items(id INTEGER PRIMARY KEY, label TEXT);
                INSERT INTO smoke_items VALUES(1, 'before'),(2, 'second');
            """)
            if args.manual_screenshots:
                demo_sql = Path(__file__).resolve().parents[1] / "docs/site-assets/manual/demo-data/sales.sql"
                db.executescript(demo_sql.read_text(encoding="utf-8"))
            if args.i18n_smoke:
                db.executescript("""
                    CREATE TABLE smoke_without_primary(id INTEGER, label TEXT);
                    INSERT INTO smoke_without_primary VALUES(1, 'untouched');
                """)
            if args.i18n_layout_smoke:
                db.executescript("""
                    CREATE TABLE qa_diagnostic_exact(id INTEGER PRIMARY KEY, value INTEGER);
                    INSERT INTO qa_diagnostic_exact VALUES(1, 0);
                    CREATE TRIGGER qa_diagnostic_exact_reject BEFORE UPDATE ON qa_diagnostic_exact
                    BEGIN SELECT RAISE(ABORT, '識別子が不正です'); END;
                """)
            if args.i18n_write_warning_smoke:
                for index in range(10):
                    db.execute(f'CREATE TABLE qa_drop_{index} (id INTEGER PRIMARY KEY)')
            if args.i18n_federated_smoke:
                db.execute('CREATE VIEW qa_view AS SELECT id, label FROM smoke_items')
                db.execute('CREATE VIRTUAL TABLE qa_virtual USING fts5(body)')
            if args.i18n_review_limit_smoke:
                db.execute('CREATE TABLE qa_limit (id INTEGER PRIMARY KEY, value INTEGER NOT NULL)')
                db.executemany('INSERT INTO qa_limit VALUES (?, 0)', ((n,) for n in range(1, 5002)))
                db.executescript("""
                    CREATE TABLE qa_rollback (id INTEGER PRIMARY KEY, value INTEGER NOT NULL);
                    INSERT INTO qa_rollback VALUES (1, 0), (2, 0);
                    CREATE TRIGGER qa_reject BEFORE UPDATE ON qa_rollback
                    WHEN NEW.id=2 BEGIN SELECT RAISE(ABORT, 'QA rollback'); END;
                    CREATE TABLE qa_mismatch (id INTEGER PRIMARY KEY, value INTEGER NOT NULL);
                    INSERT INTO qa_mismatch VALUES (1, 0), (2, 0);
                    CREATE TRIGGER qa_ignore BEFORE UPDATE ON qa_mismatch
                    WHEN NEW.id=2 BEGIN SELECT RAISE(IGNORE); END;
                """)
        if args.i18n_tns_smoke:
            tns_cases = {
                'duplicate': 'QA=(DESCRIPTION=(ADDRESS=(HOST=localhost)))\nQA=(DESCRIPTION=(ADDRESS=(HOST=localhost)))\n',
                'quote': 'QA=(DESCRIPTION="unterminated)\n',
                'definition': 'QA\n',
                'parentheses': 'QA=(DESCRIPTION=(ADDRESS=(HOST=localhost))\n',
                'ifile': 'IFILE=other.ora\n',
                'missing': 'OTHER=(DESCRIPTION=(ADDRESS=(HOST=localhost)))\n',
            }
            for name, content in tns_cases.items():
                directory = fixture / name
                directory.mkdir()
                (directory / 'tnsnames.ora').write_text(content, encoding='utf-8')
        if args.i18n_access_smoke:
            if os.environ.get('VEQSQL_ACCESS_JOIN') == '1':
                sample = Path(__file__).resolve().parents[1] / 'samples/Access/VeqSQL_Sample.accdb'
                shutil.copyfile(sample, fixture / 'LabAccess.accdb')
            else:
                sample = Path(__file__).resolve().parents[1] / "docs/acceptance/windows-db-lab/Access-100000.zip"
                with zipfile.ZipFile(sample) as archive:
                    (fixture / "LabAccess.accdb").write_bytes(archive.read("LabAccess.accdb"))
            engines.append("access")
    if args.manual_screenshots:
        source = Path(__file__).resolve().parents[1] / "docs/site-assets/manual/demo-data"
        with sqlite3.connect(fixture / "DemoMaster.sqlite") as master:
            master.executescript((source / "master.sql").read_text(encoding="utf-8"))
        shutil.copyfile(source / "daily-summary.vqm", fixture / "DailySummary.vqm")
    if args.review_limit_stress and (rows != 100000 or not postgres_cli):
        parser.error("The stress suite requires the dedicated seven-DB demo seeded with 100,000 rows")
    if args.write_policy_checks and not args.lab:
        parser.error("Write policy verification requires the dedicated demo databases")
    if args.site_screenshots:
        if not args.lab:
            parser.error("Screenshot capture requires the dedicated demo databases")
        with sqlite3.connect(fixture / "LabSQLite.sqlite") as db:
            db.execute("""
                CREATE TABLE demo_orders AS
                SELECT order_id, product_id, qty, amount_cents, state_code, note_text
                FROM vqs_order WHERE order_id BETWEEN 1 AND 12
            """)
    project = "veqsql-lab-" + secrets.token_hex(6)
    macro_profile = None
    if args.manual_screenshots:
        macro_profile = Path(os.environ["APPDATA"]) / "jp.local.safesql" / "demo" / project
        macro_profile.mkdir(parents=True, exist_ok=False)
        (macro_profile / "recent_files.json").write_text(json.dumps([str(fixture / "DailySummary.vqm")]), encoding="utf-8")
    saved_read_lock = None
    credential_test_id = None
    if args.macro_execution_smoke or args.macro_lab_smoke or args.macro_advanced_smoke or args.macro_connection_smoke or args.macro_restore_smoke or args.macro_dialog_handoff or args.macro_concurrent_smoke or args.macro_concurrent_failure or args.macro_timeout_smoke:
        if args.lab or (args.package_full_name and not args.macro_lab_smoke):
            parser.error("Macro execution smoke uses only a dedicated SQLite demo profile")
        macro_path = fixture / "MacroSmoke.vqm"
        if args.macro_lab_smoke:
            samples=Path(__file__).resolve().parents[1] / "docs" / "acceptance" / "macro" / "current-lab"
            shutil.copyfile(samples / "03-lab-snapshot.vqm",macro_path)
            if os.environ.get("VEQSQL_TEST_TASK_PARALLEL") == "1":
                (fixture / "Slow.vqm").write_text('veqsql-macro 2\nmacro "QA Slow"\nuse connection "LabSQLite"\nrows = query "QA Slow Query"\nsave rows into "QASlowHistory"\n',encoding="utf-8")
                (fixture / "Fast.vqm").write_text('veqsql-macro 2\nmacro "QA Fast"\nuse connection "LabSQLite"\nrows = query "QA Fast Query"\nsave rows into "QAFastHistory"\n',encoding="utf-8")
            if os.environ.get("VEQSQL_TEST_TASK_SWITCH") == "1":
                (fixture / "Other.vqm").write_text('veqsql-macro 2\nmacro "QA Other"\nuse connection "LabSQLite"\nrows = query "Lab Region State Summary"\nsave rows into "QAOtherHistory"\n',encoding="utf-8")
            with sqlite3.connect(fixture / "LabSQLite.sqlite") as db:
                db.executescript("""
                    CREATE TABLE vqs_customer(customer_id INTEGER PRIMARY KEY, region_code TEXT);
                    CREATE TABLE vqs_order(order_id INTEGER PRIMARY KEY, customer_id INTEGER, state_code TEXT, qty INTEGER, amount_cents INTEGER);
                    CREATE TABLE vqs_change(order_id INTEGER PRIMARY KEY, amount_cents INTEGER, note_text TEXT);
                    INSERT INTO vqs_customer VALUES(1,'north'),(2,'south');
                    INSERT INTO vqs_order VALUES(101,1,'OPEN',2,1200),(102,2,'HOLD',1,2200);
                    INSERT INTO vqs_change VALUES(101,1200,'a'),(102,2200,'b');
                """)
        elif args.macro_advanced_smoke:
            samples = Path(__file__).resolve().parents[1] / "docs" / "acceptance" / "macro"
            shutil.copyfile(samples / "sample-inventory.csv", fixture / "inventory.csv")
            shutil.copyfile(samples / "sample-inventory.xlsx", fixture / "inventory.xlsx")
            with zipfile.ZipFile(fixture / "inventory.xlsx") as source_zip, zipfile.ZipFile(fixture / "inventory-long-header.xlsx", "w") as test_zip:
                for entry in source_zip.infolist():
                    data = source_zip.read(entry.filename)
                    if entry.filename == "xl/worksheets/sheet1.xml":
                        marker = b"<t>code</t>"
                        if data.count(marker) != 1:
                            raise ValueError("Unexpected Excel fixture header")
                        data = data.replace(marker, b"<t>" + b"x" * 1025 + b"</t>")
                    test_zip.writestr(entry, data)
            csv = (fixture / "inventory.csv").as_posix()
            excel = (fixture / "inventory.xlsx").as_posix()
            output_file = (fixture / "fixed-report.xlsx").as_posix()
            error_log = (fixture / "macro-errors.log").as_posix()
            macro_path.write_text(f'''veqsql-macro 2
macro "MacroSmoke"
use connection "LabSQLite"
error log file "{error_log}"
load csv "{csv}"
encoding "utf8"
delimiter ","
headers true
types text, integer, decimal
replace "SmokeCsv"
load excel "{excel}"
sheet "Inventory"
range "A1:B3"
headers true
types text, integer
replace "SmokeExcel"
rows = query "Smoke Query"
save rows into "MacroSmokeResult"
compare "MacroSmokeResult"
key "id"
with previous
if differences > 0
log "Differences found"
else
log "No differences"
end
export excel "{output_file}" from rows
''', encoding="utf-8")
        elif args.macro_connection_smoke:
            macro_path.write_text('veqsql-macro 2\nmacro "MacroSmoke"\nuse connection "SmokeProfile"\nrows = query "Smoke Query"\nsave rows into "MacroSmokeResult"\n', encoding="utf-8")
        else:
            macro_path.write_text('veqsql-macro 2\nmacro "MacroSmoke"\nuse connection "LabSQLite"\nrows = query "Smoke Query"\n' + ('add column "executed_at" = now to rows\n' if args.macro_execution_smoke else '') + 'save rows into "MacroSmokeResult"\n' + ('compare "MacroSmokeResult"\nkey "id"\nwith previous\n' if args.macro_execution_smoke else '') + ('log "AFTER_TIMEOUT"\n' if args.macro_timeout_smoke else ''), encoding="utf-8")
        macro_profile = Path(os.environ["APPDATA"]) / "jp.local.safesql" / "demo" / project
        macro_profile.mkdir(parents=True, exist_ok=False)
        (output / "macro-test-project.json").write_text(json.dumps({"project": project}), encoding="utf-8")
        if args.macro_connection_smoke:
            credential_test_id=str(uuid.uuid4())
            (output / "credential-test-id.json").write_text(json.dumps({"id":credential_test_id}), encoding="utf-8")
        recent=[str(macro_path)]
        if args.macro_lab_smoke and os.environ.get("VEQSQL_TEST_TASK_PARALLEL") == "1":
            recent.extend([str(fixture / "Slow.vqm"),str(fixture / "Fast.vqm")])
        if args.macro_lab_smoke and os.environ.get("VEQSQL_TEST_TASK_SWITCH") == "1":
            recent.append(str(fixture / "Other.vqm"))
        (macro_profile / "recent_files.json").write_text(json.dumps(recent), encoding="utf-8")
        if args.macro_save_crash_restart:
            saved_read_lock=sqlite3.connect(macro_profile / "saved-results.sqlite3")
            saved_read_lock.execute("PRAGMA journal_mode=DELETE")
            saved_read_lock.execute("CREATE TABLE sentinel(value TEXT)")
            saved_read_lock.execute("INSERT INTO sentinel VALUES ('preserved')")
            saved_read_lock.commit()
            saved_read_lock.execute("BEGIN")
            saved_read_lock.execute("SELECT * FROM sentinel").fetchall()
    profile_input = None
    if args.procedure_checks and os.environ.get('VEQSQL_PROC_TARGET') == 'LabOracleManaged':
        if not args.lab:
            parser.error('The managed Oracle procedure check requires the dedicated lab')
        profile_input = json.dumps({'oraclePort': servers['oracle']['port'], 'oraclePassword': servers['oracle']['password']}).encode('utf-8')
    if args.procedure_checks and os.environ.get('VEQSQL_PROC_TARGET') == 'LabPostgreSQLProxy':
        if not args.lab:
            parser.error('The PostgreSQL proxy check requires the dedicated lab')
        profile_input = json.dumps({'postgresPort': servers['postgres']['port'], 'postgresPassword': servers['postgres']['password']}).encode('utf-8')
    if args.msix_profile_mode:
        if not args.package_full_name or not args.msix_profile_record or not args.lab:
            parser.error("A registered package, a profile record and the dedicated DB lab are required")
        package_parts = args.package_full_name.split('_')
        package_family = f"{package_parts[0]}_{package_parts[-1]}"
        if args.msix_profile_mode == "msix-profile-seed":
            profile = {"project": project, "connectionId": str(uuid.uuid4()),
                       "packageName": package_parts[0], "packageFamily": package_family}
            with args.msix_profile_record.open('x', encoding='utf-8') as record:
                json.dump(profile, record)
        else:
            profile = json.loads(args.msix_profile_record.read_text(encoding='utf-8'))
            project = profile['project']
            if (not re.fullmatch(r"veqsql-lab-[0-9a-f]{12}", project)
                    or str(uuid.UUID(profile['connectionId'])) != profile['connectionId']
                    or profile['packageFamily'] != package_family):
                raise ValueError("The profile record does not belong to this trial package")
        native_access = fixture / 'LabAccessNative.accdb'
        extra = {}
        if args.msix_profile_mode == "msix-profile-seed":
            extra['password'] = servers['postgres']['password']
        if args.msix_profile_mode == "msix-profile-drivers":
            shutil.copyfile(fixture / 'LabAccess.accdb', native_access)
            extra.update(accessPath=str(native_access), oraclePort=servers['oracle']['port'],
                         oraclePassword=servers['oracle']['password'])
        profile_input = json.dumps({**profile, "port": servers['postgres']['port'], **extra}).encode('utf-8')
    request = {"project": project,
               "directory": str(fixture), "engines": engines, "servers": servers}
    if args.macro_lab_smoke:
        request["tray"] = True
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = {**os.environ, "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={port}"}
    node_test = Path(__file__).with_suffix(".mjs")
    with (output / "application.log").open("wb") as log:
        child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                 stdin=subprocess.PIPE, stdout=log, stderr=log, env=env)
        result = None
        try:
            if args.package_full_name:
                observed = package_full_name(child.pid)
                if observed != args.package_full_name:
                    raise RuntimeError("The running VeqSQL process has a different package identity")
                (output / "package-identity.json").write_text(json.dumps({
                    "packageFullName": observed, "pid": child.pid, "demoProject": project,
                }), encoding="utf-8")
            with child.stdin:
                child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
            deadline = time.monotonic() + 90
            while b"VEQSQL_DEMO_READY" not in (output / "application.log").read_bytes():
                if child.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError("VeqSQL did not start in the isolated demo profile")
                time.sleep(0.1)
            if args.macro_dialog_handoff:
                print("ISOLATED_MACRO_DIALOG_READY", flush=True)
                deadline = time.monotonic() + 240
                while not (output / "handoff-complete").exists() and child.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.25)
                if not (output / "handoff-complete").exists():
                    raise RuntimeError("Isolated file-dialog test did not complete")
                return 0
            memory_before = process_memory(child.pid) if args.macro_advanced_smoke else None
            result = subprocess.run([
                "node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                str(args.max_webview_mib or 0),
                args.msix_profile_mode or ("multi-comparison-checks" if args.multi_comparison_checks else "procedure-checks" if args.procedure_checks else "toolbar-layout-checks" if args.toolbar_layout_checks else "manual-screenshots" if args.manual_screenshots else "i18n-workspace-seed" if args.i18n_workspace_restart else "i18n-worker-budget" if args.i18n_worker_budget else "i18n-single-"+args.i18n_db_engine if args.i18n_db_engine else "i18n-budget-smoke" if args.i18n_budget_smoke else "i18n-layout-smoke" if args.i18n_layout_smoke else "i18n-comparison-smoke" if args.i18n_comparison_smoke else "i18n-param-smoke" if args.i18n_param_smoke else "i18n-sqlite-connect-smoke" if args.i18n_sqlite_connect_smoke else "i18n-db-type-smoke" if args.i18n_db_type_smoke else "i18n-review-limit-smoke" if args.i18n_review_limit_smoke else "i18n-startup-language-smoke" if args.i18n_startup_language_smoke else "i18n-federated-smoke" if args.i18n_federated_smoke else "i18n-write-warning-smoke" if args.i18n_write_warning_smoke else "i18n-tns-smoke" if args.i18n_tns_smoke else "i18n-export-smoke" if args.i18n_export_smoke else "i18n-db-smoke" if args.i18n_db_smoke else "i18n-access-smoke" if args.i18n_access_smoke else "i18n-smoke" if args.i18n_smoke else "site-screenshots" if args.site_screenshots else "write-policy" if args.write_policy_checks else
                    "macro-save-crash-seed" if args.macro_save_crash_restart else "macro-crash-seed" if args.macro_crash_restart else "macro-timeout-smoke" if args.macro_timeout_smoke else "macro-concurrent-failure" if args.macro_concurrent_failure else "macro-concurrent-smoke" if args.macro_concurrent_smoke else "macro-standard-smoke" if args.macro_standard_smoke else "macro-restore-seed" if args.macro_restore_smoke else "macro-connection-smoke" if args.macro_connection_smoke else "macro-advanced-smoke" if args.macro_advanced_smoke else "macro-lab-smoke" if args.macro_lab_smoke else "macro-execution-smoke" if args.macro_execution_smoke else "macro-editor-smoke" if args.macro_editor_smoke else "review-layout" if args.review_layout else
                    "review-limit-stress" if args.review_limit_stress else "review-limit" if args.review_limit_checks else ""),
                json.dumps(postgres_cli if args.review_limit_stress else []),
                str(child.pid),
                str(macro_profile or (Path(os.environ["APPDATA"]) / "jp.local.safesql" / "demo" / project if args.i18n_startup_language_smoke else '')),
            ], input=profile_input, timeout=1950 if os.environ.get('VEQSQL_TEST_VISUAL_DELAY_MS', '0') != '0' else 365 if args.review_limit_stress else 220 if args.macro_timeout_smoke else min(1950, 120 + args.rounds * 25))
            if args.i18n_export_smoke and result.returncode == 0:
                verifier = Path(__file__).resolve().parent / 'verify-i18n-export.py'
                subprocess.run([sys.executable, str(verifier), str(output)], check=True, timeout=30)
            if args.i18n_workspace_restart and result.returncode == 0:
                stop(child)
                with (output / "workspace-reopen.log").open("wb") as reopen_log:
                    child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                             stdin=subprocess.PIPE, stdout=reopen_log, stderr=reopen_log, env=env)
                    with child.stdin:
                        child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
                    deadline = time.monotonic() + 90
                    while b"VEQSQL_DEMO_READY" not in (output / "workspace-reopen.log").read_bytes():
                        if child.poll() is not None or time.monotonic() >= deadline:
                            raise RuntimeError("VeqSQL did not restart in the isolated demo profile")
                        time.sleep(0.1)
                    result = subprocess.run(["node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                                             str(args.max_webview_mib or 0), "i18n-workspace-reopen", "[]"], timeout=120)
            if credential_test_id and result.returncode == 0:
                class Credential(ctypes.Structure):
                    _fields_ = [("Flags",wintypes.DWORD),("Type",wintypes.DWORD),("TargetName",wintypes.LPWSTR),
                        ("Comment",wintypes.LPWSTR),("LastWritten",wintypes.FILETIME),("CredentialBlobSize",wintypes.DWORD),
                        ("CredentialBlob",ctypes.POINTER(ctypes.c_ubyte)),("Persist",wintypes.DWORD),
                        ("AttributeCount",wintypes.DWORD),("Attributes",ctypes.c_void_p),("TargetAlias",wintypes.LPWSTR),("UserName",wintypes.LPWSTR)]
                advapi=ctypes.WinDLL("advapi32",use_last_error=True)
                advapi.CredReadW.argtypes=(wintypes.LPCWSTR,wintypes.DWORD,wintypes.DWORD,ctypes.POINTER(ctypes.POINTER(Credential)))
                advapi.CredReadW.restype=wintypes.BOOL
                advapi.CredFree.argtypes=(ctypes.c_void_p,)
                credential=ctypes.POINTER(Credential)()
                if not advapi.CredReadW(credential_test_id+".safesql",1,0,ctypes.byref(credential)):
                    raise RuntimeError("The isolated test credential was not stored")
                try:
                    blob=ctypes.string_at(credential.contents.CredentialBlob,credential.contents.CredentialBlobSize)
                    if blob != "VeqSQL-Test-Password-After".encode("utf-16-le"):
                        raise RuntimeError("The isolated test credential was not updated")
                finally:
                    advapi.CredFree(credential)
                # Search only this dedicated profile and fixture, never the
                # user's normal configuration or credential store.
                checked=[macro_path, output / "application.log"] + [macro_profile / name for name in (
                    "connections.json", "macro-history.sqlite3", "macro-registry.sqlite3", "macro-queries.sqlite3", "sql-history.json", "workspace.db")]
                needles=[value.encode(encoding) for value in ("VeqSQL-Test-Password-Before","VeqSQL-Test-Password-After") for encoding in ("utf-8","utf-16-le")]
                scanned=0
                for path in checked:
                    if not path.is_file():
                        continue
                    data=path.read_bytes(); scanned+=1
                    if any(needle in data for needle in needles):
                        raise RuntimeError("A test credential appeared in an isolated profile or log")
                (output / "credential-leak-check.json").write_text(json.dumps({"checkedFiles":scanned,"leaked":False}),encoding="utf-8")
            if memory_before is not None:
                (output / "macro-process-memory.json").write_text(json.dumps({
                    "scope": "VeqSQL process only; WebView processes excluded; peak covers entire process lifetime",
                    "beforeAdvancedSmoke": memory_before, "afterAdvancedSmoke": process_memory(child.pid),
                }, indent=2), encoding="utf-8")
            if args.macro_lab_smoke and os.environ.get("VEQSQL_TEST_TASK_RESTART") == "1" and result.returncode == 0:
                child.wait(timeout=10)
                with (output / "macro-task-reopen.log").open("wb") as reopen_log:
                    child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                             stdin=subprocess.PIPE, stdout=reopen_log, stderr=reopen_log, env=env)
                    with child.stdin:
                        child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
                    deadline = time.monotonic() + 90
                    while b"VEQSQL_DEMO_READY" not in (output / "macro-task-reopen.log").read_bytes():
                        if child.poll() is not None or time.monotonic() >= deadline:
                            raise RuntimeError("VeqSQL did not restart for scheduled task verification")
                        time.sleep(0.1)
                    result = subprocess.run(["node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                        str(args.max_webview_mib or 0), "macro-task-reopen", "[]", str(child.pid), str(macro_profile)], timeout=150)
            if (args.macro_crash_restart or args.macro_save_crash_restart) and result.returncode == 0:
                if not (output / "macro-crash-ready").is_file() or child.poll() is not None:
                    raise RuntimeError("The isolated macro was not running when termination was requested")
                # Terminate only the exact child launched above, after the UI has
                # observed the long query. This intentionally tests process loss.
                child.kill()
                child.wait(timeout=10)
                if saved_read_lock is not None:
                    saved_read_lock.rollback()
                    saved_read_lock.close()
                    saved_read_lock=None
                with (output / "macro-crash-reopen.log").open("wb") as reopen_log:
                    child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                             stdin=subprocess.PIPE, stdout=reopen_log, stderr=reopen_log, env=env)
                    with child.stdin:
                        child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
                    deadline = time.monotonic() + 90
                    while b"VEQSQL_DEMO_READY" not in (output / "macro-crash-reopen.log").read_bytes():
                        if child.poll() is not None or time.monotonic() >= deadline:
                            raise RuntimeError("VeqSQL did not restart after isolated termination")
                        time.sleep(0.1)
                    result = subprocess.run(["node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                        str(args.max_webview_mib or 0), "macro-save-crash-reopen" if args.macro_save_crash_restart else "macro-crash-reopen", "[]"], timeout=120)
            if args.macro_emergency_restart and result.returncode == 0:
                stop(child)
                with (output / "macro-emergency-reopen.log").open("wb") as reopen_log:
                    child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                             stdin=subprocess.PIPE, stdout=reopen_log, stderr=reopen_log, env=env)
                    with child.stdin:
                        child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
                    deadline = time.monotonic() + 90
                    while b"VEQSQL_DEMO_READY" not in (output / "macro-emergency-reopen.log").read_bytes():
                        if child.poll() is not None or time.monotonic() >= deadline:
                            raise RuntimeError("VeqSQL did not restart for emergency history verification")
                        time.sleep(0.1)
                    result = subprocess.run(["node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                        str(args.max_webview_mib or 0), "macro-emergency-reopen", "[]"], timeout=120)
            if args.macro_restore_smoke and result.returncode == 0:
                stop(child)
                for stage in ("macro-restore-reopen", "macro-restore-changed"):
                    if stage == "macro-restore-changed":
                        original = macro_path.read_bytes()
                        (fixture / "MacroSmoke.original.vqm").write_bytes(original)
                        macro_path.write_bytes(original + b"\n")
                    with (output / (stage + ".log")).open("wb") as reopen_log:
                        child = subprocess.Popen([str(app), "--veqsql-connect-demo-v1"], cwd=app.parent,
                                                 stdin=subprocess.PIPE, stdout=reopen_log, stderr=reopen_log, env=env)
                        with child.stdin:
                            child.stdin.write(json.dumps(request, ensure_ascii=False).encode("utf-8"))
                        deadline = time.monotonic() + 90
                        while b"VEQSQL_DEMO_READY" not in (output / (stage + ".log")).read_bytes():
                            if child.poll() is not None or time.monotonic() >= deadline:
                                raise RuntimeError("VeqSQL did not restart in the isolated demo profile")
                            time.sleep(0.1)
                        result = subprocess.run(["node", str(node_test), str(port), str(output), str(rows), str(args.rounds),
                            str(args.max_webview_mib or 0), stage, "[]"], timeout=120)
                        stop(child)
                        if result.returncode != 0:
                            break
        finally:
            stop(child)
            if saved_read_lock is not None:
                saved_read_lock.rollback()
                saved_read_lock.close()
            if macro_profile is not None:
                # Only the credential scoped to this newly created random demo
                # profile is removed. No existing credential is enumerated.
                resolved = str(macro_profile.resolve())
                canonical = ("\\\\?\\UNC\\" + resolved[2:]) if resolved.startswith("\\\\") else ("\\\\?\\" + resolved)
                registry = canonical + "\\macro-registry.sqlite3"
                account = "approval-key-v1-" + hashlib.sha256(registry.encode("utf-8")).hexdigest()
                target = account + ".veqsql-macro-approval"
                advapi = ctypes.WinDLL("advapi32", use_last_error=True)
                advapi.CredDeleteW.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD)
                advapi.CredDeleteW.restype = wintypes.BOOL
                if credential_test_id:
                    removed_connection=bool(advapi.CredDeleteW(credential_test_id+".safesql",1,0))
                    connection_error=0 if removed_connection else ctypes.get_last_error()
                    (output / "connection-credential-cleanup.json").write_text(json.dumps({"removed":removed_connection,"error":connection_error}),encoding="utf-8")
                    if not removed_connection and connection_error != 1168:
                        raise RuntimeError("Could not remove the isolated connection credential")
                removed = bool(advapi.CredDeleteW(target, 1, 0))
                error = 0 if removed else ctypes.get_last_error()
                (output / "credential-cleanup.json").write_text(json.dumps({"removed":removed,"error":error}), encoding="utf-8")
                if not removed and (error != 1168 or (result is not None and result.returncode == 0 and not args.macro_restore_smoke)):
                    raise RuntimeError("Could not remove the isolated demo credential")
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
