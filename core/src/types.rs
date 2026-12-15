use serde::{Deserialize, Serialize};

/// 1セルあたりの最大文字数（超過分は切り詰める）。
pub const MAX_CELL_CHARS: usize = 100_000;
/// 1回のSQLで保持する既定の最大行数。
pub const DEFAULT_MAX_ROWS: usize = 100_000;
/// 一つの結果が保持する値の概算メモリ上限。
pub const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;
/// 一つのスクリプトで保持する全結果の概算上限。
pub const MAX_SCRIPT_RESULT_BYTES: usize = 64 * 1024 * 1024;

/// 結果の蓄積を行数と独立して制限する。
pub struct ResultBudget {
    used: usize,
    limit: usize,
    clipped_cells: bool,
}
impl ResultBudget {
    pub fn new(limit: usize) -> Self {
        Self {
            used: 0,
            limit,
            clipped_cells: false,
        }
    }
    pub(crate) fn for_clipped_cells(limit: usize) -> Self {
        Self {
            used: 0,
            limit,
            clipped_cells: true,
        }
    }
    /// 複数結果では列名も結果全体の容量上限に含める。
    pub(crate) fn reserve_columns<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> bool {
        let bytes = names.into_iter().fold(0usize, |sum, name| {
            sum.saturating_add(std::mem::size_of::<String>()).saturating_add(name.len())
        });
        if bytes > self.limit.saturating_sub(self.used) {
            return false;
        }
        self.used += bytes;
        true
    }
    pub fn push(&mut self, result: &mut QueryResult, mut row: Vec<Value>) -> bool {
        let bytes = row.iter().fold(
            row.len().saturating_mul(std::mem::size_of::<Value>()),
            |sum, v| {
                sum.saturating_add(match v {
                    Value::Text(text) => text.len(),
                    _ => 0,
                })
            },
        );
        if bytes > self.limit.saturating_sub(self.used) {
            result.truncated = true;
            result
                .warnings
                .push("結果の容量上限に達したため取得を中止しました".into());
            return false;
        }
        // clip() leaves one extra character as an internal truncation signal.
        // Remove it before exposing the data and mark the result incomplete.
        for value in row.iter_mut().filter(|_| self.clipped_cells) {
            if let Value::Text(text) = value {
                if let Some((end, _)) = text.char_indices().nth(MAX_CELL_CHARS) {
                    text.truncate(end);
                    mark_text_truncated(result);
                }
            }
        }
        self.used += bytes;
        result.rows.push(row);
        true
    }
}

pub(crate) fn mark_text_truncated(result: &mut QueryResult) {
    result.truncated = true;
    let warning = "セルの文字数上限により値が切り詰められました";
    if !result.warnings.iter().any(|existing| existing == warning) {
        result.warnings.push(warning.into());
    }
}

