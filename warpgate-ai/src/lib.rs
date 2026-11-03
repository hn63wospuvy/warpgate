//! The AI assistant of the web SSH terminal: provider clients, prompt
//! building, secret redaction and command risk rules.

pub mod client;
pub mod prompt;
pub mod rate_limit;
pub mod redact;
pub mod risk;
mod shell;
pub mod types;

pub use client::{AiClient, ProviderEndpoint, ProviderError};
pub use prompt::PromptOptions;
pub use rate_limit::RateLimiter;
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
