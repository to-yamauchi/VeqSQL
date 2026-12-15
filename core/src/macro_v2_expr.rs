//! Bounded expression parser for the next macro language. It is not wired into
//! the v1 parser or runner; unsupported scripts remain rejected until v2 is ready.

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) enum Expr {
    Integer(i64),
    Decimal(String),
    Text(String),
    Bool(bool),
    Null,
    Name(String),
    Field(String, String),
    DecimalCast(Box<Expr>),
    DateCast(Box<Expr>),
    DateTimeCast(Box<Expr>),
    Compare(Box<Expr>, Op, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub(crate) enum Op {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Text(String),
    Integer(i64),
    Decimal(String),
    Dot,
    Open,
    Close,
    Op(Op),
}

fn tokenize(source: &str) -> Result<Vec<Token>, &'static str> {
    if source.len() > 16_384 {
        return Err("expression too large");
    }
    let mut iter = source.char_indices().peekable();
    let mut tokens = Vec::new();
    while let Some((start, ch)) = iter.next() {
        if ch.is_whitespace() {
            continue;
        }
        let token = match ch {
            '(' => Token::Open,
            ')' => Token::Close,
            '.' => Token::Dot,
            '=' => Token::Op(Op::Equal),
            '<' => match iter.peek().map(|p| p.1) {
                Some('=') => {
                    iter.next();
                    Token::Op(Op::LessEqual)
                }
                Some('>') => {
                    iter.next();
                    Token::Op(Op::NotEqual)
                }
                _ => Token::Op(Op::Less),
            },
            '>' => {
                if iter.peek().is_some_and(|p| p.1 == '=') {
                    iter.next();
                    Token::Op(Op::GreaterEqual)
                } else {
                    Token::Op(Op::Greater)
                }
            }
            '"' => {
                let mut escaped = false;
                let mut end = None;
                for (pos, c) in iter.by_ref() {
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    if c == '\\' {
                        escaped = true;
                        continue;
                    }
                    if c == '"' {
                        end = Some(pos + 1);
                        break;
                    }
                }
                let end = end.ok_or("unterminated string")?;
                let value: String =
                    serde_json::from_str(&source[start..end]).map_err(|_| "invalid string")?;
                Token::Text(value)
            }
            c if c.is_ascii_digit() || c == '-' => {
                let mut end = start + c.len_utf8();
                while let Some(&(pos, next)) = iter.peek() {
                    if !next.is_ascii_digit() {
                        break;
                    }
                    iter.next();
                    end = pos + next.len_utf8();
                }
                if iter.peek().is_some_and(|p| p.1 == '.') {
                    iter.next();
                    let mut fractional_digits = 0;
                    while let Some(&(pos, next)) = iter.peek() {
                        if !next.is_ascii_digit() {
                            break;
                        }
                        iter.next();
                        end = pos + next.len_utf8();
                        fractional_digits += 1;
                    }
                    if fractional_digits == 0 {
                        return Err("invalid decimal");
                    }
                    let text = &source[start..end];
                    rust_decimal::Decimal::from_str_exact(text).map_err(|_| "invalid decimal")?;
                    Token::Decimal(text.to_owned())
                } else {
                    Token::Integer(source[start..end].parse().map_err(|_| "invalid integer")?)
                }
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = start + c.len_utf8();
                while let Some(&(pos, next)) = iter.peek() {
                    if !(next.is_alphanumeric() || next == '_') {
                        break;
                    }
                    iter.next();
                    end = pos + next.len_utf8();
                }
                Token::Word(source[start..end].to_owned())
            }
            _ => return Err("invalid expression character"),
        };
        tokens.push(token);
        if tokens.len() > 512 {
            return Err("expression too complex");
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}
impl Parser {
    fn word(&mut self, word: &str) -> bool {
        if matches!(self.tokens.get(self.pos), Some(Token::Word(w)) if w.eq_ignore_ascii_case(word))
        {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<Expr, &'static str> {
        self.depth += 1;
        if self.depth > 32 {
            return Err("expression nesting limit");
        }
        let value = self.or();
        self.depth -= 1;
        value
    }
    fn or(&mut self) -> Result<Expr, &'static str> {
        let mut value = self.and()?;
        while self.word("or") {
            value = Expr::Or(Box::new(value), Box::new(self.and()?));
        }
        Ok(value)
    }
    fn and(&mut self) -> Result<Expr, &'static str> {
        let mut value = self.comparison()?;
        while self.word("and") {
            value = Expr::And(Box::new(value), Box::new(self.comparison()?));
        }
        Ok(value)
    }
    fn comparison(&mut self) -> Result<Expr, &'static str> {
        let left = self.atom()?;
        if let Some(Token::Op(op)) = self.tokens.get(self.pos).cloned() {
            self.pos += 1;
            Ok(Expr::Compare(Box::new(left), op, Box::new(self.atom()?)))
        } else {
            Ok(left)
        }
    }
    fn atom(&mut self) -> Result<Expr, &'static str> {
        let token = self
            .tokens
            .get(self.pos)
            .cloned()
            .ok_or("expected expression")?;
        self.pos += 1;
        match token {
            Token::Integer(value) => Ok(Expr::Integer(value)),
            Token::Decimal(value) => Ok(Expr::Decimal(value)),
            Token::Text(value) => Ok(Expr::Text(value)),
            Token::Word(w) if w.eq_ignore_ascii_case("true") => Ok(Expr::Bool(true)),
            Token::Word(w) if w.eq_ignore_ascii_case("false") => Ok(Expr::Bool(false)),
            Token::Word(w) if w.eq_ignore_ascii_case("null") => Ok(Expr::Null),
            Token::Word(w)
                if w.eq_ignore_ascii_case("today")
                    || w.eq_ignore_ascii_case("now")
                    || w.eq_ignore_ascii_case("differences") =>
            {
                Ok(Expr::Name(w.to_ascii_lowercase()))
            }
            Token::Word(w)
                if ["decimal", "date", "datetime"]
                    .iter()
                    .any(|name| w.eq_ignore_ascii_case(name))
                    && matches!(self.tokens.get(self.pos), Some(Token::Open)) =>
            {
                self.pos += 1;
                let arg = Box::new(self.expr()?);
                if !matches!(self.tokens.get(self.pos), Some(Token::Close)) {
                    return Err("missing closing parenthesis");
                }
                self.pos += 1;
                if w.eq_ignore_ascii_case("decimal") {
                    Ok(Expr::DecimalCast(arg))
                } else if w.eq_ignore_ascii_case("date") {
                    Ok(Expr::DateCast(arg))
                } else {
                    Ok(Expr::DateTimeCast(arg))
                }
            }
            Token::Word(w) if matches!(self.tokens.get(self.pos), Some(Token::Dot)) => {
                self.pos += 1;
                let Some(Token::Word(field)) = self.tokens.get(self.pos).cloned() else {
                    return Err("expected field");
                };
                self.pos += 1;
                Ok(Expr::Field(w, field))
            }
            Token::Word(w) => Ok(Expr::Name(w)),
            Token::Open => {
                let value = self.expr()?;
                if !matches!(self.tokens.get(self.pos), Some(Token::Close)) {
                    return Err("missing closing parenthesis");
                }
                self.pos += 1;
                Ok(value)
            }
            _ => Err("expected expression"),
        }
    }
}

