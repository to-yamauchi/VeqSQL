"""Run comparison automation against the dedicated local MySQL test cluster only."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
mysql = Path(os.environ['APPDATA']) / 'Local/lightning-services/mysql-8.4.0+2/bin/win64/bin/mysql.exe'
result = subprocess.run([str(mysql), '--no-defaults', '--protocol=TCP', '--host=127.0.0.1', '--port=25494', '--user=root', '--batch', '--skip-column-names', '-e', 'SELECT @@datadir'], check=True, capture_output=True, text=True)
actual = result.stdout.strip().replace('\\\\', '/').rstrip('/').lower()
if actual != 'c:/veqsql-safety-mysql-20261130/data':
    raise SystemExit('Refusing a MySQL server outside the dedicated test cluster')
module_path = root / 'scripts' / 'test-desktop-windows.py'
spec = importlib.util.spec_from_file_location('isolated_mysql_desktop_test', module_path)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
# The password is for the isolated throwaway local test account only.
module.lab_request = lambda source, fixture, procedure_checks=False: (['mysql'], {'mysql': {'port': 25494, 'password': 'VeqLab8_' + '0' * 32 + 'x'}}, 1000, [])
os.environ['VEQSQL_COMPARISON_ENGINE'] = 'LabMySQL'
sys.argv.extend(['--lab', r'C:\VeqSQL-safety-mysql-20261130', '--multi-comparison-checks'])
raise SystemExit(module.main())
