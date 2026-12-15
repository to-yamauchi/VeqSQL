# 翻訳ファイル

`ja.json` と `en.json` は日本語と英語、その他の JSON は言語ごとの翻訳です。キーは共通で、SQL・接続先・ファイル名・DB の原文など、利用者が入力したデータは含めません。

## 一覧で翻訳する

最新の言語ごとの編集用 CSV は `by-language-20261128-v47/` にあります。各ファイルはキー・日本語原文・対象言語の列です。実行時の正本は上記の言語別 JSON です。旧版は編集中の内容を保護するため残しています。

```powershell
node scripts/manage-locales.cjs export-languages ui/locales/by-language-new
node scripts/manage-locales.cjs import-language ui/locales/by-language-new/fr.csv fr
node scripts/manage-locales.cjs build --strict
```

書き出し先に同名ファイルがある場合は上書きせず停止します。日本語・英語は原文のため JSON を直接編集し、他の言語は対象言語の列を編集して取り込めます。キー・日本語原文の変更、重複、変数の不一致は拒否します。空欄や旧 CSV にないキーは既存の値を保持します。異なる版を編集している場合、同じキーの後の取り込みは先の変更を上書きするため注意してください。

プロジェクトのルートから次を実行します。

10言語をまとめたCSVは Excel などで一括編集できます。編集前に最新の JSON から作り直す場合は、プロジェクトのルートで次を実行します。**この操作は CSV を上書きするため、未取り込みの編集がある場合は先に別名で保存してください。**

`translations-20261127-v18.csv` は過去の一括書き出しで、現行の正本ではありません。編集中の CSV は先に保存・取り込みし、その後に最新の JSON から別名で新しい CSV を出力してください。古い CSV に含まれないキーの翻訳は取り込み時に消えません。

```powershell
node scripts/manage-locales.cjs export ui/locales/translations-new.csv
```

生成された UTF-8 BOM 付き CSV は、キー・日本語・英語・各翻訳言語の順です。翻訳対象の言語列を編集し、CSV として保存します。キー・日本語・英語の列は照合に使用するため変更しません。空欄は未翻訳です。`{name}` のような変数は英語列と同じ名前で残してください。

```powershell
node scripts/manage-locales.cjs import ui/locales/translations-new.csv
node scripts/audit-locales.cjs
node scripts/manage-locales.cjs build
```

取り込みは全行を検査したうえで JSON を更新します。不明・重複キー、原文の変更、変数の不一致を拒否します。日本語と英語の原文も、英語の複数形に使う一部の `{suffix}` を除き、同じ変数を持つことを検査します。空欄や CSV に含まれないキーは未入力として扱い、既存の翻訳を消しません。翻訳対象のキーが追加された場合、古い CSV は取り込めますが、新しいキーも翻訳するには新たに CSV を出力してください。同じキーを複数の人が編集した場合は後から取り込んだ内容が使われるため、取り込み前に変更内容を確認してください。

CSV は編集・受け渡し用の一覧であり、実行時の正本は各言語の JSON です。CSV を編集しただけではアプリに反映されません。取り込みと build を実行してください。日本語・英語の原文の修正は各 JSON で行い、CSV を再出力します。

`catalogs.js` は JSON から作るアプリ同梱用ファイルです。直接編集しません。完成した言語だけがここに含まれます。全言語の完成を確認するには `node scripts/manage-locales.cjs build --strict` を使います。言語を含める前に翻訳の正確さ、警告文の意味、RTL の画面表示も検証してください。JSON の日本語・英語を直接変更した場合は、ビルドと互換性検証をやり直す必要があります。特に `legacy_` キーの日本語は既存の文言照合にも使われます。

Rust 側の翻訳漏れ候補を調べるには `node scripts/audit-native-i18n.cjs docs/work/i18n-native-candidates.csv --core` を実行します。`--core` を外すとアプリ側のみが対象です。出力先は上書きされます。`possible-prefixed-match` は「SQLエラー: 」等の接頭辞を加えた文が辞書に存在する候補、`dynamic-review` は中括弧を含み変数などの確認が必要な候補です。実際のエラー種別や表示経路を確認してください。この一覧にはテストデータなども含まれ、解析できない文字列は漏れるため、件数がゼロでも翻訳漏れがない証明にはなりません。

翻訳言語の取り違え候補は `node scripts/audit-locale-scripts.cjs <出力先.json>` で確認できます。想定外の文字種、異なる言語で25文字以上の訳文が完全一致する候補、英語・日本語と同じ表記の候補を出力します。共通の技術用語や各言語で同じ表記になる言葉も含まれるため、目視確認用です。出力先は上書きされます。候補がなくても翻訳の自然さや正確さを保証するものではありません。

Excel・HTML 出力用の `core/src/export_locales.rs` も同じ JSON ファイルから `build` 時に生成します。直接編集せず、`node scripts/generate-export-locales.cjs --check` で生成結果との一致を確認できます。

主な Windows・macOS のビルドスクリプトは、開始時に `catalogs.js` を再生成します。`build.ps1` を使う場合も Node.js が必要です。