#[cfg(test)]
mod result_budget_tests {
    use super::*;
    #[test]
    fn column_metadata_and_rows_share_a_single_budget() {
        let metadata_bytes = std::mem::size_of::<String>() + "name".len();
        let mut budget = ResultBudget::new(metadata_bytes + std::mem::size_of::<Value>());
        assert!(budget.reserve_columns(["name"]));
        assert!(!budget.reserve_columns(["another"]));
        let mut result = QueryResult::default();
        assert!(budget.push(&mut result, vec![Value::Int(1)]));
        assert!(!budget.push(&mut result, vec![Value::Int(2)]));
        assert!(result.truncated);
    }
    #[test]
    fn marks_clipped_cells_but_not_short_text_with_same_suffix() {
        let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
        let mut result = QueryResult::default();
        assert!(budget.push(&mut result, vec![Value::Text("通常…(切り詰め)".into())]));
        assert!(!result.truncated);
        let clipped = clip("あ".repeat(MAX_CELL_CHARS + 1));
        assert!(budget.push(&mut result, vec![Value::Text(clipped.clone())]));
        assert!(budget.push(&mut result, vec![Value::Text(clipped)]));
        assert!(result.truncated);
        assert_eq!(result.warnings.len(), 1);
        assert_eq!(result.rows[1][0], Value::Text("あ".repeat(MAX_CELL_CHARS)));
    }
    #[test]
    fn ordinary_budget_preserves_long_unclipped_values() {
        let mut budget = ResultBudget::new(MAX_RESULT_BYTES);
        let mut result = QueryResult::default();
        let text = "x".repeat(MAX_CELL_CHARS + 1);
        assert!(budget.push(&mut result, vec![Value::Text(text.clone())]));
        assert_eq!(result.rows[0][0], Value::Text(text));
        assert!(!result.truncated);
    }
    #[test]
    fn driver_reported_text_truncation_marks_the_result_without_changing_values() {
        let mut result = QueryResult::default();
        result.rows.push(vec![Value::Text("取得済み😀".into())]);
        mark_text_truncated(&mut result);
        mark_text_truncated(&mut result);
        assert!(result.truncated);
        assert_eq!(result.rows[0][0], Value::Text("取得済み😀".into()));
        assert_eq!(result.warnings.len(), 1);
    }
    #[test]
    fn stops_before_exceeding_byte_budget_and_preserves_warning() {
        let mut result = QueryResult::default();
        let mut budget = ResultBudget::new(std::mem::size_of::<Value>() + 4);
        assert!(!budget.push(&mut result, vec![Value::Text("日本".into())]));
        assert!(result.truncated);
        assert!(result.rows.is_empty());
        assert!(result.warnings[0].contains("容量上限"));
    }
    #[test]
    fn large_integers_survive_json_round_trip_without_js_rounding() {
        let value = Value::Int(9_007_199_254_740_993);
        let json = serde_json::to_string(&value).unwrap();
        assert!(json.contains("\"9007199254740993\""));
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
        assert_eq!(
            serde_json::from_str::<Value>(r#"{"t":"Int","v":42}"#).unwrap(),
            Value::Int(42)
        );
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "v")]
pub enum Value {
    Null,
    Bool(bool),
    Int(#[serde(with = "json_integer")] i64),
    Float(f64),
    /// 日時・数値(Decimal)・UUID・JSONなども文字列で保持する。
    Text(String),
    /// バイナリは中身を持たずサイズのみ保持する（メモリ保護）。
    Bytes(usize),
}

mod json_integer {
    use serde::{de, Deserialize, Deserializer, Serializer};
    const MAX_SAFE: i64 = 9_007_199_254_740_991;
    pub fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        if value.unsigned_abs() > MAX_SAFE as u64 {
            serializer.serialize_str(&value.to_string())
        } else {
            serializer.serialize_i64(*value)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Number(i64),
            Text(String),
        }
        match Repr::deserialize(deserializer)? {
            Repr::Number(n) => Ok(n),
            Repr::Text(s) => s.parse().map_err(de::Error::custom),
        }
    }
}

impl Value {
    pub fn display(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Text(s) => s.clone(),
            Value::Bytes(n) => format!("<BINARY {n} bytes>"),
        }
    }
}

pub fn clip(mut s: String) -> String {
    if let Some((end, _)) = s.char_indices().nth(MAX_CELL_CHARS + 1) {
        s.truncate(end);
    }
    s
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// INSERT/UPDATE/DELETE等の影響行数（SELECTでは行数）。
    pub affected: u64,
    /// ドライバーが影響行数を取得できなかった場合 true。
    #[serde(default)]
    pub affected_unknown: bool,
    /// 行数上限で打ち切った場合 true。
    pub truncated: bool,
    pub elapsed_ms: u128,
    /// 例: WHERE無しのUPDATE/DELETE
    pub warnings: Vec<String>,
    /// 同一SQLが返した2つ目以降の結果セット。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_results: Vec<QueryResult>,
}

