//! Shared plumbing for Warpgate's browser client crates (`warpgate-web-ssh`,
//! `warpgate-web-desktop`). Both proxy a backend protocol to a WebSocket and need the
//! same machinery: a buffered outbound queue that survives brief reconnects, a session
//! phase the browser can render, a liveness flag, a disconnect grace timer, an in-memory
//! registry of live sessions, the admission gate and the WebSocket pump loop.
//!
//! Only the message type and the protocol-specific `create_session`/event loop differ,
//! so those live in each crate; everything here is generic over the message type `M`.

use std::collections::{HashMap, VecDeque};
use std::fmt::{Debug, Display};
use std::future::Future;
use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt, StreamExt};
use poem::web::websocket::{CloseCode, Message, WebSocketStream};
use serde::Serialize;
use tokio::sync::futures::Notified;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::warn;
use uuid::Uuid;
use warpgate_common::auth::RememberApprovalBy;
use warpgate_common::{Protocol, UserFacingReason, UserSessionId, WarpgateError};
use warpgate_common_http::auth::FullUserAuthorization;
use warpgate_core::approvals::{Admission, GatedConnection, admit_target_session};
use warpgate_core::{
    AdmittedTarget, Services, SessionHandle, State, TargetAuthorization, UserSessionStateInit,
    WarpgateServerHandle,
};
use warpgate_db_entities::Target::TargetKind;

/// Session grace period: how long a session lingers without a WebSocket attached before the
/// manager reaps it, so a page reload, a network blip or a phone switching apps can reattach
/// and replay the buffer. Set from `http.web_client_disconnect_grace` at startup.
static DISCONNECT_GRACE_SECS: AtomicU64 = AtomicU64::new(15 * 60);

/// Configure the disconnect grace period (see [`DISCONNECT_GRACE_SECS`]).
pub fn set_disconnect_grace(grace: Duration) {
    DISCONNECT_GRACE_SECS.store(grace.as_secs().max(1), Ordering::Relaxed);
}

fn disconnect_grace() -> Duration {
    Duration::from_secs(DISCONNECT_GRACE_SECS.load(Ordering::Relaxed))
}

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);

/// WebSocket close code sent to a client whose session was taken over by another
/// connection (another tab); the frontend must not auto-reconnect on it.
pub const SUPERSEDED_CLOSE_CODE: u16 = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveSessionPhase {
    AwaitingApproval,
    Connecting,
    Connected,
}

/// Session phase as reported to the frontend
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum SessionPhase {
    AwaitingApproval,
    Connecting,
    Connected,
    Closed {
        reason: CloseReason,
        message: Option<String>,
    },
}

