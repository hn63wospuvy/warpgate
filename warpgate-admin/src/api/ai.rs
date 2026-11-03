//! Configuration of the web SSH AI assistant: global switches and providers.

use poem_openapi::param::Path;
use poem_openapi::payload::Json;
use poem_openapi::{ApiResponse, Object, OpenApi};
use sea_orm::{ActiveModelTrait, EntityTrait, ModelTrait, QueryOrder, Set};
use time::OffsetDateTime;
use tracing::info;
use uuid::Uuid;
use warpgate_ai::{
    AiClient, AiErrorBody, AiModelInfo, AiProtocol, ProviderEndpoint, ProviderError,
};
use warpgate_common::encryption::is_envelope;
use warpgate_common::{
    AdminPermission, MaybeSecretRef, StoredSecret, StoredSecrets, UserFacingReason, WarpgateError,
};
use warpgate_db_entities::{AiProvider, Parameters};

use super::AdminContext;
use crate::api::common::is_unique_violation;

/// Global switches of the AI assistant
#[derive(Object, Debug, Clone, PartialEq, Eq)]
pub struct AiSettings {
    pub enabled: bool,
    pub allow_auto_run: bool,
    pub send_terminal_output: bool,
}

#[derive(Object)]
#[oai(rename = "AiProvider")]
pub struct AiProviderModel {
    pub id: Uuid,
    pub name: String,
    pub protocol: AiProtocol,
    pub base_url: String,
    /// A secret reference, or blank: an inline key is never returned
    pub api_key: MaybeSecretRef,
    pub enabled: bool,
    pub allowed_models: Vec<String>,
}

impl From<AiProvider::Model> for AiProviderModel {
    fn from(model: AiProvider::Model) -> Self {
        Self {
            allowed_models: model.allowed_models(),
            api_key: model.api_key.redacted(),
            id: model.id,
            name: model.name,
            protocol: model.protocol,
            base_url: model.base_url,
            enabled: model.enabled,
        }
    }
}

#[derive(Object)]
pub struct AiProviderDataRequest {
    #[oai(validator(min_length = 1, max_length = 128))]
    pub name: String,
    pub protocol: AiProtocol,
    #[oai(validator(min_length = 1, max_length = 2048))]
    pub base_url: String,
    /// Blank keeps the stored inline key (none for a new provider)
    pub api_key: MaybeSecretRef,
    pub enabled: bool,
    #[oai(validator(max_items = 1000))]
    pub allowed_models: Vec<String>,
}

#[derive(Object)]
pub struct AiDiscoverModelsRequest {
    pub protocol: AiProtocol,
    #[oai(validator(min_length = 1, max_length = 2048))]
    pub base_url: String,
    /// Blank uses the key stored for `provider_id`
    pub api_key: MaybeSecretRef,
    pub provider_id: Option<Uuid>,
}

#[derive(Object)]
pub struct AiDiscoverModelsResponse {
    pub models: Vec<AiModelInfo>,
}

#[derive(ApiResponse)]
enum AiSettingsResponse {
    #[oai(status = 200)]
    Ok(Json<AiSettings>),
}

#[derive(ApiResponse)]
enum GetAiProvidersResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<AiProviderModel>>),
}

