//! A web SSH session's link to its workspace session (the saved, shareable session the
//! user opened): which tmux shells are its, and what this user may do in them.

use std::sync::atomic::{AtomicBool, Ordering};

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};
use time::OffsetDateTime;
use tracing::warn;
use uuid::Uuid;
use warpgate_db_entities::WorkspaceSession;

use crate::tmux;

pub struct WorkspaceBinding {
    pub id: Uuid,
    pub target_id: Uuid,
    /// The user owns the workspace session (others joined a shared one)
    pub owner: bool,
    /// A viewer of a session shared read-only: sees the shells, can't type
    view_only: AtomicBool,
    db: DatabaseConnection,
}

impl WorkspaceBinding {
    pub fn new(
        id: Uuid,
        target_id: Uuid,
        owner: bool,
        view_only: bool,
        db: DatabaseConnection,
    ) -> Self {
        Self {
            id,
            target_id,
            owner,
            view_only: AtomicBool::new(view_only),
            db,
        }
    }

    pub fn view_only(&self) -> bool {
        self.view_only.load(Ordering::Relaxed)
    }

    pub fn set_view_only(&self, view_only: bool) {
        self.view_only.store(view_only, Ordering::Relaxed);
    }

    /// Names of this workspace's tmux shells start with this
    pub fn prefix(&self) -> String {
        tmux::session_prefix(self.id)
    }

    /// Ends the workspace session (its owner left a non-persistent one)
    pub async fn mark_ended(&self) {
        let result = WorkspaceSession::Entity::update_many()
            .col_expr(
                WorkspaceSession::Column::Ended,
                Expr::value(Some(OffsetDateTime::now_utc())),
            )
            .filter(WorkspaceSession::Column::Id.eq(self.id))
            .filter(WorkspaceSession::Column::Ended.is_null())
            .exec(&self.db)
            .await;
        if let Err(error) = result {
            warn!(workspace=%self.id, %error, "Failed to mark the workspace session ended");
        }
    }

    /// Shell name prefixes of the ended workspace sessions on this target: their shells
    /// are leftovers to clean up
    pub async fn ended_prefixes(&self) -> Vec<String> {
        WorkspaceSession::Entity::find()
            .select_only()
            .column(WorkspaceSession::Column::Id)
            .filter(WorkspaceSession::Column::TargetId.eq(self.target_id))
            .filter(WorkspaceSession::Column::Ended.is_not_null())
            .into_tuple::<Uuid>()
            .all(&self.db)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(tmux::session_prefix)
            .collect()
    }
}
