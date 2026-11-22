const test = require('node:test');
const assert = require('node:assert/strict');
const i18n = require('../i18n.js');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

test('ファイル名と接続名を保ったまま動的な案内を翻訳する', () => {
  i18n.setLanguage('en');
  try {
    assert.equal(i18n.translateStatus('売上DB に接続しました'), 'Connected to 売上DB');
    assert.equal(i18n.translateStatus('顧客.sql を開きました'), 'Opened 顧客.sql');
    assert.equal(i18n.translateStatus('選択範囲を実行しました（2件・パラメータ1個をバインド）'), 'Selection completed (2 statements; 1 bound parameter)');
    assert.equal(i18n.translateText('SQLエラー: 売上DBの独自診断'), 'SQLエラー: 売上DBの独自診断');
    assert.match(i18n.translateText('反映前に中止: 反映先・確認件数が一致しないかプレビューの有効期限が切れました。再確認してください'), /^Canceled before applying: /);
  } finally { i18n.setLanguage('ja'); }
});

test('Oracle文字置換の警告と比較エラーを日英で表示する', () => {
  const warning = 'Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(warning), /substituted or missing characters/);
  assert.match(i18n.translateText(`Error: ${warning}`), /substituted or missing characters/);
  assert.match(i18n.translateText(`出力エラー: ${warning}`), /Export error:.*comparison evidence/);
  assert.match(i18n.translate('copy_result_warning'), /check its warnings/i);
  assert.match(i18n.translate('export_result_warning', {path:'result.xlsx'}), /check the result warnings: result\.xlsx/i);
  assert.match(i18n.translate('export_text_clipped', {path:'result.xlsx'}), /truncated: result\.xlsx/i);
  assert.match(i18n.translate('export_text_clipped_with_warnings', {path:'result.xlsx'}), /also check result and numeric warnings: result\.xlsx/i);
  assert.match(i18n.translateText('クリップボードにコピーできませんでした'), /could not copy/i);
  assert.match(i18n.translateText('コピー後に編集内容または選択が変わったため切り取りを中止しました'), /cut was canceled/i);
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(warning), warning);
});

test('比較とExcelの既知エラーのみ接頭辞付きでも英訳する', () => {
  const duplicate='比較キーが重複しています。一意になる列を選択してください';
  const length='Excelのセル文字数上限を超える値があるため、比較エビデンスを正確に出力できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(duplicate), /keys are duplicated/i);
  assert.match(i18n.translateText(`Error: ${duplicate}`), /^Error:.*keys are duplicated/i);
  assert.match(i18n.translateText(`出力エラー: ${length}`), /^Export error:.*cell text limit/i);
  assert.match(i18n.translateText('Error: 切り詰めまたは精度不明の結果は比較できません'), /truncated results/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではMySQL・MariaDBの実行可能コメントを含むSQLを再実行できません'), /cannot rerun.*executable comments/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではロックを取得するSELECTを再実行できません'), /cannot rerun.*acquires locks/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではシーケンスを変更する可能性のあるSELECTを再実行できません'), /cannot rerun.*may change a sequence/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではPostgreSQLの文字列解釈が曖昧なSQLを再実行できません'), /string interpretation is ambiguous/i);
  assert.match(i18n.translateText('SQLエラー: PostgreSQLの文字列解釈が曖昧なため実行できません。ドル引用などを使用してください。'), /string interpretation is ambiguous.*dollar quoting/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではロックヒントを含む可能性があるSQLを再実行できません。識別子の場合は角括弧で囲んでください'), /may contain a locking hint.*square brackets/i);
  for (const unknown of ['Error: SELECT * FROM 日本語', '出力エラー: 顧客テーブルが見つかりません', 'Error: 比較キーが重複しています secret']) {
    assert.equal(i18n.translateText(unknown), unknown);
  }
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(`出力エラー: ${length}`), `出力エラー: ${length}`);
});

