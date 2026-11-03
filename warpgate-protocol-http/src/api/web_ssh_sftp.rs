//! SFTP file transfer over an existing web SSH session.
//!
//! The JSON operations are part of the gateway OpenAPI; downloads (single files and zip
//! archives) and uploads are raw streaming handlers mounted next to the session's
//! WebSocket route.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use poem::http::{StatusCode, header};
use poem::web::{Data, Query};
use poem::{Body, Request, Response, handler};
use poem_openapi::param::{Path, Query as OaQuery};
use poem_openapi::payload::Json;
use poem_openapi::{ApiResponse, Object, OpenApi};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, DuplexStream, ReadBuf, Take};
use tracing::{Instrument, info, warn};
use uuid::Uuid;
use warpgate_admin::api::cluster_proxy::{
    ReparseForwardedResponse, forwarded_error, parse_forwarded_body, proxy_or_serve,
};
use warpgate_common::UserSessionId;
use warpgate_common_http::auth::AuthenticatedRequestContext;
use warpgate_common_http::{SessionKeepalive, SessionKeepaliveGuard, is_cluster_peer_request};
use warpgate_core::cluster::Owner;
use warpgate_web_clients_common::ActivityGuard;
use warpgate_web_ssh::WebSshClientManager;
use warpgate_web_ssh::session::WebSshSession;
use warpgate_web_ssh::sftp::{
    SftpChannel, SftpEntry, SftpError, SftpFile, SftpListing, ZipLimits, basename, default_zip_name,
};

use crate::api::auth_scheme::AuthedSession;
use crate::api::common::web_client_session_owner;

pub struct Api;

#[derive(Object, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SftpErrorBody {
    pub message: String,
}

#[derive(Object, Serialize)]
struct SftpMkdirBody {
    path: String,
}

#[derive(Object, Serialize)]
struct SftpRenameBody {
    from: String,
    to: String,
}

#[derive(Object, Serialize)]
struct SftpDeleteBody {
    paths: Vec<String>,
}

/// Why an SFTP operation could not be served.
#[derive(Debug)]
enum OpError {
    SessionNotFound,
    Sftp(SftpError),
}

impl From<SftpError> for OpError {
    fn from(error: SftpError) -> Self {
        Self::Sftp(error)
    }
}

