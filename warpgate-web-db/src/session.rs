use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, Span, info, warn};
use uuid::Uuid;
use warpgate_common::{UserSessionId, WarpgateError};
use warpgate_core::{SecretBackendRegistry, WarpgateServerHandle};
use warpgate_web_clients_common::ManagedSession;

use crate::classify::analyze;
use crate::conn::{ConnectionInfo, DbConnection, DbTarget, ReadOnlyRun, STATEMENT_TIMEOUT};
use crate::error::WebDbError;
use crate::redact::redact_secrets;
use crate::types::{
    DbQueryRequest, DbQueryResult, DbQueryResultKind, DbSchemaColumn, DbSessionInfo, DbTable,
    DbTableStructure,
};

pub const DEFAULT_MAX_ROWS: u32 = 500;
pub const MAX_ROWS_CAP: u32 = 5000;

/// Client-side backstop over the server-side statement timeout
const CLIENT_TIMEOUT: Duration = STATEMENT_TIMEOUT.saturating_add(Duration::from_secs(5));

/// Told to the user with the next query result after the connection was dropped
pub const STATE_RESET_NOTICE: &str = "The database connection was reset: session state (open transactions, SET variables, temporary tables) was lost.";

const NEEDS_CONFIRMATION: &str =
    "This is a production database and the statement may modify data. Confirm to run it.";

const WROTE_IN_READ_ONLY: &str = "This is a production database and the statement tried to modify data (it was stopped; nothing was changed). Confirm to run it.";

pub struct WebDbSession {
    id: UserSessionId,
    user_id: Uuid,
    username: String,
    target_name: String,
    target: DbTarget,
    secrets: Arc<SecretBackendRegistry>,

    // Kept alive so the registered Warpgate session (and its DB row) isn't dropped early.
    _server_handle: Arc<Mutex<WarpgateServerHandle>>,
    cancel: CancellationToken,

    /// `None` after the link broke; reopened on next use
    conn: Mutex<Option<DbConnection>>,
    /// The connection was dropped since the last query result said so
    state_reset: AtomicBool,
    info: std::sync::Mutex<ConnectionInfo>,
    last_activity: std::sync::Mutex<Instant>,
    span: Span,
}

