use std::sync::Arc;

use poem::Request;
use poem::session::Session;
use poem::web::{Data, RemoteAddr};
use poem_openapi::param::Path;
use poem_openapi::payload::Json;
use poem_openapi::{Object, OpenApi};
use uuid::Uuid;
use warpgate_common::UserSessionId;
use warpgate_web_clients_common::ManagedSession;
use warpgate_web_ssh::WebSshClientManager;
use warpgate_web_ssh::workspace::WorkspaceBinding;

use crate::api::auth_scheme::AuthedSession;
use crate::api::common::{WebClientTargetAccess, authorize_web_client_target};
use crate::api::web_clients::{
    CreateWebClientSessionResponse, DeleteWebClientSessionResponse, GetWebClientSessionResponse,
    WebClientSessionCreated, create_web_client_session, delete_web_client_session,
    get_web_client_session,
};
use crate::api::workspace_sessions::{load_visible, touch};

pub struct Api;

#[derive(Object)]
struct CreateWebSshSessionBody {
    target_id: Uuid,
    /// Show this workspace session (reattaching to the user's live session for it, if any)
    workspace_session_id: Option<Uuid>,
}

#[OpenApi]
impl Api {
    #[oai(
        path = "/web-ssh/sessions",
        method = "post",
        operation_id = "create_web_ssh_session"
    )]
    async fn api_create_web_ssh_session(
        &self,
        remote_addr: &RemoteAddr,
        session: &Session,
        ctx: AuthedSession,
        body: Json<CreateWebSshSessionBody>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<CreateWebClientSessionResponse> {
        let mut persistent = false;
        let mut binding = None;
        if let Some(workspace_id) = body.workspace_session_id {
            let Some(visible) = load_visible(&ctx, workspace_id).await? else {
                return Ok(CreateWebClientSessionResponse::NotFound);
            };
            if visible.model.kind != "ssh" || visible.model.target_id != body.target_id {
                return Ok(CreateWebClientSessionResponse::NotFound);
            }
            touch(&ctx.services().db, &visible.model).await;
            // Reattaching gets the same checks as connecting: a recent web login, web
            // clients enabled, and the user's authorization for the target
            match authorize_web_client_target(&ctx, session, body.target_id).await? {
                WebClientTargetAccess::Authorized(_) => {}
                WebClientTargetAccess::ReauthRequired => {
                    return Ok(CreateWebClientSessionResponse::ReauthRequired);
                }
                WebClientTargetAccess::Forbidden => {
                    return Ok(CreateWebClientSessionResponse::Forbidden);
                }
                WebClientTargetAccess::NotFound => {
                    return Ok(CreateWebClientSessionResponse::NotFound);
                }
            }
            if let Some(user) = ctx.auth.as_full_user()
                && let Some(live) = manager
                    .user_workspace_session(user.user_id(), workspace_id)
                    .await
            {
                return Ok(CreateWebClientSessionResponse::Created(Json(
                    WebClientSessionCreated {
                        session_id: live.id(),
                    },
                )));
            }
            persistent = visible.is_owner && visible.model.persistent;
            binding = Some(WorkspaceBinding::new(
                workspace_id,
                visible.model.target_id,
                visible.is_owner,
                !visible.can_control,
                ctx.services().db.clone(),
            ));
        }
        create_web_client_session(&ctx, session, body.target_id, |authorization| {
            manager.create_session(
                ctx.services(),
                authorization,
                remote_addr.0.as_socket_addr().copied(),
                persistent,
                binding,
            )
        })
        .await
    }

    #[oai(
        path = "/web-ssh/sessions/:session_id",
        method = "get",
        operation_id = "get_web_ssh_session"
    )]
    async fn api_get_web_ssh_session(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<GetWebClientSessionResponse> {
        get_web_client_session(&ctx, req, session_id, &manager).await
    }

    #[oai(
        path = "/web-ssh/sessions/:session_id",
        method = "delete",
        operation_id = "delete_web_ssh_session"
    )]
    async fn api_delete_web_ssh_session(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<DeleteWebClientSessionResponse> {
        delete_web_client_session(&ctx, req, session_id, &manager).await
    }
}
