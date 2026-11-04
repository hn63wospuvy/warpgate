//! Web database console (MySQL / Postgres targets)

use std::sync::Arc;

use poem::http::StatusCode;
use poem::session::Session;
use poem::web::{Data, RemoteAddr};
use poem::{Request, Response};
use poem_openapi::param::{Path, Query};
use poem_openapi::payload::{Json, PlainText};
use poem_openapi::{ApiResponse, Object, OpenApi};
use tracing::warn;
use warpgate_admin::api::cluster_proxy::{
    ReparseForwardedResponse, forwarded_error, parse_forwarded_body, proxy_or_serve,
};
use warpgate_common::{Protocol, TargetOptions, UserFacingReason, UserSessionId, WarpgateError};
use warpgate_common_http::auth::web_reauth_required;
use warpgate_core::{ConfigProvider, authorize_for_target};
use warpgate_web_db::types::{
    DbQueryRequest, DbQueryResult, DbSchemaColumn, DbSessionInfo, DbSwitchDatabaseRequest, DbTable,
    DbTableStructure,
};
use warpgate_web_db::{WebDbClientManager, WebDbError, WebDbSession};

use crate::api::auth_scheme::AuthedSession;
use crate::api::common::{WebClientTargetAccess, web_client_session_owner};

pub struct Api;

#[derive(Object)]
struct CreateWebDbSessionBody {
    target_name: String,
    /// Defaults to the target's default database
    database: Option<String>,
}

