use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use russh_sftp::client::SftpSession;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, error, info, info_span, warn};
use uuid::Uuid;
use warpgate_common::{TargetSSHOptions, TargetSessionId, UserSessionId};
use warpgate_core::WarpgateServerHandle;
use warpgate_core::recordings::{SessionRecordings, TerminalRecorder};
use warpgate_db_entities::Target::TargetKind;
use warpgate_protocol_ssh::{
    ChannelAudit, ChannelOperation, PtyRequest, RCCommand, RCCommandReply, SshClientError,
    SshRecordingMetadata,
};
use warpgate_web_clients_common::{ManagedSession, Sheddable, WebSession};

use crate::protocol::ServerMessage;
use crate::sftp::{BRIDGE_BUFFER, SftpChannel, SftpError, run_bridge};

/// Chunks of SFTP channel output queued for the SFTP client before the event relay waits.
const SFTP_INBOUND_QUEUE: usize = 64;
const SFTP_OPEN_TIMEOUT: Duration = Duration::from_secs(30);

/// Terminal output ring: the byte stream is droppable, so an idle/slow client's backlog is
/// capped at the most recent [`OUTPUT_BUFFER_CAPACITY`] output messages.
const OUTPUT_BUFFER_CAPACITY: usize = 2048;

impl Sheddable for ServerMessage {
    fn is_droppable(&self) -> bool {
        matches!(self, Self::Output { .. })
    }
}

pub struct PendingHostKey {
    pub reply: oneshot::Sender<bool>,
}

pub struct WebSshSession {
    core: WebSession<ServerMessage>,

    command_tx: UnboundedSender<(RCCommand, Option<RCCommandReply>)>,

    channel_counter: Arc<AtomicUsize>,
    /// Bound once the target is admitted; recordings need it, so no channel is opened before.
    target_session_id: OnceLock<TargetSessionId>,
    recordings: Arc<SessionRecordings>,
    channel_audits: Arc<Mutex<HashMap<Uuid, ChannelAudit>>>,
    /// Open shell channels in creation order, replayed to a reattaching browser
    shell_channels: Arc<Mutex<Vec<Uuid>>>,
    pending_host_key: Arc<Mutex<Option<PendingHostKey>>>,

    username: String,
    /// The target connection is up (channels can be opened right away).
    connected: AtomicBool,
    /// The lazily opened SFTP channel, reused until it closes.
    sftp: Mutex<Option<Arc<SftpChannel>>>,
    /// Where output of the SFTP channel goes instead of the WebSocket.
    sftp_route: std::sync::Mutex<Option<(Uuid, mpsc::Sender<Bytes>)>>,
}