impl From<LiveSessionPhase> for SessionPhase {
    fn from(phase: LiveSessionPhase) -> Self {
        match phase {
            LiveSessionPhase::AwaitingApproval => Self::AwaitingApproval,
            LiveSessionPhase::Connecting => Self::Connecting,
            LiveSessionPhase::Connected => Self::Connected,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    ApprovalRejected,
    ApprovalTimedOut,
    Error,
    Disconnected,
}

pub struct WebSessionHandle(CancellationToken);

impl SessionHandle for WebSessionHandle {
    fn close(&mut self) {
        self.0.cancel();
    }
}

/// Whether a buffered outbound message may be dropped when the buffer is over budget.
///
/// Structural messages (session phase, resize, …) must return `false` — losing one desyncs
/// the client. A terminal's byte stream can shed the oldest output; a desktop can shed old
/// framebuffer deltas but never a resize. Each crate's `ServerMessage` implements this.
pub trait Sheddable {
    fn is_droppable(&self) -> bool;
}

/// outbound queue and latest phase
struct Outbox<M> {
    buffer: VecDeque<M>,
    /// Max retained *droppable* messages; non-droppable ones are never counted or shed.
    shed_cap: usize,
    phase: SessionPhase,
    /// The latest phase is still in `buffer`, not yet delivered
    phase_queued: bool,
}

impl<M: Sheddable + From<SessionPhase>> Outbox<M> {
    fn new(initial_capacity: usize, shed_cap: usize) -> Self {
        Self {
            buffer: VecDeque::with_capacity(initial_capacity),
            shed_cap,
            phase: SessionPhase::Connecting,
            phase_queued: false,
        }
    }

    /// Queue a message, shedding the oldest droppable messages beyond `shed_cap` (never a
    /// structural one). The buffer stays small, so the scan is over a handful of items.
    fn enqueue(&mut self, msg: M) {
        let droppable = msg.is_droppable();
        self.buffer.push_back(msg);
        if droppable {
            while self.buffer.iter().filter(|m| m.is_droppable()).count() > self.shed_cap {
                let Some(idx) = self.buffer.iter().position(Sheddable::is_droppable) else {
                    break;
                };
                self.buffer.remove(idx);
            }
        }
    }

    fn transition(&mut self, phase: SessionPhase) {
        self.phase = phase.clone();
        self.phase_queued = true;
        self.enqueue(M::from(phase));
    }

    /// Re-send the current phase to a newly attached client, unless it is already
    /// queued: a duplicate `connected` makes the web SSH client open a second channel.
    fn replay_phase(&mut self) {
        if !self.phase_queued {
            self.transition(self.phase.clone());
        }
    }

    /// Queue structural messages ahead of everything already buffered (they are never shed)
    fn prepend(&mut self, msgs: Vec<M>) {
        for msg in msgs.into_iter().rev() {
            self.buffer.push_front(msg);
        }
    }

    fn drain(&mut self) -> Vec<M> {
        self.phase_queued = false;
        self.buffer.drain(..).collect()
    }
}

/// Protocol-agnostic session core: identity, a bounded replayable outbound buffer, the
/// session phase, a cancellation token, a liveness flag, and the disconnect grace timer.
/// Each crate wraps this with its protocol-specific backend handles and input methods
/// (and `Deref`s to it for the shared surface).
pub struct WebSession<M> {
    id: UserSessionId,
    user_id: Uuid,
    target_name: String,
    target_kind: TargetKind,

    // Kept alive so the registered Warpgate session (and its DB row) isn't dropped early.
    server_handle: Arc<Mutex<WarpgateServerHandle>>,

    cancel: CancellationToken,

    outbox: Mutex<Outbox<M>>,
    output_notify: Notify,

    is_dead: AtomicBool,
    disconnect_timer: Mutex<Option<JoinHandle<()>>>,
    /// The WebSocket currently attached (generation, stop token). A new attach cancels the
    /// previous one so a half-dead socket (phone resumed from background) can't keep
    /// draining the buffer or reap the session when it finally times out.
    attachment: Mutex<AttachmentSlot>,
    /// Out-of-band activity (e.g. an HTTP file transfer) that must keep the session alive
    /// even when no WebSocket is attached; see [`WebSession::hold_alive`].
    activity: Arc<AtomicUsize>,
    /// Runs in the background: never reaped for lack of an attached browser, only closed
    /// when the user ends it (or the backend connection ends).
    persistent: Arc<AtomicBool>,
    created_at: SystemTime,
}

/// Keeps a [`WebSession`] from being reaped by its disconnect timer while alive.
pub struct ActivityGuard(Arc<AtomicUsize>);

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<M: Sheddable + From<SessionPhase>> WebSession<M> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: UserSessionId,
        user_id: Uuid,
        target_name: String,
        target_kind: TargetKind,
        server_handle: Arc<Mutex<WarpgateServerHandle>>,
        cancel: CancellationToken,
        initial_capacity: usize,
        shed_cap: usize,
    ) -> Self {
        Self {
            id,
            user_id,
            target_name,
            target_kind,
            server_handle,
            cancel,
            outbox: Mutex::new(Outbox::new(initial_capacity, shed_cap)),
            output_notify: Notify::new(),
            is_dead: AtomicBool::new(false),
            disconnect_timer: Mutex::new(None),
            attachment: Mutex::new(AttachmentSlot::default()),
            activity: Arc::new(AtomicUsize::new(0)),
            persistent: Arc::new(AtomicBool::new(false)),
            created_at: SystemTime::now(),
        }
    }

