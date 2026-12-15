"""Run procedure core integration tests against the isolated loopback lab only."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

root=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('lab',root/'docs/acceptance/windows-db-lab/lab.py')
lab=importlib.util.module_from_spec(spec); spec.loader.exec_module(lab)
directory=Path(sys.argv[1]).resolve(strict=True)
manifest=json.loads((directory/'manifest.json').read_text(encoding='utf-8'))
if not (directory/'setup-complete').is_file() or not manifest['project'].startswith('veqsql-lab-'):
    raise SystemExit('A completed dedicated lab is required')
docker=lab.docker_local(); compose=lab.compose_args(docker,directory,manifest)
report_name=sys.argv[2] if len(sys.argv)>2 else 'procedure-results'
if Path(report_name).name != report_name: raise SystemExit('report name must be a single directory name')
report=directory/report_name; report.mkdir(exist_ok=False)
failed=False
for engine in ('postgres','mysql','mariadb','sqlserver','oracle','oracle_odbc'):
    if engine == 'oracle_odbc' and not os.environ.get('VEQSQL_PROC_ENGINE_FILTER'):
        continue
    if os.environ.get('VEQSQL_PROC_ENGINE_FILTER') and engine not in os.environ['VEQSQL_PROC_ENGINE_FILTER'].split(','):
        continue
    settings=manifest['servers']['oracle' if engine=='oracle_odbc' else engine]
    if settings['port'] not in range(27430,27435): raise SystemExit('unexpected port')
    password=lab.container_password(docker,compose,'oracle' if engine=='oracle_odbc' else engine)
    env={**os.environ,'VEQSQL_PROC_ENGINE':engine,'VEQSQL_PROC_PORT':str(settings['port']),
         'VEQSQL_PROC_PASSWORD':password,'CARGO_TARGET_DIR':str(Path(os.environ['LOCALAPPDATA'])/'VeqSQL-target'),
         'VEQSQL_PROC_DIRECT_ROOT':str(root/'src-tauri'/'direct-db')}
    if engine == 'oracle_odbc':
        env['VEQSQL_PROC_ODBC_WORKER']=os.environ.get('VEQSQL_PROC_ODBC_WORKER',str(directory/'VeqSqlOdbcWorker.exe'))
        env['PATH']=str(Path(r'D:\SafeSQL-oracle-client-20261120\instantclient_23_26'))+os.pathsep+env.get('PATH','')
    if os.environ.get('VEQSQL_PROC_TAURI') == '1':
        command=['cargo','test','--locked','--offline','--manifest-path','src-tauri/Cargo.toml']
    else:
        command=['cargo','test','-p','safesql-core','--features','sqlite,postgres,mysql,mssql,direct-worker,odbc',
                 '--test','procedure_lab']
    if os.environ.get('VEQSQL_PROC_TEST_FILTER'):
        command.append(os.environ['VEQSQL_PROC_TEST_FILTER'])
    command += ['--','--ignored','--test-threads=1']
    if os.environ.get('VEQSQL_PROC_SKIP_TEST'):
        command += ['--skip', os.environ['VEQSQL_PROC_SKIP_TEST']]
    print(f'RUN {engine}',flush=True)
    result=subprocess.run(command,cwd=root,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=300)
    output=result.stdout.decode('utf-8',errors='replace').replace(password,'[redacted]')
    (report/f'{engine}.log').write_text(output,encoding='utf-8')
    print(f'{engine}: exit {result.returncode}; report {report / (engine+".log")}',flush=True)
    failed |= result.returncode != 0
if failed: sys.exit(1)
