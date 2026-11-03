use poem_openapi::{Enum, Object};
use sea_orm::entity::prelude::*;
use sea_orm::query::JsonValue;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

/// Severity of a log entry, mirroring the `tracing` level of the event it
/// was recorded from. Rows written before levels were stored have none and
/// count as [`LogLevel::Info`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter, Enum, DeriveActiveEnum, Serialize)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::N(16))")]
#[oai(rename = "LogLevel", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    #[sea_orm(string_value = "trace")]
    Trace,
    #[sea_orm(string_value = "debug")]
    Debug,
    #[sea_orm(string_value = "info")]
    Info,
    #[sea_orm(string_value = "warn")]
    Warn,
    #[sea_orm(string_value = "error")]
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Object)]
#[sea_orm(table_name = "log")]
#[oai(rename = "LogEntry")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    #[sea_orm(column_type = "Text")]
    pub text: String,
    pub target: String,
    pub values: JsonValue,
    pub timestamp: OffsetDateTime,
    pub session_id: Option<Uuid>,
    pub username: Option<String>,
    pub related_users: Option<String>,
    pub related_access_roles: Option<String>,
    pub related_admin_roles: Option<String>,
    /// Missing on entries recorded before levels were stored; treat as `info`.
    pub level: Option<LogLevel>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