    /// See [`WebSession::persistent`]
    pub fn set_persistent(&self, persistent: bool) {
        self.persistent.store(persistent, Ordering::Relaxed);
    }

    pub fn is_persistent(&self) -> bool {
        self.persistent.load(Ordering::Relaxed)
    }

    /// When the session was created, in milliseconds since the Unix epoch
    pub fn created_at_unix_ms(&self) -> u64 {
        self.created_at
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or_default()
    }

    /// Whether a browser is attached right now
    pub async fn is_attached(&self) -> bool {
        self.attachment.lock().await.current.is_some()
    }

    /// Queue an outbound message and wake any waiting sender.
    pub async fn push(&self, msg: M) {
        self.outbox.lock().await.enqueue(msg);
        self.output_notify.notify_waiters();
    }

    pub async fn set_phase(&self, phase: LiveSessionPhase) {
        self.transition(phase.into()).await;
    }

    async fn transition(&self, phase: SessionPhase) {
        self.outbox.lock().await.transition(phase);
        self.output_notify.notify_waiters();
    }

    async fn end(&self, reason: CloseReason, message: Option<String>) {
        self.transition(SessionPhase::Closed { reason, message })
            .await;
        self.is_dead.store(true, Ordering::Relaxed);
        self.output_notify.notify_waiters();
    }

    /// Queue messages ahead of the buffered output, e.g. to tell a reattaching client
    /// which channels exist before it receives their output.
    pub async fn push_front(&self, msgs: Vec<M>) {
        self.outbox.lock().await.prepend(msgs);
        self.output_notify.notify_waiters();
    }

    pub async fn replay_phase(&self) {
        self.outbox.lock().await.replay_phase();
        self.output_notify.notify_waiters();
    }

    pub async fn drain_buffer(&self) -> Vec<M> {
        self.outbox.lock().await.drain()
    }

    pub fn wait_buffer(&self) -> Notified<'_> {
        self.output_notify.notified()
    }

    pub const fn id(&self) -> UserSessionId {
        self.id
    }

    pub const fn user_id(&self) -> Uuid {
        self.user_id
    }

    pub fn target_name(&self) -> &str {
        &self.target_name
    }

    pub const fn target_kind(&self) -> &TargetKind {
        &self.target_kind
    }

    fn is_dead(&self) -> bool {
        self.is_dead.load(Ordering::Relaxed)
    }

    pub const fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }

    pub const fn server_handle(&self) -> &Arc<Mutex<WarpgateServerHandle>> {
        &self.server_handle
    }

    /// Ask the lifecycle task to tear this session down (admin disconnect, reaping).
    pub fn abort(&self) {
        self.cancel.cancel();
    }

    /// Forward cancellation event into mpsc channel
    pub fn forward_cancellation(&self, abort_tx: UnboundedSender<()>) {
        let cancel = self.cancel.clone();
        tokio::spawn(async move {
            cancel.cancelled().await;
            let _ = abort_tx.send(());
        });
    }

    /// Mark the session as in use by something other than its WebSocket (an HTTP file
    /// transfer, say): the disconnect timer won't reap it until the guard is dropped and a
    /// further grace period has passed.
    pub fn hold_alive(&self) -> ActivityGuard {
        self.activity.fetch_add(1, Ordering::AcqRel);
        ActivityGuard(self.activity.clone())
    }

    /// Arm the grace timer that reaps this session if no client attaches in time.
    /// A persistent session is checked again each period instead (it may be switched back).
    pub async fn start_disconnect_timer<S: ManagedSession>(&self, registry: ClientManager<S>) {
        let id = self.id;
        let activity = self.activity.clone();
        let persistent = self.persistent.clone();
        let timer = tokio::spawn(async move {
            loop {
                tokio::time::sleep(disconnect_grace()).await;
                if activity.load(Ordering::Acquire) == 0 && !persistent.load(Ordering::Relaxed) {
                    break;
                }
            }
            registry.remove_session(id).await;
        });
        *self.disconnect_timer.lock().await = Some(timer);
    }

    pub async fn cancel_disconnect_timer(&self) {
        if let Some(handle) = self.disconnect_timer.lock().await.take() {
            handle.abort();
        }
    }

    /// Register a newly attached WebSocket, superseding (and stopping) any previous one.
    /// Call this before queuing replay messages for the new client, so the superseded
    /// socket can't drain them; then hand the result to [`run_stream_loop`].
    pub async fn attach(&self) -> Attachment {
        let attachment = self.attachment.lock().await.attach();
        self.cancel_disconnect_timer().await;
        attachment
    }

    /// Unregister a WebSocket. Returns false if a newer one has replaced it meanwhile.
    async fn detach(&self, attachment: &Attachment) -> bool {
        self.attachment.lock().await.detach(attachment)
    }
}