test('日本語と英語を切り替え、明示した変数だけを埋め込む', () => {
  i18n.setLanguage('ja');
  assert.equal(i18n.translate('result', {number: 3}), '結果 3');
  i18n.setLanguage('en');
  assert.equal(i18n.translate('result', {number: 3}), 'Result 3');
  assert.equal(i18n.translate('pending_stop'), 'Stop requested');
  assert.match(i18n.translateText('接続またはトランザクション状態を確認できず、後続のSQLを中止しました'), /could not be verified/);
  assert.equal(i18n.translateText('補完候補を取得できませんでした'), 'Could not retrieve completion suggestions');
  assert.equal(i18n.translateText('補完用のスキーマを更新できませんでした'), 'Could not refresh the schema for completion');
  assert.throws(() => i18n.setLanguage('fr'));
  assert.throws(() => i18n.translate('unknown_key'));
});

test('停止未対応と接続使用中を英語で明確にし、未知のDB原文は変更しない', () => {
  i18n.setLanguage('en');
  assert.match(i18n.translateText('このDBの停止要求にはまだ対応していません'), /not yet supported/);
  assert.match(i18n.translateText('停止できるSQLは実行されていません'), /no SQL execution/i);
  assert.match(i18n.translateText('別のSQLが実行中のため、この停止要求は送りません'), /different SQL execution/);
  assert.match(i18n.translateText('接続が使用中のためトランザクションを操作できません。処理の完了後に再試行してください'), /connection is busy/i);
  assert.match(i18n.translateText('トランザクションエラー: ロールバックできるトランザクションを確認できません。SQLの結果をDB側で確認し、必要に応じて接続を切断して再接続してください'), /check the SQL outcome.*disconnect and reconnect/i);
  assert.equal(i18n.translateText('DB独自のエラー: 日本語'), 'DB独自のエラー: 日本語');
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText('このDBの停止要求にはまだ対応していません'), 'このDBの停止要求にはまだ対応していません');
});

test('結合中の強制終了エラーを英語で区別し、未知のDBエラーは保持する', () => {
  const stale = '取込先が変わりました。再度停止対象を確認してください';
  const failed = '緊急終了の要求に失敗しました。SQLと接続の状態は不明です';
  const unsupported = 'この接続では緊急終了を利用できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(stale), /source.*changed/i);
  assert.match(i18n.translateText(failed), /failed.*unknown/i);
  assert.match(i18n.translateText(unsupported), /unavailable/i);
  assert.equal(i18n.translateText('人事DB: 独自エラー'), '人事DB: 独自エラー');
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(stale), stale);
  assert.equal(i18n.translateText(failed), failed);
});

test('高精度数値を文字列として取り込む警告を日英で表示する', () => {
  const warning = '高精度数値は文字列として取り込みました。比較・並び順・演算はSQLiteの規則に従い、元DBの数値演算と異なる場合があります。';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(warning), /high-precision numbers.*as text/i);
  assert.match(i18n.translateText(warning), /comparisons, ordering, and arithmetic/i);
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(warning), warning);
});

test('未コミットの切断・削除確認を英語にし、接続名と拒否時の状態を保つ', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const section = (start, end) => source.slice(source.indexOf(start), source.indexOf(end, source.indexOf(start)));
  const prompts = [], calls = [];
  const ctx = vm.createContext({
    SafeSqlI18n:i18n, S:{tabs:[], tx:new Set(['db']), open:new Set(['db'])}, runningTabs:new WeakSet(),
    confirmConnectionAction:async (message) => { prompts.push(message); return false; },
    invoke:async (...args) => { calls.push(args); }, setMsg(){},
  });
  i18n.setLanguage('en');
  vm.runInContext(section('async function disconnectConn(cid)', '\nfunction leafMatch'), ctx);
  vm.runInContext(section('async function delConn(c)', '\n$("#btnNewConn")'), ctx);
  await ctx.disconnectConn('db');
  await ctx.delConn({id:'db', name:'日本語DB'});
  assert.match(prompts[0], /uncommitted changes/i);
  assert.match(prompts[1], /日本語DB/);
  assert.match(prompts[1], /discard/i);
  assert.equal(calls.length, 0);
  assert.ok(ctx.S.tx.has('db'));
  assert.ok(ctx.S.open.has('db'));
  assert.match(i18n.translateText('処理の結果を確認できません。DB側の状態と接続状態を確認してください'), /operation outcome is unknown/);
  assert.match(i18n.translateText('処理の結果を確認できません（SQLSTATE: 42S02）。DB側の状態と接続状態を確認してください'), /SQLSTATE: 42S02/);
  assert.match(i18n.translateText('停止要求後のSQLの結果を確認できません。更新結果と接続状態を確認してください'), /after the stop request is unknown/);
  assert.match(i18n.translateText('トランザクションエラー: ODBCのコミット結果を確認できません。DB側の状態を確認してください'), /commit outcome is unknown/);
  i18n.setLanguage('ja');
});

