use warpgate_common::{UserFacingReason, WarpgateError};

use crate::conn::describe_sql_error;

#[derive(Debug, thiserror::Error)]
pub enum WebDbError {
    #[error(transparent)]
    Warpgate(#[from] WarpgateError),
    #[error("{}", describe_sql_error(.0))]
    Sql(#[from] sqlx::Error),
    #[error("Not a MySQL or PostgreSQL target")]
    UnsupportedTarget,
    #[error("The session was refused by an administrator")]
    ApprovalRefused,
    #[error("The session approval timed out")]
    ApprovalExpired,
    #[error("The statement did not finish in time")]
    Timeout,
    #[error("The session was closed")]
    Closed,
    #[error(
        "The target does not support TLS. Set its TLS mode to Disabled to allow a plaintext connection."
    )]
    PlaintextRefused,
}

impl WebDbError {
    /// The upstream link is gone or in an unknown state
    pub const fn breaks_connection(&self) -> bool {
        match self {
            Self::Timeout | Self::Closed => true,
            Self::Sql(e) => crate::conn::is_connection_error(e),
            _ => false,
        }
    }
}

impl UserFacingReason for WebDbError {
    fn user_facing_reason(&self) -> String {
        match self {
            Self::Warpgate(e) => e.user_facing_reason(),
            other => other.to_string(),
        }
    }
}
