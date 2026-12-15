const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
test('header logo uses the original mark and theme-aware visible text',()=>{
  const root=path.join(__dirname,'..'),html=fs.readFileSync(path.join(root,'index.html'),'utf8'),css=fs.readFileSync(path.join(root,'style.css'),'utf8');
  assert.match(html, /id="appLogo"[^>]*dir="ltr"/);
  assert.match(html, /src="veqsql-mark\.svg"/);
  assert.match(html, /class="logo-veq">Veq<\/span>/);
  assert.match(html, /class="logo-sql">SQL<\/span>/);
  assert.match(css, /\.logo-veq\s*\{\s*color:\s*#e8ebf2/);
  assert.match(css, /\[data-theme="light"\] \.logo-veq\s*\{\s*color:\s*#141b2d/);
  assert.equal(fs.readFileSync(path.join(root,'veqsql-mark.svg'),'utf8'),fs.readFileSync(path.join(root,'../veqsql-logo/mark.svg'),'utf8'));
  assert.match(fs.readFileSync(path.join(root,'about.js'),'utf8'),/headerFreeBadge/);
});
