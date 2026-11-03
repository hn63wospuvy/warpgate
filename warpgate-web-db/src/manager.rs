use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::{Instrument, info, info_span, warn};
use warpgate_common::auth::RememberApprovalBy;
use warpgate_core::approvals::{Admission, GatedConnection, admit_target_session};
use warpgate_core::{Services, TargetAuthorization};
use warpgate_web_clients_common::{
    ClientManager, ManagedSession, register_provisional_web_client_session,
};

use crate::conn::{DbConnection, DbTarget};
use crate::error::WebDbError;
use crate::session::WebDbSession;
use crate::types::DbSessionInfo;

const MAX_SESSIONS_PER_USER: usize = 20;

/// Sessions without table / structure / query requests for this long are closed
pub const IDLE_TIMEOUT: Duration = Duration::from_mins(15);

#[derive(Default)]
pub struct WebDbClientManager(ClientManager<WebDbSession>);

impl std::ops::Deref for WebDbClientManager {
    type Target = ClientManager<WebDbSession>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl WebDbClientManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits the target session (waiting for an approval if the target needs
    /// one), connects to the database and registers the web-db session. The
    /// call holds until all of that is done; dropping it withdraws a pending
    /// approval and discards the provisional session.
    pub async fn create_session(
        &self,
        services: &Services,
        authorization: TargetAuthorization,
        remote_address: Option<SocketAddr>,
        database: Option<String>,
    ) -> Result<DbSessionInfo, WebDbError> {
        let target =
            DbTarget::from_options(authorization.options()).ok_or(WebDbError::UnsupportedTarget)?;
        let user_id = authorization.user_info().id;
        let username = authorization.user_info().username.clone();
        let target_name = authorization.target().name.clone();

        let cancel = CancellationToken::new();
        let server_handle = register_provisional_web_client_session(
            services,
            target.protocol(),
            remote_address,
            &cancel,
        )
        .await?;
        let session_id = server_handle.lock().await.user_session_id();
        let span =
            info_span!(parent: None, "WebDB", session=%session_id, session_username=%username);

        let connect = async {
            let admission = admit_target_session(
                services,
                &server_handle,
                authorization,
                GatedConnection {
                    remote_ip: remote_address.map(|address| address.ip()),
                    credentials: RememberApprovalBy::Nothing,
                },
                || async {
                    info!(target=%target_name, "Waiting for the session to be approved");
                    Ok(())
                },
            )
            .await?;
            let admitted = match admission {
                Admission::Admitted(admitted) => admitted,
                Admission::Refused => return Err(WebDbError::ApprovalRefused),
                Admission::Expired => return Err(WebDbError::ApprovalExpired),
            };
            let target =
                DbTarget::from_options(admitted.options()).ok_or(WebDbError::UnsupportedTarget)?;
            let database = database
                .filter(|db| !db.is_empty())
                .or_else(|| target.default_database());

            let mut conn =
                DbConnection::connect(&target, database.as_deref(), &*services.secret_backends)
                    .await
                    .inspect_err(
                        |error| warn!(%error, target=%target_name, "Target connection failed"),
                    )?;
            let info = conn.info().await?;
            info!(
                target = %target_name,
                database = %info.database,
                server_version = info.server_version.as_deref().unwrap_or_default(),
                "Web database session opened"
            );
            Ok::<_, WebDbError>((target, conn, info))
        };

        let (target, conn, info) = tokio::select! {
            () = cancel.cancelled() => return Err(WebDbError::Closed),
            result = connect.instrument(span.clone()) => result?,
        };

        let session = Arc::new(WebDbSession::new(
            session_id,
            user_id,
            username,
            target_name,
            target,
            services.secret_backends.clone(),
            server_handle,
            cancel,
            conn,
            info,
            span.clone(),
        ));

        if let Err(error) = self
            .try_insert(session.clone(), MAX_SESSIONS_PER_USER)
            .await
        {
            session.close().await;
            return Err(error.into());
        }

        tokio::spawn(watch_session(session.clone(), self.0.clone()).instrument(span));

        Ok(session.info())
    }
}

/// Reaps the session when it is closed (API, admin) or has been idle too long.
async fn watch_session(session: Arc<WebDbSession>, registry: ClientManager<WebDbSession>) {
    loop {
        let idle_for = session.idle_for();
        if idle_for >= IDLE_TIMEOUT {
            info!("Closing the idle web database session");
            break;
        }
        tokio::select! {
            () = session.cancellation().cancelled() => break,
            () = tokio::time::sleep(IDLE_TIMEOUT.saturating_sub(idle_for)) => {}
        }
    }
    registry.remove_session(session.id()).await;
    session.close().await;
    info!("Web database session closed");
}
