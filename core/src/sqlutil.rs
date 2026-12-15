//! SQLの分割・種別判定・危険SQLの検出。

#[derive(Clone, Copy, PartialEq, Eq)]
enum St {
    Normal,
    Single,
    Double,
    Backtick,
    Bracket,
    Line,
    Block,
}

// Access uses #...# for dates, not MySQL-style line comments. Preserve one
// character per input character so statement/parameter offsets remain valid.
fn scan_access(sql: &str, keep_quoted: bool) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum AccessState {
        Normal,
        Single,
        Double,
        Bracket,
        Date,
        Line,
        Block,
    }
    use AccessState::*;
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut state = Normal;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let next = chars.get(i + 1).copied();
        match state {
            Normal => match (ch, next) {
                ('-', Some('-')) | ('/', Some('*')) => {
                    state = if ch == '-' { Line } else { Block };
                    out.push(' ');
                    out.push(' ');
                    i += 1;
                }
                ('\'', _) | ('"', _) | ('[', _) | ('#', _) => {
                    state = match ch {
                        '\'' => Single,
                        '"' => Double,
                        '[' => Bracket,
                        _ => Date,
                    };
                    out.push(if keep_quoted { ch } else { ' ' });
                }
                _ => out.push(ch),
            },
            Line => {
                if ch == '\n' || ch == '\r' {
                    state = Normal;
                    out.push(ch);
                } else {
                    out.push(' ');
                }
            }
            Block => {
                if ch == '*' && next == Some('/') {
                    out.push(' ');
                    out.push(' ');
                    i += 1;
                    state = Normal;
                } else {
                    out.push(if ch == '\n' || ch == '\r' { ch } else { ' ' });
                }
            }
            _ => {
                let terminator = match state {
                    Single => '\'',
                    Double => '"',
                    Bracket => ']',
                    Date => '#',
                    _ => '\0',
                };
                out.push(if keep_quoted { ch } else { ' ' });
                if ch == terminator {
                    if state != Date && next == Some(terminator) {
                        out.push(if keep_quoted { terminator } else { ' ' });
                        i += 1;
                    } else {
                        state = Normal;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

pub(crate) fn mask_access(sql: &str) -> String {
    scan_access(sql, false)
}
#[cfg(any(test, feature = "direct-worker", all(feature = "odbc", windows)))]
pub(crate) fn strip_access_comments(sql: &str) -> String {
    scan_access(sql, true)
}

/// コメントと文字列リテラルの中身を空白に置き換えた文字列を返す（長さは保たない）。
/// 解析（先頭キーワード・WHERE有無）に使う。
pub fn mask(sql: &str) -> String {
    let c: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut st = St::Normal;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        match st {
            St::Normal => match ch {
                '\'' => {
                    st = St::Single;
                    out.push(' ');
                }
                '"' => {
                    st = St::Double;
                    out.push(' ');
                }
                '`' => {
                    st = St::Backtick;
                    out.push(' ');
                }
                '[' => {
                    st = St::Bracket;
                    out.push(' ');
                }
                '-' if next == Some('-') => {
                    st = St::Line;
                    out.push(' ');
                    i += 1;
                }
                '#' => {
                    st = St::Line;
                    out.push(' ');
                }
                '/' if next == Some('*') => {
                    st = St::Block;
                    out.push(' ');
                    i += 1;
                }
                _ => out.push(ch),
            },
            St::Single => {
                if ch == '\'' {
                    if next == Some('\'') {
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                } else if ch == '\\' {
                    i += 1;
                }
                out.push(' ');
            }
            St::Double => {
                if ch == '"' {
                    if next == Some('"') {
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                }
                out.push(' ');
            }
            St::Backtick => {
                if ch == '`' {
                    st = St::Normal;
                }
                out.push(' ');
            }
            St::Bracket => {
                if ch == ']' {
                    st = St::Normal;
                }
                out.push(' ');
            }
            St::Line => {
                if ch == '\n' {
                    st = St::Normal;
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            St::Block => {
                if ch == '*' && next == Some('/') {
                    st = St::Normal;
                    i += 1;
                }
                out.push(' ');
            }
        }
        i += 1;
    }
    out
}

/// `;` で文を分割する（文字列・コメント内の `;` は無視）。空文は除く。
pub fn split_statements(sql: &str) -> Vec<String> {
    let c: Vec<char> = sql.chars().collect();
    let mut res = Vec::new();
    let mut cur = String::new();
    let mut st = St::Normal;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        cur.push(ch);
        match st {
            St::Normal => match ch {
                ';' => {
                    cur.pop();
                    push_stmt(&mut res, &mut cur);
                }
                '\'' => st = St::Single,
                '"' => st = St::Double,
                '`' => st = St::Backtick,
                '[' => st = St::Bracket,
                '-' if next == Some('-') => {
                    st = St::Line;
                    cur.push('-');
                    i += 1;
                }
                '#' => st = St::Line,
                '/' if next == Some('*') => {
                    st = St::Block;
                    cur.push('*');
                    i += 1;
                }
                _ => {}
            },
            St::Single => {
                if ch == '\'' {
                    if next == Some('\'') {
                        cur.push('\'');
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                } else if ch == '\\' {
                    if let Some(n) = next {
                        cur.push(n);
                        i += 1;
                    }
                }
            }
            St::Double => {
                if ch == '"' {
                    if next == Some('"') {
                        cur.push('"');
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                }
            }
            St::Backtick => {
                if ch == '`' {
                    st = St::Normal;
                }
            }
            St::Bracket => {
                if ch == ']' {
                    st = St::Normal;
                }
            }
            St::Line => {
                if ch == '\n' {
                    st = St::Normal;
                }
            }
            St::Block => {
                if ch == '*' && next == Some('/') {
                    cur.push('/');
                    i += 1;
                    st = St::Normal;
                }
            }
        }
        i += 1;
    }
    push_stmt(&mut res, &mut cur);
    res
}

// MySQLではSQLモードや `--` の後の空白によって文境界が変わる。
// 複数の解釈で境界が異なる場合、既存の汎用分割結果を実行してはいけない。
pub(crate) fn mysql_statement_boundaries_ambiguous(sql: &str) -> bool {
    let generic = mysql_scan(sql, false, true).0;
    let mysql = mysql_scan(sql, false, false).0;
    let no_backslash = mysql_scan(sql, true, false).0;
    generic != mysql || mysql != no_backslash
}

#[cfg(feature = "mysql")]
pub(crate) fn mysql_has_executable_comment(sql: &str) -> bool {
    mysql_scan(sql, false, true).1
        || mysql_scan(sql, false, false).1
        || mysql_scan(sql, true, false).1
}

fn mysql_scan(sql: &str, no_backslash: bool, generic: bool) -> (Vec<usize>, bool) {
    let chars: Vec<char> = sql.chars().collect();
    let mut boundaries = Vec::new();
    let mut executable_comment = false;
    let mut state = St::Normal;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let next = chars.get(i + 1).copied();
        match state {
            St::Normal => match ch {
                ';' => boundaries.push(i),
                '\'' => state = St::Single,
                '"' => state = St::Double,
                '`' => state = St::Backtick,
                '[' if generic => state = St::Bracket,
                '#' => state = St::Line,
                '-' if next == Some('-')
                    && (generic
                        || chars
                            .get(i + 2)
                            .is_none_or(|c| c.is_whitespace() || c.is_control())) =>
                {
                    state = St::Line;
                    i += 1;
                }
                '/' if next == Some('*') => {
                    if chars.get(i + 2) == Some(&'!')
                        || (chars.get(i + 2).is_some_and(|c| *c == 'M' || *c == 'm')
                            && chars.get(i + 3) == Some(&'!'))
                    {
                        executable_comment = true;
                    }
                    state = St::Block;
                    i += 1;
                }
                _ => {}
            },
            St::Single | St::Double => {
                let quote = if state == St::Single { '\'' } else { '"' };
                if ch == quote {
                    if next == Some(quote) {
                        i += 1;
                    } else {
                        state = St::Normal;
                    }
                } else if ch == '\\'
                    && !no_backslash
                    && (!generic || state == St::Single)
                    && next.is_some()
                {
                    i += 1;
                }
            }
            St::Backtick => {
                if ch == '`' {
                    if !generic && next == Some('`') {
                        i += 1;
                    } else {
                        state = St::Normal;
                    }
                }
            }
            St::Bracket => {
                if ch == ']' {
                    state = St::Normal;
                }
            }
            St::Line => {
                if ch == '\n' {
                    state = St::Normal;
                }
            }
            St::Block => {
                if ch == '*' && next == Some('/') {
                    state = St::Normal;
                    i += 1;
                }
            }
        }
        i += 1;
    }
    (boundaries, executable_comment)
}

fn push_stmt(res: &mut Vec<String>, cur: &mut String) {
    let t = cur.trim();
    // コメントだけの文は捨てる
    if !mask(t).trim().is_empty() {
        res.push(t.to_string());
    }
    cur.clear();
}

pub(crate) fn first_word_masked(masked: &str) -> String {
    masked
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('(')
        .to_ascii_lowercase()
}

pub(crate) fn starts_write_transaction(masked: &str, kind: crate::DbKind) -> bool {
    let mut words = masked
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|word| !word.is_empty());
    let first = words.next().unwrap_or("").to_ascii_lowercase();
    match first.as_str() {
        "insert" | "update" | "delete" | "merge" | "replace" | "upsert" => true,
        "truncate" => matches!(kind, crate::DbKind::Postgres | crate::DbKind::Mssql),
        "select"
            if matches!(
                kind,
                crate::DbKind::Postgres | crate::DbKind::Mssql | crate::DbKind::Odbc
            ) =>
        {
            words.any(|word| word.eq_ignore_ascii_case("into"))
        }
        "with" => words.any(|word| {
            [
                "insert", "update", "delete", "merge", "replace", "upsert", "into",
            ]
            .iter()
            .any(|keyword| word.eq_ignore_ascii_case(keyword))
        }),
        _ => false,
    }
}

pub(crate) fn can_implicitly_commit(masked: &str, kind: crate::DbKind) -> bool {
    let first = first_word_masked(masked);
    if matches!(kind, crate::DbKind::Mysql | crate::DbKind::Odbc)
        && matches!(
            first.as_str(),
            "alter" | "create" | "drop" | "grant" | "rename" | "revoke" | "truncate"
        )
    {
        return true;
    }
    if kind != crate::DbKind::Mysql {
        return false;
    }
    matches!(
        first.as_str(),
        "analyze"
            | "begin"
            | "cache"
            | "check"
            | "flush"
            | "install"
            | "load"
            | "lock"
            | "optimize"
            | "repair"
            | "reset"
            | "start"
            | "uninstall"
            | "unlock"
            | "xa"
    ) || (first == "set" && masked.to_ascii_lowercase().contains("autocommit"))
}

/// 結果セットを返す文か。
pub fn is_query(sql: &str) -> bool {
    is_query_masked(&mask(sql))
}

pub(crate) fn is_query_masked(masked: &str) -> bool {
    matches!(
        first_word_masked(masked).as_str(),
        "select"
            | "with"
            | "show"
            | "explain"
            | "describe"
            | "desc"
            | "pragma"
            | "values"
            | "table"
    )
}

/// SQLiteの読み取り専用設定に対する代入・括弧形式の変更を検出する。
pub(crate) fn changes_sqlite_query_only(sql: &str) -> bool {
    let masked = mask_keep_len(sql).to_ascii_lowercase();
    let raw = sql.to_ascii_lowercase();
    let prefix: String = masked
        .chars()
        .zip(raw.chars())
        .take_while(|(visible, _)| *visible != '(' && *visible != '=')
        .map(|(_, original)| original)
        .collect();
    masked.trim_start().starts_with("pragma")
        && (masked.contains('(') || masked.contains('='))
        && prefix.contains("query_only")
}

/// 読み取り専用接続で許可する文か。
pub fn is_read_only_safe(sql: &str) -> bool {
    is_read_only_safe_masked(&mask(sql))
}

/// マスク済みWITH文に、CTEの括弧の後でトップレベルSELECTがあるか。
/// 安全性と単一文の検査は呼び出し元で別途行う。
pub(crate) fn with_has_top_level_select(masked: &str) -> bool {
    let bytes = masked.as_bytes();
    let mut depth = 0usize;
    let mut closed_cte = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
                if depth == 0 {
                    closed_cte = true;
                }
                i += 1;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$'))
                {
                    i += 1;
                }
                if depth == 0 && closed_cte && bytes[start..i].eq_ignore_ascii_case(b"select") {
                    return true;
                }
            }
            _ => i += 1,
        }
    }
    false
}

/// ヒントかどうか曖昧な括弧内の同名語も安全側で拒否する。
/// 引用識別子、文字列、コメントは呼び出し前にマスクされる。
pub(crate) fn mssql_may_have_strong_lock_hint(masked: &str) -> bool {
    let bytes = masked.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$'))
                {
                    i += 1;
                }
                if depth > 0
                    && (start == 0 || !matches!(bytes[start - 1], b'@' | b'#' | b':'))
                    && [
                        b"UPDLOCK".as_slice(),
                        b"XLOCK",
                        b"TABLOCKX",
                        b"HOLDLOCK",
                        b"REPEATABLEREAD",
                        b"SERIALIZABLE",
                    ]
                    .iter()
                    .any(|hint| bytes[start..i].eq_ignore_ascii_case(hint))
                {
                    return true;
                }
            }
            _ => i += 1,
        }
    }
    false
}

