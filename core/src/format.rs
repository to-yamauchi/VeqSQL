//! SQLの文字列・コメント・識別子を保護しながら整形する。

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Literal,
    Punctuation,
    Comment,
}

#[derive(Clone)]
struct Token {
    text: String,
    lower: String,
    kind: Kind,
    newline: bool,
    phrase: bool,
}

fn keyword(s: &str) -> bool {
    " select from where and or not in is null like between join left right inner outer full cross on as group by order having limit offset top distinct union all insert into values update set delete create alter drop table view index begin commit rollback case when then else end exists asc desc with primary key using returning over partition natural true false default unique references constraint truncate any some cast "
        .contains(&format!(" {s} "))
}
fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii()
}
fn is_word(c: char) -> bool {
    is_word_start(c) || c.is_ascii_digit() || c == '$'
}

fn lex(sql: &str) -> Option<Vec<Token>> {
    let mut chars = sql.chars().peekable();
    let mut tokens: Vec<Token> = Vec::new();
    let mut newline = false;
    let mut separated = true;
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            newline |= c == '\n';
            separated = true;
            continue;
        }
        // 未対応の方言固有トークンは、意味を変えないよう元のSQLを返す。
        if matches!(c, '$' | '@' | '#')
            || (c == '?' && chars.peek().is_some_and(|ch| ch.is_ascii_digit()))
        {
            return None;
        }
        if c == '\'' && !separated && tokens.last().is_some_and(|t| t.kind == Kind::Word) {
            return None; // X'...'、N'...'、E'...' 等
        }
        let mut text = String::from(c);
        let kind;
        if (c == '-' && chars.peek() == Some(&'-')) || (c == '/' && chars.peek() == Some(&'*')) {
            let second = chars.next()?;
            text.push(second);
            if c == '-' {
                while chars.peek().is_some_and(|x| *x != '\n') {
                    text.push(chars.next()?);
                }
            } else {
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    text.push(ch);
                    if ch == '/' && chars.peek() == Some(&'*') {
                        return None;
                    }
                    if ch == '*' && chars.peek() == Some(&'/') {
                        text.push(chars.next()?);
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return None;
                }
            }
            kind = Kind::Comment;
        } else if matches!(c, '\'' | '"' | '`' | '[') {
            let end = if c == '[' { ']' } else { c };
            let mut closed = false;
            while let Some(ch) = chars.next() {
                text.push(ch);
                if ch == end {
                    if chars.peek() == Some(&end) {
                        text.push(chars.next()?);
                    } else {
                        closed = true;
                        break;
                    }
                } else if c == '\'' && ch == '\\' {
                    text.push(chars.next()?);
                }
            }
            if !closed {
                return None;
            }
            kind = Kind::Literal;
        } else if is_word_start(c) {
            while chars.peek().is_some_and(|ch| is_word(*ch)) {
                text.push(chars.next()?);
            }
            kind = Kind::Word;
        } else if c.is_ascii_digit() {
            while chars
                .peek()
                .is_some_and(|ch| ch.is_ascii_digit() || *ch == '.')
            {
                text.push(chars.next()?);
            }
            if chars.peek().is_some_and(|ch| matches!(ch, 'e' | 'E')) {
                text.push(chars.next()?);
                if chars.peek().is_some_and(|ch| matches!(ch, '+' | '-')) {
                    text.push(chars.next()?);
                }
                if !chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                    return None;
                }
                while chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                    text.push(chars.next()?);
                }
            } else if chars
                .peek()
                .is_some_and(|ch| ch.is_alphabetic() || *ch == '_')
            {
                return None;
            }
            kind = Kind::Literal;
        } else if c == ':' && chars.peek().is_some_and(|ch| is_word_start(*ch)) {
            while chars.peek().is_some_and(|ch| is_word(*ch)) {
                text.push(chars.next()?);
            }
            kind = Kind::Literal;
        } else {
            if let Some(&next) = chars.peek() {
                if matches!(
                    (c, next),
                    ('-', '>')
                        | ('<', '<')
                        | ('>', '>')
                        | ('!', '~')
                        | ('~', '~')
                        | (':', '=')
                        | ('&', '&')
                        | ('/', '/')
                        | ('*', '*')
                ) {
                    return None;
                }
                if matches!(
                    (c, next),
                    (':', ':') | ('<', '>') | ('<', '=') | ('>', '=') | ('!', '=') | ('|', '|')
                ) {
                    text.push(chars.next()?);
                }
            }
            kind = Kind::Punctuation;
        }
        let lower = text.to_ascii_lowercase();
        tokens.push(Token {
            text,
            lower,
            kind,
            newline,
            phrase: false,
        });
        newline = false;
        separated = false;
    }
    Some(tokens)
}

