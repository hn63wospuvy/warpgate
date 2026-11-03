use std::future::Future;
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
use crate::conn::{ConnectionInfo, DbConnection, DbTarget, STATEMENT_TIMEOUT};
use crate::error::WebDbError;
use crate::types::{
    DbQueryRequest, DbQueryResult, DbQueryResultKind, DbSessionInfo, DbTable, DbTableStructure,
};

pub const DEFAULT_MAX_ROWS: u32 = 500;
pub const MAX_ROWS_CAP: u32 = 5000;

/// Client-side backstop over the server-side statement timeout
const CLIENT_TIMEOUT: Duration = STATEMENT_TIMEOUT.saturating_add(Duration::from_secs(5));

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
            let conn = tokio::select! {
                () = self.cancel.cancelled() => return Err(WebDbError::Closed),
                conn = tokio::time::timeout(CLIENT_TIMEOUT, reconnect) => {
                    conn.map_err(|_| WebDbError::Timeout)??
                }
            };
            info!("Reconnected to the target");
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
            *guard = None;
        }
        result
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
        self.query_inner(request)
            .instrument(self.span.clone())
            .await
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
        if self.target.production() && !analysis.read_only && !confirmed {
            info!(
                user = %self.username,
                target = %self.target_name,
                %database,
                %sql,
                "Statement held for confirmation on a production target"
            );
            return DbQueryResult::message(
                DbQueryResultKind::NeedsConfirmation,
                "This is a production database and the statement may modify data. Confirm to run it.",
                elapsed_ms(),
            );
        }

        let read_only = analysis.read_only;
        let result = self
            .with_connection(|conn| {
                let sql = sql.clone();
                Box::pin(async move { conn.run(&sql, max_rows, read_only).await })
            })
            .await;
        let elapsed_ms = elapsed_ms();

        let output = match result {
            Ok(output) => output,
            Err(error) => {
                let message = error.to_string();
                info!(
                    user = %self.username,
                    target = %self.target_name,
                    %database,
                    %sql,
                    elapsed_ms,
                    confirmed,
                    error = %message,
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
            %sql,
            rows,
            rows_affected = output.rows_affected,
            elapsed_ms,
            confirmed,
            "SQL statement executed"
        );

        if output.connection_dirty {
            warn!("Could not drain a truncated result; dropping the target connection");
            *self.conn.lock().await = None;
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
                rows_affected: (!read_only).then_some(output.rows_affected),
                elapsed_ms,
                message: None,
            },
            None => DbQueryResult {
                kind: DbQueryResultKind::Ok,
                columns: vec![],
                rows: vec![],
                truncated: false,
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

    fn on_removed(&self) {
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