impl OpError {
    const fn status(&self) -> StatusCode {
        match self {
            Self::SessionNotFound | Self::Sftp(SftpError::NotFound(_)) => StatusCode::NOT_FOUND,
            Self::Sftp(SftpError::PermissionDenied(_)) => StatusCode::FORBIDDEN,
            Self::Sftp(SftpError::AlreadyExists(_)) => StatusCode::CONFLICT,
            Self::Sftp(SftpError::BadRequest(_) | SftpError::NotConnected) => {
                StatusCode::BAD_REQUEST
            }
            Self::Sftp(SftpError::Internal(_)) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn body(&self) -> SftpErrorBody {
        SftpErrorBody {
            message: match self {
                Self::SessionNotFound => "Session not found".into(),
                Self::Sftp(error) => error.to_string(),
            },
        }
    }

    fn into_response(self) -> Response {
        json_error_response(self.status(), &self.body())
    }
}

fn json_error_response(status: StatusCode, body: &SftpErrorBody) -> Response {
    Response::builder()
        .status(status)
        .content_type("application/json; charset=utf-8")
        .body(serde_json::to_vec(body).unwrap_or_default())
}

/// Defines an operation's response: its success variant plus the shared error variants.
macro_rules! sftp_response {
    ($name:ident, $status:tt, $ok:ident) => {
        sftp_response!(@enum $name, $status, $ok, {});
        impl ReparseForwardedResponse for $name {
            async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
                match response.status().as_u16() {
                    $status => Ok(Self::$ok),
                    _ => Self::reparse_error(response).await,
                }
            }
        }
    };
    ($name:ident, $status:tt, $ok:ident($payload:ty)) => {
        sftp_response!(@enum $name, $status, $ok, { (Json<$payload>) });
        impl ReparseForwardedResponse for $name {
            async fn reparse_forwarded_response(response: Response) -> poem::Result<Self> {
                match response.status().as_u16() {
                    $status => Ok(Self::$ok(Json(parse_forwarded_body(response).await?))),
                    _ => Self::reparse_error(response).await,
                }
            }
        }
    };
    (@enum $name:ident, $status:tt, $ok:ident, { $($payload:tt)* }) => {
        #[derive(ApiResponse)]
        pub enum $name {
            #[oai(status = $status)]
            $ok $($payload)*,
            #[oai(status = 400)]
            BadRequest(Json<SftpErrorBody>),
            #[oai(status = 403)]
            Forbidden(Json<SftpErrorBody>),
            #[oai(status = 404)]
            NotFound(Json<SftpErrorBody>),
            #[oai(status = 500)]
            Error(Json<SftpErrorBody>),
        }

        impl From<OpError> for $name {
            fn from(error: OpError) -> Self {
                let body = Json(error.body());
                match error.status() {
                    StatusCode::NOT_FOUND => Self::NotFound(body),
                    StatusCode::FORBIDDEN => Self::Forbidden(body),
                    StatusCode::INTERNAL_SERVER_ERROR => Self::Error(body),
                    _ => Self::BadRequest(body),
                }
            }
        }

        impl $name {
            async fn reparse_error(response: Response) -> poem::Result<Self> {
                Ok(match response.status() {
                    StatusCode::BAD_REQUEST => Self::BadRequest(Json(parse_forwarded_body(response).await?)),
                    StatusCode::FORBIDDEN => Self::Forbidden(Json(parse_forwarded_body(response).await?)),
                    StatusCode::NOT_FOUND => Self::NotFound(Json(parse_forwarded_body(response).await?)),
                    StatusCode::INTERNAL_SERVER_ERROR => Self::Error(Json(parse_forwarded_body(response).await?)),
                    _ => return Err(forwarded_error(response).await),
                })
            }
        }
    };
}

sftp_response!(SftpListResponse, 200, Ok(SftpListing));
sftp_response!(SftpStatResponse, 200, Ok(SftpEntry));
sftp_response!(SftpMkdirResponse, 201, Created);
sftp_response!(SftpRenameResponse, 200, Ok);
sftp_response!(SftpDeleteResponse, 200, Ok);

/// The caller's own live web SSH session.
async fn lookup_session(
    ctx: &AuthenticatedRequestContext,
    manager: &WebSshClientManager,
    session_id: UserSessionId,
) -> Result<Arc<WebSshSession>, OpError> {
    let user = ctx.auth.as_full_user().ok_or(OpError::SessionNotFound)?;
    manager
        .lookup_user_session(session_id, &user)
        .await
        .ok_or(OpError::SessionNotFound)
}

/// Runs `op` against the session's SFTP channel, keeping the session alive meanwhile.
async fn with_sftp<T, F, Fut>(
    ctx: &AuthenticatedRequestContext,
    manager: &WebSshClientManager,
    session_id: UserSessionId,
    op: F,
) -> Result<T, OpError>
where
    F: FnOnce(Arc<WebSshSession>, Arc<SftpChannel>) -> Fut,
    Fut: Future<Output = Result<T, OpError>>,
{
    let session = lookup_session(ctx, manager, session_id).await?;
    let _activity = session.hold_alive();
    let sftp = session.sftp().await?;
    op(session, sftp).await
}

/// Logs an SFTP action into the session log (the `session` field routes it there).
fn log_action(session: &WebSshSession, action: &str, path: &str, result: &Result<(), SftpError>) {
    match result {
        Ok(()) => info!(
            session=%session.id(),
            session_username=%session.username(),
            user=%session.username(),
            target=%session.target_name(),
            %path,
            "SFTP {action}"
        ),
        Err(error) => warn!(
            session=%session.id(),
            session_username=%session.username(),
            user=%session.username(),
            target=%session.target_name(),
            %path,
            %error,
            "SFTP {action} failed"
        ),
    }
}

#[OpenApi]
impl Api {
    #[oai(
        path = "/web-ssh/sessions/:session_id/sftp/list",
        method = "get",
        operation_id = "sftp_list"
    )]
    async fn api_sftp_list(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        OaQuery(path): OaQuery<Option<String>>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<SftpListResponse> {
        // empty or absent lists the home directory
        let path = path.as_deref();
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            Ok(
                match with_sftp(&ctx, &manager, session_id, |_, sftp| async move {
                    Ok(sftp.list(path).await?)
                })
                .await
                {
                    Ok(listing) => SftpListResponse::Ok(Json(listing)),
                    Err(error) => error.into(),
                },
            )
        })
        .await
    }

    #[oai(
        path = "/web-ssh/sessions/:session_id/sftp/stat",
        method = "get",
        operation_id = "sftp_stat"
    )]
    async fn api_sftp_stat(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        OaQuery(path): OaQuery<String>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<SftpStatResponse> {
        let path = path.as_str();
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
            Ok(
                match with_sftp(&ctx, &manager, session_id, |_, sftp| async move {
                    Ok(sftp.stat(path).await?)
                })
                .await
                {
                    Ok(entry) => SftpStatResponse::Ok(Json(entry)),
                    Err(error) => error.into(),
                },
            )
        })
        .await
    }

    #[oai(
        path = "/web-ssh/sessions/:session_id/sftp/mkdir",
        method = "post",
        operation_id = "sftp_mkdir"
    )]
    async fn api_sftp_mkdir(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        body: Json<SftpMkdirBody>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<SftpMkdirResponse> {
        let body = &body.0;
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, Some(body), || async {
            Ok(
                match with_sftp(&ctx, &manager, session_id, |session, sftp| async move {
                    let result = sftp.mkdir(&body.path).await;
                    log_action(&session, "mkdir", &body.path, &result);
                    Ok(result?)
                })
                .await
                {
                    Ok(()) => SftpMkdirResponse::Created,
                    Err(error) => error.into(),
                },
            )
        })
        .await
    }

    #[oai(
        path = "/web-ssh/sessions/:session_id/sftp/rename",
        method = "post",
        operation_id = "sftp_rename"
    )]
    async fn api_sftp_rename(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        body: Json<SftpRenameBody>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<SftpRenameResponse> {
        let body = &body.0;
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, Some(body), || async {
            Ok(
                match with_sftp(&ctx, &manager, session_id, |session, sftp| async move {
                    let result = sftp.rename(&body.from, &body.to).await;
                    log_action(
                        &session,
                        "rename",
                        &format!("{} -> {}", body.from, body.to),
                        &result,
                    );
                    Ok(result?)
                })
                .await
                {
                    Ok(()) => SftpRenameResponse::Ok,
                    Err(error) => error.into(),
                },
            )
        })
        .await
    }

    /// Deletes files and (recursively) directories, stopping at the first failure
    #[oai(
        path = "/web-ssh/sessions/:session_id/sftp/delete",
        method = "post",
        operation_id = "sftp_delete"
    )]
    async fn api_sftp_delete(
        &self,
        ctx: AuthedSession,
        req: &Request,
        Path(session_id): Path<UserSessionId>,
        body: Json<SftpDeleteBody>,
        manager: Data<&Arc<WebSshClientManager>>,
    ) -> poem::Result<SftpDeleteResponse> {
        let body = &body.0;
        let owner = web_client_session_owner(&ctx, session_id).await?;
        proxy_or_serve(&ctx, req, owner, Some(body), || async {
            Ok(
                match with_sftp(&ctx, &manager, session_id, |session, sftp| async move {
                    for path in &body.paths {
                        let result = sftp.delete(path).await;
                        log_action(&session, "delete", path, &result);
                        result?;
                    }
                    Ok(())
                })
                .await
                {
                    Ok(()) => SftpDeleteResponse::Ok,
                    Err(error) => error.into(),
                },
            )
        })
        .await
    }
}