/// A WebSocket's claim on a [`WebSession`]; see [`WebSession::attach`].
pub struct Attachment {
    generation: u64,
    token: CancellationToken,
}

/// Tracks which WebSocket currently owns a session.
#[derive(Default)]
struct AttachmentSlot {
    generation: u64,
    current: Option<(u64, CancellationToken)>,
}

impl AttachmentSlot {
    fn attach(&mut self) -> Attachment {
        self.generation += 1;
        let token = CancellationToken::new();
        if let Some((_, previous)) = self.current.replace((self.generation, token.clone())) {
            previous.cancel();
        }
        Attachment {
            generation: self.generation,
            token,
        }
    }

    fn detach(&mut self, attachment: &Attachment) -> bool {
        let is_current = self
            .current
            .as_ref()
            .is_some_and(|(generation, _)| *generation == attachment.generation);
        if is_current {
            self.current = None;
        }
        is_current
    }
}

/// A live session held by a [`ClientManager`].
pub trait ManagedSession: Send + Sync + 'static {
    fn id(&self) -> UserSessionId;
    fn user_id(&self) -> Uuid;
    /// Invoked when the manager drops this session (abort the backend)
    fn on_removed(self: Arc<Self>);
}

pub async fn register_provisional_web_client_session(
    services: &Services,
    protocol: Protocol,
    remote_address: Option<SocketAddr>,
    cancel: &CancellationToken,
) -> Result<Arc<Mutex<WarpgateServerHandle>>, WarpgateError> {
    let server_handle = State::register_node_local_user_session(
        &services.state,
        protocol,
        UserSessionStateInit {
            remote_address,
            handle: Box::new(WebSessionHandle(cancel.clone())),
        },
    )
    .await?;
    server_handle.lock().await.mark_provisional();
    Ok(server_handle)
}

/// `connect` connects to target and relays until the backend is done
pub async fn run_web_client_lifecycle<S, M, O, E, Fut>(
    session: &Arc<S>,
    registry: ClientManager<S>,
    services: &Services,
    authorization: TargetAuthorization<O>,
    remote_address: Option<SocketAddr>,
    connect: impl FnOnce(AdmittedTarget<O>) -> Fut,
) where
    S: ManagedSession + Deref<Target = WebSession<M>>,
    M: Sheddable + From<SessionPhase>,
    O: Send + Sync,
    E: Display + UserFacingReason,
    Fut: Future<Output = Result<(), E>>,
{
    let _cancel_on_exit = session.cancellation().clone().drop_guard();
    let cancel = session.cancellation();
    // Cancellation drops the gate future, which withdraws the approval request.
    let admission = tokio::select! {
        () = cancel.cancelled() => None,
        admission = admit(session, services, authorization, remote_address) => Some(admission),
    };
    let (reason, message) = match admission {
        Some(Ok(Admission::Admitted(admitted))) if !cancel.is_cancelled() => {
            match connect(admitted).await {
                Err(error) if !cancel.is_cancelled() => {
                    (CloseReason::Error, Some(error.user_facing_reason()))
                }
                // The backend ended because we told it to.
                _ => (CloseReason::Disconnected, None),
            }
        }
        Some(Ok(Admission::Admitted(_))) | None => (CloseReason::Disconnected, None),
        Some(Ok(Admission::Refused)) => (CloseReason::ApprovalRejected, None),
        Some(Ok(Admission::Expired)) => (CloseReason::ApprovalTimedOut, None),
        Some(Err(error)) => {
            warn!(session=%session.id(), %error, "Failed to admit the web client session");
            (CloseReason::Error, Some(error.user_facing_reason()))
        }
    };
    session.end(reason, message).await;
    registry.remove_session(session.id()).await;
}

