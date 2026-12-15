"""Check translated binary labels in the real SQLite XLSX smoke-test files."""
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from zipfile import ZipFile

if len(sys.argv) != 2:
    raise SystemExit("Usage: python scripts/verify-i18n-sqlite-binary.py REPORT_DIR")

root = Path(sys.argv[1]).resolve(strict=True)
for language in ("ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi"):
    stem = root / f"sqlite-binary-{language}"
    expected = json.loads(stem.with_suffix(".json").read_text(encoding="utf-8"))["expected"]
    with ZipFile(stem.with_suffix(".xlsx")) as workbook:
        text = "\n".join(
            "".join(ET.fromstring(workbook.read(name)).itertext())
            for name in workbook.namelist()
            if name.startswith("xl/") and name.endswith(".xml")
        )
    if expected not in text:
        raise AssertionError(f"{language}: binary size label missing from Excel")
    print(f"PASS {language}: SQLite binary XLSX")