/// RFC 5987 `attr-char`s, which `filename*` may carry unencoded.
const ATTR_CHAR_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

fn content_disposition(inline: bool, filename: &str) -> String {
    format!(
        "{}; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        utf8_percent_encode(filename, ATTR_CHAR_ENCODE)
    )
}

/// Content type for an inline view. Types a browser would execute or render as an active
/// document on our origin are served as plain text instead.
fn inline_content_type(filename: &str) -> String {
    let mime = mime_guess::from_path(filename).first_or_octet_stream();
    let essence = mime.essence_str();
    let active = matches!(
        essence,
        "text/html"
            | "application/xhtml+xml"
            | "text/xml"
            | "application/xml"
            | "text/javascript"
            | "application/javascript"
            | "application/ecmascript"
            | "text/ecmascript"
    ) || essence.ends_with("+xml");
    if active {
        "text/plain; charset=utf-8".into()
    } else if mime.type_() == mime_guess::mime::TEXT {
        format!("{essence}; charset=utf-8")
    } else {
        essence.to_owned()
    }
}

fn query_flag(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true" | "yes"))
}

#[derive(Deserialize)]
pub struct DownloadParams {
    path: String,
    inline: Option<String>,
}

#[derive(Deserialize)]
pub struct UploadParams {
    path: String,
    overwrite: Option<String>,
}

