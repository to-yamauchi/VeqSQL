"""Test procedure examples using an isolated, specifically named test routine."""
from pathlib import Path
import importlib.util
import json
import sys

root=Path(__file__).resolve().parents[1]/'リリース'/'画面試験用'
spec=importlib.util.spec_from_file_location('screen_lab',root/'00_環境構築'/'lab.py')
lab=importlib.util.module_from_spec(spec); spec.loader.exec_module(lab)
directory=root/'01_DBデータ'; manifest=json.loads((directory/'manifest.json').read_text(encoding='utf-8'))
if not (directory/'setup-complete').is_file() or manifest['project']!='veqsql-lab-a813b2e61c6f': raise RuntimeError('専用Labの識別子が一致しません')
compose=lab.compose_args(lab.docker_local(),directory,manifest)
fail=[]
for db,engine in {'PostgreSQL':'postgres','MySQL':'mysql','MariaDB':'mariadb','SQLServer':'sqlserver','Oracle':'oracle'}.items():
    folder=root/'04_特殊SQL'/'プロシージャ'/db
    create='\n'.join(x for x in (folder/'01_作成.sql').read_text(encoding='utf-8').splitlines() if not x.startswith('--')).replace('veqsql_demo_adjust','veqsql_qa_check')
    call='EXEC veqsql_qa_check 10;' if engine=='sqlserver' else 'CALL veqsql_qa_check(10);'
    setup={'postgres':'','mysql':'','mariadb':'','sqlserver':'USE veqsql_lab;\nGO\n','oracle':'WHENEVER SQLERROR EXIT FAILURE\nSET PAGESIZE 0 HEADING OFF FEEDBACK OFF\nALTER SESSION SET CONTAINER=FREEPDB1;\nALTER SESSION SET CURRENT_SCHEMA=VEQSQL_LAB;\n'}[engine]
    batch='\n/\n' if engine=='oracle' else '\nGO\n' if engine=='sqlserver' else '\n'
    begin={'postgres':'BEGIN;','mysql':'START TRANSACTION;','mariadb':'START TRANSACTION;','sqlserver':'BEGIN TRANSACTION;','oracle':''}[engine]
    select='SELECT amount_cents FROM vqs_change WHERE order_id=101;\n'
    drop='DROP PROCEDURE veqsql_qa_check;\n'
    script=setup+create+batch+begin+'\n'+select+call+'\n'+select+'ROLLBACK;\n'+select+drop+('GO\n' if engine=='sqlserver' else 'EXIT\n' if engine=='oracle' else '')
    result=lab.call(lab.server_client(compose,engine),content=script,timeout=90)
    lines=[line.strip() for line in result.stdout.decode('utf-8','replace').splitlines()]
    if result.returncode or [line for line in lines if line in ('1200','1210')]!=['1200','1210','1200']:
        fail.append(db); print('FAIL',db,result.stderr.decode('utf-8','replace')[-500:],lines[-12:])
    else: print('PASS',db,'procedure update and rollback')
sys.exit(bool(fail))
