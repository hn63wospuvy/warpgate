use std::sync::Arc;

use poem::http::StatusCode;
use poem::web::websocket::{Message, WebSocket};
use poem::web::{Data, Path};
use poem::{IntoResponse, handler};
use uuid::Uuid;
use warpgate_common::UserSessionId;
use warpgate_common_http::SessionKeepalive;
use warpgate_common_http::auth::AuthenticatedRequestContext;
use warpgate_web_clients_common::{ClientManager, run_stream_loop};

use crate::manager::WebSshClientManager;
use crate::protocol::{ClientMessage, ServerMessage, TmuxStatus};
use crate::session::WebSshSession;
use crate::tmux;

#[handler]
pub async fn ws_handler(
    Path(session_id): Path<Uuid>,
    ctx: Data<&AuthenticatedRequestContext>,
    manager: Data<&Arc<WebSshClientManager>>,
    session_keepalive: Option<Data<&SessionKeepalive>>,
    ws: WebSocket,
) -> poem::Result<impl IntoResponse> {
    let session = match ctx.auth.as_full_user() {
        Some(user) => {
            manager
                .lookup_user_session(UserSessionId(session_id), &user)
                .await
        }
        None => None,
    };
    let Some(session) = session else {
        return Err(poem::Error::from_string(
            "Session not found",
            StatusCode::NOT_FOUND,
        ));
    };

    session.cancel_disconnect_timer().await;

    let registry = ClientManager::clone(&manager);
    let manager = Arc::clone(&manager);
    let session_keepalive = session_keepalive.map(|x| x.guard());

    Ok(ws.on_upgrade(move |socket| async move {
        // Take the session over from any previous socket before queuing replays for this one
        let attachment = session.attach().await;
        session.replay_channels().await;
        session.replay_phase().await;
        if session.workspace().is_some() {
            session
                .push(ServerMessage::Access {
                    view_only: session.view_only(),
                })
                .await;
        }

        let input_session = session.clone();
        let input_manager = manager.clone();
        run_stream_loop(
            &session,
            attachment,
            registry,
            socket,
            |msg| Message::Text(serde_json::to_string(msg).unwrap_or_default()),
            move |text| {
                let session = input_session.clone();
                let manager = input_manager.clone();
                async move {
                    if let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) {
                        handle_client_message(&session, &manager, client_msg).await;
                    }
                }
            },
        )
        .await;

        // reject any pending host key prompt on disconnect
        if let Some(pending) = session.take_pending_host_key().await {
            let _ = pending.reply.send(false);
        }

        drop(session_keepalive);
    }))
}

async fn handle_client_message(
    session: &Arc<WebSshSession>,
    manager: &WebSshClientManager,
    msg: ClientMessage,
) {
    match msg {
        ClientMessage::OpenChannel { cols, rows, tmux } => {
            let cols = cols.unwrap_or(80);
            let rows = rows.unwrap_or(24);
            let workspace = session.workspace().map(|w| w.id);
            let tmux_session = match (tmux.as_deref(), workspace) {
                // a viewer only watches the shells others open
                _ if session.view_only() && tmux.as_deref().is_none_or(|t| t == "new") => {
                    return;
                }
                (None, _) => None,
                (Some("new"), Some(workspace)) => Some(tmux::new_session_name(workspace)),
                // only the workspace's shells, and only one tab per shell
                (Some(name), Some(workspace))
                    if tmux::is_valid_session_name(name, workspace)
                        && !session.has_tmux_session(name) =>
                {
                    Some(name.to_owned())
                }
                (Some(_), _) => return,
            };
            let created = tmux.as_deref() == Some("new");
            if let Some(channel_id) = session
                .open_shell_channel(cols, rows, tmux_session, created)
                .await
            {
                let tmux_session = session.tmux_session_of(channel_id);
                session
                    .push(ServerMessage::ChannelOpened {
                        channel_id,
                        tmux_session: tmux_session.clone(),
                    })
                    .await;
                if created && tmux_session.is_some() {
                    manager.notify_shells_changed(session.id()).await;
                }
            }
        }
        ClientMessage::Input { channel_id, data } => {
            session.send_input(channel_id, data).await;
        }
        ClientMessage::Resize {
            channel_id,
            cols,
            rows,
        } => {
            session.resize_channel(channel_id, cols, rows).await;
        }
        ClientMessage::CloseChannel { channel_id } => {
            // Closing the tab of a shared shell ends the shell (for everyone), unless the
            // user can only watch
            match session.tmux_session_of(channel_id) {
                Some(name) if !session.view_only() => {
                    let session = session.clone();
                    tokio::spawn(async move {
                        session.kill_tmux_sessions(vec![name]).await;
                        session.close_channel(channel_id);
                    });
                }
                _ => session.close_channel(channel_id),
            }
        }
        ClientMessage::ProbeTmux => {
            let session = session.clone();
            tokio::spawn(async move {
                let result = session.probe_tmux().await;
                let status = tmux_status(&session, result, false);
                session.push(ServerMessage::TmuxStatus(status)).await;
            });
        }
        ClientMessage::InstallTmux if !session.view_only() => {
            let session = session.clone();
            tokio::spawn(async move {
                let result = session.install_tmux().await;
                let status = tmux_status(&session, result, true);
                session.push(ServerMessage::TmuxStatus(status)).await;
            });
        }
        ClientMessage::InstallTmux => {}
        ClientMessage::AcceptHostKey => {
            if let Some(pending) = session.take_pending_host_key().await {
                let _ = pending.reply.send(true);
            }
        }
        ClientMessage::RejectHostKey => {
            if let Some(pending) = session.take_pending_host_key().await {
                let _ = pending.reply.send(false);
            }
        }
    }
}

fn tmux_status(
    session: &WebSshSession,
    result: Result<tmux::Probe, crate::session::ExecError>,
    install: bool,
) -> TmuxStatus {
    match result {
        Ok(probe) => TmuxStatus {
            available: probe.tmux.is_some(),
            installable: probe.tmux.is_none() && probe.installable(),
            version: probe.version.clone(),
            sessions: probe
                .sessions
                .into_iter()
                .filter(|s| !session.has_tmux_session(&s.name))
                .collect(),
            error: None,
            installed: install,
        },
        Err(error) => TmuxStatus {
            available: false,
            version: None,
            installable: false,
            sessions: vec![],
            error: Some(error.to_string()),
            installed: false,
        },
    }
}
