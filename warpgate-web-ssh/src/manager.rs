use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use russh::keys::PublicKeyBase64;
use sea_orm::EntityTrait;
use tokio::sync::mpsc::Receiver;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, info_span, warn};
use uuid::Uuid;
use warpgate_common::{TargetSSHOptions, UserFacingReason, UserSessionId, WarpgateError};
use warpgate_core::{ConfigProvider, Services, TargetAuthorization};
use warpgate_db_entities::Parameters::SshHostKeyVerificationMode;
use warpgate_db_entities::Target::TargetKind;
use warpgate_db_entities::{Parameters, User};
use warpgate_protocol_ssh::{
    RCEvent, RCState, RemoteClient, RemoteClientHandles, SshClientError, resolve_approved_ssh_chain,
};
use warpgate_web_clients_common::{
    ClientManager, LiveSessionPhase, ManagedSession, register_provisional_web_client_session,
    run_web_client_lifecycle,
};

use crate::protocol::ServerMessage;
use crate::session::{ExecEvent, PendingHostKey, WebSshSession};
use crate::workspace::WorkspaceBinding;

const MAX_SESSIONS_PER_USER: usize = 100;

#[derive(Default)]
pub struct WebSshClientManager(ClientManager<WebSshSession>);

impl std::ops::Deref for WebSshClientManager {
    type Target = ClientManager<WebSshSession>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl WebSshClientManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn create_session(
        &self,
        services: &Services,
        authorization: TargetAuthorization,
        remote_address: Option<SocketAddr>,
        persistent: bool,
        workspace: Option<WorkspaceBinding>,
    ) -> Result<UserSessionId, WarpgateError> {
        let authorization = authorization.narrow::<TargetSSHOptions>()?;
        let user_id = authorization.user_info().id;
        let username = authorization.user_info().username.clone();
        let target_name = authorization.target().name.clone();
        let target_kind = TargetKind::from(&authorization.target().options);
        let target_id = authorization.target().id;

        let cancel = CancellationToken::new();
        let server_handle = register_provisional_web_client_session(
            services,
            warpgate_protocol_ssh::PROTOCOL_NAME,
            remote_address,
            &cancel,
        )
        .await?;
        let session_id = server_handle.lock().await.user_session_id();

        let RemoteClientHandles {
            event_rx,
            command_tx,
            abort_tx,
        } = RemoteClient::create(session_id, services.clone())?;

        let session = Arc::new(WebSshSession::new(
            session_id,
            user_id,
            username.clone(),
            target_name.clone(),
            target_kind,
            server_handle,
            cancel,
            command_tx,
            services.recordings.clone(),
            workspace,
        ));
        session.set_target_id(target_id);
        session.forward_cancellation(abort_tx);
        session.set_persistent(persistent);

        if let Err(error) = self
            .try_insert(session.clone(), MAX_SESSIONS_PER_USER)
            .await
        {
            session.abort();
            return Err(error);
        }
        // Reaped unless a client attaches; attaching cancels the timer.
        session.start_disconnect_timer(self.0.clone()).await;

        tokio::spawn(
            revalidate_access(session.clone(), self.0.clone(), services.clone())
                .instrument(info_span!("WebSSH", session=%session_id)),
        );

        tokio::spawn(
            run_session(
                session,
                authorization,
                remote_address,
                event_rx,
                self.0.clone(),
                services.clone(),
            )
            .instrument(info_span!("WebSSH", session=%session_id)),
        );

        debug!(session=%session_id, user=%username, target=%target_name, "Web-SSH session created");

        Ok(session_id)
    }
}

impl WebSshClientManager {
    /// The live sessions showing a workspace session (one per user who has it open)
    pub async fn workspace_sessions(&self, workspace_id: Uuid) -> Vec<Arc<WebSshSession>> {
        self.all_sessions()
            .await
            .into_iter()
            .filter(|s| s.workspace().is_some_and(|w| w.id == workspace_id))
            .collect()
    }

