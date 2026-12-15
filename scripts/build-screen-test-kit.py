"""Organize isolated screen-test SQL and create guided manual runners."""
from pathlib import Path
from itertools import combinations
import json
import re
import shutil

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'リリース' / '画面試験用'
SRC = ROOT / 'docs' / 'acceptance' / 'windows-db-lab' / 'sql'
DBS = ['SQLite', 'Access', 'PostgreSQL', 'MySQL', 'MariaDB', 'SQLServer', 'Oracle']

def put(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding='utf-8', newline='\n')

def copy(source, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, dest)

common = ['01-inventory.sql','02-joins-and-aggregation.sql','03-left-join-and-composite-key.sql',
          '04-data-types.sql','05-result-volume.sql','06-wide-result.sql','07-explain.sql',
          '10-compare-before-after.sql','11-update-insert-delete.sql','12-committed-state.sql',
          '13-reset-after-commit.sql','14-params-inline.sql','15-params-dialog.sql','22-after-stop.sql']
for db in DBS:
    folder = OUT / '02_DB別SQL' / db
    for name in common:
        if db == 'Access' and name == '07-explain.sql':
            continue
        copy(SRC / name, folder / '既存' / name)
    if db != 'Access':
        copy(SRC / '08-binary.sql', folder / '既存' / '08-binary.sql')
    sql = '''-- 対象: 専用Lab接続。顧客ごとの注文数・合計、注文のない顧客も含む。\nSELECT c.customer_id, c.customer_name, COUNT(o.order_id) AS order_count,\n       COALESCE(SUM(o.amount_cents), 0) AS total_cents\nFROM vqs_customer c LEFT JOIN vqs_order o ON o.customer_id = c.customer_id\nGROUP BY c.customer_id, c.customer_name ORDER BY c.customer_id;\n'''
    if db == 'Access':
        sql = sql.replace('COALESCE(SUM(o.amount_cents), 0)', 'IIF(COUNT(o.order_id)=0, 0, SUM(o.amount_cents))')
    put(folder / '顧客管理' / '01_顧客別注文件数と売上.sql', sql)
    put(folder / '顧客管理' / '02_注文が多い顧客.sql', '''-- 対象: 専用Lab接続。集計とHAVINGで注文数が平均より多い顧客を表示。\n-- 初期データは注文数が同じため0行。\nSELECT c.customer_id, c.customer_name, COUNT(o.order_id) AS order_count\nFROM vqs_customer c JOIN vqs_order o ON o.customer_id=c.customer_id\nGROUP BY c.customer_id, c.customer_name\nHAVING COUNT(o.order_id) > (SELECT COUNT(*) * 1.0 / COUNT(DISTINCT customer_id) FROM vqs_order)\nORDER BY c.customer_id;\n''') if db != 'Access' else None
    put(folder / '顧客管理' / '03_地域別売上.sql', '''-- 対象: 専用Lab接続。地域別の顧客数・注文数・売上を確認。\nSELECT c.region_code, COUNT(DISTINCT c.customer_id) AS customers,\n       COUNT(o.order_id) AS orders, SUM(o.amount_cents) AS total_cents\nFROM vqs_customer c JOIN vqs_order o ON o.customer_id=c.customer_id\nGROUP BY c.region_code ORDER BY c.region_code;\n''') if db != 'Access' else None
    put(folder / 'エラー' / '01_存在しない表.sql', '-- 期待: 存在しない表のエラー。データは変更しない。エラー後は接続状態を確認し、必要なら再接続。\nSELECT * FROM veqsql_intentionally_missing_table;\n')
    put(folder / 'エラー' / '02_存在しない列.sql', '-- 期待: 存在しない列のエラー。データは変更しない。エラー後は接続状態を確認し、必要なら再接続。\nSELECT veqsql_intentionally_missing_column FROM vqs_customer;\n')
    put(folder / 'エラー' / '03_重複キー.sql', '-- 期待: 主キー重複エラー。専用Labのみで実行後、必要ならロールバックまたは再接続。\nINSERT INTO vqs_customer (customer_id,region_code,customer_name) VALUES (1,\'TEST\',\'duplicate\');\n')

names = {'SQLite':'"LabSQLite".vqs_patch','Access':'"LabAccess".vqs_patch',
         'PostgreSQL':'"LabPostgreSQL".public.vqs_patch','MySQL':'"LabMySQL".veqsql_lab.vqs_patch',
         'MariaDB':'"LabMariaDB".veqsql_lab.vqs_patch','SQLServer':'"LabSQLServer".veqsql_lab.dbo.vqs_patch',
         'Oracle':'"LabOracle"."VEQSQL_LAB"."VQS_PATCH"'}
def col(alias, db, name):
    return f'{alias}."{name.upper()}"' if db == 'Oracle' else f'{alias}.{name}'