#[derive(ApiResponse)]
enum CreateWebDbSessionResponse {
    #[oai(status = 201)]
    Created(Json<DbSessionInfo>),
    #[oai(status = 401)]
    ReauthRequired,
    /// Not authorized for the target, or the session approval was refused / timed out
    #[oai(status = 403)]
    Forbidden,
    #[oai(status = 404)]
    NotFound,
    #[oai(status = 429)]
    TooManyRequests,
    /// Could not connect to the database. Not 502: Cloudflare replaces an
    /// origin's 502 with its own error page, which hides the reason.
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum GetWebDbSessionResponse {
    #[oai(status = 200)]
    Ok(Json<DbSessionInfo>),
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum DeleteWebDbSessionResponse {
    #[oai(status = 204)]
    Deleted,
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum WebDbListTablesResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<DbTable>>),
    #[oai(status = 404)]
    NotFound,
    /// The database returned an error
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum WebDbTableStructureResponse {
    #[oai(status = 200)]
    Ok(Json<DbTableStructure>),
    /// No such session or table
    #[oai(status = 404)]
    NotFound,
    /// The database returned an error
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum WebDbListDatabasesResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<String>>),
    #[oai(status = 404)]
    NotFound,
    /// The database returned an error
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum WebDbSwitchDatabaseResponse {
    #[oai(status = 200)]
    Ok(Json<DbSessionInfo>),
    #[oai(status = 404)]
    NotFound,
    /// Could not connect to that database (the session keeps the current one)
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum WebDbSchemaResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<DbSchemaColumn>>),
    #[oai(status = 404)]
    NotFound,
    /// The database returned an error
    #[oai(status = 424)]
    UpstreamFailed(PlainText<String>),
}

#[derive(ApiResponse)]
enum WebDbQueryResponse {
    /// Database errors are reported in the result (`kind: error`)
    #[oai(status = 200)]
    Ok(Json<DbQueryResult>),
    #[oai(status = 404)]
    NotFound,
}

/// Same gate as the other in-browser clients (full user, recent web login,
/// web clients enabled, target authorization), for database targets by name.
async fn authorize_web_db_target(
    ctx: &AuthedSession,
    session: &Session,
    target_name: &str,
) -> poem::Result<WebClientTargetAccess> {
    let Some(full) = ctx.auth.as_full_user() else {
        return Ok(WebClientTargetAccess::Forbidden);
    };
    if web_reauth_required(ctx, session).await? {
        return Ok(WebClientTargetAccess::ReauthRequired);
    }
    if !ctx.parameters().await?.web_clients_enabled {
        return Ok(WebClientTargetAccess::Forbidden);
    }
    let config_provider = ctx.services().config_provider.as_ref();
    let Some(target) = config_provider.get_target_by_name(target_name).await? else {
        return Ok(WebClientTargetAccess::NotFound);
    };
    let protocol = match target.options {
        TargetOptions::MySql(_) => Protocol::MySql,
        TargetOptions::Postgres(_) => Protocol::Postgres,
        _ => return Ok(WebClientTargetAccess::NotFound),
    };
    Ok(
        authorize_for_target(config_provider, &full.identity(protocol), target)
            .await?
            .map_or(
                WebClientTargetAccess::Forbidden,
                WebClientTargetAccess::Authorized,
            ),
    )
}

async fn lookup(
    ctx: &AuthedSession,
    manager: &WebDbClientManager,
    session_id: UserSessionId,
) -> Option<Arc<WebDbSession>> {
    let user = ctx.auth.as_full_user()?;
    manager.lookup_user_session(session_id, &user).await
}

#[OpenApi]
impl Api {
    #[oai(
        path = "/web-db/sessions",
        method = "post",
        operation_id = "create_web_db_session"
    )]
    async fn api_create_web_db_session(
        &self,
        remote_addr: &RemoteAddr,
        session: &Session,
        ctx: AuthedSession,
        body: Json<CreateWebDbSessionBody>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<CreateWebDbSessionResponse> {
        let authorization = match authorize_web_db_target(&ctx, session, &body.target_name).await? {
            WebClientTargetAccess::Authorized(authorization) => authorization,
            WebClientTargetAccess::ReauthRequired => {
                return Ok(CreateWebDbSessionResponse::ReauthRequired);
            }
            WebClientTargetAccess::Forbidden => return Ok(CreateWebDbSessionResponse::Forbidden),
            WebClientTargetAccess::NotFound => return Ok(CreateWebDbSessionResponse::NotFound),
        };

        let body = body.0;
        Ok(
            match manager
                .create_session(
                    ctx.services(),
                    authorization,
                    remote_addr.0.as_socket_addr().copied(),
                    body.database,
                )
                .await
            {
                Ok(info) => CreateWebDbSessionResponse::Created(Json(info)),
                Err(WebDbError::Warpgate(WarpgateError::SessionLimitReached)) => {
                    CreateWebDbSessionResponse::TooManyRequests
                }
                Err(
                    WebDbError::Warpgate(WarpgateError::InvalidTarget)
                    | WebDbError::UnsupportedTarget,
                ) => CreateWebDbSessionResponse::NotFound,
                Err(
                    WebDbError::ApprovalRefused
                    | WebDbError::ApprovalExpired
                    | WebDbError::Warpgate(WarpgateError::SessionNotApproved),
                ) => CreateWebDbSessionResponse::Forbidden,
                Err(WebDbError::Warpgate(e)) => return Err(e.into()),
                Err(e) => {
                    warn!(target=%body.target_name, error=%e, "Could not open a web database session");
                    CreateWebDbSessionResponse::UpstreamFailed(PlainText(e.user_facing_reason()))
                }
            },
        )
    }

    #[oai(
        path = "/web-db/sessions/:session_id",
        method = "get",
        operation_id = "get_web_db_session"
    )]
    async fn api_get_web_db_session(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<GetWebDbSessionResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            Ok(match lookup(&ctx, &manager, session_id).await {
                Some(session) => GetWebDbSessionResponse::Ok(Json(session.info())),
                None => GetWebDbSessionResponse::NotFound,
            })
        })
        .await
    }

    #[oai(
        path = "/web-db/sessions/:session_id",
        method = "delete",
        operation_id = "delete_web_db_session"
    )]
    async fn api_delete_web_db_session(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<DeleteWebDbSessionResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            if lookup(&ctx, &manager, session_id).await.is_none() {
                return Ok(DeleteWebDbSessionResponse::NotFound);
            }
            manager.remove_session(session_id).await;
            Ok(DeleteWebDbSessionResponse::Deleted)
        })
        .await
    }

    #[oai(
        path = "/web-db/sessions/:session_id/tables",
        method = "get",
        operation_id = "web_db_list_tables"
    )]
    async fn api_web_db_list_tables(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbListTablesResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbListTablesResponse::NotFound);
            };
            Ok(match session.list_tables().await {
                Ok(tables) => WebDbListTablesResponse::Ok(Json(tables)),
                Err(WebDbError::Closed) => WebDbListTablesResponse::NotFound,
                Err(e) => {
                    WebDbListTablesResponse::UpstreamFailed(PlainText(e.user_facing_reason()))
                }
            })
        })
        .await
    }

    /// The target's databases the session can switch to
    #[oai(
        path = "/web-db/sessions/:session_id/databases",
        method = "get",
        operation_id = "web_db_list_databases"
    )]
    async fn api_web_db_list_databases(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbListDatabasesResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbListDatabasesResponse::NotFound);
            };
            Ok(match session.list_databases().await {
                Ok(databases) => WebDbListDatabasesResponse::Ok(Json(databases)),
                Err(WebDbError::Closed) => WebDbListDatabasesResponse::NotFound,
                Err(e) => {
                    WebDbListDatabasesResponse::UpstreamFailed(PlainText(e.user_facing_reason()))
                }
            })
        })
        .await
    }

    /// Reconnects the session to another database of the same target
    #[oai(
        path = "/web-db/sessions/:session_id/database",
        method = "post",
        operation_id = "web_db_switch_database"
    )]
    async fn api_web_db_switch_database(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        body: Json<DbSwitchDatabaseRequest>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbSwitchDatabaseResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, Some(&body.0), || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbSwitchDatabaseResponse::NotFound);
            };
            Ok(match session.switch_database(&body.database).await {
                Ok(info) => WebDbSwitchDatabaseResponse::Ok(Json(info)),
                Err(WebDbError::Closed) => WebDbSwitchDatabaseResponse::NotFound,
                Err(e) => {
                    WebDbSwitchDatabaseResponse::UpstreamFailed(PlainText(e.user_facing_reason()))
                }
            })
        })
        .await
    }

    /// Every column of every table, for the AI query assistant
    #[oai(
        path = "/web-db/sessions/:session_id/schema",
        method = "get",
        operation_id = "web_db_schema"
    )]
    async fn api_web_db_schema(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbSchemaResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbSchemaResponse::NotFound);
            };
            Ok(match session.schema_overview().await {
                Ok(columns) => WebDbSchemaResponse::Ok(Json(columns)),
                Err(WebDbError::Closed) => WebDbSchemaResponse::NotFound,
                Err(e) => WebDbSchemaResponse::UpstreamFailed(PlainText(e.user_facing_reason())),
            })
        })
        .await
    }

    #[oai(
        path = "/web-db/sessions/:session_id/tables/structure",
        method = "get",
        operation_id = "web_db_table_structure"
    )]
    async fn api_web_db_table_structure(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        name: Query<String>,
        schema: Query<Option<String>>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbTableStructureResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbTableStructureResponse::NotFound);
            };
            let schema = schema.0.as_deref().filter(|s| !s.is_empty());
            Ok(match session.table_structure(&name, schema).await {
                Ok(Some(structure)) => WebDbTableStructureResponse::Ok(Json(structure)),
                Ok(None) | Err(WebDbError::Closed) => WebDbTableStructureResponse::NotFound,
                Err(e) => {
                    WebDbTableStructureResponse::UpstreamFailed(PlainText(e.user_facing_reason()))
                }
            })
        })
        .await
    }

    #[oai(
        path = "/web-db/sessions/:session_id/query",
        method = "post",
        operation_id = "web_db_query"
    )]
    async fn api_web_db_query(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        body: Json<DbQueryRequest>,
        manager: Data<&Arc<WebDbClientManager>>,
    ) -> poem::Result<WebDbQueryResponse> {
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, Some(&body.0), || async {
            let Some(session) = lookup(&ctx, &manager, session_id).await else {
                return Ok(WebDbQueryResponse::NotFound);
            };
            Ok(WebDbQueryResponse::Ok(Json(
                session.query(body.0.clone()).await,
            )))
        })
        .await
    }
}

