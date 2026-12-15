"""Create only procedure fixtures in an existing, isolated VeqSQL DB lab."""
import importlib.util
import json
import sys
from pathlib import Path

lab_path = Path(__file__).resolve().parents[1] / 'docs/acceptance/windows-db-lab/lab.py'
spec = importlib.util.spec_from_file_location('lab', lab_path)
lab = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lab)
directory = Path(sys.argv[1]).resolve(strict=True)
manifest = json.loads((directory / 'manifest.json').read_text(encoding='utf-8'))
if not (directory / 'setup-complete').is_file() or not manifest['project'].startswith('veqsql-lab-'):
    raise SystemExit('A completed dedicated lab is required')
docker = lab.docker_local()
compose = lab.compose_args(docker, directory, manifest)
scripts = {
    'postgres': '''DROP PROCEDURE IF EXISTS vqs_proc_update(integer); DROP PROCEDURE IF EXISTS vqs_proc_result(integer); DROP PROCEDURE IF EXISTS vqs_proc_error(); DROP PROCEDURE IF EXISTS vqs_proc_slow();
CREATE PROCEDURE vqs_proc_update(IN p integer) LANGUAGE plpgsql AS $$ BEGIN UPDATE vqs_change SET amount_cents=amount_cents+p WHERE order_id=101; END $$;
CREATE PROCEDURE vqs_proc_result(IN p integer, OUT answer integer) LANGUAGE plpgsql AS $$ BEGIN answer:=p+1; END $$;
CREATE PROCEDURE vqs_proc_error() LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'vqs intentional error'; END $$;
CREATE PROCEDURE vqs_proc_slow() LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(30); END $$;
''',
    'mysql': '''CREATE PROCEDURE vqs_proc_update(IN p INT) UPDATE vqs_change SET amount_cents=amount_cents+p WHERE order_id=101;
CREATE PROCEDURE vqs_proc_result(IN p INT) BEGIN SELECT p AS value_one; SELECT p+1 AS value_two; END;
CREATE PROCEDURE vqs_proc_empty(IN p INT) BEGIN SELECT p AS empty_value WHERE 1=0; SELECT p+1 AS value_two; END;
CREATE PROCEDURE vqs_proc_commit() BEGIN UPDATE vqs_change SET amount_cents=amount_cents+10 WHERE order_id=101; COMMIT; END;
CREATE PROCEDURE vqs_proc_error() SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='vqs intentional error';
CREATE PROCEDURE vqs_proc_slow() DO SLEEP(30);
''',
    'mariadb': '''CREATE PROCEDURE vqs_proc_update(IN p INT) UPDATE vqs_change SET amount_cents=amount_cents+p WHERE order_id=101;
CREATE PROCEDURE vqs_proc_result(IN p INT) BEGIN SELECT p AS value_one; SELECT p+1 AS value_two; END;
CREATE PROCEDURE vqs_proc_empty(IN p INT) BEGIN SELECT p AS empty_value WHERE 1=0; SELECT p+1 AS value_two; END;
CREATE PROCEDURE vqs_proc_commit() BEGIN UPDATE vqs_change SET amount_cents=amount_cents+10 WHERE order_id=101; COMMIT; END;
CREATE PROCEDURE vqs_proc_error() SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='vqs intentional error';
CREATE PROCEDURE vqs_proc_slow() DO SLEEP(30);
''',
    'sqlserver': '''USE veqsql_lab;
GO
DROP PROCEDURE IF EXISTS vqs_proc_update, vqs_proc_result, vqs_proc_empty, vqs_proc_commit, vqs_proc_error, vqs_proc_slow;
GO
CREATE PROCEDURE vqs_proc_update @p INT AS UPDATE vqs_change SET amount_cents=amount_cents+@p WHERE order_id=101;
GO
CREATE PROCEDURE vqs_proc_result @p INT AS BEGIN SELECT @p AS value_one; SELECT @p+1 AS value_two; END;
GO
CREATE PROCEDURE vqs_proc_empty @p INT AS BEGIN SELECT @p AS empty_value WHERE 1=0; SELECT @p+1 AS value_two; END;
GO
CREATE PROCEDURE vqs_proc_commit AS BEGIN UPDATE vqs_change SET amount_cents=amount_cents+10 WHERE order_id=101; COMMIT TRANSACTION; END;
GO
CREATE PROCEDURE vqs_proc_error AS THROW 50001, 'vqs intentional error', 1;
GO
CREATE PROCEDURE vqs_proc_slow AS WAITFOR DELAY '00:00:30';
GO
''',
}
for engine, sql in scripts.items():
    if engine not in manifest['servers']:
        continue
    if engine in ('mysql', 'mariadb'):
        sql = 'DROP PROCEDURE IF EXISTS vqs_proc_update; DROP PROCEDURE IF EXISTS vqs_proc_result; DROP PROCEDURE IF EXISTS vqs_proc_empty; DROP PROCEDURE IF EXISTS vqs_proc_commit; DROP PROCEDURE IF EXISTS vqs_proc_error; DROP PROCEDURE IF EXISTS vqs_proc_slow;\nDELIMITER //\n' + sql.replace(';\n', '//\n') + 'DELIMITER ;\n'
    result = lab.call(lab.server_client(compose, engine), content=sql, timeout=60)
    if result.returncode:
        print(f'FAIL {engine}: fixture creation failed: '+result.stderr.decode('utf-8',errors='replace')[-1200:], file=sys.stderr)
        sys.exit(1)
    print(f'PASS {engine}: isolated procedure fixtures created')

