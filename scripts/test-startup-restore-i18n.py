"""Exercise a corrupt restore in a disposable Windows demo profile."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import sys
import tempfile
import time

if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8')
app = Path(sys.argv[1]).resolve(strict=True)
language = sys.argv[2] if len(sys.argv) > 2 else 'en'
if language not in ('ja', 'en', 'zh-CN', 'ko', 'es', 'de', 'fr', 'ar', 'pt-BR', 'hi'):
    raise SystemExit('Unsupported test language')
catalog = json.loads((Path(__file__).resolve().parents[1] / 'ui' / 'locales' / (language + '.json')).read_text(encoding='utf-8'))
expected = catalog['legacy_c9ee14ca93ab']
project = 'veqsql-lab-' + secrets.token_hex(6)
profile = Path(os.environ['APPDATA']) / 'jp.local.safesql' / 'demo' / project
profile.mkdir(parents=True)
(profile / 'startup-language').write_text(language, encoding='utf-8')
(profile / 'restore-pending.veqbackup').write_bytes(b'intentionally invalid isolated test')
fixture = Path(tempfile.mkdtemp(prefix='veqsql-restore-i18n-'))
sqlite3.connect(fixture / 'LabSQLite.sqlite').close()
request = {'project':project, 'directory':str(fixture), 'engines':['sqlite'], 'servers':{}}
child = subprocess.Popen([str(app), '--veqsql-connect-demo-v1'], stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=app.parent)
child.stdin.write(json.dumps(request).encode()); child.stdin.close()
user32 = ctypes.windll.user32
callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.GetWindowTextLengthW.argtypes = [wintypes.HWND]
user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.EnumWindows.argtypes = [callback, wintypes.LPARAM]
user32.EnumChildWindows.argtypes = [wintypes.HWND, callback, wintypes.LPARAM]

def text(hwnd):
    size = user32.GetWindowTextLengthW(hwnd)
    buffer = ctypes.create_unicode_buffer(size + 1)
    user32.GetWindowTextW(hwnd, buffer, len(buffer))
    return buffer.value

def matching_dialogs():
    result = []
    @callback
    def visit(hwnd, _):
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value == child.pid and user32.IsWindowVisible(hwnd):
            children = []
            @callback
            def visit_child(item, _):
                value = text(item)
                if value:
                    children.append(value)
                return True
            user32.EnumChildWindows(hwnd, visit_child, 0)
            result.append({'hwnd':int(hwnd), 'title':text(hwnd), 'children':children})
        return True
    user32.EnumWindows(visit, 0)
    return result


def accessible_names(hwnd):
    # TaskDialog text can be a UI Automation element without a Win32 window.
    command = r'''
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName UIAutomationClient
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE))
$items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
@($items | ForEach-Object { $_.Current.Name } | Where-Object { $_ }) | ConvertTo-Json -Compress
'''.replace('HANDLE', str(hwnd))
    result = subprocess.run(['powershell.exe', '-NoProfile', '-Command', command],
                            capture_output=True, timeout=10, check=True)
    return json.loads(result.stdout.decode('utf-8-sig'))

try:
    deadline = time.monotonic() + 12
    observed = []
    while time.monotonic() < deadline and child.poll() is None:
        observed = matching_dialogs()
        if any(item['title'] == 'VeqSQL' and 'OK' in item['children'] for item in observed):
            break
        time.sleep(.1)
    assert any(item['title'] == 'VeqSQL' and 'OK' in item['children'] for item in observed), 'Startup dialog was not observed'
    dialog = next(item for item in observed if item['title'] == 'VeqSQL' and 'OK' in item['children'])
    names = accessible_names(dialog['hwnd'])
    print(json.dumps({'language':language, 'dialogs':observed, 'accessible':names, 'running':child.poll() is None}, ensure_ascii=False))
    assert expected in names, f'{language}: expected localized restore error was not displayed'
    time.sleep(1)
    assert child.poll() is None, 'The process exited before the dialog was acknowledged'
    assert (profile / 'restore-pending.veqbackup').read_bytes() == b'intentionally invalid isolated test'
    if os.environ.get('VEQSQL_TEST_HOLD_DIALOG') == '1':
        time.sleep(45)
    else:
        user32.PostMessageW(wintypes.HWND(dialog['hwnd']), 0x0010, 0, 0)  # WM_CLOSE
        child.wait(timeout=10)
        assert child.returncode != 0, 'Failed restore must exit unsuccessfully'
finally:
    if child.poll() is None:
        child.terminate()
        child.wait(timeout=10)