async fn upstream_failed_text(response: Response) -> poem::Result<PlainText<String>> {
    Ok(PlainText(
        response
            .into_body()
            .into_string()
            .await
            .map_err(poem::error::InternalServerError)?,
    ))
}

impl ReparseForwardedResponse for GetWebDbSessionResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for DeleteWebDbSessionResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::NO_CONTENT => Ok(Self::Deleted),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbListTablesResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            StatusCode::FAILED_DEPENDENCY => {
                Ok(Self::UpstreamFailed(upstream_failed_text(response).await?))
            }
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbTableStructureResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            StatusCode::FAILED_DEPENDENCY => {
                Ok(Self::UpstreamFailed(upstream_failed_text(response).await?))
            }
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbQueryResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbListDatabasesResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            StatusCode::FAILED_DEPENDENCY => {
                Ok(Self::UpstreamFailed(upstream_failed_text(response).await?))
            }
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbSwitchDatabaseResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            StatusCode::FAILED_DEPENDENCY => {
                Ok(Self::UpstreamFailed(upstream_failed_text(response).await?))
            }
            _ => Err(forwarded_error(response).await),
        }
    }
}

impl ReparseForwardedResponse for WebDbSchemaResponse {
    async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
        match response.status() {
            StatusCode::OK => Ok(Self::Ok(Json(parse_forwarded_body(response).await?))),
            StatusCode::NOT_FOUND => Ok(Self::NotFound),
            StatusCode::FAILED_DEPENDENCY => {
                Ok(Self::UpstreamFailed(upstream_failed_text(response).await?))
            }
            _ => Err(forwarded_error(response).await),
        }
    }
}
