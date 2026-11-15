use sea_orm::Schema;
use sea_orm_migration::prelude::*;

/// AI providers for the web SSH assistant, and its global switches
pub mod ai_provider {
    use sea_orm::entity::prelude::*;
    use time::OffsetDateTime;
    use uuid::Uuid;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "ai_providers")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(unique)]
        pub name: String,
        #[sea_orm(column_type = "String(StringLen::N(16))")]
        pub protocol: String,
        #[sea_orm(column_type = "Text")]
        pub base_url: String,
        /// A MaybeSecretRef: an encrypted key or a secret:// reference
        #[sea_orm(column_type = "Text")]
        pub api_key: String,
        pub enabled: bool,
        #[sea_orm(column_type = "Json")]
        pub allowed_models: serde_json::Value,
        pub created: OffsetDateTime,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

const PARAMETERS: &str = "parameters";

/// (column, default)
const FLAGS: [(&str, bool); 3] = [
    ("ai_enabled", false),
    ("ai_allow_auto_run", true),
    ("ai_send_terminal_output", true),
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let schema = Schema::new(manager.get_database_backend());
        manager
            .create_table(schema.create_table_from_entity(ai_provider::Entity))
            .await?;
        // one column per statement for SQLite
        for (column, default) in FLAGS {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(PARAMETERS))
                        .add_column(
                            ColumnDef::new(Alias::new(column))
                                .boolean()
                                .not_null()
                                .default(default),
                        )
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (column, _) in FLAGS.iter().rev() {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(PARAMETERS))
                        .drop_column(Alias::new(*column))
                        .to_owned(),
                )
                .await?;
        }
        manager
            .drop_table(Table::drop().table(ai_provider::Entity).to_owned())
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use sea_orm::{ActiveModelTrait, Database, EntityTrait, Set};
    use time::OffsetDateTime;
    use uuid::Uuid;
    use warpgate_ai::AiProtocol;
    use warpgate_common::MaybeSecretRef;
    use warpgate_db_entities::Parameters::{ConfigMigrationValues, set_config_migration_values};
    use warpgate_db_entities::{AiProvider, Parameters};

    use crate::{migrate_database, migrate_database_down, migrate_database_up};

    /// On SQLite, or on the (empty) database in `WARPGATE_TEST_DATABASE_URL`
    #[tokio::test]
    async fn ai_providers_and_settings_round_trip() {
        set_config_migration_values(ConfigMigrationValues::default());
        let sqlite_path = std::env::temp_dir().join(format!(
            "warpgate-ai-migration-{}.sqlite3",
            std::process::id()
        ));
        let url = std::env::var("WARPGATE_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}?mode=rwc", sqlite_path.display()));
        let db = Database::connect(url).await.unwrap();
        migrate_database(&db).await.unwrap();

        let parameters = Parameters::Entity::get(&db).await.unwrap();
        assert!(!parameters.ai_enabled);
        assert!(parameters.ai_allow_auto_run);
        assert!(parameters.ai_send_terminal_output);

        let id = Uuid::new_v4();
        let api_key = MaybeSecretRef::from_str("secret://vault/kv/ai#key").unwrap();
        AiProvider::ActiveModel {
            id: Set(id),
            name: Set("Anthropic".into()),
            protocol: Set(AiProtocol::Anthropic),
            base_url: Set("https://api.anthropic.com".into()),
            api_key: Set(api_key.clone()),
            enabled: Set(true),
            allowed_models: Set(serde_json::json!(["claude-a", "claude-b"])),
            created: Set(OffsetDateTime::now_utc()),
        }
        .insert(&db)
        .await
        .unwrap();

        let stored = AiProvider::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.protocol, AiProtocol::Anthropic);
        assert_eq!(stored.api_key, api_key);
        assert_eq!(stored.allowed_models(), ["claude-a", "claude-b"]);

        Parameters::ActiveModel {
            id: Set(parameters.id),
            ai_enabled: Set(true),
            ..Default::default()
        }
        .update(&db)
        .await
        .unwrap();
        assert!(Parameters::Entity::get(&db).await.unwrap().ai_enabled);

        // down past this migration (and the ones after it), then back
        let later = <crate::Migrator as sea_orm_migration::MigratorTrait>::migrations()
            .iter()
            .rev()
            .position(|m| m.name() == "m00099_ai_assistant")
            .unwrap() as u32;
        migrate_database_down(&db, later + 1).await.unwrap();
        migrate_database_up(&db, later + 1).await.unwrap();
        assert!(!Parameters::Entity::get(&db).await.unwrap().ai_enabled);
        assert!(
            AiProvider::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .is_empty()
        );

        db.close().await.unwrap();
        let _ = std::fs::remove_file(sqlite_path);
    }
}