impl WebDbSession {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: UserSessionId,
        user_id: Uuid,
        username: String,
        target_name: String,
        target: DbTarget,
        secrets: Arc<SecretBackendRegistry>,
        server_handle: Arc<Mutex<WarpgateServerHandle>>,
        cancel: CancellationToken,
        conn: DbConnection,
        info: ConnectionInfo,
        span: Span,
    ) -> Self {
        Self {
            id,
            user_id,
            username,
            target_name,
            target,
            secrets,
            _server_handle: server_handle,
            cancel,
            conn: Mutex::new(Some(conn)),
            state_reset: AtomicBool::new(false),
            info: std::sync::Mutex::new(info),
            last_activity: std::sync::Mutex::new(Instant::now()),
            span,
        }
    }

    pub fn info(&self) -> DbSessionInfo {
        let info = self
            .info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        DbSessionInfo {
            id: self.id,
            target_name: self.target_name.clone(),
            kind: self.target.kind(),
            database: info.database,
            schema: info.schema,
            production: self.target.production(),
            server_version: info.server_version,
        }
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn target_name(&self) -> &str {
        &self.target_name
    }

    pub const fn kind(&self) -> crate::types::DbKind {
        self.target.kind()
    }

    pub const fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }

    pub fn idle_for(&self) -> Duration {
        self.last_activity
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }

    fn touch(&self) {
        *self
            .last_activity
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn current_database(&self) -> String {
        self.info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .database
            .clone()
    }

    /// The connection, reopened if the previous one broke
    async fn connection(&self) -> Result<MutexGuard<'_, Option<DbConnection>>, WebDbError> {
        let mut guard = self.conn.lock().await;
        if guard.is_none() {
            let database = Some(self.current_database()).filter(|db| !db.is_empty());
            let reconnect =
                DbConnection::connect(&self.target, database.as_deref(), &*self.secrets);
            let mut conn = tokio::select! {
                () = self.cancel.cancelled() => return Err(WebDbError::Closed),
                conn = tokio::time::timeout(CLIENT_TIMEOUT, reconnect) => {
                    conn.map_err(|_| WebDbError::Timeout)??
                }
            };
            info!("Reconnected to the target");
            // a SET search_path is gone with the old connection
            match tokio::time::timeout(CLIENT_TIMEOUT, conn.info()).await {
                Ok(Ok(info)) => *self.info.lock().unwrap_or_else(PoisonError::into_inner) = info,
                _ => warn!("Could not refresh the session info"),
            }
            *guard = Some(conn);
        }
        Ok(guard)
    }

    /// Runs an operation on the connection, bounded by the session's lifetime and
    /// the statement timeout. A broken link is dropped so the next call reconnects.
    async fn with_connection<T, F>(&self, op: F) -> Result<T, WebDbError>
    where
        F: for<'c> FnOnce(&'c mut DbConnection) -> BoxFut<'c, Result<T, sqlx::Error>>,
    {
        let mut guard = self.connection().await?;
        let Some(conn) = guard.as_mut() else {
            return Err(WebDbError::Closed);
        };
        let result = tokio::select! {
            () = self.cancel.cancelled() => Err(WebDbError::Closed),
            result = tokio::time::timeout(CLIENT_TIMEOUT, op(conn)) => match result {
                Err(_) => Err(WebDbError::Timeout),
                Ok(result) => result.map_err(WebDbError::from),
            },
        };
        if let Err(error) = &result
            && error.breaks_connection()
        {
            warn!(%error, "Dropping the target connection");
            self.drop_connection(&mut guard);
        }
        result
    }

    /// Drops the connection (the next use reconnects) and remembers to tell
    /// the user that session state is gone
    fn drop_connection(&self, conn: &mut Option<DbConnection>) {
        if conn.take().is_some() {
            self.state_reset.store(true, Ordering::SeqCst);
        }
    }

    async fn refresh_info(&self) {
        match self.with_connection(|conn| Box::pin(conn.info())).await {
            Ok(info) => *self.info.lock().unwrap_or_else(PoisonError::into_inner) = info,
            Err(error) => warn!(%error, "Could not refresh the session info"),
        }
    }

    pub async fn list_tables(&self) -> Result<Vec<DbTable>, WebDbError> {
        self.touch();
        self.with_connection(|conn| Box::pin(conn.list_tables()))
            .instrument(self.span.clone())
            .await
    }

    pub async fn list_databases(&self) -> Result<Vec<String>, WebDbError> {
        self.touch();
        self.with_connection(|conn| Box::pin(conn.list_databases()))
            .instrument(self.span.clone())
            .await
    }

    pub async fn schema_overview(&self) -> Result<Vec<DbSchemaColumn>, WebDbError> {
        self.touch();
        self.with_connection(|conn| Box::pin(conn.schema_overview()))
            .instrument(self.span.clone())
            .await
    }

    /// Reconnects to another database of the target. Session state of the old
    /// connection (transactions, `SET`s, temporary tables) is gone afterwards;
    /// if the new connection fails, the old one is kept.
    pub async fn switch_database(&self, database: &str) -> Result<DbSessionInfo, WebDbError> {
        self.touch();
        async {
            let mut guard = self.conn.lock().await;
            let connect = DbConnection::connect(&self.target, Some(database), &*self.secrets);
            let mut conn = tokio::select! {
                () = self.cancel.cancelled() => return Err(WebDbError::Closed),
                conn = tokio::time::timeout(CLIENT_TIMEOUT, connect) => {
                    conn.map_err(|_| WebDbError::Timeout)??
                }
            };
            let info = match tokio::time::timeout(CLIENT_TIMEOUT, conn.info()).await {
                Ok(Ok(info)) => info,
                Ok(Err(error)) => {
                    conn.close().await;
                    return Err(error.into());
                }
                Err(_) => {
                    conn.close().await;
                    return Err(WebDbError::Timeout);
                }
            };
            let old = guard.replace(conn);
            *self.info.lock().unwrap_or_else(PoisonError::into_inner) = info;
            // the user asked for a fresh connection: no "connection reset" notice
            self.state_reset.store(false, Ordering::SeqCst);
            drop(guard);
            info!(
                user = %self.username,
                target = %self.target_name,
                database = %self.current_database(),
                "Switched to another database"
            );
            if let Some(old) = old {
                let _ = tokio::time::timeout(Duration::from_secs(5), old.close()).await;
            }
            Ok(self.info())
        }
        .instrument(self.span.clone())
        .await
    }

    pub async fn table_structure(
        &self,
        name: &str,
        schema: Option<&str>,
    ) -> Result<Option<DbTableStructure>, WebDbError> {
        self.touch();
        let name = name.to_owned();
        let schema = schema.map(ToOwned::to_owned);
        self.with_connection(|conn| {
            Box::pin(async move { conn.table_structure(&name, schema.as_deref()).await })
        })
        .instrument(self.span.clone())
        .await
    }

    pub async fn query(&self, request: DbQueryRequest) -> DbQueryResult {
        let mut result = self
            .query_inner(request)
            .instrument(self.span.clone())
            .await;
        // A confirmation prompt doesn't show messages; keep the notice for later
        if result.kind != DbQueryResultKind::NeedsConfirmation
            && self.state_reset.swap(false, Ordering::SeqCst)
        {
            result.message = Some(match result.message.take() {
                Some(message) => format!("{}. {STATE_RESET_NOTICE}", message.trim_end_matches('.')),
                None => STATE_RESET_NOTICE.to_owned(),
            });
        }
        result
    }

    async fn query_inner(&self, request: DbQueryRequest) -> DbQueryResult {
        self.touch();
        let started = Instant::now();
        let elapsed_ms = || started.elapsed().as_millis() as u64;
        let max_rows = request
            .max_rows
            .unwrap_or(DEFAULT_MAX_ROWS)
            .clamp(1, MAX_ROWS_CAP) as usize;
        let confirmed = request.confirm.unwrap_or(false);
        let sql = request.sql;

        let analysis = match analyze(&sql, self.target.dialect()) {
            Ok(analysis) => analysis,
            Err(error) => {
                return DbQueryResult::message(
                    DbQueryResultKind::Error,
                    error.to_string(),
                    elapsed_ms(),
                );
            }
        };
        if analysis.statement_count == 0 {
            return DbQueryResult::message(
                DbQueryResultKind::Error,
                "The query is empty",
                elapsed_ms(),
            );
        }
        if analysis.statement_count > 1 {
            return DbQueryResult::message(
                DbQueryResultKind::Error,
                "Only one statement can be run at a time",
                elapsed_ms(),
            );
        }

        let database = self.current_database();
        let redacted = redact_secrets(&sql, self.target.dialect());
        let production = self.target.production();
        if production && !analysis.read_only && !confirmed {
            info!(
                user = %self.username,
                target = %self.target_name,
                %database,
                sql = %redacted,
                "Statement held for confirmation on a production target"
            );
            return DbQueryResult::message(
                DbQueryResultKind::NeedsConfirmation,
                NEEDS_CONFIRMATION,
                elapsed_ms(),
            );
        }

        let read_only = analysis.read_only;
        // Defence in depth: on production, what the classifier calls read-only
        // also runs in a read-only transaction
        let guarded = production && read_only;
        let result = self
            .with_connection(|conn| {
                let sql = sql.clone();
                Box::pin(async move {
                    if guarded {
                        conn.run_read_only(&sql, max_rows).await
                    } else {
                        conn.run(&sql, max_rows, read_only)
                            .await
                            .map(ReadOnlyRun::Done)
                    }
                })
            })
            .await;
        let elapsed_ms = elapsed_ms();

        let output = match result {
            Ok(ReadOnlyRun::Done(output)) => output,
            Ok(ReadOnlyRun::WouldWrite) => {
                info!(
                    user = %self.username,
                    target = %self.target_name,
                    %database,
                    sql = %redacted,
                    "Statement held for confirmation on a production target: it tried to write in a read-only transaction"
                );
                return DbQueryResult::message(
                    DbQueryResultKind::NeedsConfirmation,
                    WROTE_IN_READ_ONLY,
                    elapsed_ms,
                );
            }
            Err(error) => {
                let message = error.to_string();
                info!(
                    user = %self.username,
                    target = %self.target_name,
                    %database,
                    sql = %redacted,
                    elapsed_ms,
                    confirmed,
                    error = %redacted.scrub(&message),
                    "SQL statement failed"
                );
                return DbQueryResult::message(DbQueryResultKind::Error, message, elapsed_ms);
            }
        };

        let rows = output.rows.len();
        info!(
            user = %self.username,
            target = %self.target_name,
            %database,
            sql = %redacted,
            rows,
            rows_affected = output.rows_affected,
            elapsed_ms,
            confirmed,
            read_only_transaction = output.read_only_enforced,
            "SQL statement executed"
        );

        if output.connection_dirty {
            warn!("The target connection is in an unknown state; dropping it");
            self.drop_connection(&mut *self.conn.lock().await);
        } else if !read_only {
            // USE / SET search_path may have moved the session
            self.refresh_info().await;
        }

        match output.columns {
            Some(columns) => DbQueryResult {
                kind: DbQueryResultKind::Rows,
                columns,
                rows: output.rows,
                truncated: output.truncated,
                cells_truncated: output.cells_truncated,
                rows_affected: (!read_only).then_some(output.rows_affected),
                elapsed_ms,
                message: None,
            },
            None => DbQueryResult {
                kind: DbQueryResultKind::Ok,
                columns: vec![],
                rows: vec![],
                truncated: false,
                cells_truncated: false,
                rows_affected: Some(output.rows_affected),
                elapsed_ms,
                message: None,
            },
        }
    }

    /// Closes the upstream connection (the Warpgate session ends once the last
    /// reference to this session is gone)
    pub async fn close(&self) {
        self.cancel.cancel();
        let conn = self.conn.lock().await.take();
        if let Some(conn) = conn {
            let _ = tokio::time::timeout(Duration::from_secs(5), conn.close()).await;
        }
    }
}

type BoxFut<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + Send + 'a>>;

impl ManagedSession for WebDbSession {
    fn id(&self) -> UserSessionId {
        self.id
    }

    fn user_id(&self) -> Uuid {
        self.user_id
    }

    fn on_removed(self: Arc<Self>) {
        self.cancel.cancel();
    }
}

impl From<WebDbError> for WarpgateError {
    fn from(error: WebDbError) -> Self {
        match error {
            WebDbError::Warpgate(e) => e,
            other => Self::Other(Box::new(other)),
        }
    }
}