if 'oracle' in manifest['servers']:
    sql='''WHENEVER SQLERROR EXIT FAILURE
ALTER SESSION SET CONTAINER=FREEPDB1;
GRANT CREATE PROCEDURE TO VEQSQL_LAB;
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_update(p IN NUMBER) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+p WHERE order_id=101; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_result(p IN NUMBER, answer OUT NUMBER) AS BEGIN answer:=p+1; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_out_types(p IN NUMBER, amount OUT NUMBER, label OUT VARCHAR2, missing OUT VARCHAR2) AS BEGIN amount:=p+0.5; label:='sample'; missing:=NULL; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_inout(p IN OUT NUMBER) AS BEGIN p:=p+1; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_cursor(p IN NUMBER, result OUT SYS_REFCURSOR) AS BEGIN OPEN result FOR SELECT p AS value_one, 'sample' AS label FROM DUAL UNION ALL SELECT p+1, 'second' FROM DUAL; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_nullcursor(result OUT SYS_REFCURSOR) AS BEGIN result:=NULL; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_mixcursor(result OUT SYS_REFCURSOR, n OUT NUMBER) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; OPEN result FOR SELECT 1 AS v FROM DUAL; n:=1; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB."Veq.Mixed"(p IN NUMBER, answer OUT NUMBER) AS BEGIN answer:=p+2; END;
/
CREATE OR REPLACE PACKAGE VEQSQL_LAB.vqs_overload_in AS PROCEDURE p(a IN NUMBER); PROCEDURE p(a IN VARCHAR2); END;
/
CREATE OR REPLACE PACKAGE BODY VEQSQL_LAB.vqs_overload_in AS PROCEDURE p(a IN NUMBER) AS BEGIN NULL; END; PROCEDURE p(a IN VARCHAR2) AS BEGIN NULL; END; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_commit AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+10 WHERE order_id=101; COMMIT; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_clob(p OUT CLOB) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; p:='not safe'; END;
/
CREATE OR REPLACE PACKAGE VEQSQL_LAB.vqs_overload AS PROCEDURE p(a IN NUMBER,b OUT NUMBER); PROCEDURE p(a IN VARCHAR2,b OUT NUMBER); END;
/
CREATE OR REPLACE PACKAGE BODY VEQSQL_LAB.vqs_overload AS PROCEDURE p(a IN NUMBER,b OUT NUMBER) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; b:=a; END; PROCEDURE p(a IN VARCHAR2,b OUT NUMBER) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; b:=1; END; END;
/
CREATE OR REPLACE PACKAGE VEQSQL_LAB.vqs_default_overload AS PROCEDURE p(a IN NUMBER,b OUT NUMBER); PROCEDURE p(a IN VARCHAR2,b OUT VARCHAR2,c IN NUMBER DEFAULT 1); END;
/
CREATE OR REPLACE PACKAGE BODY VEQSQL_LAB.vqs_default_overload AS PROCEDURE p(a IN NUMBER,b OUT NUMBER) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; b:=a; END; PROCEDURE p(a IN VARCHAR2,b OUT VARCHAR2,c IN NUMBER DEFAULT 1) AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+1000 WHERE order_id=101; b:=a; END; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_error AS BEGIN RAISE_APPLICATION_ERROR(-20001,'vqs intentional error'); END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_slow AS t NUMBER; BEGIN t:=DBMS_UTILITY.GET_TIME; WHILE DBMS_UTILITY.GET_TIME-t < 3000 LOOP NULL; END LOOP; END;
/
CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_slow_write AS t NUMBER; BEGIN t:=DBMS_UTILITY.GET_TIME; WHILE DBMS_UTILITY.GET_TIME-t < 300 LOOP NULL; END LOOP; UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+10 WHERE order_id=101; END;
/
EXIT
'''
    result=lab.call(lab.server_client(compose,'oracle'),content=sql,timeout=60)
    if result.returncode:
        print('FAIL oracle: procedure fixture creation failed',file=sys.stderr);sys.exit(1)
    print('PASS oracle: isolated procedure fixtures created')
