"""Verify files produced by test-desktop-windows.py --i18n-export-smoke."""
import json
import sys
import xml.etree.ElementTree as ET
from html.parser import HTMLParser
from pathlib import Path
from zipfile import ZipFile

LANGUAGES = ('ja', 'en', 'zh-CN', 'ko', 'es', 'de', 'fr', 'ar', 'pt-BR', 'hi')


class Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []
        self.cells = []

    def handle_starttag(self, tag, attrs):
        if tag in ('td', 'th'):
            self.cells.append((tag, dict(attrs)))

    def handle_data(self, data):
        self.parts.append(data)


def main():
    if len(sys.argv) != 2:
        raise SystemExit('Usage: python scripts/verify-i18n-export.py REPORT_DIR')
    root = Path(sys.argv[1]).resolve(strict=True)
    for language in LANGUAGES:
        prefix = root / ('execution-log-' + language)
        expected = json.loads(prefix.with_suffix('.json').read_text(encoding='utf-8'))
        with ZipFile(prefix.with_suffix('.xlsx')) as workbook:
            xml = '\n'.join(''.join(ET.fromstring(workbook.read(name)).itertext())
                            for name in workbook.namelist() if name.startswith('xl/') and name.endswith('.xml'))
        parser = Text()
        parser.feed(prefix.with_suffix('.html').read_text(encoding='utf-8'))
        html = '\n'.join(parser.parts)
        if expected['binary'] not in xml or expected['binary'] not in html:
            raise AssertionError(f'{language}: binary size label is not localized in both exports')
        if not any(tag == 'td' and attrs.get('dir') == 'auto' for tag, attrs in parser.cells):
            raise AssertionError(f'{language}: result HTML lacks automatic cell direction')
        raw_html = prefix.with_suffix('.html').read_text(encoding='utf-8')
        for value in ('مرحبا &lt;raw&gt; (123)', 'English &lt;raw&gt; (123)'):
            if f'<td dir="auto">{value}</td>' not in raw_html:
                raise AssertionError(f'{language}: mixed-direction result missing or not isolated')
        for kind, content in [('xlsx', xml), ('html', html)]:
            for field in ('sql', 'unknown', 'known'):
                if expected[field] not in content:
                    raise AssertionError(f'{language}: {kind} is missing {field}')
            for value in ('مرحبا <raw> (123)', 'English <raw> (123)'):
                if value not in content:
                    raise AssertionError(f'{language}: {kind} changed mixed-direction data')
        if expected['long'] not in html:
            raise AssertionError(f'{language}: HTML did not preserve the long value')
        if expected['long'][:32767] not in xml or expected['long'] in xml:
            raise AssertionError(f'{language}: XLSX did not retain exactly the allowed text prefix')
        if expected['clippedWarning'] not in xml or '…(切り詰め)' in xml:
            raise AssertionError(f'{language}: XLSX clipping notice or data is incorrect')
        print(f'PASS {language}: XLSX/HTML content')
        comparison = root / ('comparison-' + language)
        labels = json.loads(comparison.with_suffix('.json').read_text(encoding='utf-8'))
        with ZipFile(comparison.with_suffix('.xlsx')) as workbook:
            comparison_xml = '\n'.join(''.join(ET.fromstring(workbook.read(name)).itertext())
                                       for name in workbook.namelist() if name.startswith('xl/') and name.endswith('.xml'))
        comparison_html = Text()
        comparison_html.feed(comparison.with_suffix('.html').read_text(encoding='utf-8'))
        if not any(tag == 'td' and attrs.get('dir') == 'auto' and attrs.get('class') == 'changed'
                   for tag, attrs in comparison_html.cells):
            raise AssertionError(f'{language}: comparison HTML lacks automatic changed-cell direction')
        for kind, content in [('xlsx', comparison_xml), ('html', '\n'.join(comparison_html.parts))]:
            for field, value in labels.items():
                if value not in content:
                    raise AssertionError(f'{language}: comparison {kind} is missing label {field}')
            for value in ('変更前 <raw>', '変更後 <raw>', '削除 <raw>', '追加 <raw>', 'إضافة <raw> (123)', expected['sql']):
                if value not in content:
                    raise AssertionError(f'{language}: comparison {kind} is missing source data')
        print(f'PASS {language}: comparison XLSX/HTML content')


if __name__ == '__main__':
    main()