    /// The user's live session showing a workspace session, to reattach to
    pub async fn user_workspace_session(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> Option<Arc<WebSshSession>> {
        self.workspace_sessions(workspace_id)
            .await
            .into_iter()
            .find(|s| s.user_id() == user_id)
    }

    /// Tells the other viewers of a workspace session that it has a new shell
    pub async fn notify_shells_changed(&self, from: UserSessionId) {
        let sessions = self.all_sessions().await;
        let Some(workspace_id) = sessions
            .iter()
            .find(|s| s.id() == from)
            .and_then(|s| s.workspace().map(|w| w.id))
        else {
            return;
        };
        for session in sessions {
            if session.id() != from && session.workspace().is_some_and(|w| w.id == workspace_id) {
                session.push(ServerMessage::ShellsChanged).await;
            }
        }
    }

    /// Ends a workspace session's shells and closes every live session showing it.
    /// Returns false if no live session could reach the target (a later probe cleans up).
    pub async fn end_workspace(&self, workspace_id: Uuid) -> bool {
        let sessions = self.workspace_sessions(workspace_id).await;
        let mut ended = false;
        for session in &sessions {
            if session.tmux_path().is_some() {
                session.end_workspace_shells().await;
                ended = true;
                break;
            }
        }
        for session in sessions {
            self.remove_session(session.id()).await;
        }
        ended
    }

    /// Applies a sharing change to the live sessions of a workspace session: viewers that
    /// may no longer see it are closed.
    pub async fn update_workspace_access(
        &self,
        workspace_id: Uuid,
        shared: bool,
        view_only: bool,
        persistent: bool,
    ) {
        for session in self.workspace_sessions(workspace_id).await {
            let Some(workspace) = session.workspace() else {
                continue;
            };
            if workspace.owner {
                session.set_persistent(persistent);
                continue;
            }
            if !shared {
                self.remove_session(session.id()).await;
                continue;
            }
            if workspace.view_only() != view_only {
                workspace.set_view_only(view_only);
                session.push(ServerMessage::Access { view_only }).await;
            }
        }
    }
}

/// How often a live session re-checks that its user may still use the target. A
/// background session can live for weeks, so a revoked role or a disabled account must
/// end it rather than wait for the browser to go away.
const ACCESS_CHECK_INTERVAL: Duration = Duration::from_secs(60);

async fn revalidate_access(
    session: Arc<WebSshSession>,
    registry: ClientManager<WebSshSession>,
    services: Services,
) {
    let cancel = session.cancellation().clone();
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(ACCESS_CHECK_INTERVAL) => {}
        }
        let Some(target_id) = session.target_id() else {
            continue;
        };
        let user_id = session.user_id();
        let authorized = match services
            .config_provider
            .authorized_target_ids(user_id)
            .await
        {
            Ok(ids) => ids.contains(&target_id),
            Err(error) => {
                warn!(%error, "Could not re-check the session's target access");
                continue;
            }
        };
        let enabled = match User::Entity::find_by_id(user_id).one(&services.db).await {
            Ok(user) => user.is_some_and(|u| !u.disabled),
            Err(error) => {
                warn!(%error, "Could not re-check the session's user");
                continue;
            }
        };
        if !authorized || !enabled {
            info!("Closing the web SSH session: its user no longer has access to the target");
            registry.remove_session(session.id()).await;
            return;
        }
    }
}

async fn run_session(
    session: Arc<WebSshSession>,
    authorization: TargetAuthorization<TargetSSHOptions>,
    remote_address: Option<SocketAddr>,
    mut event_rx: Receiver<RCEvent>,
    registry: ClientManager<WebSshSession>,
    services: Services,
) {
    run_web_client_lifecycle(
        &session,
        registry,
        &services,
        authorization,
        remote_address,
        |admitted| async {
            session.bind_target_session(admitted.id());
            let last_error = match resolve_approved_ssh_chain(&services, admitted).await {
                Ok(chain) => {
                    session.connect(chain.into_iter().map(|x| x.ssh_options).collect());
                    relay_events(&session, &mut event_rx, &services).await
                }
                Err(error) => Err(error.into()),
            };
            if let Some(pending) = session.take_pending_host_key().await {
                let _ = pending.reply.send(false);
            }
            last_error
        },
    )
    .await;
}

