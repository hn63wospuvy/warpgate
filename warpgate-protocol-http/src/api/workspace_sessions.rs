//! Workspace sessions: named, resumable sessions on a target (web SSH shells, a DB
//! console's tabs and queries) that outlive the browser and Warpgate restarts. Their
//! owner can share them, read-only or with control, with the users who can access the
//! target; each viewer still connects with their own access.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use poem::web::Data;
use poem_openapi::param::{Path, Query};
use poem_openapi::payload::Json;
use poem_openapi::{ApiResponse, Enum, Object, OpenApi};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, Set,
};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use warpgate_common::{TargetOptions, WarpgateError};
use warpgate_core::ConfigProvider;
use warpgate_db_entities::Target::TargetKind;
use warpgate_db_entities::{User, WorkspaceSession};
use warpgate_web_ssh::WebSshClientManager;

use crate::api::auth_scheme::AuthedSession;

pub struct Api;

/// Ended sessions are kept this long so their leftover shells can be cleaned up
const ENDED_RETENTION: Duration = Duration::days(30);
/// Upper bound for a session's saved client state
const MAX_STATE_BYTES: usize = 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;

#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
#[oai(rename_all = "snake_case")]
pub enum WorkspaceSessionKind {
    Ssh,
    Db,
}

impl WorkspaceSessionKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Db => "db",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "ssh" => Some(Self::Ssh),
            "db" => Some(Self::Db),
            _ => None,
        }
    }

    const fn for_target(options: &TargetOptions) -> Option<Self> {
        match options {
            TargetOptions::Ssh(_) => Some(Self::Ssh),
            TargetOptions::MySql(_) | TargetOptions::Postgres(_) => Some(Self::Db),
            _ => None,
        }
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
#[oai(rename_all = "snake_case")]
pub enum WorkspaceShareMode {
    /// Others can watch but not type or change anything
    View,
    /// Others can do everything the owner can, except ending or re-sharing it
    Control,
}

impl WorkspaceShareMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Control => "control",
        }
    }

    fn parse(s: &str) -> Self {
        if s == "control" {
            Self::Control
        } else {
            Self::View
        }
    }
}

#[derive(Object)]
pub struct WorkspaceSessionInfo {
    pub id: Uuid,
    pub target_id: Uuid,
    pub target_name: String,
    pub target_kind: TargetKind,
    pub kind: WorkspaceSessionKind,
    pub name: String,
    pub owner_username: String,
    pub is_owner: bool,
    /// The current user may type / run queries / edit (owner, or shared with control)
    pub can_control: bool,
    pub persistent: bool,
    pub shared: bool,
    pub share_mode: WorkspaceShareMode,
    pub created: OffsetDateTime,
    pub last_used: OffsetDateTime,
    /// Someone has it open on this Warpgate node right now
    pub live: bool,
}

#[derive(Object)]
struct CreateWorkspaceSessionBody {
    target_id: Uuid,
    name: Option<String>,
    /// Keep running with no browser attached until ended (web SSH). Default true.
    persistent: Option<bool>,
}

#[derive(Object)]
struct UpdateWorkspaceSessionBody {
    name: Option<String>,
    persistent: Option<bool>,
    shared: Option<bool>,
    share_mode: Option<WorkspaceShareMode>,
}

#[derive(Object)]
pub struct WorkspaceSessionState {
    /// Opaque client state
    pub state: serde_json::Value,
    pub version: i64,
}

#[derive(Object)]
struct SaveWorkspaceSessionStateBody {
    state: serde_json::Value,
}

#[derive(ApiResponse)]
enum ListResponse {
    #[oai(status = 200)]
    Ok(Json<Vec<WorkspaceSessionInfo>>),
}

