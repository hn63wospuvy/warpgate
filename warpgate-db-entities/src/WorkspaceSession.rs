use sea_orm::entity::prelude::*;
use time::OffsetDateTime;
use uuid::Uuid;

/// A named, resumable session on a target (web SSH shells, a DB console's tabs and
/// queries). It outlives the browser and Warpgate restarts, and its owner can share it
/// with the other users who can access the target.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "workspace_sessions")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub target_id: Uuid,
    pub owner_id: Uuid,
    /// `ssh` or `db`
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub kind: String,
    #[sea_orm(column_type = "String(StringLen::N(255))")]
    pub name: String,
    /// Keeps running with no browser attached until ended; otherwise ends with its
    /// owner's browser session
    pub persistent: bool,
    pub shared: bool,
    /// `view` or `control`: what the other users can do in a shared session
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub share_mode: String,
    /// Client state (a DB console's tabs and queries), opaque to the server
    pub state: serde_json::Value,
    /// Incremented on every state write
    pub state_version: i64,
    pub created: OffsetDateTime,
    pub last_used: OffsetDateTime,
    /// Set when the session is ended; kept a while so its leftovers on the target (tmux
    /// shells) can be cleaned up by a later session
    pub ended: Option<OffsetDateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