for a,b in combinations(DBS,2):
    sql = f'''-- 接続: Lab{a} と Lab{b}。選択中の接続: Lab{a}。専用Labのみ。初期状態では3行。\nSELECT {col('a',a,'order_id')} AS order_id,\n       {col('a',a,'delta_cents')} AS first_delta, {col('b',b,'delta_cents')} AS second_delta\nFROM {names[a]} a JOIN {names[b]} b ON {col('a',a,'order_id')} = {col('b',b,'order_id')}\nORDER BY {col('a',a,'order_id')};\n'''
    put(OUT / '03_複数DB結合' / f'{a}＋{b}' / '01_差額照合.sql', sql)
for file in SRC.glob('3*.sql'):
    target = '全7DB' if file.name.startswith('31-') else 'SQLite＋PostgreSQL' if file.name.startswith(('30-','38-')) else 'SQLiteを反映先' if file.name.startswith(('32-','33-','34-','35-')) else 'Oracleを反映先' if file.name.startswith('36-') else '保存結果'
    copy(file, OUT / '03_複数DB結合' / target / '既存' / file.name)
for file in (ROOT / 'samples' / 'CrossDatabase').glob('*.sql'):
    copy(file, OUT / '03_複数DB結合' / 'SQLite＋Access_別サンプル' / file.name)
for file in ['VeqSQL_CrossDatabase.sqlite','README.md']:
    copy(ROOT / 'samples' / 'CrossDatabase' / file, OUT / '03_複数DB結合' / 'SQLite＋Access_別サンプル' / file)
copy(ROOT / 'samples' / 'Access' / 'VeqSQL_Sample.accdb', OUT / '03_複数DB結合' / 'SQLite＋Access_別サンプル' / 'VeqSQL_Sample.accdb')

special = OUT / '04_特殊SQL'
procedures = {
 'PostgreSQL': ('CREATE OR REPLACE PROCEDURE veqsql_demo_adjust(IN p_delta integer) LANGUAGE SQL AS $$ UPDATE vqs_change SET amount_cents=amount_cents+p_delta WHERE order_id=101 $$;', 'CALL veqsql_demo_adjust(10);'),
 'MySQL': ('CREATE PROCEDURE veqsql_demo_adjust(IN p_delta INT) UPDATE vqs_change SET amount_cents=amount_cents+p_delta WHERE order_id=101;', 'CALL veqsql_demo_adjust(10);'),
 'MariaDB': ('CREATE PROCEDURE veqsql_demo_adjust(IN p_delta INT) UPDATE vqs_change SET amount_cents=amount_cents+p_delta WHERE order_id=101;', 'CALL veqsql_demo_adjust(10);'),
 'SQLServer': ('CREATE OR ALTER PROCEDURE veqsql_demo_adjust @p_delta INT AS UPDATE vqs_change SET amount_cents=amount_cents+@p_delta WHERE order_id=101;', 'EXEC veqsql_demo_adjust 10;'),
 'Oracle': ('CREATE OR REPLACE PROCEDURE veqsql_demo_adjust(p_delta IN NUMBER) AS BEGIN UPDATE vqs_change SET amount_cents=amount_cents+p_delta WHERE order_id=101; END;', 'CALL veqsql_demo_adjust(10);'),
}
for db,(create,call) in procedures.items():
    put(special / 'プロシージャ' / db / '01_作成.sql', '-- 専用Labのみ。DDLはDBによって暗黙コミットされる。未コミットの変更を先に処理する。\n'+create+'\n')
    put(special / 'プロシージャ' / db / '02_呼出と確認.sql', '-- 専用Labのみ。手続きの内部COMMITや副作用は戻せない場合がある。\n'+call+'\nSELECT order_id, amount_cents FROM vqs_change WHERE order_id=101;\n-- 更新後は画面でロールバックし、元の値を確認。\n')
for db in ['SQLite','Access']:
    put(special / 'プロシージャ' / db / 'README.md', 'SQLite・Accessには、このサーバー型ストアドプロシージャはありません。Access保存クエリは別機能です。\n')
merge = {
 'PostgreSQL': 'MERGE INTO vqs_change AS t USING (VALUES (101,1350)) AS s(order_id,amount_cents) ON t.order_id=s.order_id WHEN MATCHED THEN UPDATE SET amount_cents=s.amount_cents WHEN NOT MATCHED THEN INSERT (order_id,amount_cents) VALUES (s.order_id,s.amount_cents);',
 'SQLServer': 'MERGE INTO vqs_change AS t USING (VALUES (101,1350)) AS s(order_id,amount_cents) ON t.order_id=s.order_id WHEN MATCHED THEN UPDATE SET amount_cents=s.amount_cents WHEN NOT MATCHED THEN INSERT (order_id,amount_cents) VALUES (s.order_id,s.amount_cents);',
 'Oracle': 'MERGE INTO vqs_change t USING (SELECT 101 AS order_id, 1350 AS amount_cents FROM dual) s ON (t.order_id=s.order_id) WHEN MATCHED THEN UPDATE SET t.amount_cents=s.amount_cents WHEN NOT MATCHED THEN INSERT (order_id,amount_cents) VALUES (s.order_id,s.amount_cents);',
 'SQLite': 'INSERT INTO vqs_change (order_id,amount_cents) VALUES (101,1350) ON CONFLICT(order_id) DO UPDATE SET amount_cents=excluded.amount_cents;',
 'MySQL': 'INSERT INTO vqs_change (order_id,amount_cents) VALUES (101,1350) ON DUPLICATE KEY UPDATE amount_cents=1350;',
 'MariaDB': 'INSERT INTO vqs_change (order_id,amount_cents) VALUES (101,1350) ON DUPLICATE KEY UPDATE amount_cents=1350;',
}
for db,sql in merge.items():
    put(special / 'MERGE_UPSERT' / db / '01_更新または追加.sql', '-- 専用Labのみ。実行後に対象行を確認し、ロールバックする。SQLite/MySQL/MariaDBはUPSERT構文。\n'+sql+'\n')
