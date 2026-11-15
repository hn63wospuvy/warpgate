use bytes::Bytes;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use warpgate_web_clients_common::SessionPhase;

use crate::tmux::TmuxSessionInfo;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    OpenChannel {
        cols: Option<u32>,
        rows: Option<u32>,
        /// Run the shell in tmux: `new` for a new shell of the workspace session, or the
        /// name of one of its shells to show
        #[serde(default)]
        tmux: Option<String>,
    },
    Input {
        channel_id: Uuid,
        #[serde(with = "warpgate_common::helpers::serde_base64")]
        data: Bytes,
    },
    Resize {
        channel_id: Uuid,
        cols: u32,
        rows: u32,
    },
    CloseChannel {
        channel_id: Uuid,
    },
    AcceptHostKey,
    RejectHostKey,
    /// Look for tmux on the target (answered with [`ServerMessage::TmuxStatus`])
    ProbeTmux,
    /// Install the bundled tmux into the user's home on the target
    InstallTmux,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    State(SessionPhase),
    Output {
        channel_id: Uuid,
        #[serde(with = "warpgate_common::helpers::serde_base64")]
        data: Bytes,
    },
    ChannelOpened {
        channel_id: Uuid,
        /// The tmux session the shell runs in
        #[serde(skip_serializing_if = "Option::is_none")]
        tmux_session: Option<String>,
    },
    ChannelClosed {
        channel_id: Uuid,
    },
    Eof {
        channel_id: Uuid,
    },
    ExitStatus {
        channel_id: Uuid,
        code: u32,
    },
    /// A non-fatal notice; the session ends through [`ServerMessage::State`] alone.
    Error {
        message: String,
    },
    HostKeyUnknown {
        host: String,
        port: u16,
        key_type: String,
        key_base64: String,
    },
    /// What this user may do in the workspace session (sent on attach and on changes)
    Access {
        view_only: bool,
    },
    /// Someone opened a shell in the workspace session: probe again to show it
    ShellsChanged,
    TmuxStatus(TmuxStatus),
}

/// tmux on the target, as probed (or after an install attempt)
#[derive(Debug, Clone, Serialize)]
pub struct TmuxStatus {
    /// tmux is usable; new background shells run in it
    pub available: bool,
    pub version: Option<String>,
    /// tmux is missing but the bundled build can be installed
    pub installable: bool,
    /// Shells of the workspace session that this session doesn't show yet
    pub sessions: Vec<TmuxSessionInfo>,
    /// The probe or install failed
    pub error: Option<String>,
    /// Answers an install request
    pub installed: bool,
}

impl From<SessionPhase> for ServerMessage {
    fn from(phase: SessionPhase) -> Self {
        Self::State(phase)
    }
}
