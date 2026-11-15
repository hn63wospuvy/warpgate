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
use crate::tmux;
use crate::workspace::WorkspaceBinding;

/// Chunks of SFTP channel output queued for the SFTP client before the event relay waits.
const SFTP_INBOUND_QUEUE: usize = 64;
const SFTP_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// Stdin of a helper command goes to the target in chunks of this size
const EXEC_STDIN_CHUNK: usize = 32 * 1024;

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

/// Output of a helper command channel (see [`WebSshSession::exec`])
pub enum ExecEvent {
    Stdout(Bytes),
    Stderr(Bytes),
    Exit(u32),
    Closed,
}

#[derive(Debug, Default)]
pub struct ExecOutput {
    pub exit_status: Option<u32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ExecOutput {
    pub fn succeeded(&self) -> bool {
        self.exit_status == Some(0)
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// stderr (or stdout) for an error message
    pub fn error_text(&self) -> String {
        let text = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = String::from_utf8_lossy(text).trim().to_owned();
        match self.exit_status {
            Some(code) if text.is_empty() => format!("exit status {code}"),
            _ if text.is_empty() => "the command did not complete".into(),
            _ => text,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("not connected to the target")]
    NotConnected,
    #[error("could not run a command on the target: {0}")]
    Failed(String),
    #[error("timed out running a command on the target")]
    Timeout,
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
    /// Helper command channels (tmux probe, install, …) and where their output goes
    exec_routes: std::sync::Mutex<HashMap<Uuid, mpsc::UnboundedSender<ExecEvent>>>,
    /// The tmux found by the last probe; new shells of a persistent session run in it
    tmux: std::sync::Mutex<Option<String>>,
    /// Shell channels running in tmux, and the tmux session of each
    tmux_channels: std::sync::Mutex<HashMap<Uuid, String>>,
    /// Serializes tmux probes and installs
    tmux_lock: Mutex<()>,
    /// The workspace session this session shows; its shells run in tmux when possible
    workspace: Option<WorkspaceBinding>,
    /// The target, for re-checking the user's access to it
    target_id: OnceLock<Uuid>,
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
        workspace: Option<WorkspaceBinding>,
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
            exec_routes: std::sync::Mutex::new(HashMap::new()),
            tmux: std::sync::Mutex::new(None),
            tmux_channels: std::sync::Mutex::new(HashMap::new()),
            tmux_lock: Mutex::new(()),
            workspace,
            target_id: OnceLock::new(),
        }
    }

    pub fn set_target_id(&self, id: Uuid) {
        let _ = self.target_id.set(id);
    }

    pub fn target_id(&self) -> Option<Uuid> {
        self.target_id.get().copied()
    }

    pub const fn workspace(&self) -> Option<&WorkspaceBinding> {
        self.workspace.as_ref()
    }

    pub fn view_only(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(WorkspaceBinding::view_only)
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
        if let Ok(mut channels) = self.tmux_channels.lock() {
            channels.remove(&channel_id);
        }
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

    /// Opens a shell; with `tmux_session`, one attached to that tmux session (created
    /// first if `create`).
    pub async fn open_shell_channel(
        &self,
        cols: u32,
        rows: u32,
        tmux_session: Option<String>,
        create: bool,
    ) -> Option<Uuid> {
        let target_session_id = self.target_session_id.get()?;
        let channel_id = Uuid::new_v4();

        let tmux = tmux_session.and_then(|name| Some((self.tmux_path()?, name)));
        info!(session=%self.id(), channel=%channel_id, tmux=?tmux.as_ref().map(|t| &t.1), "Opening session channel");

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
        if let Some((path, name)) = tmux {
            self.command(RCCommand::Channel(
                channel_id,
                ChannelOperation::RequestExec(tmux::attach_command(
                    &path,
                    &name,
                    create,
                    u32::from(cols),
                    u32::from(rows),
                    self.view_only(),
                )),
            ));
            if let Ok(mut channels) = self.tmux_channels.lock() {
                channels.insert(channel_id, name);
            }
        } else {
            self.command(RCCommand::Channel(
                channel_id,
                ChannelOperation::RequestShell,
            ));
        }
        Some(channel_id)
    }

    pub fn tmux_path(&self) -> Option<String> {
        self.tmux.lock().ok()?.clone()
    }

    pub fn tmux_session_of(&self, channel_id: Uuid) -> Option<String> {
        self.tmux_channels.lock().ok()?.get(&channel_id).cloned()
    }

    /// Whether a tmux session is shown by one of this session's shells
    pub fn has_tmux_session(&self, name: &str) -> bool {
        self.tmux_channels
            .lock()
            .is_ok_and(|channels| channels.values().any(|n| n == name))
    }

    /// Finds tmux on the target and lists the shells of this workspace session there,
    /// ending the leftovers of ended workspace sessions on the way.
    pub async fn probe_tmux(&self) -> Result<tmux::Probe, ExecError> {
        let _guard = self.tmux_lock.lock().await;
        let mut probe = self.probe_tmux_locked().await?;
        let Some(workspace) = &self.workspace else {
            probe.sessions.clear();
            return Ok(probe);
        };
        let ended = workspace.ended_prefixes().await;
        let (leftovers, live): (Vec<_>, Vec<_>) = probe
            .sessions
            .into_iter()
            .partition(|s| ended.iter().any(|prefix| s.name.starts_with(prefix)));
        if !leftovers.is_empty() {
            info!(session=%self.id(), count=leftovers.len(), "Ending shells of ended workspace sessions");
            self.kill_tmux_sessions(leftovers.into_iter().map(|s| s.name).collect())
                .await;
        }
        let prefix = workspace.prefix();
        probe.sessions = live
            .into_iter()
            .filter(|s| s.name.starts_with(&prefix))
            .collect();
        Ok(probe)
    }

    async fn probe_tmux_locked(&self) -> Result<tmux::Probe, ExecError> {
        let output = self
            .exec(tmux::probe_command(), None, Duration::from_secs(20))
            .await?;
        let probe = tmux::parse_probe(&output.stdout_text());
        if probe.os.is_empty() {
            return Err(ExecError::Failed(output.error_text()));
        }
        if let Ok(mut tmux) = self.tmux.lock() {
            tmux.clone_from(&probe.tmux);
        }
        Ok(probe)
    }

    /// Ends all shells of the workspace session on the target
    pub async fn end_workspace_shells(&self) {
        let (Some(workspace), Some(path)) = (&self.workspace, self.tmux_path()) else {
            return;
        };
        if let Err(error) = self
            .exec(
                tmux::kill_prefix_command(&path, &workspace.prefix()),
                None,
                Duration::from_secs(10),
            )
            .await
        {
            warn!(session=%self.id(), %error, "Failed to end the workspace shells");
        }
    }

    /// Installs the bundled tmux into the user's home on the target, then probes again.
    pub async fn install_tmux(&self) -> Result<tmux::Probe, ExecError> {
        let _guard = self.tmux_lock.lock().await;
        let probe = self.probe_tmux_locked().await?;
        if probe.tmux.is_some() {
            return Ok(probe);
        }
        let Some(gz) = probe.bundled_binary() else {
            return Err(ExecError::Failed(format!(
                "no bundled tmux for {} {}",
                probe.os, probe.arch
            )));
        };
        let binary = tmux::decompress(gz).map_err(|e| ExecError::Failed(e.to_string()))?;
        info!(session=%self.id(), arch=%probe.arch, "Installing the bundled tmux on the target");
        let output = self
            .exec(
                tmux::install_command(),
                Some(Bytes::from(binary)),
                Duration::from_secs(120),
            )
            .await?;
        if !output.succeeded() {
            return Err(ExecError::Failed(output.error_text()));
        }
        let probe = self.probe_tmux_locked().await?;
        if probe.tmux.is_none() {
            return Err(ExecError::Failed(
                "tmux was copied but does not run on the target (is the home directory mounted noexec?)"
                    .into(),
            ));
        }
        Ok(probe)
    }

    /// Ends tmux sessions on the target (their shells and programs exit)
    pub async fn kill_tmux_sessions(&self, names: Vec<String>) {
        let Some(path) = self.tmux_path() else {
            return;
        };
        if names.is_empty() {
            return;
        }
        if let Err(error) = self
            .exec(
                tmux::kill_command(&path, &names),
                None,
                Duration::from_secs(10),
            )
            .await
        {
            warn!(session=%self.id(), %error, "Failed to end tmux sessions");
        }
    }

    /// Runs a helper command on the target in its own channel (no PTY), feeding it
    /// `stdin` and collecting its output.
    pub async fn exec(
        &self,
        command: String,
        stdin: Option<Bytes>,
        timeout: Duration,
    ) -> Result<ExecOutput, ExecError> {
        if self.target_session_id.get().is_none() || !self.connected.load(Ordering::Relaxed) {
            return Err(ExecError::NotConnected);
        }
        let channel_id = Uuid::new_v4();
        let (tx, mut rx) = mpsc::unbounded_channel();
        if let Ok(mut routes) = self.exec_routes.lock() {
            routes.insert(channel_id, tx);
        }

        let run = async {
            let opened = self
                .command(RCCommand::Channel(channel_id, ChannelOperation::OpenShell))
                .ok_or(ExecError::NotConnected)?;
            match opened.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => return Err(ExecError::Failed(error.to_string())),
                Err(_) => return Err(ExecError::NotConnected),
            }
            self.send_command(RCCommand::Channel(
                channel_id,
                ChannelOperation::RequestExec(command),
            ));
            if let Some(stdin) = stdin {
                let mut offset = 0;
                while offset < stdin.len() {
                    let end = (offset + EXEC_STDIN_CHUNK).min(stdin.len());
                    self.send_command(RCCommand::Channel(
                        channel_id,
                        ChannelOperation::Data(stdin.slice(offset..end)),
                    ));
                    offset = end;
                }
            }
            self.send_command(RCCommand::Channel(channel_id, ChannelOperation::Eof));

            let mut output = ExecOutput::default();
            while let Some(event) = rx.recv().await {
                match event {
                    ExecEvent::Stdout(data) => output.stdout.extend_from_slice(&data),
                    ExecEvent::Stderr(data) => output.stderr.extend_from_slice(&data),
                    ExecEvent::Exit(code) => output.exit_status = Some(code),
                    ExecEvent::Closed => break,
                }
            }
            Ok(output)
        };
        let result = match tokio::time::timeout(timeout, run).await {
            Ok(result) => result,
            Err(_) => {
                self.close_channel(channel_id);
                Err(ExecError::Timeout)
            }
        };
        if let Ok(mut routes) = self.exec_routes.lock() {
            routes.remove(&channel_id);
        }
        result
    }

    fn send_command(&self, cmd: RCCommand) {
        let _ = self.command_tx.send((cmd, None));
    }

    /// Feeds a helper command if `channel_id` is one; `false` otherwise. The route is
    /// dropped when its channel closes.
    pub fn route_exec_event(&self, channel_id: Uuid, event: ExecEvent) -> bool {
        let Ok(mut routes) = self.exec_routes.lock() else {
            return false;
        };
        let closed = matches!(event, ExecEvent::Closed);
        let Some(tx) = routes.get(&channel_id) else {
            return false;
        };
        let _ = tx.send(event);
        if closed {
            routes.remove(&channel_id);
        }
        true
    }

    pub fn is_exec_channel(&self, channel_id: Uuid) -> bool {
        self.exec_routes
            .lock()
            .is_ok_and(|routes| routes.contains_key(&channel_id))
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
                .map(|channel_id| ServerMessage::ChannelOpened {
                    channel_id,
                    tmux_session: self.tmux_session_of(channel_id),
                })
                .collect(),
        )
        .await;
    }

    pub async fn send_input(&self, channel_id: Uuid, data: Bytes) {
        if self.view_only() {
            return;
        }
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

    /// Closed or reaped. Shells in tmux keep running for the workspace session, unless
    /// this is its owner leaving a non-persistent one: that ends the workspace session.
    /// (Shells that can't be reached now are ended by a later session's probe.)
    fn on_removed(self: Arc<Self>) {
        let ends_workspace = self
            .workspace
            .as_ref()
            .is_some_and(|w| w.owner && !self.is_persistent());
        if !ends_workspace {
            self.core.abort();
            return;
        }
        tokio::spawn(async move {
            self.end_workspace_shells().await;
            if let Some(workspace) = &self.workspace {
                workspace.mark_ended().await;
            }
            self.core.abort();
        });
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
