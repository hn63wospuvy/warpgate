//! HTTP clients for OpenAI-compatible and Anthropic APIs.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::prompt::{
    Prompt, ReplyError, format_correction, head_tail_chars, parse_reply, parse_reply_text,
};
use crate::redact::redact;
use crate::types::{AiModelInfo, AiProtocol, AiUsage};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ERROR_MESSAGE_CHARS: usize = 300;
const ANTHROPIC_VERSION: &str = "2023-06-01";
const ANTHROPIC_MAX_TOKENS: u32 = 2048;
const MAX_MODEL_PAGES: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("invalid base URL: {0}")]
    InvalidUrl(String),
    #[error("could not reach the AI provider: {0}")]
    Transport(String),
    #[error("the AI provider returned HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("the AI provider's response was not understood: {0}")]
    InvalidResponse(String),
    #[error(transparent)]
    Reply(#[from] ReplyError),
}

impl ProviderError {
    /// The error with any occurrence of the API key removed
    #[must_use]
    pub fn scrubbed(self, api_key: &str) -> Self {
        if api_key.len() < 4 {
            return self;
        }
        let scrub = |s: String| s.replace(api_key, "[REDACTED]");
        match self {
            Self::InvalidUrl(s) => Self::InvalidUrl(scrub(s)),
            Self::Transport(s) => Self::Transport(scrub(s)),
            Self::Http { status, message } => Self::Http {
                status,
                message: scrub(message),
            },
            Self::InvalidResponse(s) => Self::InvalidResponse(scrub(s)),
            Self::Reply(r) => Self::Reply(r),
        }
    }
}

/// Where and how to reach a provider
#[derive(Clone, Copy)]
pub struct ProviderEndpoint<'a> {
    pub protocol: AiProtocol,
    pub base_url: &'a str,
    pub api_key: &'a str,
}

impl std::fmt::Debug for ProviderEndpoint<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderEndpoint")
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

/// A model reply before validation
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub reply: Value,
    pub usage: AiUsage,
}

/// What a provider returned, before it is read as a reply
enum RawReply {
    /// Already structured (an Anthropic tool call)
    Object(Value),
    /// Text that should hold the JSON object; `cut_off` if the provider
    /// stopped it at the length limit
    Text { text: String, cut_off: bool },
}

struct RawCompletion {
    reply: RawReply,
    usage: AiUsage,
}

/// A second request after a reply that could not be read: the conversation
/// goes on with that reply and a correction
#[derive(Clone, Copy)]
struct Retry<'a> {
    previous: &'a str,
    correction: &'a str,
}

/// The longest earlier reply sent back with a retry
const MAX_RETRY_ECHO_CHARS: usize = 4000;

fn add_usage(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    }
}

