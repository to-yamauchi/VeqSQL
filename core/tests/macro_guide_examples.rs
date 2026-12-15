#![cfg(feature = "pro-macros")]

#[test]
#[ignore = "requires VEQSQL_GUIDE_PATH pointing to the staged or published HTML"]
fn all_complete_guide_examples_parse_as_current_macro_syntax() {
    let file = std::env::var_os("VEQSQL_GUIDE_PATH").expect("VEQSQL_GUIDE_PATH");
    let html = std::fs::read_to_string(file).expect("read guide");
    let mut count = 0;
    for fragment in html.split("<pre><code>").skip(1) {
        let Some((code, _)) = fragment.split_once("</code></pre>") else { panic!("unclosed code block"); };
        if !code.trim_start().starts_with("veqsql-macro") { continue; }
        let source = code.replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&").replace("&quot;", "\"");
        assert!(source.starts_with("veqsql-macro 2"), "legacy macro in example {count}");
        safesql_core::macro_language::parse(&source).unwrap_or_else(|error| panic!("example {}: {:?}", count + 1, error));
        count += 1;
    }
    assert!(count >= 10, "expected Japanese and English examples, found {count}");
}
