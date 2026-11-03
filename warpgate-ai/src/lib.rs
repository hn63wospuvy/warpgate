//! The AI assistants of the web SSH terminal and the database console:
//! provider clients, prompt building, secret redaction and command risk rules.

pub mod client;
pub mod prompt;
pub mod rate_limit;
pub mod redact;
pub mod risk;
mod shell;
pub mod sql;
pub mod types;

pub use client::{AiClient, ProviderEndpoint, ProviderError};
pub use prompt::PromptOptions;
pub use rate_limit::RateLimiter;
pub use sql::{AiSqlRequest, AiSqlResponse};
pub use types::*;

/// Builds the prompt, asks the model and returns the validated, re-classified reply
pub async fn assist(
    client: &AiClient,
    endpoint: ProviderEndpoint<'_>,
    request: &AiAssistRequest,
    options: PromptOptions,
) -> Result<AiAssistResponse, ProviderError> {
    let prompt = prompt::build_prompt(request, options);
    let completion = client.complete(endpoint, &request.model, &prompt).await?;
    let reply = prompt::validate_reply(&completion.reply)?;
    let usage = completion.usage;
    Ok(AiAssistResponse {
        message: reply.message,
        commands: reply.commands,
        done: reply.done,
        usage: (usage.input_tokens.is_some() || usage.output_tokens.is_some()).then_some(usage),
    })
}

/// Asks the model for one SQL statement answering the user's question.
/// `is_read_only` is Warpgate's own classifier for the proposed statement.
pub async fn suggest_sql(
    client: &AiClient,
    endpoint: ProviderEndpoint<'_>,
    request: &AiSqlRequest,
    options: PromptOptions,
    is_read_only: impl FnOnce(&str) -> bool,
) -> Result<AiSqlResponse, ProviderError> {
    let prompt = sql::build_sql_prompt(request, options);
    let completion = client.complete(endpoint, &request.model, &prompt).await?;
    let reply = sql::validate_sql_reply(&completion.reply)?;
    let usage = completion.usage;
    Ok(AiSqlResponse {
        message: reply.message,
        read_only: reply.sql.as_deref().is_some_and(is_read_only),
        sql: reply.sql,
        usage: (usage.input_tokens.is_some() || usage.output_tokens.is_some()).then_some(usage),
    })
}
