//! Wire types shared by the admin and gateway APIs.

use poem_openapi::{Enum, Object, Union};
use sea_orm::prelude::StringLen;
use sea_orm::{DeriveActiveEnum, EnumIter};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The HTTP dialect an AI provider speaks
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Enum,
    EnumIter,
    DeriveActiveEnum,
)]
#[serde(rename_all = "lowercase")]
#[oai(rename_all = "lowercase")]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::N(16))")]
pub enum AiProtocol {
    /// OpenAI-compatible `/models` + `/chat/completions`
    #[sea_orm(string_value = "openai")]
    Openai,
    /// Anthropic `/v1/models` + `/v1/messages`
    #[sea_orm(string_value = "anthropic")]
    Anthropic,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiModelInfo {
    pub id: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Enum, Serialize, Deserialize)]
#[oai(rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum AiCommandRisk {
    Safe,
    Caution,
    Destructive,
}

impl AiCommandRisk {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Caution => "caution",
            Self::Destructive => "destructive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
#[oai(rename_all = "lowercase")]
pub enum AiAssistMode {
    Manual,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
#[oai(rename_all = "lowercase")]
pub enum AiExecutionStatus {
    Completed,
    Timeout,
    Skipped,
    Rejected,
}

impl AiExecutionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Timeout => "timed out",
            Self::Skipped => "skipped",
            Self::Rejected => "rejected by the user",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Object)]
pub struct AiEnvironment {
    #[oai(validator(max_length = 512))]
    pub target_name: Option<String>,
    #[oai(validator(max_length = 512))]
    pub user: Option<String>,
    #[oai(validator(max_length = 512))]
    pub host: Option<String>,
    #[oai(validator(max_length = 4096))]
    pub cwd: Option<String>,
    #[oai(validator(max_length = 512))]
    pub shell: Option<String>,
    #[oai(validator(max_length = 512))]
    pub os: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiUserTurn {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiAssistantTurn {
    pub text: String,
    #[oai(default)]
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiExecutionResult {
    pub command: String,
    pub status: AiExecutionStatus,
    /// Head and tail of the output, truncated by the client
    #[oai(default)]
    pub output: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiExecutionTurn {
    pub results: Vec<AiExecutionResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiSummaryTurn {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Union)]
#[oai(discriminator_name = "kind", one_of)]
pub enum AiTurn {
    #[oai(mapping = "user")]
    User(AiUserTurn),
    #[oai(mapping = "assistant")]
    Assistant(AiAssistantTurn),
    #[oai(mapping = "execution")]
    Execution(AiExecutionTurn),
    #[oai(mapping = "summary")]
    Summary(AiSummaryTurn),
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiAssistRequest {
    pub provider_id: Uuid,
    #[oai(validator(min_length = 1, max_length = 256))]
    pub model: String,
    /// Must be the caller's own live web SSH session
    pub web_ssh_session_id: Uuid,
    /// The user's current request
    #[oai(validator(min_length = 1, max_length = 4000))]
    pub goal: String,
    /// Compacted conversation, oldest first
    #[oai(default, validator(max_items = 200))]
    pub history: Vec<AiTurn>,
    #[oai(default)]
    pub environment: AiEnvironment,
    /// Tail of the visible terminal (plain text)
    pub screen: Option<String>,
    pub mode: AiAssistMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiProposedCommand {
    pub command: String,
    pub explanation: String,
    pub risk: AiCommandRisk,
    /// Needs a TTY UI (editors, pagers, `top`…) or never terminates on its own
    pub interactive: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Object)]
pub struct AiUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Object)]
pub struct AiAssistResponse {
    /// Short explanation / assessment for the user (plain text)
    pub message: String,
    pub commands: Vec<AiProposedCommand>,
    /// The goal is met (or impossible): no further commands
    pub done: bool,
    pub usage: Option<AiUsage>,
}

/// `{ message }` error body
#[derive(Debug, Clone, PartialEq, Eq, Object, Serialize, Deserialize)]
pub struct AiErrorBody {
    pub message: String,
}

impl AiErrorBody {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}