impl WebSshSession {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: UserSessionId,
        user_id: Uuid,
        username: String,
        target_name: String,
        target_kind: TargetKind,
        server_handle: Arc<Mutex<WarpgateServerHandle>>,
        cancel: CancellationToken,
        command_tx: UnboundedSender<(RCCommand, Option<RCCommandReply>)>,
        recordings: Arc<SessionRecordings>,
    ) -> Self {
        Self {
            core: WebSession::new(
                id,
                user_id,
                target_name,
                target_kind,
                server_handle,
                cancel,
                OUTPUT_BUFFER_CAPACITY,
                OUTPUT_BUFFER_CAPACITY,
            ),
            command_tx,
            channel_counter: Arc::new(AtomicUsize::new(0)),
            target_session_id: OnceLock::new(),
            recordings,
            channel_audits: Arc::new(Mutex::new(HashMap::new())),
            shell_channels: Arc::new(Mutex::new(Vec::new())),
            pending_host_key: Arc::new(Mutex::new(None)),
            username,
            connected: AtomicBool::new(false),
            sftp: Mutex::new(None),
            sftp_route: std::sync::Mutex::new(None),
        }
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn set_connected(&self, connected: bool) {
        self.connected.store(connected, Ordering::Relaxed);
    }

    pub fn bind_target_session(&self, id: TargetSessionId) {
        let _ = self.target_session_id.set(id);
    }

    pub async fn set_pending_host_key(&self, pending: PendingHostKey) {
        *self.pending_host_key.lock().await = Some(pending);
    }

    pub async fn take_pending_host_key(&self) -> Option<PendingHostKey> {
        self.pending_host_key.lock().await.take()
    }

    pub fn connect(&self, chain: Vec<TargetSSHOptions>) {
        let _ = self.command_tx.send((RCCommand::Connect(chain), None));
    }

    async fn start_recording(
        &self,
        target_session_id: &TargetSessionId,
        channel_id: Uuid,
    ) -> Option<TerminalRecorder> {
        let channel_number = self
            .channel_counter
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match self
            .recordings
            .start::<TerminalRecorder, _>(
                target_session_id,
                None,
                SshRecordingMetadata::Shell {
                    channel: channel_number,
                },
            )
            .await
        {
            Ok(recorder) => recorder,
            Err(e) => {
                error!(%channel_id, ?e, "Failed to start terminal recording");
                None
            }
        }
    }

    pub async fn end_channel(&self, channel_id: Uuid) {
        self.channel_audits.lock().await.remove(&channel_id);
        self.shell_channels
            .lock()
            .await
            .retain(|id| *id != channel_id);
    }

    fn command(&self, cmd: RCCommand) -> Option<oneshot::Receiver<Result<(), SshClientError>>> {
        let (tx, rx) = oneshot::channel();

        if self.command_tx.send((cmd, Some(tx))).is_err() {
            return None;
        }

        Some(rx)
    }

    pub async fn open_shell_channel(&self, cols: u32, rows: u32) -> Option<Uuid> {
        let target_session_id = self.target_session_id.get()?;
        let channel_id = Uuid::new_v4();

        info!(session=%self.id(), channel=%channel_id, "Opening session channel");

        let pty_request = make_pty_request(cols, rows);
        let mut audit = ChannelAudit::new(channel_id);
        let (cols, rows) = pty_request.screen_size();
        audit.start_command_detection(cols, rows);
        if let Some(recorder) = self.start_recording(target_session_id, channel_id).await {
            audit.set_recorder(recorder);
        }
        // seeds the recording with the initial screen size
        audit.on_resize(&pty_request).await;
        self.channel_audits.lock().await.insert(channel_id, audit);
        self.shell_channels.lock().await.push(channel_id);

        self.command(RCCommand::Channel(channel_id, ChannelOperation::OpenShell));
        self.command(RCCommand::Channel(
            channel_id,
            ChannelOperation::RequestPty(pty_request),
        ));
        self.command(RCCommand::Channel(
            channel_id,
            ChannelOperation::RequestShell,
        ));
        Some(channel_id)
    }

    /// Tell a (re)attaching browser which shells are still open, ahead of their buffered
    /// output, so a reloaded page adopts them instead of opening a new one.
    pub async fn replay_channels(&self) {
        let channels = self.shell_channels.lock().await.clone();
        if channels.is_empty() {
            return;
        }
        self.push_front(
            channels
                .into_iter()
                .map(|channel_id| ServerMessage::ChannelOpened { channel_id })
                .collect(),
        )
        .await;
    }

    pub async fn send_input(&self, channel_id: Uuid, data: Bytes) {
        if let Some(audit) = self.channel_audits.lock().await.get_mut(&channel_id) {
            audit.on_input(&data).await;
        }
        self.command(RCCommand::Channel(channel_id, ChannelOperation::Data(data)));
    }

    pub async fn on_output(&self, channel_id: Uuid, data: &[u8]) {
        if let Some(audit) = self.channel_audits.lock().await.get_mut(&channel_id) {
            audit.on_output(data).await;
        }
    }

    pub async fn resize_channel(&self, channel_id: Uuid, cols: u32, rows: u32) {
        let pty_request = make_pty_request(cols, rows);
        if let Some(audit) = self.channel_audits.lock().await.get_mut(&channel_id) {
            audit.on_resize(&pty_request).await;
        }
        self.command(RCCommand::Channel(
            channel_id,
            ChannelOperation::ResizePty(pty_request),
        ));
    }

    pub fn close_channel(&self, channel_id: Uuid) {
        self.command(RCCommand::Channel(channel_id, ChannelOperation::Close));
    }

    /// The session's SFTP channel, opened on first use and reopened if it has closed.
    pub async fn sftp(&self) -> Result<Arc<SftpChannel>, SftpError> {
        let mut cached = self.sftp.lock().await;
        if let Some(channel) = cached.as_ref().filter(|c| c.is_alive()) {
            return Ok(channel.clone());
        }
        *cached = None;
        let channel = Arc::new(self.open_sftp().await?);
        *cached = Some(channel.clone());
        Ok(channel)
    }

    async fn open_sftp(&self) -> Result<SftpChannel, SftpError> {
        if self.target_session_id.get().is_none() || !self.connected.load(Ordering::Relaxed) {
            return Err(SftpError::NotConnected);
        }
        let channel_id = Uuid::new_v4();
        info!(session=%self.id(), channel=%channel_id, "Opening SFTP channel");

        let (route_tx, route_rx) = mpsc::channel(SFTP_INBOUND_QUEUE);
        self.set_sftp_route(Some((channel_id, route_tx)));

        let result = self.start_sftp(channel_id, route_rx).await;
        if let Err(error) = &result {
            warn!(session=%self.id(), channel=%channel_id, %error, "Failed to open SFTP channel");
            self.end_sftp_channel(channel_id);
            self.close_channel(channel_id);
        }
        result
    }

    async fn start_sftp(
        &self,
        channel_id: Uuid,
        route_rx: mpsc::Receiver<Bytes>,
    ) -> Result<SftpChannel, SftpError> {
        let opened = self
            .command(RCCommand::Channel(channel_id, ChannelOperation::OpenShell))
            .ok_or(SftpError::NotConnected)?;
        match tokio::time::timeout(SFTP_OPEN_TIMEOUT, opened).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(error))) => {
                return Err(SftpError::Internal(format!(
                    "Failed to open the SFTP channel: {error}"
                )));
            }
            Ok(Err(_)) => return Err(SftpError::NotConnected),
            Err(_) => {
                return Err(SftpError::Internal(
                    "Timed out opening the SFTP channel".into(),
                ));
            }
        }
        self.command(RCCommand::Channel(
            channel_id,
            ChannelOperation::RequestSubsystem("sftp".into()),
        ));

        let (client_end, bridge_end) = tokio::io::duplex(BRIDGE_BUFFER);
        let alive = CancellationToken::new();
        let command_tx = self.command_tx.clone();
        tokio::spawn(
            {
                let alive = alive.clone();
                async move {
                    let data_tx = command_tx.clone();
                    run_bridge(
                        bridge_end,
                        route_rx,
                        move |data| {
                            data_tx
                                .send((
                                    RCCommand::Channel(channel_id, ChannelOperation::Data(data)),
                                    None,
                                ))
                                .is_ok()
                        },
                        alive,
                    )
                    .await;
                    let _ = command_tx.send((
                        RCCommand::Channel(channel_id, ChannelOperation::Close),
                        None,
                    ));
                    info!("SFTP channel closed");
                }
            }
            .instrument(info_span!("WebSSH-SFTP", session=%self.id(), channel=%channel_id)),
        );

        let sftp = match tokio::time::timeout(
            SFTP_OPEN_TIMEOUT,
            SftpSession::new_with_config(client_end, SftpChannel::client_config()),
        )
        .await
        {
            Ok(Ok(sftp)) => sftp,
            Ok(Err(error)) => {
                alive.cancel();
                return Err(SftpError::Internal(format!(
                    "Failed to start SFTP (is the subsystem enabled on the target?): {error}"
                )));
            }
            Err(_) => {
                alive.cancel();
                return Err(SftpError::Internal(
                    "Timed out starting SFTP (is the subsystem enabled on the target?)".into(),
                ));
            }
        };
        Ok(SftpChannel::new(channel_id, sftp, alive))
    }

    fn set_sftp_route(&self, route: Option<(Uuid, mpsc::Sender<Bytes>)>) {
        if let Ok(mut current) = self.sftp_route.lock() {
            *current = route;
        }
    }

    fn sftp_route_for(&self, channel_id: Uuid) -> Option<mpsc::Sender<Bytes>> {
        self.sftp_route
            .lock()
            .ok()?
            .as_ref()
            .filter(|(id, _)| *id == channel_id)
            .map(|(_, tx)| tx.clone())
    }

    pub fn is_sftp_channel(&self, channel_id: Uuid) -> bool {
        self.sftp_route_for(channel_id).is_some()
    }

    /// Feeds the SFTP client if `channel_id` is the SFTP channel; `false` otherwise.
    pub async fn route_sftp_output(&self, channel_id: Uuid, data: Bytes) -> bool {
        let Some(tx) = self.sftp_route_for(channel_id) else {
            return false;
        };
        // An error means the SFTP client is gone; the bridge closes the channel.
        let _ = tx.send(data).await;
        true
    }

    /// The SFTP channel closed: stop routing its output (which ends the bridge).
    pub fn end_sftp_channel(&self, channel_id: Uuid) {
        if let Ok(mut current) = self.sftp_route.lock()
            && current.as_ref().is_some_and(|(id, _)| *id == channel_id)
        {
            *current = None;
        }
    }
}

impl std::ops::Deref for WebSshSession {
    type Target = WebSession<ServerMessage>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl ManagedSession for WebSshSession {
    fn id(&self) -> UserSessionId {
        self.core.id()
    }

    fn user_id(&self) -> Uuid {
        self.core.user_id()
    }

    fn on_removed(&self) {
        self.core.abort();
    }
}

pub fn make_pty_request(cols: u32, rows: u32) -> PtyRequest {
    PtyRequest {
        term: "xterm-256color".to_owned(),
        col_width: cols,
        row_height: rows,
        pix_width: 0,
        pix_height: 0,
        modes: vec![],
    }
}