fn merge(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut iter = tokens.into_iter().peekable();
    while let Some(mut token) = iter.next() {
        if token.kind == Kind::Word {
            let next = match token.lower.as_str() {
                "group" | "order" | "partition" => Some("by"),
                "insert" => Some("into"),
                "delete" => Some("from"),
                "union" => Some("all"),
                _ => None,
            };
            if next.is_some_and(|s| {
                iter.peek()
                    .is_some_and(|t| t.kind == Kind::Word && t.lower == s)
            }) {
                if let Some(t) = iter.next() {
                    token.text.push(' ');
                    token.text.push_str(&t.text);
                    token.lower.push(' ');
                    token.lower.push_str(&t.lower);
                    token.phrase = true;
                }
            } else if matches!(
                token.lower.as_str(),
                "natural" | "left" | "right" | "inner" | "outer" | "full" | "cross" | "join"
            ) {
                let mut parts = vec![token.clone()];
                while iter.peek().is_some_and(|t| {
                    t.kind == Kind::Word
                        && matches!(
                            t.lower.as_str(),
                            "natural" | "left" | "right" | "inner" | "outer" | "full" | "cross"
                        )
                }) {
                    if let Some(t) = iter.next() {
                        parts.push(t);
                    }
                }
                if token.lower == "join"
                    || iter
                        .peek()
                        .is_some_and(|t| t.kind == Kind::Word && t.lower == "join")
                {
                    if token.lower != "join" {
                        if let Some(t) = iter.next() {
                            parts.push(t);
                        }
                    }
                    token.text = parts
                        .iter()
                        .map(|p| p.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    token.lower = "join".into();
                    token.phrase = true;
                } else {
                    result.extend(parts);
                    continue;
                }
            }
        }
        result.push(token);
    }
    result
}

#[derive(Default)]
struct Output {
    text: String,
    start: bool,
    level: usize,
}
impl Output {
    fn new() -> Self {
        Self {
            text: String::new(),
            start: true,
            level: 0,
        }
    }
    fn line(&mut self, level: usize) {
        while self.text.ends_with([' ', '\t']) {
            self.text.pop();
        }
        if !self.start && !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(&"    ".repeat(level));
        self.level = level;
        self.start = true;
    }
    fn put(&mut self, text: &str, no_space: bool) {
        if !self.start && !no_space {
            self.text.push(' ');
        }
        self.text.push_str(text);
        self.start = false;
    }
}

// SELECTごとに同じ括弧・CASE階層のカンマを数える。入れ子でも一度だけ走査する。
fn multiline_selects(tokens: &[Token]) -> Vec<bool> {
    let mut result = vec![false; tokens.len()];
    let mut stack: Vec<(usize, usize, usize)> = Vec::new();
    let (mut depth, mut cases) = (0usize, 0usize);
    for (i, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Comment {
            continue;
        }
        if token.kind == Kind::Word {
            match token.lower.as_str() {
                "case" => cases += 1,
                "end" => cases = cases.saturating_sub(1),
                "select" => stack.push((i, depth, cases)),
                "from" | "where" | "group by" | "having" | "order by" | "limit" | "offset"
                | "union" | "union all" | "into"
                    if stack
                        .last()
                        .is_some_and(|(_, d, c)| *d == depth && *c == cases) =>
                {
                    stack.pop();
                }
                _ => {}
            }
        }
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => {
                depth = depth.saturating_sub(1);
                while stack.last().is_some_and(|(_, d, _)| *d > depth) {
                    stack.pop();
                }
            }
            ";" => stack.clear(),
            "," => {
                if let Some(&(index, d, c)) = stack.last() {
                    if d == depth && c == cases {
                        result[index] = true;
                    }
                }
            }
            _ => {}
        }
    }
    result
}