/// A download body: keeps the session (and the user's HTTP session) alive while it streams
/// and logs the outcome when the transfer ends.
struct DownloadStream<R> {
    inner: R,
    expected: u64,
    sent: u64,
    session: Arc<WebSshSession>,
    path: String,
    _sftp: Arc<SftpChannel>,
    _activity: ActivityGuard,
    _keepalive: Option<SessionKeepaliveGuard>,
}

impl<R: AsyncRead + Unpin> AsyncRead for DownloadStream<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) {
            self.sent += (buf.filled().len() - before) as u64;
        }
        poll
    }
}

impl<R> Drop for DownloadStream<R> {
    fn drop(&mut self) {
        let session = &self.session;
        if self.sent >= self.expected {
            info!(
                session=%session.id(),
                session_username=%session.username(),
                user=%session.username(),
                target=%session.target_name(),
                path=%self.path,
                bytes=self.sent,
                "SFTP download finished"
            );
        } else {
            warn!(
                session=%session.id(),
                session_username=%session.username(),
                user=%session.username(),
                target=%session.target_name(),
                path=%self.path,
                bytes=self.sent,
                expected=self.expected,
                "SFTP download interrupted"
            );
        }
    }
}

type DownloadBody = DownloadStream<Take<SftpFile>>;

#[handler]
pub async fn sftp_download_handler(
    req: &Request,
    poem::web::Path(session_id): poem::web::Path<Uuid>,
    Query(params): Query<DownloadParams>,
    ctx: Data<&AuthenticatedRequestContext>,
    manager: Data<&Arc<WebSshClientManager>>,
    session_keepalive: Option<Data<&SessionKeepalive>>,
) -> poem::Result<Response> {
    let session_id = UserSessionId(session_id);
    let owner = web_client_session_owner(&ctx, session_id).await?;
    proxy_or_serve(&ctx, req, owner, None::<&()>, || async {
        Ok(
            match serve_download(&ctx, &manager, session_id, params, session_keepalive).await {
                Ok(response) => response,
                Err(error) => error.into_response(),
            },
        )
    })
    .await
}

async fn serve_download(
    ctx: &AuthenticatedRequestContext,
    manager: &WebSshClientManager,
    session_id: UserSessionId,
    params: DownloadParams,
    session_keepalive: Option<Data<&SessionKeepalive>>,
) -> Result<Response, OpError> {
    let inline = query_flag(params.inline.as_deref());
    let session = lookup_session(ctx, manager, session_id).await?;
    let activity = session.hold_alive();
    let sftp = session.sftp().await?;

    let opened = sftp.open_read(&params.path).await;
    log_action(
        &session,
        "download",
        &params.path,
        &opened.as_ref().map(|_| ()).map_err(Clone::clone),
    );
    let (file, size) = opened?;

    let filename = basename(&params.path).to_owned();
    let content_type = if inline {
        inline_content_type(&filename)
    } else {
        "application/octet-stream".into()
    };
    let body: DownloadBody = DownloadStream {
        inner: file.take(size),
        expected: size,
        sent: 0,
        session,
        path: params.path,
        _sftp: sftp,
        _activity: activity,
        _keepalive: session_keepalive.map(|k| k.guard()),
    };

    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            content_disposition(inline, &filename),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if inline && !filename.to_ascii_lowercase().ends_with(".pdf") {
        // never let remote content script against the Warpgate origin
        response = response.header(header::CONTENT_SECURITY_POLICY, "sandbox");
    }
    Ok(response.body(Body::from_async_read(body)))
}