/// PostgreSQL settings/functions need a token-aware check in addition to the DB transaction.
#[cfg(feature = "postgres")]
pub(crate) fn is_postgres_read_only_safe(sql: &str) -> bool {
    use sqlparser::{
        dialect::PostgreSqlDialect,
        tokenizer::{Token, Tokenizer},
    };
    if !is_read_only_safe_masked(&mask_postgres(sql)) {
        return false;
    }
    let Ok(tokens) = Tokenizer::new(&PostgreSqlDialect {}, sql).tokenize() else {
        return false;
    };
    let tokens: Vec<_> = tokens
        .into_iter()
        .filter(|t| !matches!(t, Token::Whitespace(_)))
        .collect();
    for (i, token) in tokens.iter().enumerate() {
        if matches!(token, Token::SemiColon) && i + 1 != tokens.len() {
            return false;
        }
        if let Token::Word(word) = token {
            if [
                "set_config",
                "nextval",
                "setval",
                "lo_create",
                "lo_creat",
                "lo_from_bytea",
                "lo_import",
                "lo_unlink",
                "lo_put",
                "lowrite",
                "lo_export",
            ]
            .iter()
            .any(|name| word.value.eq_ignore_ascii_case(name))
                && matches!(tokens.get(i + 1), Some(Token::LParen))
            {
                return false;
            }
            // U& quoted function names can spell a protected name with arbitrary escapes.
            // Unicode column/table identifiers remain usable; only function calls fail closed.
            if word.quote_style.is_none()
                && word.value.eq_ignore_ascii_case("u")
                && matches!(tokens.get(i + 1), Some(Token::Ampersand))
                && matches!(tokens.get(i + 2), Some(Token::Word(w)) if w.quote_style == Some('"'))
            {
                let mut next = i + 3;
                if matches!(tokens.get(next), Some(Token::Word(w)) if w.value.eq_ignore_ascii_case("uescape"))
                {
                    next += 2;
                }
                if matches!(tokens.get(next), Some(Token::LParen)) {
                    return false;
                }
            }
        }
    }
    true
}

