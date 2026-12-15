"""Guided, human-operated screen tests; never runs SQL or modifies databases."""
from datetime import datetime
from pathlib import Path
import json
import subprocess
import sys

root = Path(__file__).resolve().parent
cases = json.loads((root / 'screen-test-manifest.json').read_text(encoding='utf-8'))
print('VeqSQL 画面試験ガイド。SQLの実行・コミットは行いません。')
print('専用Labを接続後、各ファイルをVeqSQLにドラッグして確認してください。')
print('各画面で Enter: 次 / o: フォルダーを開く / p: 合格 / f: 問題 / s: 保留 / q: 終了')
choice = input(f'開始番号 1〜{len(cases)}（Enterで1）: ').strip()
try:
    start = int(choice) if choice else 1
    if not 1 <= start <= len(cases): raise ValueError()
except ValueError:
    print('開始番号が不正です。'); sys.exit(1)
results=[]
try:
    for index in range(start-1,len(cases)):
        case=cases[index]; path=(root/case['path']).resolve()
        if not path.is_relative_to(root.resolve()) or not path.is_file():
            raise RuntimeError(f'試験SQLが見つかりません: {case["path"]}')
        print(f'\n[{index+1}/{len(cases)}] {case["kind"]} | 接続: {case["connection"]}')
        print(f'ファイル: {path}\n期待・注意: {case["expected"]}\n')
        print(path.read_text(encoding='utf-8-sig'))
        while True:
            action=input('結果を確認して入力 [Enter/o/p/f/s/q]: ').strip().lower()
            if action=='o':
                if sys.platform=='win32': subprocess.Popen(['explorer',str(path.parent)])
                elif sys.platform=='darwin': subprocess.Popen(['open',str(path.parent)])
                else: print('このOSではフォルダーを自動表示できません。')
                continue
            if action in ('','p','f','s','q'): break
        if action=='q': break
        note=input('メモ（任意）: ').strip() if action in ('f','s') else ''
        results.append({'number':index+1,'path':case['path'],'result':{'':'未判定','p':'合格','f':'問題','s':'保留'}[action],'note':note})
finally:
    if results:
        logdir=root/'試験結果'; logdir.mkdir(exist_ok=True)
        path=logdir / ('手動試験-'+datetime.now().strftime('%Y%m%d-%H%M%S-%f')+'.json')
        path.write_text(json.dumps({'time':datetime.now().isoformat(timespec='seconds'),'results':results},ensure_ascii=False,indent=2),encoding='utf-8')
        print(f'結果を保存: {path}')
