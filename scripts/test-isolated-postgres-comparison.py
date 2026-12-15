"""Run the existing comparison smoke only against its dedicated loopback PostgreSQL cluster."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
psql = Path(r'C:\Program Files\PostgreSQL\15\bin\psql.exe')
result = subprocess.run([str(psql), '-h', '127.0.0.1', '-p', '25493', '-U', 'veqsql_test', '-d', 'postgres', '-Atc', 'SHOW data_directory'], check=True, capture_output=True, text=True)
if Path(result.stdout.strip()).resolve() != Path(r'C:\VeqSQL-safety-pg-20261130\data').resolve():
    raise SystemExit('Refusing a PostgreSQL server outside the dedicated test cluster')
module_path = root / 'scripts' / 'test-desktop-windows.py'
spec = importlib.util.spec_from_file_location('isolated_desktop_test', module_path)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
# This is a fixed-format dummy required by the demo-profile validator; the local
# dedicated cluster uses trust authentication and the string is not a credential.
module.lab_request = lambda source, fixture, procedure_checks=False: (['postgres'], {'postgres': {'port': 25493, 'password': 'VeqLab8_' + '0' * 32 + 'x'}}, 1000, [])
os.environ['VEQSQL_COMPARISON_ENGINE'] = 'LabPostgreSQL'
sys.argv.extend(['--lab', r'C:\VeqSQL-safety-pg-20261130', '--multi-comparison-checks'])
raise SystemExit(module.main())