/// Request body of a zip download.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
pub struct ZipDownloadParams {
    /// Absolute paths of the files and directories to archive
    paths: Vec<String>,
    /// Archive file name; `.zip` is appended if missing
    #[serde(default)]
    name: Option<String>,
}

/// Upper bound of a zip download's request body (the list of paths).
const ZIP_REQUEST_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Archive bytes buffered between the archive writer and the response body.
const ZIP_PIPE_BUFFER: usize = 256 * 1024;

/// Parses a zip download request: `application/x-www-form-urlencoded` (`paths` repeated,
/// optional `name`) as a browser form submits it, or the JSON form of
/// [`ZipDownloadParams`] — which is also what a cluster peer forwards.
fn parse_zip_params(
    content_type: Option<&str>,
    from_peer: bool,
    body: &[u8],
) -> Result<ZipDownloadParams, SftpError> {
    let is_json = from_peer
        || content_type.is_some_and(|ct| {
            ct.split(';')
                .next()
                .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json"))
        });
    if is_json {
        return serde_json::from_slice(body)
            .map_err(|error| SftpError::BadRequest(format!("Invalid request body: {error}")));
    }
    let mut params = ZipDownloadParams::default();
    for (key, value) in url::form_urlencoded::parse(body) {
        match key.as_ref() {
            "paths" => params.paths.push(value.into_owned()),
            "name" => params.name = Some(value.into_owned()),
            _ => {}
        }
    }
    Ok(params)
}

/// The archive's file name: the requested one or one derived from the selection, made
/// safe for a download name, with a `.zip` extension.
fn zip_filename(requested: Option<&str>, paths: &[String]) -> String {
    let base = requested
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(|| default_zip_name(paths), ToOwned::to_owned);
    let mut base: String = base
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(200)
        .collect();
    if !base.to_lowercase().ends_with(".zip") {
        base.push_str(".zip");
    }
    base
}

/// A zip download body: the read end of the pipe the archive is written into. EOF before
/// the archive was completed is reported as an error, so the HTTP response is aborted
/// instead of ending like a complete (but truncated) file.
struct ZipBody {
    inner: DuplexStream,
    completed: Arc<AtomicBool>,
}

impl AsyncRead for ZipBody {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        match Pin::new(&mut self.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(()))
                if buf.filled().len() == before
                    && buf.remaining() > 0
                    && !self.completed.load(Ordering::Acquire) =>
            {
                Poll::Ready(Err(std::io::Error::other(
                    "the archive could not be completed",
                )))
            }
            poll => poll,
        }
    }
}

/// Streams a zip archive of files and directories.
///
/// `POST /api/web-ssh/sessions/:session_id/sftp/download-zip`, body as parsed by
/// [`parse_zip_params`]. A POST so that large selections don't run into URL length
/// limits; the frontend submits a form into a hidden frame, so the browser streams the
/// download to disk.
#[handler]
pub async fn sftp_download_zip_handler(
    req: &Request,
    poem::web::Path(session_id): poem::web::Path<Uuid>,
    ctx: Data<&AuthenticatedRequestContext>,
    manager: Data<&Arc<WebSshClientManager>>,
    session_keepalive: Option<Data<&SessionKeepalive>>,
    body: Body,
) -> poem::Result<Response> {
    let session_id = UserSessionId(session_id);
    let params = match body.into_bytes_limit(ZIP_REQUEST_MAX_BYTES).await {
        Ok(bytes) => parse_zip_params(req.content_type(), is_cluster_peer_request(req), &bytes),
        Err(error) => Err(SftpError::BadRequest(format!(
            "Invalid request body: {error}"
        ))),
    };
    let params = match params {
        Ok(params) => params,
        Err(error) => return Ok(OpError::Sftp(error).into_response()),
    };
    let owner = web_client_session_owner(&ctx, session_id).await?;
    proxy_or_serve(&ctx, req, owner, Some(&params), || async {
        Ok(
            match serve_zip_download(&ctx, &manager, session_id, &params, session_keepalive).await {
                Ok(response) => response,
                Err(error) => error.into_response(),
            },
        )
    })
    .await
}

