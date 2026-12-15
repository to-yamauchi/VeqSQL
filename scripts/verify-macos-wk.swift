import AppKit
import WebKit
import Foundation

final class Check: NSObject, WKNavigationDelegate {
    let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 1280, height: 800))
    func start() throws {
        let dir = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
        let html = try String(contentsOf: dir.appendingPathComponent("index.html"), encoding: .utf8)
        let clean = html.replacingOccurrences(of: "(?is)<script\\b[^>]*>.*?</script\\s*>", with: "", options: .regularExpression)
            .replacingOccurrences(of: "</body>", with: "<script src=\"locales/catalogs.js\"></script><script src=\"i18n.js\"></script></body>")
        web.navigationDelegate = self
        web.loadHTMLString(clean, baseURL: dir)
        DispatchQueue.main.asyncAfter(deadline: .now() + 30) { fputs("WKWebView timed out\n", stderr); exit(2) }
        NSApplication.shared.run()
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        let js = #"""
        (() => {
          const sql="SELECT '日本語 <raw>';", rawError='vendor diagnostic <raw> مرحبا';
          const editor=document.querySelector('#editor'); editor.value=sql;
          const languages=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
          const languageChecks=languages.map(language=>{
            SafeSqlI18n.setLanguage(language); document.documentElement.lang=language; document.documentElement.dir=SafeSqlI18n.direction();
            SafeSqlI18n.apply(document);
            return {language,label:document.querySelector('[data-i18n="settings"]').textContent,expected:SafeSqlI18n.translate('settings'),sql:editor.value,sqlDirection:getComputedStyle(editor).direction,rawError:SafeSqlI18n.translateText(rawError)};
          });
          const rows=[];
          for (const theme of ['dark','light']) for (const free of [false,true]) {
            document.documentElement.dataset.theme=theme; document.documentElement.dir='rtl'; document.documentElement.lang='ar';
            document.querySelector('#headerFreeBadge').hidden=!free;
            const root=document.querySelector('#appLogo'), veq=root.querySelector('.logo-veq'), sql=root.querySelector('.logo-sql'), badge=root.querySelector('#headerFreeBadge'), img=root.querySelector('img');
            const rect=e=>{const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height,right:r.right,bottom:r.bottom}};
            const v=rect(veq),s=rect(sql),b=rect(badge),a=rect(root);
            let parent=root.parentElement, clips=[]; let background=''; while(parent) {let color=getComputedStyle(parent).backgroundColor; if(color!=='rgba(0, 0, 0, 0)') {background=color; break;} parent=parent.parentElement;} parent=root.parentElement;
            while(parent) {const st=getComputedStyle(parent), r=parent.getBoundingClientRect(); if ((/(hidden|clip|scroll|auto)/.test(st.overflowX) && (v.x<r.left || s.right>r.right || (free && b.right>r.right))) || (/(hidden|clip|scroll|auto)/.test(st.overflowY) && (v.y<r.top || s.bottom>r.bottom || (free && b.bottom>r.bottom)))) clips.push(parent.tagName+'#'+parent.id); parent=parent.parentElement;}
            const dialog=document.querySelector('#businessCalendarDlg'), select=dialog.querySelector('select');
            const banner=document.createElement('div'),detail=document.createElement('bdi');
            banner.className='banner err'; detail.dir='auto'; detail.textContent='database error: <raw> (123)'; banner.appendChild(detail); document.body.appendChild(banner);
            rows.push({theme,free,veq:veq.textContent,sql:sql.textContent,veqColor:getComputedStyle(veq).color,sqlColor:getComputedStyle(sql).color,background,editorDirection:getComputedStyle(document.querySelector('#editor')).direction,badgeText:badge.textContent,fontSize:getComputedStyle(veq).fontSize,logo:a,veqRect:v,sqlRect:s,badgeRect:b,badgeVisible:getComputedStyle(badge).display!=='none',imageLoaded:img.complete&&img.naturalWidth>0,clippedBy:clips,arabicSelectFont:getComputedStyle(select).fontFamily,arabicErrorFont:getComputedStyle(banner).fontFamily,uiFont:getComputedStyle(document.body).fontFamily,diagnosticDirection:getComputedStyle(detail).direction,diagnosticText:detail.textContent,languageChecks});
            banner.remove();
          }
          return JSON.stringify(rows);
        })()
        """#
        webView.evaluateJavaScript(js) { value, error in
            if let error = error { fputs("JavaScript: \(error)\n", stderr); exit(3) }
            guard let text = value as? String else { fputs("No result\n", stderr); exit(4) }
            print(text)
            fflush(stdout)
            NSApplication.shared.terminate(nil)
        }
    }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { fputs("Navigation: \(error)\n", stderr); exit(5) }
}
let delegate = Check()
do { try delegate.start() } catch { fputs("\(error)\n", stderr); exit(1) }
