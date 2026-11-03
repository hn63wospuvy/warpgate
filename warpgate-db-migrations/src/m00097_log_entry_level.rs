use sea_orm_migration::prelude::*;

/// Stores the severity (`tracing` level) of each log entry so the log viewer
/// can filter by it. Existing rows keep `NULL`, which readers treat as `info`.
#[derive(DeriveMigrationName)]
pub struct Migration;

const LOG: &str = "log";
const LEVEL: &str = "level";
/// The log viewer filters by level and sorts by timestamp; warn/error rows are
/// sparse, so this keeps those queries from scanning the whole table.
const INDEX: &str = "log_level_timestamp";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new(LOG))
                    .add_column(ColumnDef::new(Alias::new(LEVEL)).string_len(16).null())
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .table(Alias::new(LOG))
                    .name(INDEX)
                    .col(Alias::new(LEVEL))
                    .col(Alias::new("timestamp"))
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // SQLite refuses to drop an indexed column, so the index goes first.
        manager
            .drop_index(Index::drop().table(Alias::new(LOG)).name(INDEX).to_owned())
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new(LOG))
                    .drop_column(Alias::new(LEVEL))
                    .to_owned(),
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
    use sea_orm_migration::MigratorTrait;
    use warpgate_db_entities::Parameters::{ConfigMigrationValues, set_config_migration_values};

    use crate::{Migrator, migrate_database, migrate_database_down, migrate_database_up};

    /// Steps to roll back so that this migration is undone, however many came after it
    fn steps_to_this_migration() -> u32 {
        let migrations = Migrator::migrations();
        let position = migrations
            .iter()
            .position(|m| m.name() == "m00097_log_entry_level")
            .unwrap();
        (migrations.len() - position) as u32
    }

    async fn has_level_column(db: &DatabaseConnection) -> bool {
        let row = db
            .query_one(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT COUNT(*) AS n FROM pragma_table_info('log') WHERE name = 'level'",
            ))
            .await
            .unwrap()
            .unwrap();
        row.try_get::<i64>("", "n").unwrap() == 1
    }

    async fn count(db: &DatabaseConnection, sql: &str) -> i64 {
        db.query_one(Statement::from_string(DbBackend::Sqlite, sql))
            .await
            .unwrap()
            .unwrap()
            .try_get::<i64>("", "n")
            .unwrap()
    }

    #[tokio::test]
    async fn sqlite_up_down_keeps_existing_rows() {
        set_config_migration_values(ConfigMigrationValues::default());
        let db = Database::connect("sqlite::memory:").await.unwrap();
        migrate_database(&db).await.unwrap();
        assert!(has_level_column(&db).await);

        db.execute_unprepared(
            r#"INSERT INTO "log" ("id", "text", "values", "timestamp", "target", "level")
               VALUES (UNHEX('00000000000000000000000000000001'), 'x', '{}', '2025-01-01T00:00:00Z', 'warpgate', 'warn')"#,
        )
        .await
        .unwrap();

        let steps = steps_to_this_migration();
        migrate_database_down(&db, steps).await.unwrap();
        assert!(!has_level_column(&db).await);
        assert_eq!(count(&db, r#"SELECT COUNT(*) AS n FROM "log""#).await, 1);

        migrate_database_up(&db, steps).await.unwrap();
        assert!(has_level_column(&db).await);
        // Rows from before the column existed have no level (read as info)
        assert_eq!(
            count(
                &db,
                r#"SELECT COUNT(*) AS n FROM "log" WHERE "level" IS NULL"#
            )
            .await,
            1
        );
    }
}