put(special / 'MERGE_UPSERT' / 'Access' / 'README.md', 'AccessにはこのMERGE構文はありません。更新と追加を個別に確認してください。\n')
for file in (ROOT / 'samples' / 'Access').glob('*.sql'):
    copy(file, OUT / '02_DB別SQL' / 'Access' / '別サンプル' / file.name)
copy(ROOT / 'samples' / 'Access' / 'README.md', OUT / '02_DB別SQL' / 'Access' / '別サンプル' / 'README.md')
copy(ROOT / 'samples' / 'Access' / 'VeqSQL_Sample.accdb', OUT / '02_DB別SQL' / 'Access' / '別サンプル' / 'VeqSQL_Sample.accdb')

for name in ['comparison-transaction','parameter-binding','rc7','macro']:
    src=ROOT / 'docs' / 'acceptance' / name
    for file in src.rglob('*.sql'):
        copy(file, OUT / '05_既存参考SQL' / name / file.relative_to(src))
for file in (ROOT / 'veqsql-testdb').rglob('*.sql'):
    copy(file, OUT / '05_既存参考SQL' / 'veqsql-testdb' / file.relative_to(ROOT / 'veqsql-testdb'))
for file in (ROOT / 'docs' / 'site-assets' / 'manual' / 'demo-data').glob('*.sql'):
    copy(file, OUT / '05_既存参考SQL' / 'manual-demo-data' / file.name)

manifest=[]
for db in DBS:
    folder=OUT/'02_DB別SQL'/db
    for file in sorted((folder/'顧客管理').glob('*.sql')):
        manifest.append({'connection':'Lab'+db,'path':file.relative_to(OUT).as_posix(),'expected':'結果を確認。注文数が同じ場合、平均を超える顧客は0行。' if file.name.startswith('02_') else '結果が表示される。架空の顧客・注文を確認。','kind':'参照'})
    for file in sorted((folder/'エラー').glob('*.sql')):
        manifest.append({'connection':'Lab'+db,'path':file.relative_to(OUT).as_posix(),'expected':'意図したエラーが表示される。接続状態を確認し、必要に応じてロールバックまたは再接続。','kind':'エラー'})
for file in sorted((OUT/'03_複数DB結合').glob('*＋*/01_差額照合.sql')):
    manifest.append({'connection':file.parent.name.replace('＋',' と Lab').join(['Lab','']), 'path':file.relative_to(OUT).as_posix(),'expected':'両DBを接続し、先頭のDBを選択して3行を確認。','kind':'複数DB参照'})
seen={item['path'] for item in manifest}
for root in ['02_DB別SQL','03_複数DB結合','04_特殊SQL','05_既存参考SQL']:
    for file in sorted((OUT/root).rglob('*.sql')):
        rel=file.relative_to(OUT).as_posix()
        if rel in seen: continue
        parts=file.relative_to(OUT).parts
        connection='Lab'+parts[1] if root=='02_DB別SQL' else 'SQL冒頭の指示に従う'
        content=file.read_text(encoding='utf-8-sig',errors='replace')
        risky=any(word in file.name.lower() for word in ('update','insert','delete','reset','seed','init','rollback','stop','lock','作成','更新','呼出')) or root=='04_特殊SQL' or bool(re.search(r'(?im)^\s*(?:UPDATE|INSERT|DELETE|MERGE|CREATE|ALTER|DROP|TRUNCATE|CALL|EXEC)\b',content))
        manifest.append({'connection':connection,'path':rel,'expected':'SQL冒頭の説明・前提を確認。'+('更新・DDL等に注意。専用DBのみで実行。' if risky else '必要なDBと表を確認。'), 'kind':'要確認' if risky else '参考'})
put(OUT/'screen-test-manifest.json', json.dumps(manifest,ensure_ascii=False,indent=2)+'\n')
print(f'Created {len(manifest)} guided cases and {len(list(combinations(DBS,2)))} pairwise joins in {OUT}')
