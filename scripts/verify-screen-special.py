"""Test MERGE/UPSERT examples against the dedicated lab, rolling back."""
from pathlib import Path
from contextlib import closing
import importlib.util
import json
import shutil
import sqlite3
import tempfile
import sys

root=Path(__file__).resolve().parents[1]/'リリース'/'画面試験用'
spec=importlib.util.spec_from_file_location('screen_lab',root/'00_環境構築'/'lab.py')
lab=importlib.util.module_from_spec(spec); spec.loader.exec_module(lab)
directory=root/'01_DBデータ'; manifest=json.loads((directory/'manifest.json').read_text(encoding='utf-8'))
if not (directory/'setup-complete').is_file() or manifest['project']!='veqsql-lab-a813b2e61c6f':
    raise RuntimeError('専用Labの識別子が一致しません')
compose=lab.compose_args(lab.docker_local(),directory,manifest)
fail=[]
for db,engine in {'PostgreSQL':'postgres','MySQL':'mysql','MariaDB':'mariadb','SQLServer':'sqlserver','Oracle':'oracle'}.items():
    path=root/'04_特殊SQL'/'MERGE_UPSERT'/db/'01_更新または追加.sql'
    sql=path.read_text(encoding='utf-8')
    before="SELECT amount_cents FROM vqs_change WHERE order_id=101;\n"
    head={'postgres':'BEGIN;\n','mysql':'START TRANSACTION;\n','mariadb':'START TRANSACTION;\n','sqlserver':'USE veqsql_lab;\nGO\nSET NOCOUNT ON; BEGIN TRANSACTION;\n','oracle':'WHENEVER SQLERROR EXIT FAILURE\nSET PAGESIZE 0 HEADING OFF FEEDBACK OFF\nALTER SESSION SET CONTAINER=FREEPDB1;\nALTER SESSION SET CURRENT_SCHEMA=VEQSQL_LAB;\n'}[engine]
    tail='\nROLLBACK;\n'+before+('GO\n' if engine=='sqlserver' else 'EXIT\n' if engine=='oracle' else '')
    result=lab.call(lab.server_client(compose,engine),content=head+before+sql+'\n'+before+tail,timeout=60)
    lines=[line.strip() for line in result.stdout.decode('utf-8','replace').splitlines()]
    if result.returncode or [line for line in lines if line in ('1200','1350')]!=['1200','1350','1200']:
        fail.append(db); print('FAIL',db,result.stderr.decode('utf-8','replace')[-500:],lines[-12:])
    else: print('PASS',db,'MERGE/UPSERT and rollback')
with tempfile.TemporaryDirectory(prefix='veqsql-screen-sqlite-') as tmp:
    target=Path(tmp)/'fixture.sqlite'; shutil.copyfile(directory/'LabSQLite.sqlite',target)
    with closing(sqlite3.connect(target)) as db:
        before=db.execute('SELECT amount_cents FROM vqs_change WHERE order_id=101').fetchone()[0]
        sql='\n'.join(line for line in (root/'04_特殊SQL'/'MERGE_UPSERT'/'SQLite'/'01_更新または追加.sql').read_text(encoding='utf-8').splitlines() if not line.lstrip().startswith('--'))
        db.execute('BEGIN'); db.execute(sql)
        after=db.execute('SELECT amount_cents FROM vqs_change WHERE order_id=101').fetchone()[0]
        db.rollback(); restored=db.execute('SELECT amount_cents FROM vqs_change WHERE order_id=101').fetchone()[0]
        if (before,after,restored)!=(1200,1350,1200): fail.append('SQLite')
        else: print('PASS SQLite UPSERT and rollback')
sys.exit(bool(fail))