async fn admit<M, O>(
    session: &WebSession<M>,
    services: &Services,
    authorization: TargetAuthorization<O>,
    remote_address: Option<SocketAddr>,
) -> Result<Admission<O>, WarpgateError>
where
    M: Sheddable + From<SessionPhase>,
    O: Send + Sync,
{
    admit_target_session(
        services,
        session.server_handle(),
        authorization,
        GatedConnection {
            remote_ip: remote_address.map(|address| address.ip()),
            credentials: RememberApprovalBy::Nothing,
        },
        || async {
            session.set_phase(LiveSessionPhase::AwaitingApproval).await;
            Ok(())
        },
    )
    .await
}

/// In-memory registry of live sessions, keyed by id. Each crate wraps this and adds its own
/// protocol-specific `create_session`.
pub struct ClientManager<S> {
    sessions: Arc<Mutex<HashMap<UserSessionId, Arc<S>>>>,
}

impl<S> Default for ClientManager<S> {
    fn default() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

// avoid S: Clone
impl<S> Clone for ClientManager<S> {
    fn clone(&self) -> Self {
        Self {
            sessions: self.sessions.clone(),
        }
    }
}

impl<S: ManagedSession> ClientManager<S> {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn lookup_user_session(
        &self,
        id: UserSessionId,
        user: &FullUserAuthorization,
    ) -> Option<Arc<S>> {
        self.sessions
            .lock()
            .await
            .get(&id)
            .filter(|session| session.user_id() == user.user_id())
            .cloned()
    }

    /// All live sessions
    pub async fn all_sessions(&self) -> Vec<Arc<S>> {
        self.sessions.lock().await.values().cloned().collect()
    }

    /// All live sessions of a user
    pub async fn user_sessions(&self, user: &FullUserAuthorization) -> Vec<Arc<S>> {
        self.sessions
            .lock()
            .await
            .values()
            .filter(|session| session.user_id() == user.user_id())
            .cloned()
            .collect()
    }

    pub async fn try_insert(
        &self,
        session: Arc<S>,
        max_per_user: usize,
    ) -> Result<(), WarpgateError> {
        let mut sessions = self.sessions.lock().await;
        let live = sessions
            .values()
            .filter(|s| s.user_id() == session.user_id())
            .count();
        if live >= max_per_user {
            return Err(WarpgateError::SessionLimitReached);
        }
        sessions.insert(session.id(), session);
        Ok(())
    }

