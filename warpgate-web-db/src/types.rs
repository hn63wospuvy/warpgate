//! API shapes of the web database console.

use std::borrow::Cow;

use poem_openapi::registry::{MetaSchema, MetaSchemaRef, Registry};
use poem_openapi::types::{ParseFromJSON, ParseResult, ToJSON, Type};
use poem_openapi::{Enum, Object};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use warpgate_common::UserSessionId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum DbKind {
    MySql,
    Postgres,
}

#[derive(Debug, Clone, Object)]
pub struct DbSessionInfo {
    pub id: UserSessionId,
    pub target_name: String,
    pub kind: DbKind,
    pub database: String,
    pub schema: Option<String>,
    pub production: bool,
    pub server_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
#[oai(rename_all = "lowercase")]
pub enum DbTableKind {
    Table,
    View,
}

#[derive(Debug, Clone, Object)]
pub struct DbTable {
    pub name: String,
    pub schema: Option<String>,
    pub kind: DbTableKind,
    pub row_estimate: Option<i64>,
}

/// One column of a schema overview
#[derive(Debug, Clone, Object)]
pub struct DbSchemaColumn {
    pub schema: Option<String>,
    pub table: String,
    pub column: String,
    pub data_type: String,
}

#[derive(Debug, Clone, Object, Serialize, Deserialize)]
pub struct DbSwitchDatabaseRequest {
    #[oai(validator(min_length = 1, max_length = 512))]
    pub database: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum DbColumnKey {
    #[oai(rename = "PK")]
    Primary,
    #[oai(rename = "FK")]
    Foreign,
    #[oai(rename = "UNI")]
    Unique,
}

impl DbColumnKey {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "PK" => Some(Self::Primary),
            "FK" => Some(Self::Foreign),
            "UNI" => Some(Self::Unique),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Object)]
pub struct DbColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub key: Option<DbColumnKey>,
    #[oai(rename = "default")]
    pub default_value: Option<String>,
}

#[derive(Debug, Clone, Object)]
pub struct DbTableStructure {
    pub name: String,
    pub schema: Option<String>,
    pub columns: Vec<DbColumn>,
}

#[derive(Debug, Clone, Object, Serialize, Deserialize)]
pub struct DbQueryRequest {
    pub sql: String,
    /// Required to run a statement that is not read-only on a production target
    pub confirm: Option<bool>,
    /// Default 500, capped at 5000
    pub max_rows: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
#[oai(rename_all = "snake_case")]
pub enum DbQueryResultKind {
    Rows,
    Ok,
    NeedsConfirmation,
    Error,
}

#[derive(Debug, Clone, Object)]
pub struct DbResultColumn {
    pub name: String,
    pub data_type: String,
}

#[derive(Debug, Clone, Object)]
pub struct DbQueryResult {
    pub kind: DbQueryResultKind,
    pub columns: Vec<DbResultColumn>,
    /// Values rendered as text; binary values as hex (`\x…`)
    pub rows: Vec<Vec<DbCell>>,
    /// Rows were left out (`max_rows` reached, or the result grew past ~8 MiB)
    pub truncated: bool,
    /// Some values were cut at 64 KiB of text (and end with `…`)
    pub cells_truncated: bool,
    pub rows_affected: Option<u64>,
    pub elapsed_ms: u64,
    /// The error, or a notice next to rows / `ok` (e.g. that the connection
    /// was reset and session state lost)
    pub message: Option<String>,
}

impl DbQueryResult {
    pub fn message(kind: DbQueryResultKind, message: impl Into<String>, elapsed_ms: u64) -> Self {
        Self {
            kind,
            columns: vec![],
            rows: vec![],
            truncated: false,
            cells_truncated: false,
            rows_affected: None,
            elapsed_ms,
            message: Some(message.into()),
        }
    }
}

/// A result cell: a string, or `null` for SQL NULL. Unlike `Option<String>`
/// (which poem-openapi documents as a plain optional string), this is
/// documented as nullable, since it appears inside arrays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbCell(pub Option<String>);

impl Type for DbCell {
    const IS_REQUIRED: bool = true;

    type RawValueType = Self;

    type RawElementValueType = Self;

    fn name() -> Cow<'static, str> {
        "nullable_string".into()
    }

    fn schema_ref() -> MetaSchemaRef {
        MetaSchemaRef::Inline(Box::new(MetaSchema {
            nullable: true,
            ..MetaSchema::new("string")
        }))
    }

    fn register(_registry: &mut Registry) {}

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }

    fn raw_element_iter<'a>(
        &'a self,
    ) -> Box<dyn Iterator<Item = &'a Self::RawElementValueType> + 'a> {
        Box::new(std::iter::once(self))
    }
}

impl ParseFromJSON for DbCell {
    fn parse_from_json(value: Option<Value>) -> ParseResult<Self> {
        match value.unwrap_or_default() {
            Value::Null => Ok(Self(None)),
            Value::String(s) => Ok(Self(Some(s))),
            other => Err(poem_openapi::types::ParseError::expected_type(other)),
        }
    }
}

impl ToJSON for DbCell {
    fn to_json(&self) -> Option<Value> {
        Some(self.0.clone().map_or(Value::Null, Value::String))
    }
}
