//! The web SSH terminal's AI assistant.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use poem::web::Data;
use poem::{Request, Response};
use poem_openapi::payload::Json;
use poem_openapi::types::ToJSON;
use poem_openapi::{ApiResponse, Object, OpenApi};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Serialize, Serializer};
use tracing::{info, warn};
use uuid::Uuid;
use warpgate_admin::api::cluster_proxy::{
    ReparseForwardedResponse, forwarded_error, parse_forwarded_body, proxy_or_serve,
};
use warpgate_ai::redact::redact;
use warpgate_ai::{
    AiAssistRequest, AiAssistResponse, AiClient, AiErrorBody, PromptOptions, ProviderEndpoint,
    RateLimiter,
};
use warpgate_common::{UserFacingReason, UserSessionId};
use warpgate_db_entities::AiProvider;
use warpgate_web_ssh::WebSshClientManager;

use crate::api::auth_scheme::AuthedSession;
use crate::api::common::web_client_session_owner;

/// Assist calls per user and minute
const RATE_LIMIT: usize = 20;
const MAX_LOGGED_GOAL_CHARS: usize = 500;
const MAX_LOGGED_COMMAND_CHARS: usize = 300;

static RATE_LIMITER: LazyLock<RateLimiter> =
    LazyLock::new(|| RateLimiter::new(RATE_LIMIT, Duration::from_secs(60)));

pub struct Api;

#[derive(Object, Debug, Clone)]
pub struct AiAvailableModel {
    pub provider_id: Uuid,
    pub provider_name: String,
    pub model: String,
}

#[derive(Object, Debug, Clone)]
pub struct AiAvailability {
    pub enabled: bool,
    pub allow_auto_run: bool,
    pub send_terminal_output: bool,
    pub models: Vec<AiAvailableModel>,
}

#[derive(ApiResponse)]
enum GetAiModelsResponse {
    #[oai(status = 200)]
    Ok(Json<AiAvailability>),
}

#[derive(ApiResponse)]
pub enum AiAssistApiResponse {
    #[oai(status = 200)]
    Ok(Json<AiAssistResponse>),
    /// AI is disabled, or the provider/model is not allowed
    #[oai(status = 403)]
    Forbidden(Json<AiErrorBody>),
    /// The web SSH session is not the caller's
    #[oai(status = 404)]
    NotFound(Json<AiErrorBody>),
    #[oai(status = 429)]
    TooManyRequests(Json<AiErrorBody>),
    /// The provider failed or its reply could not be used
    #[oai(status = 502)]
    BadGateway(Json<AiErrorBody>),
}

impl AiAssistApiResponse {
    fn forbidden(message: &str) -> Self {
        Self::Forbidden(Json(AiErrorBody::new(message)))
    }

    fn not_found() -> Self {
        Self::NotFound(Json(AiErrorBody::new("Session not found")))
    }
}

impl ReparseForwardedResponse for AiAssistApiResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        Ok(match response.status().as_u16() {
            200 => Self::Ok(Json(parse_forwarded_body(response).await?)),
            403 => Self::Forbidden(Json(parse_forwarded_body(response).await?)),
            404 => Self::NotFound(Json(parse_forwarded_body(response).await?)),
            429 => Self::TooManyRequests(Json(parse_forwarded_body(response).await?)),
            502 => Self::BadGateway(Json(parse_forwarded_body(response).await?)),
            _ => return Err(forwarded_error(response).await),
        })
    }
}

/// Serializes a poem-openapi object (which has no serde impl) for forwarding
struct AsJson<'a, T>(&'a T);

impl<T: ToJSON> Serialize for AsJson<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.to_json().serialize(serializer)
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

