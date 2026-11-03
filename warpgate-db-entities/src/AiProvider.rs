use sea_orm::entity::prelude::*;
use time::OffsetDateTime;
use uuid::Uuid;
use warpgate_ai::AiProtocol;
use warpgate_common::MaybeSecretRef;

/// An AI provider the web SSH assistant can use. The API key is not
/// serializable: API responses use their own redacted DTO.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "ai_providers")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    #[sea_orm(unique)]
    pub name: String,
    pub protocol: AiProtocol,
    #[sea_orm(column_type = "Text")]
    pub base_url: String,
    /// The API key (encrypted at rest) or a reference to a secret backend
    #[sea_orm(column_type = "Text")]
    pub api_key: MaybeSecretRef,
    pub enabled: bool,
    /// JSON array of the model ids users may pick
    pub allowed_models: serde_json::Value,
    pub created: OffsetDateTime,
}

impl Model {
    pub fn allowed_models(&self) -> Vec<String> {
        serde_json::from_value(self.allowed_models.clone()).unwrap_or_default()
    }
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_models_tolerates_bad_json() {
        let mut model = Model {
            id: Uuid::nil(),
            name: "x".into(),
            protocol: AiProtocol::Openai,
            base_url: "http://x".into(),
            api_key: MaybeSecretRef::default(),
            enabled: true,
            allowed_models: serde_json::json!(["a", "b"]),
            created: OffsetDateTime::UNIX_EPOCH,
        };
        assert_eq!(model.allowed_models(), ["a", "b"]);
        model.allowed_models = serde_json::json!({"a": 1});
        assert!(model.allowed_models().is_empty());
    }
}
