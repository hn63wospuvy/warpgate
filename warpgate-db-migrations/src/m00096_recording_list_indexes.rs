use sea_orm_migration::prelude::*;

/// Indexes behind the admin recordings list (newest first) and the per-user
/// "last used" lookup on the gateway target list.
#[derive(DeriveMigrationName)]
pub struct Migration;

/// `(index name, table, column)`
const INDEXES: &[(&str, &str, &str)] = &[
    ("idx_recordings_started", "recordings", "started"),
    ("idx_user_sessions_user_id", "user_sessions", "user_id"),
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, table, column) in INDEXES {
            manager
                .create_index(
                    Index::create()
                        .name(*name)
                        .table(Alias::new(*table))
                        .col(Alias::new(*column))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, table, _) in INDEXES.iter().rev() {
            manager
                .drop_index(
                    Index::drop()
                        .name(*name)
                        .table(Alias::new(*table))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