pub(crate) fn parse(source: &str) -> Result<Expr, &'static str> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        pos: 0,
        depth: 0,
    };
    let value = parser.expr()?;
    if parser.pos != parser.tokens.len() {
        return Err("unexpected expression token");
    }
    Ok(value)
}

/// Values are not coerced across types: a failed comparison must never turn
/// into a surprising true/false result in an unattended macro.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Scalar {
    Null,
    Bool(bool),
    Integer(i64),
    Decimal(rust_decimal::Decimal),
    Float(f64),
    Text(String),
    Date(chrono::NaiveDate),
    DateTime(chrono::NaiveDateTime),
}

#[derive(Default)]
pub(crate) struct Environment {
    pub values: std::collections::HashMap<String, Scalar>,
    pub rows: std::collections::HashMap<String, std::collections::HashMap<String, Scalar>>,
}

impl Environment {
    pub fn eval(&self, expr: &Expr) -> Result<Scalar, &'static str> {
        use std::cmp::Ordering;
        match expr {
            Expr::Integer(v) => Ok(Scalar::Integer(*v)),
            Expr::Decimal(v) => Ok(Scalar::Decimal(
                rust_decimal::Decimal::from_str_exact(v).map_err(|_| "invalid decimal")?,
            )),
            Expr::Text(v) => Ok(Scalar::Text(v.clone())),
            Expr::Bool(v) => Ok(Scalar::Bool(*v)),
            Expr::Null => Ok(Scalar::Null),
            Expr::Name(name) => self.values.get(name).cloned().ok_or("unknown variable"),
            Expr::Field(row, field) => self
                .rows
                .get(row)
                .and_then(|v| v.get(field))
                .cloned()
                .ok_or("unknown row or column"),
            Expr::DecimalCast(value) => match self.eval(value)? {
                Scalar::Integer(n) => Ok(Scalar::Decimal(n.into())),
                Scalar::Decimal(n) => Ok(Scalar::Decimal(n)),
                Scalar::Text(s) => Ok(Scalar::Decimal(
                    rust_decimal::Decimal::from_str_exact(&s).map_err(|_| "invalid decimal")?,
                )),
                Scalar::Float(n) if n.is_finite() => Ok(Scalar::Decimal(
                    rust_decimal::Decimal::from_str_exact(&n.to_string())
                        .map_err(|_| "invalid decimal")?,
                )),
                _ => Err("invalid decimal conversion"),
            },
            Expr::DateCast(value) => match self.eval(value)? {
                Scalar::Text(s) => Ok(Scalar::Date(
                    chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                        .map_err(|_| "invalid date")?,
                )),
                Scalar::Date(d) => Ok(Scalar::Date(d)),
                _ => Err("invalid date conversion"),
            },
            Expr::DateTimeCast(value) => match self.eval(value)? {
                Scalar::Text(s) => Ok(Scalar::DateTime(
                    chrono::NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S")
                        .map_err(|_| "invalid datetime")?,
                )),
                Scalar::DateTime(d) => Ok(Scalar::DateTime(d)),
                _ => Err("invalid datetime conversion"),
            },
            Expr::And(left, right) => {
                if !self.condition(left)? {
                    Ok(Scalar::Bool(false))
                } else {
                    Ok(Scalar::Bool(self.condition(right)?))
                }
            }
            Expr::Or(left, right) => {
                if self.condition(left)? {
                    Ok(Scalar::Bool(true))
                } else {
                    Ok(Scalar::Bool(self.condition(right)?))
                }
            }
            Expr::Compare(left, op, right) => {
                let left = self.eval(left)?;
                let right = self.eval(right)?;
                // NULL has explicit equality semantics; ordering it is an error.
                if left == Scalar::Null || right == Scalar::Null {
                    return match op {
                        Op::Equal => Ok(Scalar::Bool(left == right)),
                        Op::NotEqual => Ok(Scalar::Bool(left != right)),
                        _ => Err("cannot order null"),
                    };
                }
                let order = match (&left, &right) {
                    (Scalar::Integer(a), Scalar::Integer(b)) => Some(a.cmp(b)),
                    (Scalar::Decimal(a), Scalar::Decimal(b)) => Some(a.cmp(b)),
                    (Scalar::Integer(a), Scalar::Decimal(b)) => {
                        Some(rust_decimal::Decimal::from(*a).cmp(b))
                    }
                    (Scalar::Decimal(a), Scalar::Integer(b)) => {
                        Some(a.cmp(&rust_decimal::Decimal::from(*b)))
                    }
                    (Scalar::Float(a), Scalar::Float(b)) => a.partial_cmp(b),
                    // REAL values are already approximate. Compare the shortest
                    // round-trippable decimal representation rather than
                    // converting an exact decimal to a potentially lossy f64.
                    (Scalar::Float(a), Scalar::Decimal(b)) if a.is_finite() => {
                        rust_decimal::Decimal::from_str_exact(&a.to_string())
                            .ok()
                            .map(|a| a.cmp(b))
                    }
                    (Scalar::Decimal(a), Scalar::Float(b)) if b.is_finite() => {
                        rust_decimal::Decimal::from_str_exact(&b.to_string())
                            .ok()
                            .map(|b| a.cmp(&b))
                    }
                    (Scalar::Float(a), Scalar::Integer(b))
                        if b.unsigned_abs() <= 9_007_199_254_740_992 =>
                    {
                        a.partial_cmp(&(*b as f64))
                    }
                    (Scalar::Integer(a), Scalar::Float(b))
                        if a.unsigned_abs() <= 9_007_199_254_740_992 =>
                    {
                        (*a as f64).partial_cmp(b)
                    }
                    (Scalar::Text(a), Scalar::Text(b)) => Some(a.cmp(b)),
                    (Scalar::Bool(a), Scalar::Bool(b)) => Some(a.cmp(b)),
                    (Scalar::Date(a), Scalar::Date(b)) => Some(a.cmp(b)),
                    (Scalar::DateTime(a), Scalar::DateTime(b)) => Some(a.cmp(b)),
                    _ => None,
                }
                .ok_or("incompatible comparison")?;
                Ok(Scalar::Bool(match op {
                    Op::Equal => order == Ordering::Equal,
                    Op::NotEqual => order != Ordering::Equal,
                    Op::Less => order == Ordering::Less,
                    Op::LessEqual => order != Ordering::Greater,
                    Op::Greater => order == Ordering::Greater,
                    Op::GreaterEqual => order != Ordering::Less,
                }))
            }
        }
    }
    pub fn condition(&self, expr: &Expr) -> Result<bool, &'static str> {
        match self.eval(expr)? {
            Scalar::Bool(value) => Ok(value),
            _ => Err("condition must be boolean"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_unicode_fields_and_boolean_precedence() {
        let result =
            parse("売上.金額 >= 基準金額 and (売上.状態 = \"確定\" or 売上.状態 = \"入金済\")")
                .unwrap();
        assert!(matches!(result, Expr::And(_, _)));
        assert!(matches!(
            parse("true or false and false").unwrap(),
            Expr::Or(_, _)
        ));
    }
    #[test]
    fn rejects_incomplete_or_ambiguous_expressions() {
        for expr in [
            "売上.",
            "a >=",
            "a = b = c",
            "(true",
            "1.",
            "a or",
            "\"unterminated",
        ] {
            assert!(parse(expr).is_err(), "{expr}");
        }
        assert!(parse(&format!("{}true{}", "(".repeat(33), ")".repeat(33))).is_err());
    }
    #[test]
    fn strings_are_decoded_and_integer_overflow_is_rejected() {
        assert_eq!(parse(r#""a\"b""#).unwrap(), Expr::Text("a\"b".into()));
        assert!(parse("9223372036854775808").is_err());
        assert_eq!(parse("-1").unwrap(), Expr::Integer(-1));
    }

    #[test]
    fn evaluates_fields_short_circuits_and_rejects_unsafe_coercion() {
        let mut env = Environment::default();
        env.values.insert("基準".into(), Scalar::Integer(1_000_000));
        env.rows.insert(
            "売上".into(),
            [("金額".into(), Scalar::Integer(1_200_000))].into(),
        );
        assert!(env.condition(&parse("売上.金額 >= 基準").unwrap()).unwrap());
        assert!(!env
            .condition(&parse("false and 不明 = 1").unwrap())
            .unwrap());
        assert!(env.condition(&parse("true or 不明 = 1").unwrap()).unwrap());
        assert!(env.condition(&parse("売上.不存在 = 1").unwrap()).is_err());
        assert!(env
            .condition(&parse("基準 = \"1000000\"").unwrap())
            .is_err());
        assert!(env.condition(&parse("null > 0").unwrap()).is_err());
        assert!(env.condition(&parse("null = null").unwrap()).unwrap());
        assert!(env.condition(&parse("1").unwrap()).is_err());
    }

    #[test]
    fn exact_decimal_and_date_comparisons_require_explicit_conversions() {
        let mut env = Environment::default();
        env.values.insert("real".into(), Scalar::Float(100.10));
        for expression in [
            "0.10 = decimal(\"0.1\")",
            "decimal(\"9007199254740993.01\") > 9007199254740993",
            "date(\"2026-12-01\") > date(\"2026-11-30\")",
            "datetime(\"2026-11-30 13:00:00\") > datetime(\"2026-11-30 12:59:59\")",
            "real = 100.10",
            "100.11 > real",
        ] {
            assert!(
                env.condition(&parse(expression).unwrap()).unwrap(),
                "{expression}"
            );
        }
        assert!(env.eval(&parse("date(\"2026-02-30\")").unwrap()).is_err());
        assert!(env.condition(&parse("0.1 = \"0.1\"").unwrap()).is_err());
    }
}