#[cfg(all(test, feature = "postgres"))]
mod postgres_readonly_tests {
    use super::is_postgres_read_only_safe;
    #[test]
    fn settings_and_sequence_functions_are_rejected_as_calls() {
        for sql in [
            "SELECT set_config('default_transaction_read_only','off',false)",
            "SELECT pg_catalog.\"set_config\" /* gap */ ('x','y',false)",
            "SELECT nextval('s')",
            "WITH c AS (SELECT pg_catalog.setval('s',7)) SELECT * FROM c",
            "SET default_transaction_read_only=off",
            "RESET ALL",
            "BEGIN READ WRITE",
        ] {
            assert!(!is_postgres_read_only_safe(sql), "{sql}");
        }
    }
    #[test]
    fn quoted_unicode_function_names_fail_closed() {
        for sql in [
            r#"SELECT U&"\0073et_config"('x','y',false)"#,
            r#"SELECT pg_catalog.U&"!0073et_config" UESCAPE '!' ('x','y',false)"#,
        ] {
            assert!(!is_postgres_read_only_safe(sql), "{sql}");
        }
        assert!(is_postgres_read_only_safe(
            r#"SELECT U&"\0061" FROM public.t"#
        ));
    }
    #[test]
    fn literals_columns_comments_and_normal_queries_are_preserved() {
        for sql in [
            "SELECT 'set_config( nextval(' AS text",
            "SELECT $$set_config('x','y')$$",
            "SELECT set_config, nextval FROM t",
            "SELECT 1 /* set_config('x') */",
            "WITH c AS (SELECT 7) SELECT * FROM c",
            "SHOW transaction_read_only",
            "SELECT current_setting('transaction_read_only')",
            "EXPLAIN SELECT 7",
            "VALUES (7);",
            "SELECT :n::bigint",
        ] {
            assert!(is_postgres_read_only_safe(sql), "{sql}");
        }
    }
    #[test]
    fn direct_driver_does_not_accept_a_multi_statement_escape() {
        assert!(!is_postgres_read_only_safe("SELECT 1; COMMIT; SELECT 2"));
        assert!(is_postgres_read_only_safe("SELECT ';'"));
    }
}