async fn serve_zip_download(
    ctx: &AuthenticatedRequestContext,
    manager: &WebSshClientManager,
    session_id: UserSessionId,
    params: &ZipDownloadParams,
    session_keepalive: Option<Data<&SessionKeepalive>>,
) -> Result<Response, OpError> {
    let session = lookup_session(ctx, manager, session_id).await?;
    let activity = session.hold_alive();
    let sftp = session.sftp().await?;
    let limits = ZipLimits::default();
    let paths = params.paths.join(", ");

    // resolved up front, so that a bad selection is an error response, not a broken file
    let roots = sftp.zip_selection(&params.paths, limits).await;
    log_action(
        &session,
        "zip download",
        &paths,
        &roots.as_ref().map(|_| ()).map_err(Clone::clone),
    );
    let roots = roots?;

    let filename = zip_filename(params.name.as_deref(), &params.paths);
    let (mut writer, reader) = tokio::io::duplex(ZIP_PIPE_BUFFER);
    let completed = Arc::new(AtomicBool::new(false));
    let keepalive = session_keepalive.map(|k| k.guard());
    tokio::spawn({
        let completed = completed.clone();
        let filename = filename.clone();
        async move {
            let _activity = activity;
            let _keepalive = keepalive;
            let result = sftp.write_zip(roots, &mut writer, limits).await;
            if result.is_ok() {
                completed.store(true, Ordering::Release);
            }
            drop(writer);
            match result {
                Ok(summary) => info!(
                    session=%session.id(),
                    session_username=%session.username(),
                    user=%session.username(),
                    target=%session.target_name(),
                    %paths,
                    archive=%filename,
                    entries=summary.entries,
                    bytes=summary.file_bytes,
                    skipped=summary.skipped,
                    truncated=summary.truncated,
                    "SFTP zip download finished"
                ),
                Err(error) => warn!(
                    session=%session.id(),
                    session_username=%session.username(),
                    user=%session.username(),
                    target=%session.target_name(),
                    %paths,
                    archive=%filename,
                    %error,
                    "SFTP zip download interrupted"
                ),
            }
        }
        .instrument(tracing::Span::current())
    });

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::CONTENT_DISPOSITION,
            content_disposition(false, &filename),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from_async_read(ZipBody {
            inner: reader,
            completed,
        })))
}

#[handler]
pub async fn sftp_upload_handler(
    poem::web::Path(session_id): poem::web::Path<Uuid>,
    Query(params): Query<UploadParams>,
    ctx: Data<&AuthenticatedRequestContext>,
    manager: Data<&Arc<WebSshClientManager>>,
    session_keepalive: Option<Data<&SessionKeepalive>>,
    body: Body,
) -> poem::Result<Response> {
    let session_id = UserSessionId(session_id);
    if let Owner::Remote(_) = web_client_session_owner(&ctx, session_id).await? {
        return Ok(json_error_response(
            StatusCode::BAD_GATEWAY,
            &SftpErrorBody {
                message: "This session is held by another cluster node, which uploads \
                          can't be forwarded to"
                    .into(),
            },
        ));
    }
    let _keepalive = session_keepalive.map(|k| k.guard());
    Ok(
        match serve_upload(&ctx, &manager, session_id, params, body).await {
            Ok(()) => Response::builder().status(StatusCode::CREATED).finish(),
            Err(error) => error.into_response(),
        },
    )
}

