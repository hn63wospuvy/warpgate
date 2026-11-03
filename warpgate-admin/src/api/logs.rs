use poem_openapi::payload::Json;
use poem_openapi::{ApiResponse, Object, OpenApi};
use sea_orm::prelude::Expr;
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use time::OffsetDateTime;
use uuid::Uuid;
use warpgate_common::WarpgateError;
use warpgate_db_entities::LogEntry;
use warpgate_db_entities::LogEntry::LogLevel;

use super::AdminContext;
use crate::api::common::{case_insensitive_search_expr, json_as_text};

pub struct Api;

#[derive(ApiResponse)]
enum GetLogsResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<LogEntry::Model>>),
}

#[derive(Object)]
struct GetLogsRequest {
    before: Option<OffsetDateTime>,
    after: Option<OffsetDateTime>,
    limit: Option<u64>,
    session_id: Option<Uuid>,
    username: Option<String>,
    search: Option<String>,
    target: Option<String>,
    related_users: Option<Uuid>,
    related_access_roles: Option<Uuid>,
    related_admin_roles: Option<Uuid>,
    /// Only return entries with one of these levels. Entries stored before
    /// levels were recorded count as `info`. Omitted or empty = all levels.
    levels: Option<Vec<LogLevel>>,
}

/// Matches entries whose level is one of `levels`, treating a missing level as
/// `info`.
fn level_condition(levels: &[LogLevel]) -> Condition {
    let mut condition = Condition::any().add(LogEntry::Column::Level.is_in(levels.iter().copied()));
    if levels.contains(&LogLevel::Info) {
        condition = condition.add(LogEntry::Column::Level.is_null());
    }
    condition
}

#[OpenApi]
impl Api {
    #[oai(path = "/logs", method = "post", operation_id = "get_logs")]
    async fn api_get_all_logs(
        &self,
        admin: AdminContext,
        body: Json<GetLogsRequest>,
    ) -> Result<GetLogsResponse, WarpgateError> {
        use warpgate_db_entities::LogEntry;

        let db = &admin.services().db;
        let mut q = LogEntry::Entity::find()
            .order_by_desc(LogEntry::Column::Timestamp)
            .limit(body.limit.unwrap_or(100));

        if let Some(before) = body.before {
            q = q.filter(LogEntry::Column::Timestamp.lt(before));
        }
        if let Some(after) = body.after {
            q = q
                .filter(LogEntry::Column::Timestamp.gt(after))
                .order_by_asc(LogEntry::Column::Timestamp);
        }
        if let Some(ref session_id) = body.session_id {
            q = q.filter(LogEntry::Column::SessionId.eq(*session_id));
        }
        if let Some(ref username) = body.username {
            q = q.filter(LogEntry::Column::Username.eq(username.clone()));
        }
        if let Some(ref target) = body.target
            && !target.is_empty()
        {
            q = q.filter(LogEntry::Column::Target.eq(target.clone()));
        }
        if let Some(ref levels) = body.levels
            && !levels.is_empty()
        {
            q = q.filter(level_condition(levels));
        }
        if let Some(ref related_user) = body.related_users {
            q = q.filter(LogEntry::Column::RelatedUsers.contains(format!("${related_user}$")));
        }
        if let Some(ref related_access_role) = body.related_access_roles {
            q = q.filter(
                LogEntry::Column::RelatedAccessRoles.contains(format!("${related_access_role}$")),
            );
        }
        if let Some(ref related_admin_role) = body.related_admin_roles {
            q = q.filter(
                LogEntry::Column::RelatedAdminRoles.contains(format!("${related_admin_role}$")),
            );
        }
        if let Some(ref search) = body.search
            && !search.is_empty()
        {
            q = q.filter(case_insensitive_search_expr(
                search,
                [
                    Expr::col(LogEntry::Column::Text).into(),
                    Expr::col(LogEntry::Column::Username).into(),
                    // `values` is a JSON column and needs an explicit cast on Postgres
                    json_as_text(db.get_database_backend(), LogEntry::Column::Values),
                ],
            ));
        }

        let logs = q.all(db).await?;
        Ok(GetLogsResponse::Ok(Json(logs)))
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::ActiveValue::Set;
    use sea_orm::{ActiveModelTrait, Database, DatabaseConnection};
    use warpgate_db_entities::Parameters::{ConfigMigrationValues, set_config_migration_values};
    use warpgate_db_migrations::migrate_database;

    use super::*;

    async fn insert(db: &DatabaseConnection, text: &str, level: Option<LogLevel>) {
        LogEntry::ActiveModel {
            id: Set(Uuid::new_v4()),
            text: Set(text.into()),
            target: Set("warpgate".into()),
            values: Set(serde_json::json!({})),
            timestamp: Set(OffsetDateTime::now_utc()),
            session_id: Set(None),
            username: Set(None),
            related_users: Set(None),
            related_access_roles: Set(None),
            related_admin_roles: Set(None),
            level: Set(level),
        }
        .insert(db)
        .await
        .unwrap();
    }

    async fn texts(db: &DatabaseConnection, levels: &[LogLevel]) -> Vec<String> {
        let mut texts: Vec<_> = LogEntry::Entity::find()
            .filter(level_condition(levels))
            .all(db)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.text)
            .collect();
        texts.sort();
        texts
    }

    #[tokio::test]
    async fn filters_by_level_and_treats_missing_as_info() {
        set_config_migration_values(ConfigMigrationValues::default());
        let db = Database::connect("sqlite::memory:").await.unwrap();
        migrate_database(&db).await.unwrap();

        insert(&db, "legacy", None).await;
        insert(&db, "info", Some(LogLevel::Info)).await;
        insert(&db, "warn", Some(LogLevel::Warn)).await;
        insert(&db, "error", Some(LogLevel::Error)).await;

        assert_eq!(texts(&db, &[LogLevel::Warn]).await, ["warn"]);
        assert_eq!(texts(&db, &[LogLevel::Error]).await, ["error"]);
        assert_eq!(texts(&db, &[LogLevel::Info]).await, ["info", "legacy"]);
        assert_eq!(
            texts(&db, &[LogLevel::Warn, LogLevel::Error]).await,
            ["error", "warn"]
        );
    }
}