#[derive(ApiResponse)]
enum GetAiProviderResponse {
    #[oai(status = 200)]
    Ok(Json<AiProviderModel>),
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum CreateAiProviderResponse {
    #[oai(status = 201)]
    Created(Json<AiProviderModel>),
    #[oai(status = 400)]
    BadRequest(Json<AiErrorBody>),
    #[oai(status = 409)]
    Conflict(Json<AiErrorBody>),
}

#[derive(ApiResponse)]
enum UpdateAiProviderResponse {
    #[oai(status = 200)]
    Ok(Json<AiProviderModel>),
    #[oai(status = 400)]
    BadRequest(Json<AiErrorBody>),
    #[oai(status = 404)]
    NotFound,
    #[oai(status = 409)]
    Conflict(Json<AiErrorBody>),
}

#[derive(ApiResponse)]
enum DeleteAiProviderResponse {
    #[oai(status = 204)]
    Deleted,
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum DiscoverModelsResponse {
    #[oai(status = 200)]
    Ok(Json<AiDiscoverModelsResponse>),
    #[oai(status = 400)]
    BadRequest(Json<AiErrorBody>),
    #[oai(status = 404)]
    NotFound(Json<AiErrorBody>),
    /// The provider could not be reached or returned an error
    #[oai(status = 502)]
    BadGateway(Json<AiErrorBody>),
}

const NAME_TAKEN: &str = "An AI provider with this name already exists";
const MAX_MODEL_ID_LEN: usize = 256;

/// Why a provider request was rejected
struct Invalid(String);

const fn settings_of(parameters: &Parameters::Model) -> AiSettings {
    AiSettings {
        enabled: parameters.ai_enabled,
        allow_auto_run: parameters.ai_allow_auto_run,
        send_terminal_output: parameters.ai_send_terminal_output,
    }
}

/// The key to store for an incoming one. A blank key keeps the stored inline
/// key; an encrypted envelope is only accepted when it is the stored one, so
/// a credential copied from elsewhere cannot be decrypted through a provider.
fn incoming_api_key(
    incoming: &MaybeSecretRef,
    existing: Option<&MaybeSecretRef>,
) -> Result<MaybeSecretRef, Invalid> {
    let stored_inline = existing.filter(|k| k.is_inline());
    match incoming {
        MaybeSecretRef::Inline(value) if value.stored_value().is_empty() => {
            Ok(stored_inline.cloned().unwrap_or_default())
        }
        MaybeSecretRef::Inline(value) if is_envelope(value.stored_value()) => match stored_inline {
            Some(MaybeSecretRef::Inline(stored))
                if stored.stored_value() == value.stored_value() =>
            {
                Ok(MaybeSecretRef::Inline(stored.clone()))
            }
            _ => Err(Invalid("The API key is invalid".into())),
        },
        MaybeSecretRef::Inline(value) => StoredSecret::encrypted(value.stored_value().to_owned())
            .map(MaybeSecretRef::Inline)
            .map_err(|e| Invalid(e.to_string())),
        MaybeSecretRef::Reference(_) | MaybeSecretRef::Malformed(_) => Ok(incoming.clone()),
    }
}

fn clean_models(models: &[String]) -> Result<Vec<String>, Invalid> {
    let mut out: Vec<String> = vec![];
    for model in models {
        let model = model.trim();
        if model.is_empty() {
            continue;
        }
        if model.len() > MAX_MODEL_ID_LEN {
            return Err(Invalid("A model id is too long".into()));
        }
        if !out.iter().any(|m| m == model) {
            out.push(model.to_owned());
        }
    }
    Ok(out)
}

fn apply_request(
    model: &mut AiProvider::ActiveModel,
    body: &AiProviderDataRequest,
    existing: Option<&AiProvider::Model>,
) -> Result<(), Invalid> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(Invalid("The name is required".into()));
    }
    let base_url = warpgate_ai::client::normalize_base_url(body.protocol, &body.base_url)
        .map_err(|e| Invalid(e.to_string()))?;
    let api_key = incoming_api_key(&body.api_key, existing.map(|m| &m.api_key))?;
    let models = clean_models(&body.allowed_models)?;

    model.name = Set(name.to_owned());
    model.protocol = Set(body.protocol);
    model.base_url = Set(base_url);
    model.api_key = Set(api_key);
    model.enabled = Set(body.enabled);
    model.allowed_models = Set(serde_json::Value::from(models));
    Ok(())
}

fn provider_error(error: &ProviderError) -> DiscoverModelsResponse {
    let body = Json(AiErrorBody::new(error.to_string()));
    match error {
        ProviderError::InvalidUrl(_) => DiscoverModelsResponse::BadRequest(body),
        _ => DiscoverModelsResponse::BadGateway(body),
    }
}

pub struct Api;

