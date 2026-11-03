use std::sync::OnceLock;

use sea_orm::query::JsonValue;
use sea_orm::{ActiveModelTrait, DatabaseConnection};
use time::OffsetDateTime;
use tracing::{Level, Subscriber, error};
use tracing_subscriber::Layer;
use tracing_subscriber::registry::LookupSpan;
use uuid::Uuid;
pub use warpgate_common::helpers::logging::format_related_ids;
use warpgate_db_entities::LogEntry;
use warpgate_db_entities::LogEntry::LogLevel;

use super::layer::ValuesLogLayer;
use super::values::SerializedRecordValues;

static LOG_SENDER: OnceLock<tokio::sync::broadcast::Sender<LogEntry::ActiveModel>> =
    OnceLock::new();

pub fn make_database_logger_layer<S>() -> impl Layer<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let _ = LOG_SENDER.set(tokio::sync::broadcast::channel(1024).0);
    ValuesLogLayer::new(|values, target, level| {
        if let Some(sender) = LOG_SENDER.get()
            && let Some(entry) = values_to_log_entry_data(values, target, level)
        {
            let _ = sender.send(entry);
        }
    })
}

pub fn install_database_logger(database: DatabaseConnection) {
    tokio::spawn(async move {
        #[allow(clippy::expect_used)]
        let mut receiver = LOG_SENDER
            .get()
            .expect("Log sender not ready yet")
            .subscribe();
        loop {
            match receiver.recv().await {
                Err(_) => break,
                Ok(log_entry) => {
                    if let Err(error) = log_entry.insert(&database).await {
                        error!(?error, "Failed to store log entry");
                    }
                }
            }
        }
    });
}

fn values_to_log_entry_data(
    mut values: SerializedRecordValues,
    target: String,
    level: Level,
) -> Option<LogEntry::ActiveModel> {
    use sea_orm::ActiveValue::Set;

    let session_id = (*values)
        .remove("session")
        .and_then(|x| Uuid::parse_str(&x).ok());

    // include audit events even if they don't have a session ID
    if session_id.is_none() && target != "audit" {
        return None;
    }

    // In a session, username field = session user
    // outside it's the subject and session_username is the actor
    let username = (*values).remove("session_username").or_else(|| {
        (*values)
            .get("username")
            .cloned()
            .filter(|_| session_id.is_some())
    });
    let related_users = (*values).remove("related_users");
    let related_access_roles = (*values).remove("related_access_roles");
    let related_admin_roles = (*values).remove("related_admin_roles");
    let message = (*values).remove("message").unwrap_or_default();

    Some(LogEntry::ActiveModel {
        id: Set(Uuid::new_v4()),
        text: Set(message),
        target: Set(target),
        values: Set(values
            .into_values()
            .into_iter()
            .map(|(k, v)| (k, JsonValue::from(v)))
            .collect()),
        session_id: Set(session_id),
        username: Set(username),
        related_users: Set(related_users),
        related_access_roles: Set(related_access_roles),
        related_admin_roles: Set(related_admin_roles),
        timestamp: Set(OffsetDateTime::now_utc()),
        level: Set(Some(log_level(level))),
    })
}

const fn log_level(level: Level) -> LogLevel {
    match level {
        Level::TRACE => LogLevel::Trace,
        Level::DEBUG => LogLevel::Debug,
        Level::INFO => LogLevel::Info,
        Level::WARN => LogLevel::Warn,
        Level::ERROR => LogLevel::Error,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use sea_orm::{Database, EntityTrait};
    use tracing_subscriber::layer::SubscriberExt;
    use warpgate_db_entities::Parameters::{ConfigMigrationValues, set_config_migration_values};
    use warpgate_db_migrations::migrate_database;

    use super::*;

    /// A `warn!` in a session goes through the same layer the database sink
    /// uses and lands in the `log` table with level `warn`.
    #[tokio::test]
    async fn warn_event_is_stored_with_warn_level() {
        set_config_migration_values(ConfigMigrationValues::default());
        let db = Database::connect("sqlite::memory:").await.unwrap();
        migrate_database(&db).await.unwrap();

        let captured = Arc::new(Mutex::new(Vec::new()));
        let sink = captured.clone();
        let subscriber = tracing_subscriber::registry().with(ValuesLogLayer::new(
            move |values, target, level| {
                if let Some(entry) = values_to_log_entry_data(values, target, level) {
                    sink.lock().unwrap().push(entry);
                }
            },
        ));

        let session = Uuid::new_v4();
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(target: "warpgate::test", session = %session, "something is off");
            tracing::info!(target: "warpgate::test", session = %session, "all good");
            // Below INFO is not stored, as before levels were recorded
            tracing::debug!(target: "warpgate::test", session = %session, "noise");
        });

        let entries = std::mem::take(&mut *captured.lock().unwrap());
        assert_eq!(entries.len(), 2);
        for entry in entries {
            entry.insert(&db).await.unwrap();
        }

        let mut stored = LogEntry::Entity::find().all(&db).await.unwrap();
        stored.sort_by(|a, b| a.text.cmp(&b.text));
        let levels: Vec<_> = stored.iter().map(|e| (e.text.as_str(), e.level)).collect();
        assert_eq!(
            levels,
            vec![
                ("all good", Some(LogLevel::Info)),
                ("something is off", Some(LogLevel::Warn)),
            ]
        );
    }
}