/// Trims whitespace and trailing slashes, lowercases the scheme and host,
/// drops a default port and checks that the URL is http(s). Two URLs reach the
/// same server exactly when their normalized forms are equal.
pub fn normalize_base_url(protocol: AiProtocol, base_url: &str) -> Result<String, ProviderError> {
    let mut base = base_url.trim().trim_end_matches('/').to_owned();
    if protocol == AiProtocol::Anthropic
        && let Some(stripped) = base.strip_suffix("/v1")
    {
        // the API paths already include the version
        base = stripped.to_owned();
    }
    let parsed = url::Url::parse(&base).map_err(|e| ProviderError::InvalidUrl(e.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ProviderError::InvalidUrl(
            "the scheme must be http or https".into(),
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(ProviderError::InvalidUrl("the URL has no host".into()));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ProviderError::InvalidUrl(
            "the URL must not have a query or fragment".into(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidUrl(
            "put credentials in the API key, not the URL".into(),
        ));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        let text = inner.to_string();
        if !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = inner.source();
    }
    message
}

fn transport(error: &reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        return ProviderError::Transport("the request timed out".into());
    }
    ProviderError::Transport(error_chain(error))
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

/// The human-readable message of an error response body
fn error_message(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let message = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            let error = value.get("error");
            error
                .and_then(|e| e.get("message"))
                .or_else(|| error.filter(|e| e.is_string()))
                .or_else(|| value.get("message"))
                .or_else(|| value.get("detail"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let message = message.unwrap_or_else(|| text.trim().to_owned());
    if message.is_empty() {
        "no details".into()
    } else {
        truncate(&message, MAX_ERROR_MESSAGE_CHARS)
    }
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, ProviderError> {
    let mut body = vec![];
    while let Some(chunk) = response.chunk().await.map_err(|e| transport(&e))? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ProviderError::InvalidResponse(
                "the response is too large".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Sends a request and returns the JSON body of a successful response
async fn send(request: reqwest::RequestBuilder) -> Result<Value, ProviderError> {
    let response = request.send().await.map_err(|e| transport(&e))?;
    let status = response.status();
    let body = read_body(response).await?;
    if !status.is_success() {
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: error_message(&body),
        });
    }
    serde_json::from_slice(&body)
        .map_err(|e| ProviderError::InvalidResponse(format!("invalid JSON: {e}")))
}

fn sort_models(mut models: Vec<AiModelInfo>) -> Vec<AiModelInfo> {
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    models
}

fn model_list_items(value: &Value) -> Result<&Vec<Value>, ProviderError> {
    value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::InvalidResponse("no model list in the response".into()))
}

fn model_info(item: &Value) -> Option<AiModelInfo> {
    let id = item
        .get("id")
        .or_else(|| item.get("name"))
        .or_else(|| item.get("model"))
        .and_then(Value::as_str)?
        .trim();
    if id.is_empty() {
        return None;
    }
    let display_name = item
        .get("display_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != id)
        .map(str::to_owned);
    Some(AiModelInfo {
        id: id.to_owned(),
        display_name,
    })
}

fn usage_number(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|k| value.get(*k).and_then(Value::as_u64))
}

pub struct AiClient {
    http: reqwest::Client,
}

static SHARED: OnceLock<AiClient> = OnceLock::new();

impl AiClient {
    pub fn new(timeout: Duration) -> Result<Self, ProviderError> {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(15))
            // the API key must not follow a redirect to another host
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("warpgate-ai/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| ProviderError::Transport(error_chain(&e)))?;
        Ok(Self { http })
    }

    /// A process-wide client with the default timeout
    pub fn shared() -> Result<&'static Self, ProviderError> {
        if let Some(client) = SHARED.get() {
            return Ok(client);
        }
        let client = Self::new(REQUEST_TIMEOUT)?;
        Ok(SHARED.get_or_init(|| client))
    }

    fn openai_request(
        &self,
        method: reqwest::Method,
        url: String,
        api_key: &str,
    ) -> reqwest::RequestBuilder {
        let request = self.http.request(method, url);
        if api_key.is_empty() {
            request
        } else {
            request.bearer_auth(api_key)
        }
    }

    fn anthropic_request(
        &self,
        method: reqwest::Method,
        url: String,
        api_key: &str,
    ) -> reqwest::RequestBuilder {
        let request = self
            .http
            .request(method, url)
            .header("anthropic-version", ANTHROPIC_VERSION);
        if api_key.is_empty() {
            request
        } else {
            request.header("x-api-key", api_key)
        }
    }

    /// Lists the models the provider offers
    pub async fn list_models(
        &self,
        endpoint: ProviderEndpoint<'_>,
    ) -> Result<Vec<AiModelInfo>, ProviderError> {
        let result = self.list_models_inner(endpoint).await;
        result.map_err(|e| e.scrubbed(endpoint.api_key))
    }

    async fn list_models_inner(
        &self,
        endpoint: ProviderEndpoint<'_>,
    ) -> Result<Vec<AiModelInfo>, ProviderError> {
        let base = normalize_base_url(endpoint.protocol, endpoint.base_url)?;
        match endpoint.protocol {
            AiProtocol::Openai => {
                let value = send(self.openai_request(
                    reqwest::Method::GET,
                    format!("{base}/models"),
                    endpoint.api_key,
                ))
                .await?;
                Ok(sort_models(
                    model_list_items(&value)?
                        .iter()
                        .filter_map(model_info)
                        .collect(),
                ))
            }
            AiProtocol::Anthropic => {
                let mut models = vec![];
                let mut after: Option<String> = None;
                for _ in 0..MAX_MODEL_PAGES {
                    let mut url = url::Url::parse(&format!("{base}/v1/models"))
                        .map_err(|e| ProviderError::InvalidUrl(e.to_string()))?;
                    url.query_pairs_mut().append_pair("limit", "1000");
                    if let Some(after) = &after {
                        url.query_pairs_mut().append_pair("after_id", after);
                    }
                    let value = send(self.anthropic_request(
                        reqwest::Method::GET,
                        url.into(),
                        endpoint.api_key,
                    ))
                    .await?;
                    models.extend(model_list_items(&value)?.iter().filter_map(model_info));
                    let has_more = value
                        .get("has_more")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let last_id = value
                        .get("last_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    match last_id {
                        Some(last) if has_more && after.as_deref() != Some(last.as_str()) => {
                            after = Some(last);
                        }
                        _ => break,
                    }
                }
                Ok(sort_models(models))
            }
        }
    }

    /// Asks the model for a reply to the prompt
    pub async fn complete(
        &self,
        endpoint: ProviderEndpoint<'_>,
        model: &str,
        prompt: &Prompt,
    ) -> Result<Completion, ProviderError> {
        self.complete_with_retry(endpoint, model, prompt)
            .await
            .map_err(|e| e.scrubbed(endpoint.api_key))
    }

    /// Asks once more when the reply is not the JSON object the prompt asks
    /// for; only then reads it as plain text (where the format allows)
    async fn complete_with_retry(
        &self,
        endpoint: ProviderEndpoint<'_>,
        model: &str,
        prompt: &Prompt,
    ) -> Result<Completion, ProviderError> {
        let first = self.complete_raw(endpoint, model, prompt, None).await?;
        let (text, cut_off) = match first.reply {
            RawReply::Object(reply) => {
                return Ok(Completion {
                    reply,
                    usage: first.usage,
                });
            }
            RawReply::Text { text, cut_off } => match parse_reply_text(&text) {
                Ok(reply) => {
                    return Ok(Completion {
                        reply,
                        usage: first.usage,
                    });
                }
                Err(_) => (text, cut_off),
            },
        };
        tracing::info!(
            cut_off,
            reply = %redact(&head_tail_chars(&text, 1000)),
            "The AI model's reply was not a JSON object, asking again"
        );
        let previous = head_tail_chars(&text, MAX_RETRY_ECHO_CHARS);
        let retry = Retry {
            previous: &previous,
            correction: format_correction(cut_off),
        };
        let second = self
            .complete_raw(endpoint, model, prompt, Some(retry))
            .await?;
        let reply = match second.reply {
            RawReply::Object(reply) => reply,
            RawReply::Text { text, cut_off } => parse_reply(prompt.format, &text, cut_off)?,
        };
        Ok(Completion {
            reply,
            usage: AiUsage {
                input_tokens: add_usage(first.usage.input_tokens, second.usage.input_tokens),
                output_tokens: add_usage(first.usage.output_tokens, second.usage.output_tokens),
            },
        })
    }

    async fn complete_raw(
        &self,
        endpoint: ProviderEndpoint<'_>,
        model: &str,
        prompt: &Prompt,
        retry: Option<Retry<'_>>,
    ) -> Result<RawCompletion, ProviderError> {
        match endpoint.protocol {
            AiProtocol::Openai => self.complete_openai(endpoint, model, prompt, retry).await,
            AiProtocol::Anthropic => {
                self.complete_anthropic(endpoint, model, prompt, retry)
                    .await
            }
        }
    }

    async fn complete_openai(
        &self,
        endpoint: ProviderEndpoint<'_>,
        model: &str,
        prompt: &Prompt,
        retry: Option<Retry<'_>>,
    ) -> Result<RawCompletion, ProviderError> {
        let base = normalize_base_url(endpoint.protocol, endpoint.base_url)?;
        let url = format!("{base}/chat/completions");
        let mut messages = vec![
            json!({ "role": "system", "content": prompt.system }),
            json!({ "role": "user", "content": prompt.user }),
        ];
        if let Some(retry) = retry {
            messages.push(json!({ "role": "assistant", "content": retry.previous }));
            messages.push(json!({ "role": "user", "content": retry.correction }));
        }
        let mut body = json!({
            "model": model,
            "messages": messages,
            "temperature": 0.2,
            "response_format": { "type": "json_object" },
        });

        let mut retries = 2;
        let value = loop {
            let request = self
                .openai_request(reqwest::Method::POST, url.clone(), endpoint.api_key)
                .json(&body);
            match send(request).await {
                Err(ProviderError::Http { status, message })
                    if status == StatusCode::BAD_REQUEST.as_u16() && retries > 0 =>
                {
                    retries -= 1;
                    let Some(fields) = body.as_object_mut() else {
                        return Err(ProviderError::Http { status, message });
                    };
                    // Servers that reject a parameter say which one; otherwise
                    // JSON mode is the usual suspect
                    let removed = if message.to_lowercase().contains("temperature")
                        && fields.contains_key("temperature")
                    {
                        fields.remove("temperature")
                    } else {
                        fields.remove("response_format")
                    };
                    if removed.is_none() {
                        return Err(ProviderError::Http { status, message });
                    }
                    tracing::debug!(%message, "Retrying the AI request without an optional parameter");
                }
                other => break other?,
            }
        };

        let choice = value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .ok_or_else(|| ProviderError::InvalidResponse("no choices in the response".into()))?;
        let message = choice.get("message").unwrap_or(&Value::Null);
        let content = match message.get("content") {
            Some(Value::String(text)) => text.clone(),
            // content parts
            Some(Value::Array(parts)) => parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        };
        let finish_reason = choice.get("finish_reason").and_then(Value::as_str);
        if content.trim().is_empty() {
            if let Some(refusal) = message.get("refusal").and_then(Value::as_str) {
                return Err(ProviderError::InvalidResponse(format!(
                    "the model refused: {}",
                    truncate(refusal, MAX_ERROR_MESSAGE_CHARS)
                )));
            }
            let reason = finish_reason.unwrap_or("unknown");
            return Err(ProviderError::InvalidResponse(format!(
                "the model returned no content (finish reason: {reason})"
            )));
        }

        let usage = value.get("usage").unwrap_or(&Value::Null);
        Ok(RawCompletion {
            reply: RawReply::Text {
                text: content,
                cut_off: finish_reason == Some("length"),
            },
            usage: AiUsage {
                input_tokens: usage_number(usage, &["prompt_tokens", "input_tokens"]),
                output_tokens: usage_number(usage, &["completion_tokens", "output_tokens"]),
            },
        })
    }

    async fn complete_anthropic(
        &self,
        endpoint: ProviderEndpoint<'_>,
        model: &str,
        prompt: &Prompt,
        retry: Option<Retry<'_>>,
    ) -> Result<RawCompletion, ProviderError> {
        let base = normalize_base_url(endpoint.protocol, endpoint.base_url)?;
        let mut messages = vec![json!({ "role": "user", "content": prompt.user })];
        if let Some(retry) = retry {
            messages.push(json!({ "role": "assistant", "content": retry.previous }));
            messages.push(json!({ "role": "user", "content": retry.correction }));
        }
        let body = json!({
            "model": model,
            "max_tokens": ANTHROPIC_MAX_TOKENS,
            "system": prompt.system,
            "messages": messages,
            "tools": [{
                "name": prompt.format.tool_name(),
                "description": prompt.format.tool_description(),
                "input_schema": prompt.format.schema(),
            }],
            "tool_choice": { "type": "tool", "name": prompt.format.tool_name() },
        });
        let value = send(
            self.anthropic_request(
                reqwest::Method::POST,
                format!("{base}/v1/messages"),
                endpoint.api_key,
            )
            .json(&body),
        )
        .await?;

        let blocks = value
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(|| ProviderError::InvalidResponse("no content in the response".into()))?;
        let tool_input = blocks.iter().find_map(|block| {
            (block.get("type").and_then(Value::as_str) == Some("tool_use")
                && block.get("name").and_then(Value::as_str) == Some(prompt.format.tool_name()))
            .then(|| block.get("input"))
            .flatten()
        });
        let stop_reason = value.get("stop_reason").and_then(Value::as_str);
        let cut_off = stop_reason == Some("max_tokens");
        let reply = match tool_input {
            Some(input @ Value::Object(_)) => RawReply::Object(input.clone()),
            // a stringified input
            Some(Value::String(text)) => RawReply::Text {
                text: text.clone(),
                cut_off,
            },
            _ => {
                let text = blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                if text.trim().is_empty() {
                    let reason = stop_reason.unwrap_or("unknown");
                    return Err(ProviderError::InvalidResponse(format!(
                        "the model returned no proposal (stop reason: {reason})"
                    )));
                }
                RawReply::Text { text, cut_off }
            }
        };

        let usage = value.get("usage").unwrap_or(&Value::Null);
        Ok(RawCompletion {
            reply,
            usage: AiUsage {
                input_tokens: usage_number(usage, &["input_tokens"]),
                output_tokens: usage_number(usage, &["output_tokens"]),
            },
        })
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[derive(Debug, Clone)]
    struct Recorded {
        method: String,
        path: String,
        headers: Vec<(String, String)>,
        body: Value,
    }

    impl Recorded {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    type Handler = dyn Fn(&Recorded, usize) -> (u16, String) + Send + Sync;

    /// A one-request-per-connection HTTP/1.1 server answering from `handler`
    async fn mock_server(handler: Arc<Handler>) -> (String, Arc<Mutex<Vec<Recorded>>>) {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::<Recorded>::new()));
        let log2 = log.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let handler = handler.clone();
                let log = log2.clone();
                tokio::spawn(async move {
                    let mut buf = vec![];
                    let mut chunk = [0u8; 8192];
                    let header_end = loop {
                        let n = stream.read(&mut chunk).await.unwrap();
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos;
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let mut lines = head.split("\r\n");
                    let request_line = lines.next().unwrap().to_owned();
                    let mut parts = request_line.split(' ');
                    let method = parts.next().unwrap().to_owned();
                    let path = parts.next().unwrap().to_owned();
                    let headers: Vec<(String, String)> = lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                        .collect();
                    let length: usize = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, v)| v.parse().unwrap());
                    while buf.len() < header_end + 4 + length {
                        let n = stream.read(&mut chunk).await.unwrap();
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    let body_bytes = &buf[header_end + 4..];
                    let body = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
                    let recorded = Recorded {
                        method,
                        path,
                        headers,
                        body,
                    };
                    let index = {
                        let mut log = log.lock().unwrap();
                        log.push(recorded.clone());
                        log.len() - 1
                    };
                    let (status, response) = handler(&recorded, index);
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{response}",
                        response.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (url, log)
    }

    fn client() -> AiClient {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        AiClient::new(Duration::from_secs(10)).unwrap()
    }

    fn prompt() -> Prompt {
        Prompt {
            system: "system JSON".into(),
            user: "user".into(),
            format: crate::prompt::ReplyFormat::Commands,
        }
    }

    const REPLY: &str = r#"{"message":"Check disk","commands":[{"command":"df -h","explanation":"usage","risk":"safe","interactive":false}],"done":false}"#;

    #[test]
    fn base_urls_are_normalized() {
        assert_eq!(
            normalize_base_url(AiProtocol::Openai, " https://api.openai.com/v1/ ").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url(AiProtocol::Anthropic, "https://api.anthropic.com/v1/").unwrap(),
            "https://api.anthropic.com"
        );
        assert_eq!(
            normalize_base_url(AiProtocol::Openai, "http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1"
        );
        assert_eq!(
            normalize_base_url(AiProtocol::Openai, "HTTPS://API.OpenAI.com:443/v1//").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url(AiProtocol::Anthropic, "https://API.anthropic.com").unwrap(),
            normalize_base_url(AiProtocol::Anthropic, "https://api.anthropic.com/v1/").unwrap(),
        );
        for bad in [
            "",
            "localhost:11434",
            "ftp://x",
            "https://x/v1?key=1",
            "https://user:pw@x/v1",
        ] {
            assert!(
                normalize_base_url(AiProtocol::Openai, bad).is_err(),
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn openai_model_discovery() {
        let (url, log) = mock_server(Arc::new(|_, _| {
            (
                200,
                r#"{"object":"list","data":[{"id":"gpt-b"},{"id":"gpt-a","object":"model"},{"id":"gpt-a"},{"id":""}]}"#.into(),
            )
        }))
        .await;
        let models = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &format!("{url}/v1/"),
                api_key: "sk-test",
            })
            .await
            .unwrap();
        let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["gpt-a", "gpt-b"]);
        let request = log.lock().unwrap()[0].clone();
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/v1/models");
        assert_eq!(request.header("authorization"), Some("Bearer sk-test"));
    }

    #[tokio::test]
    async fn openai_without_key_sends_no_authorization() {
        let (url, log) = mock_server(Arc::new(|_, _| (200, r#"{"data":[]}"#.into()))).await;
        client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &url,
                api_key: "",
            })
            .await
            .unwrap();
        assert_eq!(log.lock().unwrap()[0].header("authorization"), None);
    }

    #[tokio::test]
    async fn anthropic_model_discovery_paginates() {
        let (url, log) = mock_server(Arc::new(|request, _| {
            if request.path.contains("after_id=m2") {
                (
                    200,
                    r#"{"data":[{"id":"m3","display_name":"Model 3"}],"has_more":false,"last_id":"m3"}"#.into(),
                )
            } else {
                (
                    200,
                    r#"{"data":[{"id":"m1","display_name":"Model 1"},{"id":"m2","display_name":"m2"}],"has_more":true,"last_id":"m2"}"#.into(),
                )
            }
        }))
        .await;
        let models = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Anthropic,
                base_url: &format!("{url}/v1"),
                api_key: "ant-key",
            })
            .await
            .unwrap();
        assert_eq!(
            models,
            [
                AiModelInfo {
                    id: "m1".into(),
                    display_name: Some("Model 1".into())
                },
                AiModelInfo {
                    id: "m2".into(),
                    display_name: None
                },
                AiModelInfo {
                    id: "m3".into(),
                    display_name: Some("Model 3".into())
                },
            ]
        );
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[0].path.starts_with("/v1/models?limit=1000"));
        assert_eq!(log[0].header("x-api-key"), Some("ant-key"));
        assert_eq!(log[0].header("anthropic-version"), Some(ANTHROPIC_VERSION));
        assert_eq!(log[0].header("authorization"), None);
    }

    #[tokio::test]
    async fn openai_chat_parses_reply_and_usage() {
        let (url, log) = mock_server(Arc::new(|_, _| {
            let content = format!("```json\n{REPLY}\n```");
            (
                200,
                json!({
                    "choices": [{"message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 120, "completion_tokens": 30},
                })
                .to_string(),
            )
        }))
        .await;
        let completion = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Openai,
                    base_url: &url,
                    api_key: "k",
                },
                "gpt-x",
                &prompt(),
            )
            .await
            .unwrap();
        assert_eq!(completion.reply["message"], "Check disk");
        assert_eq!(completion.usage.input_tokens, Some(120));
        assert_eq!(completion.usage.output_tokens, Some(30));
        let request = log.lock().unwrap()[0].clone();
        assert_eq!(request.path, "/chat/completions");
        assert_eq!(request.body["model"], "gpt-x");
        assert_eq!(request.body["temperature"], 0.2);
        assert_eq!(request.body["response_format"]["type"], "json_object");
        assert_eq!(request.body["messages"][0]["role"], "system");
        assert_eq!(request.body["messages"][1]["content"], "user");
    }

    fn openai_endpoint(url: &str) -> ProviderEndpoint<'_> {
        ProviderEndpoint {
            protocol: AiProtocol::Openai,
            base_url: url,
            api_key: "k",
        }
    }

    fn openai_text(content: &str, finish_reason: &str) -> (u16, String) {
        (
            200,
            json!({
                "choices": [{"message": {"content": content}, "finish_reason": finish_reason}],
                "usage": {"prompt_tokens": 100, "completion_tokens": 10},
            })
            .to_string(),
        )
    }

    #[tokio::test]
    async fn unreadable_reply_is_asked_for_once_more() {
        let (url, log) = mock_server(Arc::new(|_, i| {
            if i == 0 {
                openai_text("Sure, I will check the disk.", "stop")
            } else {
                openai_text(REPLY, "stop")
            }
        }))
        .await;
        let completion = client()
            .complete(openai_endpoint(&url), "m", &prompt())
            .await
            .unwrap();
        assert_eq!(completion.reply["message"], "Check disk");
        assert_eq!(completion.usage.input_tokens, Some(200));
        assert_eq!(completion.usage.output_tokens, Some(20));
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        let messages = &log[1].body["messages"];
        assert_eq!(messages[2]["role"], "assistant");
        assert_eq!(messages[2]["content"], "Sure, I will check the disk.");
        assert_eq!(messages[3]["role"], "user");
        assert!(
            messages[3]["content"]
                .as_str()
                .unwrap()
                .contains("not a single valid JSON object")
        );
    }

    #[tokio::test]
    async fn a_cut_off_reply_is_asked_for_more_briefly() {
        let (url, log) = mock_server(Arc::new(|_, i| {
            if i == 0 {
                openai_text(r#"{"message":"Check disk","commands":[{"comm"#, "length")
            } else {
                openai_text(REPLY, "stop")
            }
        }))
        .await;
        client()
            .complete(openai_endpoint(&url), "m", &prompt())
            .await
            .unwrap();
        let log = log.lock().unwrap();
        assert!(
            log[1].body["messages"][3]["content"]
                .as_str()
                .unwrap()
                .contains("cut off")
        );
    }

    #[tokio::test]
    async fn after_one_retry_sql_reads_plain_text_and_commands_fail() {
        let (url, log) = mock_server(Arc::new(|_, _| {
            openai_text("Có 42 dòng:\n```sql\nSELECT count(*) FROM t\n```", "stop")
        }))
        .await;
        let sql_prompt = Prompt {
            format: crate::prompt::ReplyFormat::Sql,
            ..prompt()
        };
        let completion = client()
            .complete(openai_endpoint(&url), "m", &sql_prompt)
            .await
            .unwrap();
        assert_eq!(completion.reply["sql"], "SELECT count(*) FROM t");
        assert_eq!(log.lock().unwrap().len(), 2);

        let error = client()
            .complete(openai_endpoint(&url), "m", &prompt())
            .await
            .unwrap_err();
        assert!(matches!(error, ProviderError::Reply(ReplyError::NoJson)));
        assert_eq!(log.lock().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn openai_json_mode_falls_back_on_400() {
        let (url, log) = mock_server(Arc::new(|request, _| {
            if request.body.get("response_format").is_some() {
                (
                    400,
                    r#"{"error":{"message":"response_format is not supported","type":"invalid_request_error"}}"#.into(),
                )
            } else {
                (
                    200,
                    json!({"choices": [{"message": {"content": REPLY}}]}).to_string(),
                )
            }
        }))
        .await;
        let completion = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Openai,
                    base_url: &url,
                    api_key: "k",
                },
                "local",
                &prompt(),
            )
            .await
            .unwrap();
        assert_eq!(completion.reply["commands"][0]["command"], "df -h");
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[1].body.get("response_format").is_none());
        assert_eq!(log[1].body["temperature"], 0.2);
    }

    #[tokio::test]
    async fn openai_unsupported_temperature_is_dropped() {
        let (url, log) = mock_server(Arc::new(|request, _| {
            if request.body.get("temperature").is_some() {
                (
                    400,
                    r#"{"error":{"message":"Unsupported value: 'temperature' does not support 0.2"}}"#.into(),
                )
            } else {
                (200, json!({"choices": [{"message": {"content": REPLY}}]}).to_string())
            }
        }))
        .await;
        client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Openai,
                    base_url: &url,
                    api_key: "k",
                },
                "o-model",
                &prompt(),
            )
            .await
            .unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[1].body.get("temperature").is_none());
        assert!(log[1].body.get("response_format").is_some());
    }

    #[tokio::test]
    async fn persistent_400_gives_up() {
        let (url, log) = mock_server(Arc::new(|_, _| {
            (400, r#"{"error":{"message":"model not found"}}"#.into())
        }))
        .await;
        let error = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Openai,
                    base_url: &url,
                    api_key: "k",
                },
                "nope",
                &prompt(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(error, ProviderError::Http { status: 400, ref message } if message == "model not found")
        );
        // the original request and one retry without JSON mode
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn anthropic_forced_tool_output_is_parsed() {
        let (url, log) = mock_server(Arc::new(|_, _| {
            (
                200,
                json!({
                    "type": "message",
                    "content": [
                        {"type": "text", "text": "Let me propose"},
                        {"type": "tool_use", "id": "t1", "name": "propose_commands", "input": serde_json::from_str::<Value>(REPLY).unwrap()},
                    ],
                    "stop_reason": "tool_use",
                    "usage": {"input_tokens": 10, "output_tokens": 5},
                })
                .to_string(),
            )
        }))
        .await;
        let completion = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Anthropic,
                    base_url: &format!("{url}/"),
                    api_key: "ant",
                },
                "claude-x",
                &prompt(),
            )
            .await
            .unwrap();
        assert_eq!(completion.reply["commands"][0]["command"], "df -h");
        assert_eq!(completion.usage.input_tokens, Some(10));
        let request = log.lock().unwrap()[0].clone();
        assert_eq!(request.path, "/v1/messages");
        assert_eq!(request.header("x-api-key"), Some("ant"));
        assert_eq!(request.body["system"], "system JSON");
        assert_eq!(request.body["max_tokens"], 2048);
        assert_eq!(request.body["tool_choice"]["type"], "tool");
        assert_eq!(request.body["tool_choice"]["name"], "propose_commands");
        assert_eq!(request.body["tools"][0]["name"], "propose_commands");
        assert_eq!(request.body["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(request.body["messages"][0]["role"], "user");
    }

    #[tokio::test]
    async fn anthropic_text_reply_is_a_fallback() {
        let (url, _) = mock_server(Arc::new(|_, _| {
            (
                200,
                json!({"content": [{"type": "text", "text": format!("Here: {REPLY}")}]})
                    .to_string(),
            )
        }))
        .await;
        let completion = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Anthropic,
                    base_url: &url,
                    api_key: "ant",
                },
                "claude-x",
                &prompt(),
            )
            .await
            .unwrap();
        assert_eq!(completion.reply["message"], "Check disk");
    }

    #[tokio::test]
    async fn errors_are_mapped_and_scrubbed() {
        let (url, _) = mock_server(Arc::new(|_, _| {
            (
                401,
                r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key secret-key-123"}}"#.into(),
            )
        }))
        .await;
        let error = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Anthropic,
                    base_url: &url,
                    api_key: "secret-key-123",
                },
                "claude-x",
                &prompt(),
            )
            .await
            .unwrap_err();
        let text = error.to_string();
        assert!(text.contains("HTTP 401"), "{text}");
        assert!(text.contains("invalid x-api-key"), "{text}");
        assert!(!text.contains("secret-key-123"), "{text}");

        let (url, _) = mock_server(Arc::new(|_, _| (500, "upstream exploded".into()))).await;
        let error = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &url,
                api_key: "k",
            })
            .await
            .unwrap_err();
        assert!(error.to_string().contains("upstream exploded"));

        let (url, _) = mock_server(Arc::new(|_, _| (200, "not json".into()))).await;
        let error = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &url,
                api_key: "k",
            })
            .await
            .unwrap_err();
        assert!(matches!(error, ProviderError::InvalidResponse(_)));

        let (url, _) = mock_server(Arc::new(|_, _| {
            (
                200,
                json!({"choices": [{"message": {"content": "I cannot help"}}]}).to_string(),
            )
        }))
        .await;
        let error = client()
            .complete(
                ProviderEndpoint {
                    protocol: AiProtocol::Openai,
                    base_url: &url,
                    api_key: "k",
                },
                "m",
                &prompt(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, ProviderError::Reply(ReplyError::NoJson)));

        // nothing listening
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let error = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &dead,
                api_key: "k",
            })
            .await
            .unwrap_err();
        assert!(matches!(error, ProviderError::Transport(_)));
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let (url, log) = mock_server(Arc::new(|_, _| (302, String::new()))).await;
        let error = client()
            .list_models(ProviderEndpoint {
                protocol: AiProtocol::Openai,
                base_url: &url,
                api_key: "k",
            })
            .await
            .unwrap_err();
        assert!(matches!(error, ProviderError::Http { status: 302, .. }));
        assert_eq!(log.lock().unwrap().len(), 1);
    }
}