async fn serve_upload(
    ctx: &AuthenticatedRequestContext,
    manager: &WebSshClientManager,
    session_id: UserSessionId,
    params: UploadParams,
    body: Body,
) -> Result<(), OpError> {
    let overwrite = query_flag(params.overwrite.as_deref());
    with_sftp(ctx, manager, session_id, |session, sftp| async move {
        let mut reader = body.into_async_read();
        let result = sftp.upload(&params.path, &mut reader, overwrite).await;
        match &result {
            Ok(bytes) => info!(
                session=%session.id(),
                session_username=%session.username(),
                user=%session.username(),
                target=%session.target_name(),
                path=%params.path,
                bytes,
                overwrite,
                "SFTP upload"
            ),
            Err(error) => warn!(
                session=%session.id(),
                session_username=%session.username(),
                user=%session.username(),
                target=%session.target_name(),
                path=%params.path,
                overwrite,
                %error,
                "SFTP upload failed"
            ),
        }
        result.map(|_| ()).map_err(OpError::from)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_content_disposition() {
        assert_eq!(
            content_disposition(false, "report.tar.gz"),
            "attachment; filename*=UTF-8''report.tar.gz"
        );
        assert_eq!(
            content_disposition(true, "my file \"1\";.txt"),
            "inline; filename*=UTF-8''my%20file%20%221%22%3B.txt"
        );
        assert_eq!(
            content_disposition(false, "résumé.pdf"),
            "attachment; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf"
        );
    }

    #[test]
    fn inline_types_are_never_active() {
        assert_eq!(inline_content_type("a.png"), "image/png");
        assert_eq!(inline_content_type("a.txt"), "text/plain; charset=utf-8");
        assert_eq!(inline_content_type("a.html"), "text/plain; charset=utf-8");
        assert_eq!(inline_content_type("a.svg"), "text/plain; charset=utf-8");
        assert_eq!(inline_content_type("a.js"), "text/plain; charset=utf-8");
        assert_eq!(inline_content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn maps_errors_to_statuses() {
        let status = |e: SftpError| OpError::Sftp(e).status();
        assert_eq!(OpError::SessionNotFound.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            status(SftpError::NotFound(String::new())),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status(SftpError::PermissionDenied(String::new())),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            status(SftpError::AlreadyExists(String::new())),
            StatusCode::CONFLICT
        );
        assert_eq!(status(SftpError::NotConnected), StatusCode::BAD_REQUEST);
        assert_eq!(
            status(SftpError::Internal(String::new())),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert!(matches!(
            SftpStatResponse::from(OpError::Sftp(SftpError::PermissionDenied("x".into()))),
            SftpStatResponse::Forbidden(Json(SftpErrorBody { message })) if message == "x"
        ));
    }

    #[test]
    fn parses_zip_requests() {
        let expected = ZipDownloadParams {
            paths: vec!["/home/u/a b".into(), "/home/u/c&d".into()],
            name: Some("my files".into()),
        };
        let form = b"paths=%2Fhome%2Fu%2Fa+b&paths=%2Fhome%2Fu%2Fc%26d&name=my+files&x=1";
        assert_eq!(
            parse_zip_params(Some("application/x-www-form-urlencoded"), false, form).unwrap(),
            expected
        );
        let json = serde_json::to_vec(&expected).unwrap();
        assert_eq!(
            parse_zip_params(Some("application/json; charset=utf-8"), false, &json).unwrap(),
            expected
        );
        // forwarded by a peer: JSON regardless of the original content type
        assert_eq!(
            parse_zip_params(Some("application/x-www-form-urlencoded"), true, &json).unwrap(),
            expected
        );
        assert!(matches!(
            parse_zip_params(Some("application/json"), false, b"paths=x"),
            Err(SftpError::BadRequest(_))
        ));
        assert_eq!(
            parse_zip_params(None, false, b"").unwrap(),
            ZipDownloadParams::default()
        );
    }

    #[test]
    fn names_zip_archives() {
        let paths = vec!["/home/u/a".to_owned(), "/home/u/b".to_owned()];
        assert_eq!(zip_filename(None, &paths), "u.zip");
        assert_eq!(zip_filename(Some("  "), &paths[..1]), "a.zip");
        assert_eq!(zip_filename(Some("x/y\\z\tq\n"), &paths), "x_y_z_q.zip");
        assert_eq!(zip_filename(Some("Backup.ZIP"), &paths), "Backup.ZIP");
    }

    #[tokio::test]
    async fn zip_body_fails_on_premature_eof() {
        use tokio::io::AsyncWriteExt;

        for complete in [true, false] {
            let (mut writer, reader) = tokio::io::duplex(64);
            let completed = Arc::new(AtomicBool::new(false));
            let mut body = ZipBody {
                inner: reader,
                completed: completed.clone(),
            };
            writer.write_all(b"data").await.unwrap();
            completed.store(complete, Ordering::Release);
            drop(writer);
            let mut out = Vec::new();
            let result = body.read_to_end(&mut out).await;
            assert_eq!(out, b"data");
            assert_eq!(result.is_ok(), complete);
        }
    }

    #[test]
    fn parses_flags() {
        assert!(query_flag(Some("1")));
        assert!(query_flag(Some("true")));
        assert!(!query_flag(Some("0")));
        assert!(!query_flag(None));
    }
}