/// SQLを整形して返す。閉じていない文字列などは元のまま返す。
pub fn format_sql(sql: &str) -> String {
    let Some(tokens) = lex(sql).map(merge) else {
        return sql.to_owned();
    };
    let multiline = multiline_selects(&tokens);
    let mut out = Output::new();
    let mut base = 0usize;
    let mut clause = String::new();
    let mut inline = 0usize;
    let mut cases = 0usize;
    let mut list_start = false;
    let mut expect_number = false;
    let mut between = false;
    let mut pending_newline = false;
    let mut statement_end = false;
    let mut stack: Vec<Option<(usize, String, usize)>> = Vec::new();
    let mut previous: Option<&Token> = None;
    for (i, token) in tokens.iter().enumerate() {
        let l = token.lower.as_str();
        let w = token.kind == Kind::Word;
        if statement_end {
            out.text.push('\n');
            out.start = false;
            out.line(0);
            statement_end = false;
        }
        if token.kind == Kind::Comment {
            if token.newline && !out.start {
                out.line(base + usize::from(!clause.is_empty()));
            }
            out.put(&token.text, false);
            if token.text.starts_with("--") {
                pending_newline = true;
            }
            previous = Some(token);
            continue;
        }
        if pending_newline {
            out.line(base + usize::from(!clause.is_empty()));
            pending_newline = false;
        }
        let text = if w && (keyword(l) || token.phrase) {
            token.text.to_uppercase()
        } else {
            token.text.clone()
        };
        if list_start && inline == 0 {
            if w && matches!(l, "distinct" | "all") {
                out.put(&text, false);
                previous = Some(token);
                continue;
            }
            if w && l == "top" {
                out.put(&text, false);
                expect_number = true;
                previous = Some(token);
                continue;
            }
            if expect_number && token.kind == Kind::Literal {
                expect_number = false;
                out.put(&text, false);
                previous = Some(token);
                continue;
            }
            expect_number = false;
            out.line(base + 1);
            list_start = false;
        }
        let no_space = matches!(token.text.as_str(), "," | ")" | ";" | "." | "::")
            || previous.is_some_and(|p| matches!(p.text.as_str(), "(" | "." | "::"))
            || (token.text == "("
                && previous.is_some_and(|p| {
                    (p.kind == Kind::Word
                        && !matches!(
                            p.lower.as_str(),
                            "in" | "and"
                                | "or"
                                | "on"
                                | "values"
                                | "as"
                                | "from"
                                | "join"
                                | "where"
                                | "select"
                                | "not"
                                | "exists"
                                | "using"
                                | "over"
                                | "by"
                                | "then"
                                | "else"
                                | "when"
                                | "case"
                                | "set"
                                | "having"
                                | "limit"
                                | "into"
                                | "union"
                                | "all"
                                | "any"
                                | "some"
                                | "like"
                                | "between"
                                | "is"
                                | "distinct"
                                | "returning"
                                | "update"
                                | "table"
                                | "end"
                                | "group by"
                                | "order by"
                                | "union all"
                                | "insert into"
                                | "delete from"
                        )
                        && !(clause == "insert into" && inline == 0))
                        || (p.kind == Kind::Literal && p.text.starts_with(['"', '`', '[']))
                }));
        if inline == 0
            && w
            && matches!(
                l,
                "select"
                    | "from"
                    | "where"
                    | "having"
                    | "limit"
                    | "offset"
                    | "values"
                    | "set"
                    | "returning"
                    | "update"
                    | "with"
                    | "group by"
                    | "order by"
                    | "union"
                    | "union all"
                    | "insert into"
                    | "delete from"
            )
        {
            out.line(base);
            out.put(&text, true);
            clause = l.into();
            if l == "select" {
                list_start = multiline[i];
            }
            if l == "set" {
                list_start = true;
            }
            previous = Some(token);
            continue;
        }
        if inline == 0 && w && l == "join" {
            out.line(base);
            out.put(&text, true);
            clause = "from".into();
            previous = Some(token);
            continue;
        }
        if w && l == "between" {
            between = true;
        }
        if inline == 0
            && w
            && matches!(l, "and" | "or")
            && matches!(clause.as_str(), "where" | "having" | "from")
        {
            if l == "and" && between {
                between = false;
            } else {
                out.line(base + 1);
            }
        }
        if w && l == "case" {
            cases += 1;
            inline += 1;
        }
        if w && l == "end" && cases > 0 {
            cases -= 1;
            inline = inline.saturating_sub(1);
        }
        match token.text.as_str() {
            ";" => {
                out.put(";", true);
                statement_end = true;
                base = 0;
                clause.clear();
                inline = 0;
                cases = 0;
                list_start = false;
                stack.clear();
            }
            "," => {
                out.put(",", true);
                if inline == 0 && matches!(clause.as_str(), "select" | "set") {
                    out.line(base + 1);
                }
            }
            "(" => {
                let sub = inline == 0
                    && tokens.get(i + 1).is_some_and(|t| {
                        t.kind == Kind::Word && matches!(t.lower.as_str(), "select" | "with")
                    });
                out.put("(", no_space);
                if sub {
                    stack.push(Some((base, clause.clone(), out.level)));
                    base = out.level + 1;
                    clause.clear();
                } else {
                    stack.push(None);
                    inline += 1;
                }
            }
            ")" => {
                if let Some(Some((old_base, old_clause, level))) = stack.pop() {
                    base = old_base;
                    clause = old_clause;
                    out.line(level);
                    out.put(")", true);
                } else {
                    inline = inline.saturating_sub(1);
                    out.put(")", true);
                }
            }
            _ => out.put(&text, no_space),
        }
        previous = Some(token);
    }
    out.text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden_and_idempotence() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../docs/specs/fixtures/format_cases.json"))
                .unwrap();
        for case in cases.as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let expected = case["expected"].as_str().unwrap();
            assert_eq!(format_sql(input), expected);
            assert_eq!(format_sql(expected), expected);
        }
    }
    #[test]
    fn preserves_literals_comments_and_unclosed_input() {
        assert_eq!(
            format_sql("select 'where ; and' from t"),
            "SELECT 'where ; and'\nFROM t"
        );
        assert!(format_sql("select 1 -- 末尾コメント\nfrom t").contains("1 -- 末尾コメント\n"));
        assert!(format_sql("select /* a */ 1").contains("/* a */"));
        assert!(format_sql("select 名前 from 表 -- 注釈").contains("名前"));
        assert_eq!(format_sql("select 'abc"), "select 'abc");
    }

    #[test]
    fn single_and_multiple_select_items() {
        for (sql, expected) in [
            ("select x from t", "SELECT x\nFROM t"),
            ("select distinct x from t", "SELECT DISTINCT x\nFROM t"),
            (
                "select coalesce(a,b) from t",
                "SELECT coalesce(a, b)\nFROM t",
            ),
            (
                "select case when a in (1,2) then 1 else 0 end from t",
                "SELECT CASE WHEN a IN (1, 2) THEN 1 ELSE 0 END\nFROM t",
            ),
            ("select a,b from t", "SELECT\n    a,\n    b\nFROM t"),
            (
                "select (select x from t), y from z",
                "SELECT\n    (\n        SELECT x\n        FROM t\n    ),\n    y\nFROM z",
            ),
        ] {
            assert_eq!(format_sql(sql), expected);
            assert_eq!(format_sql(expected), expected);
        }
    }

    #[test]
    fn unsupported_dialect_tokens_remain_unchanged() {
        for sql in [
            "select X'0102'",
            "select E'hello'",
            "select $1, $$from$$",
            "select ?1",
            "select data->>'key'",
            "select 0x1234",
            "select /* a /* nested */ b */ 1",
        ] {
            assert_eq!(format_sql(sql), sql);
        }
        assert!(format_sql("select 1e-3 from t").contains("1e-3"));
    }

    #[test]
    fn large_sql_completes() {
        let sql = "select x from t where a=1;".repeat(4_000);
        let start = std::time::Instant::now();
        let result = format_sql(&sql);
        eprintln!("{}文字の整形: {:?}", sql.chars().count(), start.elapsed());
        assert!(result.contains("WHERE a = 1;"));
    }
}