test('状態不明の切断は結果を断定せず確認し拒否なら接続を維持する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('async function disconnectConn(cid)'), end = source.indexOf('\nfunction leafMatch', start);
  const prompts = [], calls = [];
  const S = {tabs:[], tx:new Set(['db']), txUncertain:new Set(['db']), open:new Set(['db'])};
  const ctx = vm.createContext({ SafeSqlI18n:i18n, S, runningTabs:new WeakSet(),
    confirmConnectionAction:async (message) => { prompts.push(message); return false; }, invoke:async (...args) => calls.push(args) });
  i18n.setLanguage('en'); vm.runInContext(source.slice(start, end), ctx);
  await ctx.disconnectConn('db');
  assert.match(prompts[0], /outcome.*unknown/i); assert.match(prompts[0], /may discard/i);
  assert.equal(calls.length, 0); assert.equal(S.open.has('db'), true); assert.equal(S.txUncertain.has('db'), true);
  i18n.setLanguage('ja');
});

test('指定されたUIだけを翻訳し、SQLや入力値は変更しない', () => {
  const text = {dataset:{i18n:'save'}, textContent:'保存'};
  const input = {dataset:{i18nPlaceholder:'editor_hint'}, value:'SELECT 日本語 FROM 表', setAttribute(k,v){this[k]=v;}};
  const icon = {dataset:{i18nTitle:'excel_current'}, attributes:{'aria-label':'旧'}, setAttribute(k,v){this.attributes[k]=v;}, hasAttribute(k){return k in this.attributes;}};
  const inputLabel = {dataset:{i18nAria:'encoding'}, setAttribute(k,v){this[k]=v;}};
  const root = {querySelectorAll(selector){return ({'[data-i18n]':[text],'[data-i18n-placeholder]':[input],'[data-i18n-title]':[icon],'[data-i18n-aria]':[inputLabel]})[selector];}};
  i18n.setLanguage('en'); i18n.apply(root);
  assert.equal(text.textContent, 'Save');
  assert.match(input.placeholder, /Enter SQL/);
  assert.equal(input.value, 'SELECT 日本語 FROM 表');
  assert.equal(icon.attributes['aria-label'], 'Export current result to Excel');
  assert.equal(inputLabel['aria-label'], 'Encoding');
  i18n.setLanguage('ja'); i18n.apply(root);
  assert.equal(text.textContent, '保存');
  assert.equal(inputLabel['aria-label'], '文字コード');
  assert.equal(input.value, 'SELECT 日本語 FROM 表');
});

test('選択を保存し、不正な保存値は日本語へ戻す', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('function setLanguage(language)'), end = source.indexOf('function dragResize(', start);
  assert.ok(start >= 0 && end > start);
  const select = {}, values = {}, document = {documentElement:{lang:''}, querySelectorAll:() => []};
  const ctx = vm.createContext({SafeSqlI18n:i18n, document, $:() => select, store:{get:(k) => values[k],set:(k,v) => {values[k]=v;}}, S:{tabs:[]},
    hideMenu(){}, hideSuggest(){}, renderStatusMessage(){}, renderTree(){}});
  vm.runInContext(source.slice(start,end), ctx);
  assert.equal(document.documentElement.lang, 'ja');
  select.onchange({target:{value:'en'}});
  assert.equal(values.language, 'en');
  assert.equal(document.documentElement.lang, 'en');
  ctx.setLanguage('unexpected');
  assert.equal(values.language, 'ja');
});

test('画面で参照する翻訳キーが両言語に存在する', () => {
  const html = fs.readFileSync(path.join(__dirname, '..', 'index.html'), 'utf8');
  const keys = [...html.matchAll(/data-i18n(?:-placeholder|-title|-aria)?="([^"]+)"/g)].map((m) => m[1]);
  assert.ok(keys.length > 20);
  for (const language of ['ja','en']) {
    i18n.setLanguage(language);
    for (const key of keys) assert.doesNotThrow(() => i18n.translate(key), `${language}: ${key}`);
  }
});
