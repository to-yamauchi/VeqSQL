"""Verify the files and rolled-back DB produced by --multi-comparison-checks."""
from pathlib import Path
import json
import sqlite3
import sys
import xml.etree.ElementTree as ET
import zipfile

directory=Path(sys.argv[1]).resolve(strict=True)
server='--server' in sys.argv[2:]
observed=json.loads((directory/'comparison-observed.json').read_text(encoding='utf-8')) if server else None
ns={'s':'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
def sheet_cells(z, name, shared):
    result=[]
    for cell in ET.fromstring(z.read(name)).findall('.//s:c',ns):
        value=cell.find('s:v',ns); inline=cell.find('s:is',ns)
        text=''.join(t.text or '' for t in inline.findall('.//s:t',ns)) if inline is not None else (value.text if value is not None else '')
        if cell.get('t')=='s' and text: text=shared[int(text)]
        if text: result.append((text,cell.get('s')))
    return result
for filename,separate in [('comparison-separate.xlsx',True),('comparison-combined.xlsx',False)]:
    with zipfile.ZipFile(directory/filename) as z:
        assert z.testzip() is None, 'broken ZIP'
        shared=[''.join(t.text or '' for t in item.findall('.//s:t',ns)) for item in ET.fromstring(z.read('xl/sharedStrings.xml')).findall('s:si',ns)]
        sheets=[n for n in z.namelist() if n.startswith('xl/worksheets/sheet') and n.endswith('.xml')]
        assert len(sheets)==(3 if separate else 2),sheets
        comparison=[sheet_cells(z,n,shared) for n in sheets[:-1]]
        groups=([[pair['before']['rows'][0][1]['v'],pair['after']['rows'][0][1]['v'],pair['before']['rows'][1][1]['v'],pair['after']['rows'][1][1]['v']] for pair in observed['pairs']] if server else [['before','changed','second','added'],['BEFORE','CHANGED','SECOND','ADDED']])
        for index, expected in enumerate(groups):
            cells=comparison[index if separate else 0]; values=[v for v,_ in cells]
            for text in expected: assert text in values,(filename,text)
            assert all(next(style for value,style in cells if value==text) is not None for text in expected)
        log=[v for v,_ in sheet_cells(z,sheets[-1],shared)]
        assert len([v for v in log if v=='SQL'])==8, (filename,log)  # header plus seven statements
        comments=b''.join(z.read(n) for n in z.namelist() if n.startswith('xl/comments') and n.endswith('.xml'))
        statements=(b'UPDATE vqs_change',b'INSERT INTO vqs_change',b'DELETE FROM vqs_change',b'SELECT order_id') if server else (b'UPDATE smoke_items',b'INSERT INTO smoke_items',b'DELETE FROM smoke_items',b'SELECT id')
        for sql in statements:
            assert sql in comments,(filename,sql)
        print('PASS',filename,'comparison values, styles, seven log entries and SQL comments')
if not server:
    with sqlite3.connect(f'file:{(directory / "demo-fixture" / "LabSQLite.sqlite").as_posix()}?mode=ro',uri=True) as db:
        assert db.execute('SELECT id,label FROM smoke_items ORDER BY id').fetchall()==[(1,'before'),(2,'second')]
    print('PASS SQLite rollback restored the original rows')
