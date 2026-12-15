"""Windows実アプリの隔離試験を選択して実行する。"""
import argparse
import datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
CASES = {
    '1': ('マクロの編集・構文検証', '--macro-editor-smoke'),
    '2': ('マクロの承認・実行・変更拒否', '--macro-execution-smoke'),
    '3': ('CSV・Excelの取込、比較、出力', '--macro-advanced-smoke'),
    '4': ('自動タスクの登録・実行・解除', '--macro-lab-smoke'),
    '5': ('接続変更後の再承認', '--macro-connection-smoke'),
    '6': ('マクロ画面の復元', '--macro-restore-smoke'),
}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--app', type=Path, help='展開済みインストーラー内の VeqSQL.exe')
    p.add_argument('--case', action='append', choices=CASES, help='試験番号。複数回指定可能')
    p.add_argument('--speed', choices=['fast', 'normal', 'slow'], default='normal')
    p.add_argument('--delay-ms', type=int, help='ボタン操作前後の待ち時間（0〜3000ms）')
    p.add_argument('--report-dir', type=Path, help='結果の保存先。既存フォルダの上書きはしません')
    p.add_argument('--list', action='store_true', help='試験の一覧を表示')
    args = p.parse_args()
    for key, (title, _) in CASES.items():
        print(f'{key}: {title}')
    if args.list:
        return 0
    if os.name != 'nt':
        p.error('Windows 上で実行してください')
    if not args.app:
        p.error('--app に展開済み VeqSQL.exe のパスを指定してください')
    app = args.app.resolve()
    if not app.is_file() or app.name.lower() != 'veqsql.exe':
        p.error('展開済みの VeqSQL.exe が見つかりません')
    cases = args.case
    if not cases:
        raw = input('実行する番号（例: 1,2,4）: ').strip()
        cases = [x.strip() for x in raw.replace(' ', ',').split(',') if x.strip()]
        if not cases or any(x not in CASES for x in cases):
            p.error('一覧にある試験番号を指定してください')
    delay = args.delay_ms if args.delay_ms is not None else {'fast': 0, 'normal': 500, 'slow': 1200}[args.speed]
    if not 0 <= delay <= 3000:
        p.error('--delay-ms は 0〜3000 です')
    if args.report_dir:
        report = args.report_dir.resolve()
        report.mkdir(parents=True, exist_ok=False)
    else:
        parent = Path(os.environ.get('LOCALAPPDATA', tempfile.gettempdir())) / 'VeqSQL-test-reports'
        parent.mkdir(parents=True, exist_ok=True)
        report = Path(tempfile.mkdtemp(prefix=datetime.datetime.now().strftime('%Y%m%d-%H%M%S-'), dir=parent))
    print(f'試験用データと結果: {report}', flush=True)
    print(f'ボタン操作前後の待ち時間: {delay}ms。試験用の別プロファイルで実行します。', flush=True)
    print('画面内を自動操作します。カーソル操作・文字入力の再現ではありません。', flush=True)
    env = os.environ.copy()
    env['VEQSQL_TEST_VISUAL_DELAY_MS'] = str(delay)
    outcomes = []
    for index, key in enumerate(cases, 1):
        title, flag = CASES[key]
        target = report / f'{index:02d}-case-{key}'
        target.mkdir()
        print(f'\n[{index}/{len(cases)}] {title}', flush=True)
        code = subprocess.call([sys.executable, str(ROOT / 'scripts/test-desktop-windows.py'),
                                '--app', str(app), '--output', str(target), flag], cwd=ROOT, env=env)
        outcomes.append({'case': key, 'name': title, 'exitCode': code, 'report': str(target)})
        print(('成功' if code == 0 else '失敗') + ': ' + title, flush=True)
    (report / 'summary.json').write_text(json.dumps(outcomes, ensure_ascii=False, indent=2), encoding='utf-8')
    print(f'\n結果一覧: {report / "summary.json"}', flush=True)
    return 1 if any(x['exitCode'] for x in outcomes) else 0

if __name__ == '__main__':
    raise SystemExit(main())