    pub async fn remove_session(&self, id: UserSessionId) {
        if let Some(session) = self.sessions.lock().await.remove(&id) {
            session.on_removed();
        }
    }
}

pub async fn run_stream_loop<S, M, Fut>(
    session: &Arc<S>,
    attachment: Attachment,
    registry: ClientManager<S>,
    socket: WebSocketStream,
    encode: impl Fn(&M) -> Message,
    mut decode_and_handle: impl FnMut(String) -> Fut,
) where
    S: ManagedSession + Deref<Target = WebSession<M>>,
    M: Sheddable + From<SessionPhase>,
    Fut: Future<Output = ()> + Send,
{
    let (mut sink, mut stream) = socket.split();

    let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await; // consume the immediate first tick

    let mut superseded = false;
    loop {
        let notified = session.wait_buffer();
        tokio::pin!(notified);
        notified.as_mut().enable();

        // A newer WebSocket took over. Checked before draining: the new socket's replay
        // messages are queued right after it cancels us and must not end up here.
        if attachment.token.is_cancelled() {
            superseded = true;
            break;
        }

        // flush entire outbound buffer before reading inputs
        let mut closed = false;
        let batch = session.drain_buffer().await;
        let had_messages = !batch.is_empty();
        for msg in batch {
            if sink.feed(encode(&msg)).await.is_err() {
                closed = true;
                break;
            }
        }
        if !closed && had_messages && sink.flush().await.is_err() {
            closed = true;
        }
        if closed || session.is_dead() {
            break;
        }

        tokio::select! {
            biased;

            () = attachment.token.cancelled() => {
                superseded = true;
                break;
            }

            () = notified.as_mut() => {}

            maybe_msg = stream.next() => {
                match maybe_msg {
                    Some(Ok(Message::Text(text))) => decode_and_handle(text).await,
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }

            _ = keepalive.tick() => {
                if sink.send(Message::Ping(vec![])).await.is_err() {
                    break;
                }
            }
        }
    }

    if superseded {
        // Tell the browser why, so it doesn't reconnect and take the session back
        // (two tabs would otherwise fight over it forever)
        let _ = sink
            .send(Message::Close(Some((
                CloseCode::from(SUPERSEDED_CLOSE_CODE),
                "superseded".into(),
            ))))
            .await;
    }

    // Only the socket currently attached starts the grace timer: a superseded one closing
    // late must not reap a session that is in use again.
    if session.detach(&attachment).await {
        session.start_disconnect_timer(registry).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct TestMessage(SessionPhase);

    impl From<SessionPhase> for TestMessage {
        fn from(phase: SessionPhase) -> Self {
            Self(phase)
        }
    }

    impl Sheddable for TestMessage {
        fn is_droppable(&self) -> bool {
            false
        }
    }

    fn outbox() -> Outbox<TestMessage> {
        Outbox::new(0, 16)
    }

    #[test]
    fn replay_does_not_repeat_an_undelivered_phase() {
        let mut outbox = outbox();
        outbox.transition(SessionPhase::Connecting);
        outbox.transition(SessionPhase::Connected);

        // the first WebSocket attaches before anything was delivered
        outbox.replay_phase();

        assert_eq!(
            outbox.drain(),
            vec![
                TestMessage(SessionPhase::Connecting),
                TestMessage(SessionPhase::Connected),
            ]
        );
    }

    #[test]
    fn replay_resends_the_phase_after_delivery() {
        let mut outbox = outbox();
        outbox.transition(SessionPhase::Connected);
        outbox.drain();

        // a reconnecting WebSocket needs the current phase again
        outbox.replay_phase();
        outbox.replay_phase();

        assert_eq!(outbox.drain(), vec![TestMessage(SessionPhase::Connected)]);
    }

    #[test]
    fn new_attachment_supersedes_old() {
        let mut slot = AttachmentSlot::default();
        let first = slot.attach();
        let second = slot.attach();
        assert!(first.token.is_cancelled());
        assert!(!second.token.is_cancelled());
        // the superseded socket closing late must not count as the session detaching
        assert!(!slot.detach(&first));
        assert!(slot.detach(&second));
        assert!(!slot.detach(&second));
    }

    #[test]
    fn prepend_goes_ahead_of_buffered_output() {
        let mut ob = outbox();
        ob.enqueue(TestMessage(SessionPhase::Connecting));
        ob.prepend(vec![
            TestMessage(SessionPhase::AwaitingApproval),
            TestMessage(SessionPhase::Connected),
        ]);
        assert_eq!(
            ob.drain(),
            vec![
                TestMessage(SessionPhase::AwaitingApproval),
                TestMessage(SessionPhase::Connected),
                TestMessage(SessionPhase::Connecting),
            ]
        );
    }
}