#[OpenApi]
impl Api {
    #[oai(
        path = "/ai/settings",
        method = "get",
        operation_id = "get_ai_settings"
    )]
    async fn api_get_settings(
        &self,
        admin: AdminContext,
    ) -> Result<AiSettingsResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let parameters = admin.parameters().await?;
        Ok(AiSettingsResponse::Ok(Json(settings_of(parameters))))
    }

    #[oai(
        path = "/ai/settings",
        method = "put",
        operation_id = "update_ai_settings"
    )]
    async fn api_update_settings(
        &self,
        admin: AdminContext,
        body: Json<AiSettings>,
    ) -> Result<AiSettingsResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let db = &admin.services().db;
        let parameters = admin.parameters().await?;
        let model = Parameters::ActiveModel {
            id: Set(parameters.id),
            ai_enabled: Set(body.enabled),
            ai_allow_auto_run: Set(body.allow_auto_run),
            ai_send_terminal_output: Set(body.send_terminal_output),
            ..Default::default()
        };
        let updated = model.update(db).await?;
        info!(
            enabled = body.enabled,
            allow_auto_run = body.allow_auto_run,
            send_terminal_output = body.send_terminal_output,
            "AI assistant settings updated"
        );
        Ok(AiSettingsResponse::Ok(Json(settings_of(&updated))))
    }

    #[oai(
        path = "/ai/providers",
        method = "get",
        operation_id = "get_ai_providers"
    )]
    async fn api_get_providers(
        &self,
        admin: AdminContext,
    ) -> Result<GetAiProvidersResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let providers = AiProvider::Entity::find()
            .order_by_asc(AiProvider::Column::Name)
            .all(&admin.services().db)
            .await?
            .into_iter()
            .map(Into::into)
            .collect();
        Ok(GetAiProvidersResponse::Ok(Json(providers)))
    }

    #[oai(
        path = "/ai/providers",
        method = "post",
        operation_id = "create_ai_provider"
    )]
    async fn api_create_provider(
        &self,
        admin: AdminContext,
        body: Json<AiProviderDataRequest>,
    ) -> Result<CreateAiProviderResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let db = &admin.services().db;

        let mut model = AiProvider::ActiveModel {
            id: Set(Uuid::new_v4()),
            created: Set(OffsetDateTime::now_utc()),
            ..Default::default()
        };
        if let Err(Invalid(message)) = apply_request(&mut model, &body, None) {
            return Ok(CreateAiProviderResponse::BadRequest(Json(
                AiErrorBody::new(message),
            )));
        }
        match model.insert(db).await {
            Ok(model) => {
                info!(provider = %model.name, "AI provider created");
                Ok(CreateAiProviderResponse::Created(Json(model.into())))
            }
            Err(e) if is_unique_violation(&e) => Ok(CreateAiProviderResponse::Conflict(Json(
                AiErrorBody::new(NAME_TAKEN),
            ))),
            Err(e) => Err(e.into()),
        }
    }

    #[oai(
        path = "/ai/providers/:id",
        method = "get",
        operation_id = "get_ai_provider"
    )]
    async fn api_get_provider(
        &self,
        admin: AdminContext,
        Path(id): Path<Uuid>,
    ) -> Result<GetAiProviderResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        Ok(
            match AiProvider::Entity::find_by_id(id)
                .one(&admin.services().db)
                .await?
            {
                Some(model) => GetAiProviderResponse::Ok(Json(model.into())),
                None => GetAiProviderResponse::NotFound,
            },
        )
    }

    #[oai(
        path = "/ai/providers/:id",
        method = "put",
        operation_id = "update_ai_provider"
    )]
    async fn api_update_provider(
        &self,
        admin: AdminContext,
        Path(id): Path<Uuid>,
        body: Json<AiProviderDataRequest>,
    ) -> Result<UpdateAiProviderResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let db = &admin.services().db;

        let Some(existing) = AiProvider::Entity::find_by_id(id).one(db).await? else {
            return Ok(UpdateAiProviderResponse::NotFound);
        };
        let mut model: AiProvider::ActiveModel = existing.clone().into();
        if let Err(Invalid(message)) = apply_request(&mut model, &body, Some(&existing)) {
            return Ok(UpdateAiProviderResponse::BadRequest(Json(
                AiErrorBody::new(message),
            )));
        }
        match model.update(db).await {
            Ok(model) => {
                info!(provider = %model.name, "AI provider updated");
                Ok(UpdateAiProviderResponse::Ok(Json(model.into())))
            }
            Err(e) if is_unique_violation(&e) => Ok(UpdateAiProviderResponse::Conflict(Json(
                AiErrorBody::new(NAME_TAKEN),
            ))),
            Err(e) => Err(e.into()),
        }
    }

    #[oai(
        path = "/ai/providers/:id",
        method = "delete",
        operation_id = "delete_ai_provider"
    )]
    async fn api_delete_provider(
        &self,
        admin: AdminContext,
        Path(id): Path<Uuid>,
    ) -> Result<DeleteAiProviderResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let db = &admin.services().db;
        let Some(model) = AiProvider::Entity::find_by_id(id).one(db).await? else {
            return Ok(DeleteAiProviderResponse::NotFound);
        };
        let name = model.name.clone();
        model.delete(db).await?;
        info!(provider = %name, "AI provider deleted");
        Ok(DeleteAiProviderResponse::Deleted)
    }

    /// Lists the models a provider offers, to pick the allowed ones
    #[oai(
        path = "/ai/discover-models",
        method = "post",
        operation_id = "discover_ai_models"
    )]
    async fn api_discover_models(
        &self,
        admin: AdminContext,
        body: Json<AiDiscoverModelsRequest>,
    ) -> Result<DiscoverModelsResponse, WarpgateError> {
        admin.require(AdminPermission::ConfigEdit)?;
        let services = admin.services();

        let stored = match body.provider_id {
            Some(id) => match AiProvider::Entity::find_by_id(id).one(&services.db).await? {
                Some(provider) => Some(provider.api_key),
                None => {
                    return Ok(DiscoverModelsResponse::NotFound(Json(AiErrorBody::new(
                        "AI provider not found",
                    ))));
                }
            },
            None => None,
        };
        // the same rules as saving, so a blank key means "the stored one"
        let api_key = match incoming_api_key(&body.api_key, stored.as_ref()) {
            Ok(key) => key,
            Err(Invalid(message)) => {
                return Ok(DiscoverModelsResponse::BadRequest(Json(AiErrorBody::new(
                    message,
                ))));
            }
        };
        let api_key = match api_key.resolve(&*services.secret_backends).await {
            Ok(key) => key,
            Err(error) => {
                return Ok(DiscoverModelsResponse::BadRequest(Json(AiErrorBody::new(
                    format!("Could not read the API key: {}", error.user_facing_reason()),
                ))));
            }
        };

        let client = match AiClient::shared() {
            Ok(client) => client,
            Err(error) => return Ok(provider_error(&error)),
        };
        Ok(
            match client
                .list_models(ProviderEndpoint {
                    protocol: body.protocol,
                    base_url: &body.base_url,
                    api_key: api_key.expose_secret(),
                })
                .await
            {
                Ok(models) => DiscoverModelsResponse::Ok(Json(AiDiscoverModelsResponse { models })),
                Err(error) => provider_error(&error),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(value: &str) -> MaybeSecretRef {
        MaybeSecretRef::Inline(StoredSecret::from(value.to_owned()))
    }

    fn value(key: &MaybeSecretRef) -> String {
        match key {
            MaybeSecretRef::Inline(v) => v.reveal().unwrap().expose_secret().clone(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn blank_key_keeps_the_stored_inline_key() {
        let stored = inline("sk-old");
        assert_eq!(
            value(&incoming_api_key(&inline(""), Some(&stored)).ok().unwrap()),
            "sk-old"
        );
        assert_eq!(
            value(&incoming_api_key(&inline(""), None).ok().unwrap()),
            ""
        );
        assert_eq!(
            value(
                &incoming_api_key(&inline("sk-new"), Some(&stored))
                    .ok()
                    .unwrap()
            ),
            "sk-new"
        );
    }

    #[test]
    fn blank_key_clears_a_stored_reference() {
        let reference: MaybeSecretRef = "secret://vault/kv/ai#key".parse().unwrap();
        let out = incoming_api_key(&inline(""), Some(&reference))
            .ok()
            .unwrap();
        assert_eq!(value(&out), "");
        let kept = incoming_api_key(&reference, Some(&inline("x")))
            .ok()
            .unwrap();
        assert_eq!(kept, reference);
    }

    #[test]
    fn foreign_envelopes_are_rejected() {
        let envelope = inline(&format!("wgenc:v1:0123abcd:{}", "A".repeat(40)));
        let MaybeSecretRef::Inline(raw) = &envelope else {
            unreachable!()
        };
        assert!(is_envelope(raw.stored_value()));
        assert!(incoming_api_key(&envelope, None).is_err());
        assert!(incoming_api_key(&envelope, Some(&inline("other"))).is_err());
        assert!(incoming_api_key(&envelope, Some(&envelope)).is_ok());
    }

    #[test]
    fn models_are_trimmed_and_deduplicated() {
        let models = clean_models(&[" a ".into(), "b".into(), "a".into(), String::new()])
            .ok()
            .unwrap();
        assert_eq!(models, ["a", "b"]);
        assert!(clean_models(&["x".repeat(300)]).is_err());
    }
}
