use sea_orm::Schema;
use sea_orm_migration::prelude::*;

/// Named, resumable (and shareable) web client sessions on a target
pub mod workspace_session {
    use sea_orm::entity::prelude::*;
    use time::OffsetDateTime;
    use uuid::Uuid;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "workspace_sessions")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub target_id: Uuid,
        pub owner_id: Uuid,
        #[sea_orm(column_type = "String(StringLen::N(16))")]
        pub kind: String,
        #[sea_orm(column_type = "String(StringLen::N(255))")]
        pub name: String,
        pub persistent: bool,
        pub shared: bool,
        #[sea_orm(column_type = "String(StringLen::N(16))")]
        pub share_mode: String,
        pub state: serde_json::Value,
        pub state_version: i64,
        pub created: OffsetDateTime,
        pub last_used: OffsetDateTime,
        pub ended: Option<OffsetDateTime>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

const TABLE: &str = "workspace_sessions";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let schema = Schema::new(manager.get_database_backend());
        manager
            .create_table(schema.create_table_from_entity(workspace_session::Entity))
            .await?;
        for column in ["target_id", "owner_id"] {
            manager
                .create_index(
                    Index::create()
                        .name(format!("idx_{TABLE}_{column}"))
                        .table(Alias::new(TABLE))
                        .col(Alias::new(column))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Alias::new(TABLE)).to_owned())
            .await
    }
}