/// `risk: command` lines for the session log
fn describe_commands(response: &AiAssistResponse) -> String {
    response
        .commands
        .iter()
        .map(|c| {
            format!(
                "[{}] {}",
                c.risk.as_str(),
                redact(&truncate(&c.command, MAX_LOGGED_COMMAND_CHARS))
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

async fn serve_assist(
    ctx: &AuthedSession,
    manager: &WebSshClientManager,
    body: &AiAssistRequest,
) -> poem::Result<AiAssistApiResponse> {
    let Some(user) = ctx.auth.as_full_user() else {
        return Ok(AiAssistApiResponse::not_found());
    };
    let parameters = ctx.parameters().await?;
    if !parameters.ai_enabled {
        return Ok(AiAssistApiResponse::forbidden(
            "The AI assistant is disabled",
        ));
    }
    let Some(session) = manager
        .lookup_user_session(UserSessionId(body.web_ssh_session_id), &user)
        .await
    else {
        return Ok(AiAssistApiResponse::not_found());
    };
    if !RATE_LIMITER.check(user.user_id()) {
        return Ok(AiAssistApiResponse::TooManyRequests(Json(
            AiErrorBody::new("Too many AI requests, try again in a minute"),
        )));
    }

    let provider = AiProvider::Entity::find_by_id(body.provider_id)
        .one(&ctx.services().db)
        .await
        .map_err(warpgate_common::WarpgateError::from)?
        .filter(|p| p.enabled && p.allowed_models().contains(&body.model));
    let Some(provider) = provider else {
        return Ok(AiAssistApiResponse::forbidden(
            "This model is not available",
        ));
    };

    let goal = redact(&truncate(body.goal.trim(), MAX_LOGGED_GOAL_CHARS));
    let api_key = match provider
        .api_key
        .resolve(&*ctx.services().secret_backends)
        .await
    {
        Ok(key) => key,
        Err(error) => {
            warn!(
                session = %session.id(),
                provider = %provider.name,
                error = %error.user_facing_reason(),
                "Could not read the AI provider's API key"
            );
            return Ok(AiAssistApiResponse::BadGateway(Json(AiErrorBody::new(
                "The AI provider is not configured correctly",
            ))));
        }
    };

    let result = match AiClient::shared() {
        Ok(client) => {
            warpgate_ai::assist(
                client,
                ProviderEndpoint {
                    protocol: provider.protocol,
                    base_url: &provider.base_url,
                    api_key: api_key.expose_secret(),
                },
                body,
                PromptOptions {
                    send_terminal_output: parameters.ai_send_terminal_output,
                },
            )
            .await
        }
        Err(error) => Err(error),
    };

    match result {
        Ok(response) => {
            info!(
                session = %session.id(),
                session_username = %session.username(),
                user = %session.username(),
                target = %session.target_name(),
                provider = %provider.name,
                model = %body.model,
                mode = ?body.mode,
                %goal,
                commands = %describe_commands(&response),
                done = response.done,
                input_tokens = response.usage.as_ref().and_then(|u| u.input_tokens),
                output_tokens = response.usage.as_ref().and_then(|u| u.output_tokens),
                "AI assistant proposed {} command(s)",
                response.commands.len()
            );
            Ok(AiAssistApiResponse::Ok(Json(response)))
        }
        Err(error) => {
            warn!(
                session = %session.id(),
                session_username = %session.username(),
                user = %session.username(),
                target = %session.target_name(),
                provider = %provider.name,
                model = %body.model,
                %goal,
                %error,
                "AI assistant request failed"
            );
            Ok(AiAssistApiResponse::BadGateway(Json(AiErrorBody::new(
                error.to_string(),
            ))))
        }
    }
}

#[OpenApi]
impl Api {
    /// What the AI assistant offers the current user
    #[oai(path = "/ai/models", method = "get", operation_id = "get_ai_models")]
    async fn api_get_models(&self, ctx: AuthedSession) -> poem::Result<GetAiModelsResponse> {
        let parameters = ctx.parameters().await?;
        let enabled = parameters.ai_enabled && ctx.auth.as_full_user().is_some();
        let mut models = vec![];
        if enabled {
            let providers = AiProvider::Entity::find()
                .filter(AiProvider::Column::Enabled.eq(true))
                .order_by_asc(AiProvider::Column::Name)
                .all(&ctx.services().db)
                .await
                .map_err(warpgate_common::WarpgateError::from)?;
            for provider in providers {
                for model in provider.allowed_models() {
                    models.push(AiAvailableModel {
                        provider_id: provider.id,
                        provider_name: provider.name.clone(),
                        model,
                    });
                }
            }
        }
        Ok(GetAiModelsResponse::Ok(Json(AiAvailability {
            enabled,
            allow_auto_run: enabled && parameters.ai_allow_auto_run,
            send_terminal_output: enabled && parameters.ai_send_terminal_output,
            models,
        })))
    }

    /// Asks the AI for commands towards the user's goal in their web SSH session
    #[oai(path = "/ai/assist", method = "post", operation_id = "ai_assist")]
    async fn api_assist(
        &self,
        ctx: AuthedSession,
        req: &Request,
        body: Json<AiAssistRequest>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<AiAssistApiResponse> {
        let body = &body.0;
        let manager: &WebSshClientManager = manager.0;
        let owner = web_client_session_owner(&ctx, UserSessionId(body.web_ssh_session_id)).await?;
        proxy_or_serve(&ctx, req, owner, Some(&AsJson(body)), || {
            serve_assist(&ctx, manager, body)
        })
        .await
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use poem_openapi::types::ParseFromJSON;
    use warpgate_ai::{AiCommandRisk, AiProposedCommand};

    use super::*;

    #[test]
    fn logged_commands_are_redacted_and_labelled() {
        let response = AiAssistResponse {
            message: "m".into(),
            commands: vec![
                AiProposedCommand {
                    command: "mysql -u root -phunter2 -e 'select 1'".into(),
                    explanation: String::new(),
                    risk: AiCommandRisk::Safe,
                    interactive: false,
                },
                AiProposedCommand {
                    command: "rm -rf /tmp/x".into(),
                    explanation: String::new(),
                    risk: AiCommandRisk::Destructive,
                    interactive: false,
                },
            ],
            done: false,
            usage: None,
        };
        let text = describe_commands(&response);
        assert!(!text.contains("hunter2"));
        assert!(text.contains("[destructive] rm -rf /tmp/x"));
    }

    #[test]
    fn requests_serialize_for_forwarding() {
        let request = AiAssistRequest::parse_from_json(Some(serde_json::json!({
            "provider_id": Uuid::nil(),
            "model": "m",
            "web_ssh_session_id": Uuid::nil(),
            "goal": "g",
            "history": [{"kind": "user", "text": "hi"}, {"kind": "execution", "results": [{"command": "ls", "status": "completed", "output": "x", "exit_code": 0}]}],
            "environment": {"cwd": "/"},
            "mode": "auto",
        })))
        .unwrap();
        let json = serde_json::to_value(AsJson(&request)).unwrap();
        assert_eq!(json["history"][0]["kind"], "user");
        assert_eq!(json["history"][1]["results"][0]["status"], "completed");
        assert_eq!(json["mode"], "auto");
        let back = AiAssistRequest::parse_from_json(Some(json)).unwrap();
        assert_eq!(back, request);
    }
}
