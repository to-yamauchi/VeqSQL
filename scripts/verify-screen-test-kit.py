"""Read-only native-client checks of the newly generated customer SELECTs."""
from pathlib import Path
import importlib.util
import json
import sqlite3
import sys

root=Path(__file__).resolve().parent
if not (root/'00_環境構築'/'lab.py').exists():
    root=Path(__file__).resolve().parents[1]/'リリース'/'画面試験用'
spec=importlib.util.spec_from_file_location('screen_lab', root/'00_環境構築'/'lab.py')
lab=importlib.util.module_from_spec(spec); spec.loader.exec_module(lab)
directory=root/'01_DBデータ'
manifest=json.loads((directory/'manifest.json').read_text(encoding='utf-8'))
if not (directory/'setup-complete').is_file(): raise RuntimeError('構築未完了')
compose=lab.compose_args(lab.docker_local(),directory,manifest)
engines={'PostgreSQL':'postgres','MySQL':'mysql','MariaDB':'mariadb','SQLServer':'sqlserver','Oracle':'oracle'}
passed=0; errors=[]
for db,engine in engines.items():
    for path in sorted((root/'02_DB別SQL'/db/'顧客管理').glob('*.sql')):
        sql=path.read_text(encoding='utf-8')
        if engine=='oracle': sql='WHENEVER SQLERROR EXIT FAILURE\nALTER SESSION SET CONTAINER=FREEPDB1;\nALTER SESSION SET CURRENT_SCHEMA=VEQSQL_LAB;\n'+sql+'\nEXIT\n'
        if engine=='sqlserver': sql='USE veqsql_lab;\nGO\n'+sql+'\nGO\n'
        result=lab.call(lab.server_client(compose,engine),content=sql,timeout=120)
        if result.returncode:
            errors.append((db,path.name,result.stderr.decode('utf-8','replace')[-800:],result.stdout.decode('utf-8','replace')[-800:]))
            print('FAIL',db,path.name)
        else:
            passed+=1; print('PASS',db,path.name)
sqlite_path=directory/'LabSQLite.sqlite'
if not sqlite_path.is_file(): raise RuntimeError('SQLite fixture missing')
with sqlite3.connect(str(sqlite_path)) as db:
    db.execute('PRAGMA query_only=ON')
    for path in sorted((root/'02_DB別SQL'/'SQLite'/'顧客管理').glob('*.sql')):
        try:
            rows=db.execute(path.read_text(encoding='utf-8')).fetchall()
            if not rows and not path.name.startswith('02_'): raise ValueError('結果が0行')
            passed+=1; print('PASS SQLite',path.name)
        except Exception as error:
            errors.append(('SQLite',path.name,str(error),'')); print('FAIL SQLite',path.name)
print(f'{passed} passed; {len(errors)} failed. Access, joins, write, errors, procedures and GUI not covered.')
for item in errors: print('DETAIL',*item)
sys.exit(bool(errors))
