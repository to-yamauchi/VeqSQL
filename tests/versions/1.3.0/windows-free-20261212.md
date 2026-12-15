# Windows Free 1.3.0 公開前試験（2026-12-12）

- 対象: Windows x64 Free 1.3.0、ZIP SHA-256 `2541da331e863d9e38e3bb4a2f3c524305116f7dc84aa36a6a16646a0401d86f`。
- 通常回帰: UI 509件、core 420件、integration 85件、app 86件成功。実DB等を必要とする319件は無視。app-standard構成チェック成功。
- NSISから展開した配布用アプリを分離試験プロファイルで起動し、試験用SQLiteのSELECT結果3行を確認。実インストールや1.2.0からの上書き更新・設定保持は未確認。
- ZIPの展開とCRC、公開URLからの取得およびSHA-256一致を確認。
- [リリース資料](../../../docs/releases/1.3.0/README.md)