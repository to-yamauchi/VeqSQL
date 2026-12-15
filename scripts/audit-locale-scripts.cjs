'use strict';
// Heuristic review aid, not proof of translation quality. Translation strings
// may intentionally contain examples, names, or SQL in another script.
const fs = require('node:fs');
const path = require('node:path');
const scriptPatterns = {
  arabic: /\p{Script=Arabic}/gu,
  devanagari: /\p{Script=Devanagari}/gu,
  han: /\p{Script=Han}/gu,
  hiragana: /\p{Script=Hiragana}/gu,
  katakana: /\p{Script=Katakana}/gu,
  hangul: /\p{Script=Hangul}/gu,
};
const unexpected = {
  ja:['arabic','devanagari','hangul'],
  'zh-CN':['arabic','devanagari','hiragana','katakana','hangul'],
  ko:['arabic','devanagari','hiragana','katakana'],
  ar:['devanagari','han','hiragana','katakana','hangul'],
  hi:['arabic','han','hiragana','katakana','hangul'],
  en:['arabic','devanagari','han','hiragana','katakana','hangul'],
  es:['arabic','devanagari','han','hiragana','katakana','hangul'],
  de:['arabic','devanagari','han','hiragana','katakana','hangul'],
  fr:['arabic','devanagari','han','hiragana','katakana','hangul'],
  'pt-BR':['arabic','devanagari','han','hiragana','katakana','hangul'],
};
function scan(language, catalog) {
  if (!Object.hasOwn(unexpected, language)) throw new Error('Unsupported language: '+language);
  const findings=[];
  for (const [key,value] of Object.entries(catalog)) {
    if (typeof value !== 'string') continue;
    for (const script of unexpected[language]) {
      const count=[...value.matchAll(scriptPatterns[script])].length;
      if (count>=3) findings.push({language,key,script,count,text:value});
    }
  }
  return findings;
}
// Identical text is often legitimate for related languages or product names.
// Report candidates only; never rewrite or reject translations automatically.
function scanIdentical(catalogs, minimumLength = 25) {
  const langs = Object.keys(catalogs).filter(lang => lang !== 'ja');
  const findings = [];
  for (let i = 0; i < langs.length; i++) for (let j = i + 1; j < langs.length; j++) {
    const a = langs[i], b = langs[j];
    for (const [key, text] of Object.entries(catalogs[a])) {
      if (typeof text === 'string' && text.length >= minimumLength && text === catalogs[b][key]) {
        findings.push({languages:[a,b], key, text});
      }
    }
  }
  return findings;
}
// Short English text can also be untranslated, but shared international terms
// and words identical in related languages are valid; require human review.
function scanEnglishReuse(catalogs) {
  const {ja,en}=catalogs, findings=[];
  if (!ja || !en) throw new Error('Japanese and English catalogs are required');
  for (const [language,catalog] of Object.entries(catalogs)) {
    if (language==='ja' || language==='en') continue;
    for (const [key,text] of Object.entries(catalog)) {
      if (typeof text==='string' && text.length>=3 && /[a-zA-Z]{3}/.test(text) && text===en[key] && text!==ja[key]) findings.push({language,key,text});
    }
  }
  return findings;
}
function scanJapaneseReuse(catalogs) {
  if (!catalogs.ja) throw new Error('Japanese catalog is required');
  const findings=[];
  for (const [language,catalog] of Object.entries(catalogs)) {
    if (language==='ja') continue;
    for (const [key,text] of Object.entries(catalog)) {
      if (typeof text==='string' && /[\u3040-\u30ff\u4e00-\u9fff]/u.test(text) && text===catalogs.ja[key]) findings.push({language,key,text});
    }
  }
  return findings;
}
if (require.main === module) {
  const destination=process.argv[2];
  if (!destination) throw new Error('Specify an output JSON file; it will be overwritten');
  const dir=path.join(__dirname,'../ui/locales');
  const catalogs=Object.fromEntries(Object.keys(unexpected).map(language=>[language,JSON.parse(fs.readFileSync(path.join(dir,language+'.json'),'utf8'))]));
  const findings=Object.keys(unexpected).flatMap(language=>scan(language,catalogs[language]));
  const identical=scanIdentical(catalogs);
  const englishReuse=scanEnglishReuse(catalogs);
  const japaneseReuse=scanJapaneseReuse(catalogs);
  fs.writeFileSync(destination,JSON.stringify({unexpectedScripts:findings,identicalTranslations:identical,englishReuse,japaneseReuse},null,2)+'\n','utf8');
  console.log(`Wrote ${findings.length} script, ${identical.length} identical-translation, ${englishReuse.length} English-reuse and ${japaneseReuse.length} Japanese-reuse review candidates to ${destination}`);
}
module.exports={scan,scanIdentical,scanEnglishReuse,scanJapaneseReuse};