#[cfg(test)]
mod readonly_sequence_tests {
    use super::{is_mssql_read_only_safe, mask_mssql};
    #[test]
    fn mssql_sequence_write_is_rejected_without_blocking_literals_and_identifiers() {
        for sql in [
            "SELECT NEXT VALUE FOR dbo.s",
            "SELECT NEXT/* gap */VALUE FOR dbo.s",
            "WITH c AS (SELECT NEXT VALUE FOR dbo.s n) SELECT * FROM c",
        ] {
            assert!(!is_mssql_read_only_safe(&mask_mssql(sql)), "{sql}");
        }
        for sql in [
            "SELECT 'NEXT VALUE FOR dbo.s'",
            "SELECT [next], [value], [for] FROM dbo.t",
            "SELECT ROW_NUMBER() OVER(ORDER BY id) FROM dbo.t",
        ] {
            assert!(is_mssql_read_only_safe(&mask_mssql(sql)), "{sql}");
        }
    }
}

pub(crate) fn is_read_only_safe_masked(masked: &str) -> bool {
    let m = masked.to_ascii_lowercase();
    let w = first_word_masked(masked);
    let words: Vec<&str> = m
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|word| !word.is_empty())
        .collect();
    let has_into = words.contains(&"into");
    let has_for_update = words.windows(2).any(|pair| pair == ["for", "update"]);
    match w.as_str() {
        "select" | "show" | "describe" | "desc" | "values" | "table" => {
            // SELECT ... INTO や FOR UPDATE は更新扱い
            !(has_into || has_for_update)
        }
        // EXPLAIN ANALYZE は説明対象の文を実行する。EXECUTE は準備済み文の
        // 中身をここで判定できないため、読み取り専用では安全側に拒否する。
        "explain" => {
            !has_for_update
                && !words.iter().any(|word| {
                    [
                        "insert", "update", "delete", "merge", "replace", "into", "execute",
                        "call", "create", "alter", "drop", "truncate",
                    ]
                    .contains(word)
                })
        }
        // WITH は後続がデータ更新の可能性があるため、更新キーワードを含まない場合のみ許可
        "with" => !words
            .iter()
            .any(|word| ["insert", "update", "delete", "merge", "into"].contains(word)),
        // PRAGMA は引数付き（=）の設定変更を拒否
        "pragma" => !m.contains('='),
        _ => false,
    }
}