#[derive(ApiResponse)]
enum CreateResponse {
    #[oai(status = 201)]
    Created(Json<WorkspaceSessionInfo>),
    #[oai(status = 403)]
    Forbidden,
    /// No such target, or it has no web client that supports sessions
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum GetResponse {
    #[oai(status = 200)]
    Ok(Json<WorkspaceSessionInfo>),
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum UpdateResponse {
    #[oai(status = 200)]
    Ok(Json<WorkspaceSessionInfo>),
    /// Only the owner can change a session
    #[oai(status = 403)]
    Forbidden,
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum DeleteResponse {
    #[oai(status = 204)]
    Deleted,
    #[oai(status = 403)]
    Forbidden,
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum GetStateResponse {
    #[oai(status = 200)]
    Ok(Json<WorkspaceSessionState>),
    #[oai(status = 404)]
    NotFound,
}

#[derive(ApiResponse)]
enum SaveStateResponse {
    #[oai(status = 200)]
    Ok(Json<WorkspaceSessionState>),
    /// Shared read-only
    #[oai(status = 403)]
    Forbidden,
    #[oai(status = 404)]
    NotFound,
    #[oai(status = 413)]
    TooLarge,
}

/// A workspace session as the current user sees it
pub struct Visible {
    pub model: WorkspaceSession::Model,
    pub is_owner: bool,
    pub can_control: bool,
}

/// Loads a workspace session the user can see: their own, or one shared with them on a
/// target they can access. Ended sessions are not visible.
pub async fn load_visible(ctx: &AuthedSession, id: Uuid) -> Result<Option<Visible>, WarpgateError> {
    let Some(user) = ctx.auth.as_full_user() else {
        return Ok(None);
    };
    let services = ctx.services();
    let Some(model) = WorkspaceSession::Entity::find_by_id(id)
        .filter(WorkspaceSession::Column::Ended.is_null())
        .one(&services.db)
        .await?
    else {
        return Ok(None);
    };
    // Owner or not, a user who has lost access to the target loses its sessions
    let authorized = services
        .config_provider
        .authorized_target_ids(user.user_id())
        .await?;
    if !authorized.contains(&model.target_id) {
        return Ok(None);
    }
    if model.owner_id == user.user_id() {
        return Ok(Some(Visible {
            model,
            is_owner: true,
            can_control: true,
        }));
    }
    if !model.shared {
        return Ok(None);
    }
    let can_control = WorkspaceShareMode::parse(&model.share_mode) == WorkspaceShareMode::Control;
    Ok(Some(Visible {
        model,
        is_owner: false,
        can_control,
    }))
}

/// Marks a session used now
pub async fn touch(db: &DatabaseConnection, model: &WorkspaceSession::Model) {
    let mut active = model.clone().into_active_model();
    active.last_used = Set(OffsetDateTime::now_utc());
    let _ = active.update(db).await;
}

struct InfoContext {
    targets: HashMap<Uuid, (String, TargetKind)>,
    usernames: HashMap<Uuid, String>,
    live: HashSet<Uuid>,
}

impl InfoContext {
    async fn load(
        ctx: &AuthedSession,
        models: &[&WorkspaceSession::Model],
        ssh: &WebSshClientManager,
    ) -> Result<Self, WarpgateError> {
        let services = ctx.services();
        let targets = services
            .config_provider
            .list_targets()
            .await?
            .into_iter()
            .map(|t| {
                let kind = TargetKind::from(&t.options);
                (t.id, (t.name, kind))
            })
            .collect();
        let owner_ids: HashSet<Uuid> = models.iter().map(|m| m.owner_id).collect();
        let usernames = User::Entity::find()
            .filter(User::Column::Id.is_in(owner_ids))
            .all(&services.db)
            .await?
            .into_iter()
            .map(|u| (u.id, u.username))
            .collect();
        let mut live = HashSet::new();
        for model in models {
            if !ssh.workspace_sessions(model.id).await.is_empty() {
                live.insert(model.id);
            }
        }
        Ok(Self {
            targets,
            usernames,
            live,
        })
    }

    fn info(&self, visible: &Visible) -> Option<WorkspaceSessionInfo> {
        let model = &visible.model;
        let (target_name, target_kind) = self.targets.get(&model.target_id)?.clone();
        Some(WorkspaceSessionInfo {
            id: model.id,
            target_id: model.target_id,
            target_name,
            target_kind,
            kind: WorkspaceSessionKind::parse(&model.kind)?,
            name: model.name.clone(),
            owner_username: self
                .usernames
                .get(&model.owner_id)
                .cloned()
                .unwrap_or_default(),
            is_owner: visible.is_owner,
            can_control: visible.can_control,
            persistent: model.persistent,
            shared: model.shared,
            share_mode: WorkspaceShareMode::parse(&model.share_mode),
            created: model.created,
            last_used: model.last_used,
            live: self.live.contains(&model.id),
        })
    }
}

async fn info_of(
    ctx: &AuthedSession,
    visible: &Visible,
    ssh: &WebSshClientManager,
) -> Result<Option<WorkspaceSessionInfo>, WarpgateError> {
    Ok(InfoContext::load(ctx, &[&visible.model], ssh)
        .await?
        .info(visible))
}

fn clean_name(name: &str) -> String {
    name.trim().chars().take(MAX_NAME_CHARS).collect()
}

#[OpenApi]
impl Api {
    /// The user's own sessions and those shared with them, most recently used first
    #[oai(
        path = "/workspace-sessions",
        method = "get",
        operation_id = "get_workspace_sessions"
    )]
    async fn api_list(
        &self,
        ctx: AuthedSession,
        target_id: Query<Option<Uuid>>,
        ssh: Data<&Arc<WebSshClientManager>>,
    ) -> Result<ListResponse, WarpgateError> {
        let Some(user) = ctx.auth.as_full_user() else {
            return Ok(ListResponse::Ok(Json(vec![])));
        };
        let services = ctx.services();

        WorkspaceSession::Entity::delete_many()
            .filter(WorkspaceSession::Column::Ended.lt(OffsetDateTime::now_utc() - ENDED_RETENTION))
            .exec(&services.db)
            .await?;

        let authorized = services
            .config_provider
            .authorized_target_ids(user.user_id())
            .await?;
        let mut query = WorkspaceSession::Entity::find()
            .filter(WorkspaceSession::Column::Ended.is_null())
            .order_by_desc(WorkspaceSession::Column::LastUsed);
        if let Some(target_id) = *target_id {
            query = query.filter(WorkspaceSession::Column::TargetId.eq(target_id));
        }
        let visible: Vec<Visible> = query
            .all(&services.db)
            .await?
            .into_iter()
            .filter(|model| authorized.contains(&model.target_id))
            .filter_map(|model| {
                if model.owner_id == user.user_id() {
                    Some(Visible {
                        model,
                        is_owner: true,
                        can_control: true,
                    })
                } else if model.shared {
                    let can_control =
                        WorkspaceShareMode::parse(&model.share_mode) == WorkspaceShareMode::Control;
                    Some(Visible {
                        model,
                        is_owner: false,
                        can_control,
                    })
                } else {
                    None
                }
            })
            .collect();

        let models: Vec<_> = visible.iter().map(|v| &v.model).collect();
        let info = InfoContext::load(&ctx, &models, &ssh).await?;
        Ok(ListResponse::Ok(Json(
            visible.iter().filter_map(|v| info.info(v)).collect(),
        )))
    }

    #[oai(
        path = "/workspace-sessions",
        method = "post",
        operation_id = "create_workspace_session"
    )]
    async fn api_create(
        &self,
        ctx: AuthedSession,
        body: Json<CreateWorkspaceSessionBody>,
        ssh: Data<&Arc<WebSshClientManager>>,
    ) -> Result<CreateResponse, WarpgateError> {
        let Some(user) = ctx.auth.as_full_user() else {
            return Ok(CreateResponse::Forbidden);
        };
        let services = ctx.services();
        let Some(target) = services
            .config_provider
            .get_target_by_id(body.target_id)
            .await?
        else {
            return Ok(CreateResponse::NotFound);
        };
        let Some(kind) = WorkspaceSessionKind::for_target(&target.options) else {
            return Ok(CreateResponse::NotFound);
        };
        let authorized = services
            .config_provider
            .authorized_target_ids(user.user_id())
            .await?;
        if !authorized.contains(&target.id) {
            return Ok(CreateResponse::Forbidden);
        }

        let now = OffsetDateTime::now_utc();
        let name = body
            .name
            .as_deref()
            .map(clean_name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                let format = time::macros::format_description!(
                    "[month repr:short] [day padding:none], [hour]:[minute]"
                );
                now.format(&format).unwrap_or_else(|_| "Session".into())
            });
        let model = WorkspaceSession::ActiveModel {
            id: Set(Uuid::new_v4()),
            target_id: Set(target.id),
            owner_id: Set(user.user_id()),
            kind: Set(kind.as_str().into()),
            name: Set(name),
            persistent: Set(body.persistent.unwrap_or(true)),
            shared: Set(false),
            share_mode: Set(WorkspaceShareMode::View.as_str().into()),
            state: Set(serde_json::Value::Null),
            state_version: Set(0),
            created: Set(now),
            last_used: Set(now),
            ended: Set(None),
        }
        .insert(&services.db)
        .await?;