async fn relay_events(
    session: &WebSshSession,
    event_rx: &mut Receiver<RCEvent>,
    services: &Services,
) -> Result<(), SshClientError> {
    let session_id = session.id();
    let mut final_result = Ok(());
    while let Some(event) = event_rx.recv().await {
        match event {
            RCEvent::State(RCState::Connecting) => {
                session.set_phase(LiveSessionPhase::Connecting).await;
            }
            RCEvent::State(RCState::Connected) => {
                session.set_connected(true);
                session.set_phase(LiveSessionPhase::Connected).await;
            }
            RCEvent::State(RCState::Disconnected) => {
                session.set_connected(false);
            }
            RCEvent::Output(channel_id, data)
                if session.route_exec_event(channel_id, ExecEvent::Stdout(data.clone())) => {}
            RCEvent::ExtendedData { channel, data, .. }
                if session.route_exec_event(channel, ExecEvent::Stderr(data.clone())) => {}
            RCEvent::ExitStatus(channel_id, code)
                if session.route_exec_event(channel_id, ExecEvent::Exit(code)) => {}
            RCEvent::Eof(channel_id) if session.is_exec_channel(channel_id) => {}
            RCEvent::Close(channel_id) | RCEvent::ChannelFailure(channel_id)
                if session.route_exec_event(channel_id, ExecEvent::Closed) => {}
            RCEvent::Output(channel_id, data) => {
                if session.route_sftp_output(channel_id, data.clone()).await {
                    continue;
                }
                session.on_output(channel_id, &data).await;
                session
                    .push(ServerMessage::Output { channel_id, data })
                    .await;
            }
            RCEvent::Eof(channel_id) if session.is_sftp_channel(channel_id) => {}
            RCEvent::Close(channel_id) | RCEvent::ChannelFailure(channel_id)
                if session.is_sftp_channel(channel_id) =>
            {
                session.end_sftp_channel(channel_id);
            }
            RCEvent::Eof(channel_id) => {
                session.push(ServerMessage::Eof { channel_id }).await;
            }
            RCEvent::ExitStatus(channel_id, code) => {
                session
                    .push(ServerMessage::ExitStatus { channel_id, code })
                    .await;
            }
            RCEvent::Close(channel_id) | RCEvent::ChannelFailure(channel_id) => {
                session.end_channel(channel_id).await;
                session
                    .push(ServerMessage::ChannelClosed { channel_id })
                    .await;
            }
            RCEvent::Error(e) => {
                session
                    .push(ServerMessage::Error {
                        message: e.user_facing_reason(),
                    })
                    .await;
                final_result = Err(e)
            }
            RCEvent::ConnectionError(e) => {
                session
                    .push(ServerMessage::Error {
                        message: e.user_facing_reason(),
                    })
                    .await;
                final_result = Err(e.into())
            }
            RCEvent::HostKeyReceived(key, host, port) => {
                debug!(%session_id, "Host key received for {host}:{port}: {}", key.algorithm());
            }
            RCEvent::HostKeyUnknown(key, host, port, reply) => {
                let mode = match Parameters::Entity::get(&services.db).await {
                    Ok(p) => p.ssh_host_key_verification,
                    Err(e) => {
                        error!(%session_id, ?e, "Failed to read the host key verification mode");
                        let _ = reply.send(false);
                        continue;
                    }
                };
                match mode {
                    SshHostKeyVerificationMode::Ignore | SshHostKeyVerificationMode::AutoAccept => {
                        let _ = reply.send(true);
                    }
                    SshHostKeyVerificationMode::Prompt => {
                        session
                            .push(ServerMessage::HostKeyUnknown {
                                host,
                                port,
                                key_type: key.algorithm().to_string(),
                                key_base64: key.public_key_base64(),
                            })
                            .await;
                        session.set_pending_host_key(PendingHostKey { reply }).await;
                    }
                    SshHostKeyVerificationMode::AutoReject => {
                        warn!(%session_id, "Unknown host key rejected (auto-reject mode)");
                        let _ = reply.send(false);
                    }
                }
            }
            RCEvent::Done => break,
            // Includes the `Disconnected` state: the end is reported once, with
            // its reason, when the client is done.
            _ => {}
        }
    }
    final_result
}