impl QueryResult {
    /// 保持中の列・行の値について、メモリ使用量を保守的に見積もる。
    pub fn estimated_bytes(&self) -> usize {
        let columns = self.columns.iter().fold(
            self.columns
                .capacity()
                .saturating_mul(std::mem::size_of::<String>()),
            |n, value| n.saturating_add(value.capacity()),
        );
        let own = self.rows.iter().fold(
            columns.saturating_add(
                self.rows
                    .capacity()
                    .saturating_mul(std::mem::size_of::<Vec<Value>>()),
            ),
            |total, row| {
                row.iter().fold(
                    total.saturating_add(
                        row.capacity().saturating_mul(std::mem::size_of::<Value>()),
                    ),
                    |sum, value| {
                        sum.saturating_add(match value {
                            Value::Text(text) => text.capacity(),
                            _ => 0,
                        })
                    },
                )
            },
        );
        let own = own.saturating_add(self.additional_results.capacity().saturating_mul(std::mem::size_of::<QueryResult>()));
        self.additional_results.iter().fold(own, |sum, result| {
            sum.saturating_add(result.estimated_bytes())
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Schema {
    /// テーブル名 -> 列名一覧
    pub tables: Vec<(String, Vec<String>)>,
}

/// 実行時パラメータの型（UIの選択肢と対応）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    Text,
    Int,
    Int32,
    Float,
    Date,
    Datetime,
    Bool,
    Null,
}

/// SQL中の `:name` に対応する値。**文字列として埋め込まず、必ずバインドで渡す**（SQLインジェクション対策）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ParamType,
    pub value: Option<String>,
}

/// DBへバインドする値。日付は型を保ったまま渡す（PostgreSQL等は文字列では型エラーになるため）。
#[derive(Debug, Clone, PartialEq)]
pub enum BindValue {
    Null,
    Bool(bool),
    Int(i64),
    Int32(i32),
    Float(f64),
    Text(String),
    Date(chrono::NaiveDate),
    Datetime(chrono::NaiveDateTime),
}

impl Param {
    /// UIから来た文字列を、型に従って `BindValue` に変換する。不正な値は日本語のエラー文字列。
    pub fn to_bind(&self) -> Result<BindValue, String> {
        let v = match (&self.ty, &self.value) {
            (ParamType::Null, _) | (_, None) => return Ok(BindValue::Null),
            (_, Some(v)) => v.trim(),
        };
        let bad = |what: &str| format!(":{} は{}として正しくありません", self.name, what);
        match self.ty {
            ParamType::Text => Ok(BindValue::Text(self.value.clone().unwrap_or_default())),
            ParamType::Int => v
                .parse::<i64>()
                .map(BindValue::Int)
                .map_err(|_| bad("整数")),
            ParamType::Int32 => v
                .parse::<i32>()
                .map(BindValue::Int32)
                .map_err(|_| bad("整数")),
            ParamType::Float => v
                .parse::<f64>()
                .map(BindValue::Float)
                .map_err(|_| bad("数値")),
            ParamType::Bool => match v.to_ascii_lowercase().as_str() {
                "true" | "1" | "t" | "yes" => Ok(BindValue::Bool(true)),
                "false" | "0" | "f" | "no" => Ok(BindValue::Bool(false)),
                _ => Err(bad("真偽値")),
            },
            ParamType::Date => chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d")
                .map(BindValue::Date)
                .map_err(|_| bad("日付(YYYY-MM-DD)")),
            ParamType::Datetime => [
                "%Y-%m-%d %H:%M:%S%.f",
                "%Y-%m-%dT%H:%M:%S%.f",
                "%Y-%m-%d %H:%M",
                "%Y-%m-%d",
            ]
            .iter()
            .find_map(|f| {
                chrono::NaiveDateTime::parse_from_str(v, f)
                    .ok()
                    .or_else(|| {
                        chrono::NaiveDate::parse_from_str(v, f)
                            .ok()
                            .and_then(|d| d.and_hms_opt(0, 0, 0))
                    })
            })
            .map(BindValue::Datetime)
            .ok_or_else(|| bad("日時(YYYY-MM-DD HH:MM:SS)")),
            ParamType::Null => Ok(BindValue::Null),
        }
    }
}

/// ツリーのノード種別。UI（ui/app.js）が `kind` 文字列でアイコンと挙動を決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Db,
    Schema,
    /// 「テーブル」「ビュー」などのフォルダ。`key` は `folder:tables|views|procs|funcs|indexes`
    Folder,
    Table,
    View,
    Proc,
    Func,
    Index,
    Column,
}

/// オブジェクトツリーの1ノード。`list_children` が返す。
///
/// `key` は `"<kind>:<名前>"`（例 `db:shop` `schema:public` `folder:tables` `table:customers` `column:id`）。
/// UI は祖先の key を順に並べた配列（path）で子を問い合わせる。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub key: String,
    pub label: String,
    pub kind: NodeKind,
    /// 子を持つか（展開ボタンを出すか）。
    pub expandable: bool,
    /// 右側に薄く出す補足。テーブル/ビューはコメント（論理名）、列は型。
    #[serde(default)]
    pub sub: Option<String>,
    /// ツールチップ用コメント。
    #[serde(default)]
    pub comment: Option<String>,
    /// フォルダ内の件数。
    #[serde(default)]
    pub count: Option<u64>,
    /// 主キー列か。
    #[serde(default)]
    pub pk: bool,
    /// 主キー情報の取得に失敗したか。DBコメントとは独立して保持する。
    #[serde(default)]
    pub pk_info_unavailable: bool,
    /// 主キー内の列順（1始まり）。未取得の場合はNone。
    #[serde(default)]
    pub pk_position: Option<u32>,
}