        let visible = Visible {
            model,
            is_owner: true,
            can_control: true,
        };
        match info_of(&ctx, &visible, &ssh).await? {
            Some(info) => Ok(CreateResponse::Created(Json(info))),
            None => Ok(CreateResponse::NotFound),
        }
    }

    #[oai(
        path = "/workspace-sessions/:id",
        method = "get",
        operation_id = "get_workspace_session"
    )]
    async fn api_get(
        &self,
        ctx: AuthedSession,
        id: Path<Uuid>,
        ssh: Data<&Arc<WebSshClientManager>>,
    ) -> Result<GetResponse, WarpgateError> {
        let Some(visible) = load_visible(&ctx, *id).await? else {
            return Ok(GetResponse::NotFound);
        };
        Ok(match info_of(&ctx, &visible, &ssh).await? {
            Some(info) => GetResponse::Ok(Json(info)),
            None => GetResponse::NotFound,
        })
    }

    /// Rename, share or unshare (owner only)
    #[oai(
        path = "/workspace-sessions/:id",
        method = "patch",
        operation_id = "update_workspace_session"
    )]
    async fn api_update(
        &self,
        ctx: AuthedSession,
        id: Path<Uuid>,
        body: Json<UpdateWorkspaceSessionBody>,
        ssh: Data<&Arc<WebSshClientManager>>,
    ) -> Result<UpdateResponse, WarpgateError> {
        let Some(visible) = load_visible(&ctx, *id).await? else {
            return Ok(UpdateResponse::NotFound);
        };
        if !visible.is_owner {
            return Ok(UpdateResponse::Forbidden);
        }
        let mut active = visible.model.into_active_model();
        if let Some(name) = body
            .name
            .as_deref()
            .map(clean_name)
            .filter(|n| !n.is_empty())
        {
            active.name = Set(name);
        }
        if let Some(persistent) = body.persistent {
            active.persistent = Set(persistent);
        }
        if let Some(shared) = body.shared {
            active.shared = Set(shared);
        }
        if let Some(mode) = body.share_mode {
            active.share_mode = Set(mode.as_str().into());
        }
        let model = active.update(&ctx.services().db).await?;

        ssh.update_workspace_access(
            model.id,
            model.shared,
            WorkspaceShareMode::parse(&model.share_mode) == WorkspaceShareMode::View,
            model.persistent,
        )
        .await;

        let visible = Visible {
            model,
            is_owner: true,
            can_control: true,
        };
        Ok(match info_of(&ctx, &visible, &ssh).await? {
            Some(info) => UpdateResponse::Ok(Json(info)),
            None => UpdateResponse::NotFound,
        })
    }

    /// Ends the session for everyone: its shells exit (owner only)
    #[oai(
        path = "/workspace-sessions/:id",
        method = "delete",
        operation_id = "delete_workspace_session"
    )]
    async fn api_delete(
        &self,
        ctx: AuthedSession,
        id: Path<Uuid>,
        ssh: Data<&Arc<WebSshClientManager>>,
    ) -> Result<DeleteResponse, WarpgateError> {
        let Some(visible) = load_visible(&ctx, *id).await? else {
            return Ok(DeleteResponse::NotFound);
        };
        if !visible.is_owner {
            return Ok(DeleteResponse::Forbidden);
        }
        let mut active = visible.model.into_active_model();
        active.ended = Set(Some(OffsetDateTime::now_utc()));
        let model = active.update(&ctx.services().db).await?;
        // Shells nobody can reach now are ended by the next session on the target
        ssh.end_workspace(model.id).await;
        Ok(DeleteResponse::Deleted)
    }

    #[oai(
        path = "/workspace-sessions/:id/state",
        method = "get",
        operation_id = "get_workspace_session_state"
    )]
    async fn api_get_state(
        &self,
        ctx: AuthedSession,
        id: Path<Uuid>,
    ) -> Result<GetStateResponse, WarpgateError> {
        let Some(visible) = load_visible(&ctx, *id).await? else {
            return Ok(GetStateResponse::NotFound);
        };
        Ok(GetStateResponse::Ok(Json(WorkspaceSessionState {
            state: visible.model.state,
            version: visible.model.state_version,
        })))
    }

    /// Replaces the saved client state (last write wins)
    #[oai(
        path = "/workspace-sessions/:id/state",
        method = "put",
        operation_id = "save_workspace_session_state"
    )]
    async fn api_save_state(
        &self,
        ctx: AuthedSession,
        id: Path<Uuid>,
        body: Json<SaveWorkspaceSessionStateBody>,
    ) -> Result<SaveStateResponse, WarpgateError> {
        let Some(visible) = load_visible(&ctx, *id).await? else {
            return Ok(SaveStateResponse::NotFound);
        };
        if !visible.can_control {
            return Ok(SaveStateResponse::Forbidden);
        }
        if serde_json::to_vec(&body.state).map_or(true, |s| s.len() > MAX_STATE_BYTES) {
            return Ok(SaveStateResponse::TooLarge);
        }
        let version = visible.model.state_version + 1;
        let mut active = visible.model.into_active_model();
        active.state = Set(body.0.state);
        active.state_version = Set(version);
        active.last_used = Set(OffsetDateTime::now_utc());
        let model = active.update(&ctx.services().db).await?;
        Ok(SaveStateResponse::Ok(Json(WorkspaceSessionState {
            state: model.state,
            version: model.state_version,
        })))
    }
}