/// T-SQLはセミコロンを使わずSELECTの後ろに更新文を続けられる。
pub(crate) fn is_mssql_read_only_safe(masked: &str) -> bool {
    let mut normalized: Vec<char> = masked.chars().collect();
    let mut i = 0;
    while i < normalized.len() {
        if matches!(normalized[i], ':' | '@' | '#') {
            normalized[i] = ' ';
            i += 1;
            while i < normalized.len()
                && (normalized[i].is_alphanumeric()
                    || matches!(normalized[i], '_' | '$' | '@' | '#'))
            {
                normalized[i] = ' ';
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    if !is_read_only_safe_masked(&normalized.iter().collect::<String>()) {
        return false;
    }
    let text: String = normalized.iter().collect();
    let words: Vec<_> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|w| !w.is_empty())
        .collect();
    if words.windows(3).any(|w| {
        w[0].eq_ignore_ascii_case("next")
            && w[1].eq_ignore_ascii_case("value")
            && w[2].eq_ignore_ascii_case("for")
    }) {
        return false;
    }
    let forbidden = [
        "insert", "update", "delete", "merge", "exec", "execute", "create", "alter", "drop",
        "truncate", "grant", "revoke", "deny", "backup", "restore", "dbcc",
    ];
    let chars = normalized;
    let mut start = 0;
    while start < chars.len() {
        if !(chars[start].is_alphanumeric() || chars[start] == '_' || chars[start] == '$') {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < chars.len()
            && (chars[end].is_alphanumeric() || chars[end] == '_' || chars[end] == '$')
        {
            end += 1;
        }
        let token: String = chars[start..end].iter().collect();
        if (start == 0 || !matches!(chars[start - 1], ':' | '@' | '#'))
            && forbidden
                .iter()
                .any(|word| token.eq_ignore_ascii_case(word))
        {
            return false;
        }
        start = end;
    }
    true
}

/// 危険なSQLの警告を返す。
pub fn analyze(sql: &str) -> Vec<String> {
    analyze_masked(&mask(sql))
}

pub(crate) fn analyze_masked(masked: &str) -> Vec<String> {
    let m = masked.to_ascii_lowercase();
    let w = first_word_masked(masked);
    let has_where = m.split_whitespace().any(|t| t == "where");
    let mut v = vec![];
    match w.as_str() {
        "update" if !has_where => v.push("WHERE句のないUPDATEです。全行が更新されます。".into()),
        "delete" if !has_where => v.push("WHERE句のないDELETEです。全行が削除されます。".into()),
        "drop" => v.push("DROP文です。オブジェクトが削除されます。".into()),
        "truncate" => v.push("TRUNCATE文です。全行が削除されます。".into()),
        _ => {}
    }
    v
}

/// プレースホルダの書式（DBごとに異なる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placeholder {
    /// `?`（SQLite / MySQL / ODBC）。出現ごとに引数が必要。
    Question,
    /// `$1, $2…`（PostgreSQL）。同名は同じ番号を再利用。
    Dollar,
    /// `@p1, @p2…`（SQL Server）。同名は同じ番号を再利用。
    AtP,
}

/// `:name` 形式のパラメータ名を出現順（重複なし）で返す。
/// 文字列・コメント・引用識別子の中、および `::`（PostgreSQLのキャスト）は対象外。
pub fn find_params(sql: &str) -> Vec<String> {
    scan_params(sql)
        .into_iter()
        .fold(Vec::new(), |mut acc, (_, _, n)| {
            if !acc.contains(&n) {
                acc.push(n);
            }
            acc
        })
}

/// (開始位置, 終了位置, 名前)。位置は `mask` 後の文字列（= 元の文字列と同じ文字位置）で数える。
fn scan_params(sql: &str) -> Vec<(usize, usize, String)> {
    scan_params_masked(&mask_keep_len(sql))
}

fn scan_params_masked(mask: &str) -> Vec<(usize, usize, String)> {
    let masked: Vec<char> = mask.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < masked.len() {
        if masked[i] == ':' {
            let prev = if i > 0 { Some(masked[i - 1]) } else { None };
            let prev_ok = !matches!(prev, Some(c) if c == ':' || c.is_alphanumeric() || c == '_');
            let next_is_start = masked
                .get(i + 1)
                .is_some_and(|c| c.is_alphabetic() || *c == '_');
            if prev_ok && next_is_start {
                let mut j = i + 1;
                while j < masked.len() && (masked[j].is_alphanumeric() || masked[j] == '_') {
                    j += 1;
                }
                out.push((i, j, masked[i + 1..j].iter().collect()));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `mask` と同じ規則でコメント・文字列を空白にするが、文字数を保つ。
pub(crate) fn mask_keep_len(sql: &str) -> String {
    mask_keep_len_for(sql, false, false, true)
}

/// SQLite does not treat backslash as an escape in string literals.
pub(crate) fn mask_sqlite_strings(sql: &str) -> String {
    mask_keep_len_for(sql, false, false, false)
}

pub(crate) fn mask_postgres(sql: &str) -> String {
    mask_keep_len_for(sql, true, false, true)
}

pub(crate) fn mask_postgres_standard_strings(sql: &str) -> String {
    mask_keep_len_for(sql, true, false, false)
}

pub(crate) fn mask_mssql(sql: &str) -> String {
    mask_keep_len_for(sql, false, true, true)
}

fn mask_keep_len_for(sql: &str, postgres: bool, mssql: bool, backslash_escape: bool) -> String {
    let c: Vec<char> = sql.chars().collect();
    let mut out: Vec<char> = c.clone();
    let mut st = St::Normal;
    let mut block_depth = 0usize;
    let mut single_backslash_escape = backslash_escape;
    let mut i = 0;
    while i < c.len() {
        if postgres
            && st == St::Normal
            && c[i] == '$'
            && (i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_' || c[i - 1] == '$'))
        {
            let mut end = i + 1;
            if c.get(end)
                .is_some_and(|ch| ch.is_alphabetic() || *ch == '_')
            {
                end += 1;
                while c
                    .get(end)
                    .is_some_and(|ch| ch.is_alphanumeric() || *ch == '_')
                {
                    end += 1;
                }
            }
            if c.get(end) == Some(&'$') {
                let delimiter = &c[i..=end];
                let body = end + 1;
                let close = (body..c.len()).find(|&pos| c[pos..].starts_with(delimiter));
                let stop = close.map_or(c.len(), |pos| pos + delimiter.len());
                for ch in &mut out[i..stop] {
                    if *ch != '\n' {
                        *ch = ' ';
                    }
                }
                i = stop;
                continue;
            }
        }
        let ch = c[i];
        let next = c.get(i + 1).copied();
        let blank = |k: usize, out: &mut Vec<char>| {
            if out[k] != '\n' {
                out[k] = ' ';
            }
        };
        match st {
            St::Normal => match ch {
                '\'' => {
                    st = St::Single;
                    let explicit_escape = postgres
                        && i > 0
                        && matches!(out[i - 1], 'e' | 'E')
                        && (i < 2
                            || !(out[i - 2].is_alphanumeric() || matches!(out[i - 2], '_' | '$')));
                    single_backslash_escape = backslash_escape || explicit_escape;
                    blank(i, &mut out);
                }
                '"' => {
                    st = St::Double;
                    blank(i, &mut out);
                }
                '`' if !postgres && !mssql => {
                    st = St::Backtick;
                    blank(i, &mut out);
                }
                '[' if !postgres => {
                    st = St::Bracket;
                    blank(i, &mut out);
                }
                '-' if next == Some('-') => {
                    st = St::Line;
                    blank(i, &mut out);
                    blank(i + 1, &mut out);
                    i += 1;
                }
                '#' if !postgres && !mssql => {
                    st = St::Line;
                    blank(i, &mut out);
                }
                '/' if next == Some('*') => {
                    st = St::Block;
                    block_depth = 1;
                    blank(i, &mut out);
                    blank(i + 1, &mut out);
                    i += 1;
                }
                _ => {}
            },
            St::Single => {
                blank(i, &mut out);
                if ch == '\'' {
                    if next == Some('\'') {
                        blank(i + 1, &mut out);
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                } else if !mssql && single_backslash_escape && ch == '\\' && i + 1 < c.len() {
                    blank(i + 1, &mut out);
                    i += 1;
                }
            }
            St::Double => {
                blank(i, &mut out);
                if ch == '"' {
                    if next == Some('"') {
                        blank(i + 1, &mut out);
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                }
            }
            St::Backtick => {
                blank(i, &mut out);
                if ch == '`' {
                    st = St::Normal;
                }
            }
            St::Bracket => {
                blank(i, &mut out);
                if ch == ']' {
                    if mssql && next == Some(']') {
                        blank(i + 1, &mut out);
                        i += 1;
                    } else {
                        st = St::Normal;
                    }
                }
            }
            St::Line => {
                if ch == '\n' {
                    st = St::Normal;
                } else {
                    blank(i, &mut out);
                }
            }
            St::Block => {
                blank(i, &mut out);
                if (postgres || mssql) && ch == '/' && next == Some('*') {
                    blank(i + 1, &mut out);
                    i += 1;
                    block_depth += 1;
                } else if ch == '*' && next == Some('/') {
                    blank(i + 1, &mut out);
                    i += 1;
                    block_depth -= 1;
                    if block_depth == 0 {
                        st = St::Normal;
                    }
                }
            }
        }
        i += 1;
    }
    out.into_iter().collect()
}

/// `:name` をDB用のプレースホルダに置換する。
/// 戻り値は (書き換え後SQL, 引数を渡す順の名前一覧)。
pub fn rewrite_params(sql: &str, style: Placeholder) -> (String, Vec<String>) {
    rewrite_params_found(sql, style, scan_params(sql))
}

pub(crate) fn rewrite_postgres_params(sql: &str) -> (String, Vec<String>) {
    rewrite_params_found(
        sql,
        Placeholder::Dollar,
        scan_params_masked(&mask_postgres(sql)),
    )
}

pub(crate) fn rewrite_mssql_params(sql: &str) -> (String, Vec<String>) {
    rewrite_params_found(sql, Placeholder::AtP, scan_params_masked(&mask_mssql(sql)))
}

pub(crate) fn rewrite_access_params(sql: &str) -> (String, Vec<String>) {
    rewrite_params_found(
        sql,
        Placeholder::Question,
        scan_params_masked(&mask_access(sql)),
    )
}

pub(crate) fn split_access_statements(sql: &str) -> Vec<String> {
    split_masked_statements(sql, &mask_access(sql))
}

fn rewrite_params_found(
    sql: &str,
    style: Placeholder,
    found: Vec<(usize, usize, String)>,
) -> (String, Vec<String>) {
    if found.is_empty() {
        return (sql.to_string(), vec![]);
    }
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut order: Vec<String> = Vec::new();
    let mut last = 0;
    for (s, e, name) in found {
        out.extend(&chars[last..s]);
        let idx = match style {
            Placeholder::Question => {
                order.push(name);
                None
            }
            _ => Some(match order.iter().position(|n| *n == name) {
                Some(p) => p + 1,
                None => {
                    order.push(name);
                    order.len()
                }
            }),
        };
        match (style, idx) {
            (Placeholder::Question, _) => out.push('?'),
            (Placeholder::Dollar, Some(n)) => out.push_str(&format!("${n}")),
            (Placeholder::AtP, Some(n)) => out.push_str(&format!("@p{n}")),
            _ => {}
        }
        last = e;
    }
    out.extend(&chars[last..]);
    (out, order)
}

pub(crate) fn split_postgres_statements(sql: &str) -> Vec<String> {
    split_masked_statements(sql, &mask_postgres(sql))
}

pub(crate) fn split_mssql_statements(sql: &str) -> Vec<String> {
    split_masked_statements(sql, &mask_mssql(sql))
}

fn split_masked_statements(sql: &str, masked: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let masked_chars: Vec<char> = masked.chars().collect();
    let mut result = Vec::new();
    let mut start = 0;
    for (i, ch) in masked_chars.iter().enumerate() {
        if *ch == ';' {
            if masked_chars[start..i].iter().any(|c| !c.is_whitespace()) {
                let stmt: String = chars[start..i].iter().collect();
                result.push(stmt.trim().to_string());
            }
            start = i + 1;
        }
    }
    if masked_chars[start..].iter().any(|c| !c.is_whitespace()) {
        let stmt: String = chars[start..].iter().collect();
        result.push(stmt.trim().to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_comments_dates_and_parameters_are_scanned_without_corrupting_literals() {
        let sql = "-- heading :ignored\nSELECT 'a--b', 'c/*d*/', #2026-11-20 12:34:56#, [a--b] FROM t /* :ignored ; */ WHERE x=:wanted; -- next\nSELECT :second";
        let statements = split_access_statements(sql);
        assert_eq!(statements.len(), 2);
        let (rewritten, names) = rewrite_access_params(&statements[0]);
        assert_eq!(names, vec!["wanted"]);
        let cleaned = strip_access_comments(&rewritten);
        assert!(cleaned.contains("'a--b'"));
        assert!(cleaned.contains("'c/*d*/'"));
        assert!(cleaned.contains("#2026-11-20 12:34:56#"));
        assert!(cleaned.contains("[a--b]"));
        assert!(cleaned.contains("x=?"));
        assert!(!cleaned.contains("heading"));
        assert!(!cleaned.contains("ignored"));
        assert_eq!(sql.chars().count(), mask_access(sql).chars().count());
        assert_eq!(
            sql.chars().count(),
            strip_access_comments(sql).chars().count()
        );
        assert_eq!(rewrite_access_params(&statements[1]).1, vec!["second"]);
    }

    #[test]
    fn mssql_read_only_rejects_semicolonless_following_update() {
        for sql in [
            "SELECT 1 DELETE FROM t",
            "SELECT 1 UPDATE t SET n=2",
            "SELECT 1 EXEC dangerous_proc",
            "SELECT 1 /* comment */ DROP TABLE t",
        ] {
            assert!(!is_mssql_read_only_safe(&mask_mssql(sql)), "{sql}");
        }
        for sql in [
            "SELECT 'DELETE FROM t'",
            "SELECT [delete] FROM t WHERE n=:update",
            "SELECT @update",
            "SELECT * FROM #delete",
            "SELECT * FROM ##update",
            "WITH c AS (SELECT * FROM #delete) SELECT * FROM c",
            "SELECT 1 /* DROP TABLE t */",
        ] {
            assert!(is_mssql_read_only_safe(&mask_mssql(sql)), "{sql}");
        }
    }

    #[cfg(feature = "mysql")]
    #[test]
    fn mysql_finds_executable_comments_outside_strings_and_comments() {
        assert!(mysql_has_executable_comment(
            "SELECT 1 /*! INTO OUTFILE 'x' */"
        ));
        assert!(mysql_has_executable_comment(
            "SELECT 1 /*M! INTO OUTFILE 'x' */"
        ));
        assert!(!mysql_has_executable_comment(
            "SELECT '/*! text */', 1 /* regular */"
        ));
        assert!(!mysql_has_executable_comment(
            "SELECT 1 -- /*! ordinary comment */\n"
        ));
    }

    #[test]
    fn mysql_rejects_mode_dependent_or_comment_dependent_boundaries() {
        assert!(mysql_statement_boundaries_ambiguous(
            r"UPDATE t SET note='abc\'; UPDATE t SET n=2;"
        ));
        assert!(mysql_statement_boundaries_ambiguous(
            r#"UPDATE t SET note="abc\"; UPDATE t SET n=2;"#
        ));
        assert!(mysql_statement_boundaries_ambiguous(
            "UPDATE t SET n=n--1; UPDATE t SET n=2;"
        ));
        assert!(!mysql_statement_boundaries_ambiguous(
            "SELECT 'a; b'; SELECT 2;"
        ));
        assert!(!mysql_statement_boundaries_ambiguous(
            "SELECT 'it''s'; -- comment;\n SELECT 2;"
        ));
        assert!(!mysql_statement_boundaries_ambiguous(
            "SELECT `semi;colon`; SELECT 2;"
        ));
    }

    #[test]
    fn mssql_temporary_tables_and_escaped_bracket_identifiers() {
        let sql = "SELECT [列]];:ignored] FROM #temp WHERE x=:value; SELECT ':hidden'";
        let statements = split_mssql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(
            rewrite_mssql_params(&statements[0]),
            (
                "SELECT [列]];:ignored] FROM #temp WHERE x=@p1".into(),
                vec!["value".into()]
            )
        );
        assert!(!is_read_only_safe_masked(&mask_mssql(
            "SELECT * FROM #temp INTO other"
        )));
        assert!(is_query_masked(&mask_mssql(
            "/* 外 /* 中 */ 外 */ SELECT 1"
        )));
        assert_eq!(split_mssql_statements("SELECT '\\'; SELECT 2").len(), 2);
        assert_eq!(
            split_statements("SELECT 1 # comment ; ignored\n; SELECT 2").len(),
            2
        );
    }

    #[test]
    fn postgres_operators_arrays_and_nested_comments() {
        let sql =
            "SELECT 7 # 2, ARRAY[:index] /* outer /* :hidden; */ still :hidden; */; SELECT :next";
        let statements = split_postgres_statements(sql);
        assert_eq!(statements.len(), 2);
        let (rewritten, names) = rewrite_postgres_params(&statements[0]);
        assert!(rewritten.contains("ARRAY[$1]"));
        assert_eq!(names, ["index"]);
        assert_eq!(rewrite_postgres_params(&statements[1]).1, ["next"]);
        assert!(split_postgres_statements("/* outer /* nested */ comment */ ;").is_empty());
        assert!(is_read_only_safe_masked(&mask_postgres("SELECT 7 # 2")));
        assert!(!is_read_only_safe_masked(&mask_postgres(
            "SELECT 7 # 2 INTO target"
        )));
        assert!(analyze_masked(&mask_postgres("UPDATE t SET n=7 # 2 WHERE id=1")).is_empty());
        assert_eq!(
            analyze_masked(&mask_postgres("UPDATE t SET n=7 # 2 /* WHERE id=1 */")).len(),
            1
        );
        assert!(find_params("SELECT 7 # :ignored").is_empty());
        assert!(is_query_masked(&mask_postgres(
            "/* outer /* inner */ end */ SELECT 1"
        )));
    }

    #[test]
    fn postgres_dollar_quotes_protect_statements_and_parameters() {
        let sql = "CREATE FUNCTION f() RETURNS text AS $本体$ BEGIN RETURN ':ignored;'''; END $本体$ LANGUAGE plpgsql; SELECT :actual, $$:hidden;$$, :actual";
        let statements = split_postgres_statements(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].contains("RETURN ':ignored;'''; END"));
        let (rewritten, names) = rewrite_postgres_params(&statements[1]);
        assert_eq!(rewritten, "SELECT $1, $$:hidden;$$, $1");
        assert_eq!(names, ["actual"]);
        assert_eq!(rewrite_postgres_params(&statements[0]).1.len(), 0);
        assert_eq!(split_postgres_statements("select foo$tag$, :x;").len(), 1);
        assert_eq!(rewrite_postgres_params("select foo$tag$, :x").1, ["x"]);
        assert_eq!(rewrite_postgres_params("select $1, :x").1, ["x"]);
        assert!(rewrite_postgres_params("select $tag$ :x; unclosed")
            .1
            .is_empty());
        assert_eq!(
            rewrite_params("select $$:x$$", Placeholder::Question).1,
            ["x"]
        );
        assert!(is_read_only_safe(&mask_postgres("SELECT $$ INTO $$")));
        assert_eq!(
            analyze(&mask_postgres("UPDATE t SET x=$$ where $$")).len(),
            1
        );
    }

    #[test]
    fn split_ignores_semicolon_in_string_and_comment() {
        let s = "select ';' ; -- a;b\nselect 2; /* x;y */ select 3";
        let v = split_statements(s);
        assert_eq!(v.len(), 3);
        assert!(v[0].starts_with("select ';'"));
    }

    #[test]
    fn comment_only_is_dropped() {
        assert!(split_statements("-- hi\n;  ;").is_empty());
    }

    #[test]
    fn detect_query() {
        assert!(is_query("  /* c */ SELECT 1"));
        assert!(is_query("(select 1)"));
        assert!(!is_query("update t set a=1"));
    }

    #[test]
    fn warn_no_where() {
        assert_eq!(analyze("delete from t").len(), 1);
        assert!(analyze("delete from t where id=1").is_empty());
        // 文字列中の where は無視
        assert_eq!(analyze("update t set a='where'").len(), 1);
    }

    #[test]
    fn read_only_guard() {
        assert!(is_read_only_safe("select 1"));
        assert!(!is_read_only_safe("delete from t"));
        assert!(!is_read_only_safe("select * into x from t"));
        assert!(!is_read_only_safe("with a as (select 1) delete from t"));
        assert!(!is_read_only_safe("pragma foreign_keys = off"));
        for sql in [
            "EXPLAIN ANALYZE DELETE FROM t",
            "EXPLAIN (ANALYZE, BUFFERS) UPDATE t SET x=1",
            "EXPLAIN ANALYZE WITH x AS (DELETE FROM t RETURNING *) SELECT * FROM x",
            "EXPLAIN EXECUTE prepared_statement",
        ] {
            assert!(!is_read_only_safe(sql), "{sql}");
        }
        assert!(is_read_only_safe("EXPLAIN ANALYZE SELECT 'delete'"));
        for sql in [
            "SELECT *\nINTO copy FROM original",
            "SELECT * INTO\ncopy FROM original",
            "SELECT * FROM t FOR\nUPDATE",
            "SELECT * FROM t FOR /*comment*/ UPDATE",
            "WITH x AS (SELECT 1) SELECT *\nINTO copy FROM x",
        ] {
            assert!(!is_read_only_safe(sql), "{sql}");
        }
        assert!(is_read_only_safe("SELECT 'into' AS value FROM t"));
        assert!(is_read_only_safe(
            "WITH x AS (SELECT updated_at FROM t) SELECT * FROM x"
        ));
    }

    #[test]
    fn params_found_outside_strings_and_casts() {
        let sql =
            "select :a, ':not', x::int, 'a:b' from t where id = :id and n = :a -- :c\n and m = :m2";
        assert_eq!(find_params(sql), vec!["a", "id", "m2"]);
    }

    #[test]
    fn rewrite_each_style() {
        let sql = "select * from t where a = :x and b = :y or c = :x";
        let (q, o) = rewrite_params(sql, Placeholder::Question);
        assert_eq!(q, "select * from t where a = ? and b = ? or c = ?");
        assert_eq!(o, vec!["x", "y", "x"]);
        let (q, o) = rewrite_params(sql, Placeholder::Dollar);
        assert_eq!(q, "select * from t where a = $1 and b = $2 or c = $1");
        assert_eq!(o, vec!["x", "y"]);
        let (q, _) = rewrite_params(sql, Placeholder::AtP);
        assert!(q.contains("@p1") && q.contains("@p2"));
    }

    #[test]
    fn rewrite_keeps_japanese_text() {
        let (q, _) = rewrite_params("select '日本語:x', :名前", Placeholder::Question);
        assert_eq!(q, "select '日本語:x', ?");
    }
}