impl Node {
    pub fn new(kind: NodeKind, name: &str, expandable: bool) -> Self {
        let k = match kind {
            NodeKind::Db => "db",
            NodeKind::Schema => "schema",
            NodeKind::Folder => "folder",
            NodeKind::Table => "table",
            NodeKind::View => "view",
            NodeKind::Proc => "proc",
            NodeKind::Func => "func",
            NodeKind::Index => "index",
            NodeKind::Column => "column",
        };
        Node {
            key: format!("{k}:{name}"),
            label: name.to_string(),
            kind,
            expandable,
            sub: None,
            comment: None,
            count: None,
            pk: false,
            pk_info_unavailable: false,
            pk_position: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn column_warning_provenance_defaults_to_false_and_round_trips() {
        let mut node = Node::new(NodeKind::Column, "sample", false);
        assert!(!node.pk_info_unavailable);
        node.pk_info_unavailable = true;
        let encoded = serde_json::to_value(&node).unwrap();
        assert_eq!(encoded["pk_info_unavailable"], true);
        assert!(
            serde_json::from_value::<Node>(encoded)
                .unwrap()
                .pk_info_unavailable
        );
        let mut old = serde_json::to_value(&node).unwrap();
        old.as_object_mut().unwrap().remove("pk_info_unavailable");
        assert!(
            !serde_json::from_value::<Node>(old)
                .unwrap()
                .pk_info_unavailable
        );
    }
    fn p(ty: ParamType, v: &str) -> Param {
        Param {
            name: "x".into(),
            ty,
            value: Some(v.into()),
        }
    }
    #[test]
    fn bind_conversion() {
        assert_eq!(p(ParamType::Int, " 42 ").to_bind(), Ok(BindValue::Int(42)));
        assert_eq!(p(ParamType::Int32, " -2147483648 ").to_bind(), Ok(BindValue::Int32(i32::MIN)));
        assert_eq!(p(ParamType::Int32, "2147483647").to_bind(), Ok(BindValue::Int32(i32::MAX)));
        assert!(p(ParamType::Int32, "2147483648").to_bind().is_err());
        assert!(p(ParamType::Int32, "-2147483649").to_bind().is_err());
        assert!(p(ParamType::Int, "4.2").to_bind().is_err());
        assert_eq!(
            p(ParamType::Bool, "TRUE").to_bind(),
            Ok(BindValue::Bool(true))
        );
        assert!(matches!(
            p(ParamType::Date, "2026-11-19").to_bind(),
            Ok(BindValue::Date(_))
        ));
        assert!(p(ParamType::Date, "2026/11/19").to_bind().is_err());
        assert!(matches!(
            p(ParamType::Datetime, "2026-11-19 10:00:00").to_bind(),
            Ok(BindValue::Datetime(_))
        ));
        assert!(matches!(
            p(ParamType::Datetime, "2026-11-19").to_bind(),
            Ok(BindValue::Datetime(_))
        ));
        // Textは前後の空白も含めて保持する
        assert_eq!(
            p(ParamType::Text, " a ").to_bind(),
            Ok(BindValue::Text(" a ".into()))
        );
        assert_eq!(
            Param {
                name: "x".into(),
                ty: ParamType::Int,
                value: None
            }
            .to_bind(),
            Ok(BindValue::Null)
        );
    }
}
/// The packaged Oracle ODBC worker can convert characters through the client code page.
pub const ORACLE_WORKER_TEXT_WARNING: &str =
    "Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません";
