use poem_openapi::param::Query;
use poem_openapi::payload::Json;
use poem_openapi::{ApiResponse, Object, OpenApi};
use sea_orm::prelude::Expr;
use sea_orm::sea_query::{Condition, Func, Query as SqlQuery, SimpleExpr};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, FromQueryResult, JoinType,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, RelationTrait, Select,
};
use time::OffsetDateTime;
use uuid::Uuid;
use warpgate_common::{AdminPermission, TargetSessionId, UserSessionId, WarpgateError};
use warpgate_db_entities::Recording::{self, RecordingKind};
use warpgate_db_entities::Target::{self, TargetKind};
use warpgate_db_entities::{LogEntry, TargetSession, UserSession};

use super::AdminContext;
use super::pagination::PaginatedResponse;
use crate::api::common::json_as_text;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 500;

/// Log messages of the SSH command audit, searched by the recordings list.
const COMMAND_LOG_MESSAGES: [&str; 2] = ["Shell command", "Exec command"];

pub struct Api;

/// A recording with the session context a list needs to show it.
#[derive(Object)]
pub struct RecordingListItem {
    #[oai(flatten)]
    pub recording: Recording::Model,
    pub user_session_id: UserSessionId,
    pub username: Option<String>,
    pub target_id: Uuid,
    /// The target's current name, else its name when the session started
    pub target_name: Option<String>,
    pub target_kind: Option<TargetKind>,
    /// Start of the target session the recording belongs to
    pub session_started: OffsetDateTime,
    pub session_ended: Option<OffsetDateTime>,
    /// Storage size; absent when unknown (e.g. completed recordings on S3)
    pub size_bytes: Option<u64>,
}

#[derive(ApiResponse)]
enum GetRecordingsResponse {
    #[oai(status = 200)]
    Ok(Json<PaginatedResponse<RecordingListItem>>),
}

#[OpenApi]
impl Api {
    /// Recordings, newest first. `search` matches the username, the target
    /// name and shell commands detected in the recorded session.
    #[oai(path = "/recordings", method = "get", operation_id = "get_recordings")]
    async fn api_get_recordings(
        &self,
        admin: AdminContext,
        offset: Query<Option<u64>>,
        limit: Query<Option<u64>>,
        search: Query<Option<String>>,
        kind: Query<Option<RecordingKind>>,
    ) -> poem::Result<GetRecordingsResponse> {
        admin.require(AdminPermission::RecordingsView)?;

        let services = admin.services();
        let offset = offset.unwrap_or(0);
        let limit = limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        let (rows, total) = list_recordings(
            &services.db,
            offset,
            limit,
            search.as_deref(),
            kind.0.as_ref(),
        )
        .await?;

        let recordings = rows
            .iter()
            .map(|row| row.recording.clone())
            .collect::<Vec<_>>();
        let sizes = services.recordings.sizes(&recordings).await;
        let items = rows
            .into_iter()
            .zip(sizes)
            .map(|(row, size_bytes)| RecordingListItem { size_bytes, ..row })
            .collect();

        Ok(GetRecordingsResponse::Ok(Json(
            PaginatedResponse::from_parts(items, offset, total),
        )))
    }
}

/// One joined row of [`list_recordings`].
#[derive(FromQueryResult)]
struct RecordingRow {
    id: Uuid,
    name: String,
    started: OffsetDateTime,
    ended: Option<OffsetDateTime>,
    session_id: TargetSessionId,
    kind: RecordingKind,
    metadata: String,
    generation: i32,
    user_session_id: UserSessionId,
    username: Option<String>,
    target_id: Uuid,
    target_snapshot: String,
    current_target_name: Option<String>,
    current_target_kind: Option<TargetKind>,
    session_started: OffsetDateTime,
    session_ended: Option<OffsetDateTime>,
}

impl From<RecordingRow> for RecordingListItem {
    fn from(row: RecordingRow) -> Self {
        // A deleted target is described by the session's snapshot of it
        let snapshot = if row.current_target_name.is_some() && row.current_target_kind.is_some() {
            None
        } else {
            serde_json::from_str::<warpgate_common::Target>(&row.target_snapshot).ok()
        };
        Self {
            recording: Recording::Model {
                id: row.id,
                name: row.name,
                started: row.started,
                ended: row.ended,
                session_id: row.session_id,
                kind: row.kind,
                metadata: row.metadata,
                generation: row.generation,
            },
            user_session_id: row.user_session_id,
            username: row.username,
            target_id: row.target_id,
            target_name: row
                .current_target_name
                .or_else(|| snapshot.as_ref().map(|t| t.name.clone())),
            target_kind: row
                .current_target_kind
                .or_else(|| snapshot.as_ref().map(|t| (&t.options).into())),
            session_started: row.session_started,
            session_ended: row.session_ended,
            size_bytes: None,
        }
    }
}

/// Recordings joined with their target session, user session and target, all
/// filters applied, in no particular order and selecting only the recording.
fn filtered_recordings(
    backend: DbBackend,
    search: Option<&str>,
    kind: Option<&RecordingKind>,
) -> Select<Recording::Entity> {
    // No foreign key: the target may have been deleted since
    let target = TargetSession::Entity::belongs_to(Target::Entity)
        .from(TargetSession::Column::TargetId)
        .to(Target::Column::Id)
        .into();

    let mut q = Recording::Entity::find()
        .join(
            JoinType::InnerJoin,
            Recording::Relation::TargetSession.def(),
        )
        .join(
            JoinType::LeftJoin,
            TargetSession::Relation::UserSession.def(),
        )
        .join(JoinType::LeftJoin, target);

    if let Some(kind) = kind {
        q = q.filter(Recording::Column::Kind.eq(kind.clone()));
    }

    if let Some(search) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pattern = format!("%{}%", search.to_lowercase());
        let matches = |expr: SimpleExpr| Expr::expr(Func::lower(expr)).like(pattern.clone());

        // Indexed on log.session_id, so this is a lookup per candidate row
        let detected_command = SqlQuery::select()
            .expr(Expr::val(1))
            .from(LogEntry::Entity)
            .and_where(
                Expr::col((LogEntry::Entity, LogEntry::Column::SessionId))
                    .equals((TargetSession::Entity, TargetSession::Column::UserSessionId)),
            )
            .and_where(
                Expr::col((LogEntry::Entity, LogEntry::Column::Text)).is_in(COMMAND_LOG_MESSAGES),
            )
            .and_where(matches(json_as_text(backend, LogEntry::Column::Values)))
            .to_owned();

        q = q.filter(
            Condition::any()
                .add(matches(
                    Expr::col((UserSession::Entity, UserSession::Column::Username)).into(),
                ))
                .add(matches(
                    Expr::col((Target::Entity, Target::Column::Name)).into(),
                ))
                .add(
                    Condition::all()
                        .add(Expr::col((Target::Entity, Target::Column::Id)).is_null())
                        .add(matches(
                            Expr::col((
                                TargetSession::Entity,
                                TargetSession::Column::TargetSnapshot,
                            ))
                            .into(),
                        )),
                )
                .add(Expr::exists(detected_command)),
        );
    }
    q
}

/// A page of recordings (newest first) and the total matching count.
async fn list_recordings<C: ConnectionTrait>(
    db: &C,
    offset: u64,
    limit: u64,
    search: Option<&str>,
    kind: Option<&RecordingKind>,
) -> Result<(Vec<RecordingListItem>, u64), WarpgateError> {
    let q = filtered_recordings(db.get_database_backend(), search, kind);
    let total = q.clone().count(db).await?;

    let rows = q
        .select_only()
        .columns([
            Recording::Column::Id,
            Recording::Column::Name,
            Recording::Column::Started,
            Recording::Column::Ended,
            Recording::Column::SessionId,
            Recording::Column::Kind,
            Recording::Column::Metadata,
            Recording::Column::Generation,
        ])
        .column_as(TargetSession::Column::UserSessionId, "user_session_id")
        .column_as(UserSession::Column::Username, "username")
        .column_as(TargetSession::Column::TargetId, "target_id")
        .column_as(TargetSession::Column::TargetSnapshot, "target_snapshot")
        .column_as(Target::Column::Name, "current_target_name")
        .column_as(Target::Column::Kind, "current_target_kind")
        .column_as(TargetSession::Column::Started, "session_started")
        .column_as(TargetSession::Column::Ended, "session_ended")
        // id as a tiebreaker keeps pages stable
        .order_by_desc(Recording::Column::Started)
        .order_by_desc(Recording::Column::Id)
        .offset(offset)
        .limit(limit)
        .into_model::<RecordingRow>()
        .all(db)
        .await?;

    Ok((rows.into_iter().map(Into::into).collect(), total))
}

#[cfg(test)]
mod tests {
    use sea_orm::ActiveValue::Set;
    use sea_orm::{ActiveModelTrait, Database, DatabaseConnection};
    use warpgate_db_entities::Parameters::{ConfigMigrationValues, set_config_migration_values};
    use warpgate_db_migrations::migrate_database;

    use super::*;

    async fn db() -> DatabaseConnection {
        set_config_migration_values(ConfigMigrationValues::default());
        let db = Database::connect("sqlite::memory:").await.unwrap();
        migrate_database(&db).await.unwrap();
        db
    }

    fn at(minutes: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000 + minutes * 60).unwrap()
    }

    async fn target(db: &DatabaseConnection, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        Target::ActiveModel {
            id: Set(id),
            name: Set(name.into()),
            description: Set(String::new()),
            kind: Set(TargetKind::Ssh),
            options: Set(serde_json::json!({})),
            rate_limit_bytes_per_second: Set(None),
            group_id: Set(None),
            ticket_max_duration_seconds: Set(None),
            ticket_requests_disabled: Set(false),
            ticket_require_approval: Set(false),
            ticket_max_uses: Set(None),
            require_approval: Set(false),
        }
        .insert(db)
        .await
        .unwrap();
        id
    }

    /// A user session with one target session and its recording, started at
    /// `minute`. Returns (user session, recording) ids.
    async fn recording(
        db: &DatabaseConnection,
        username: &str,
        target_id: Uuid,
        snapshot: &str,
        kind: RecordingKind,
        minute: i64,
    ) -> (UserSessionId, Uuid) {
        let user_session_id = UserSessionId(Uuid::new_v4());
        UserSession::ActiveModel {
            id: Set(user_session_id),
            username: Set(Some(username.into())),
            user_id: Set(Some(Uuid::new_v4())),
            remote_address: Set("127.0.0.1:22".into()),
            started: Set(at(minute)),
            ended: Set(None),
            protocol: Set("SSH".into()),
            node_id: Set(None),
            auth_state_node_id: Set(None),
        }
        .insert(db)
        .await
        .unwrap();
        let target_session_id = TargetSessionId(Uuid::new_v4());
        TargetSession::ActiveModel {
            id: Set(target_session_id),
            user_session_id: Set(user_session_id),
            target_snapshot: Set(snapshot.into()),
            target_id: Set(target_id),
            started: Set(at(minute)),
            ended: Set(Some(at(minute + 5))),
            ticket_id: Set(None),
            node_id: Set(None),
        }
        .insert(db)
        .await
        .unwrap();
        let id = Uuid::new_v4();
        Recording::ActiveModel {
            id: Set(id),
            name: Set("shell".into()),
            started: Set(at(minute)),
            ended: Set(Some(at(minute + 5))),
            session_id: Set(target_session_id),
            kind: Set(kind),
            metadata: Set("{}".into()),
            generation: Set(3),
        }
        .insert(db)
        .await
        .unwrap();
        (user_session_id, id)
    }

    async fn log_command(db: &DatabaseConnection, session: UserSessionId, text: &str, cmd: &str) {
        LogEntry::ActiveModel {
            id: Set(Uuid::new_v4()),
            text: Set(text.into()),
            target: Set("warpgate_protocol_ssh".into()),
            values: Set(serde_json::json!({ "command": cmd })),
            timestamp: Set(at(0)),
            session_id: Set(Some(session.0)),
            username: Set(None),
            related_users: Set(None),
            related_access_roles: Set(None),
            related_admin_roles: Set(None),
            level: Set(None),
        }
        .insert(db)
        .await
        .unwrap();
    }

    async fn ids(db: &DatabaseConnection, search: Option<&str>) -> (Vec<Uuid>, u64) {
        let (items, total) = list_recordings(db, 0, 100, search, None).await.unwrap();
        (items.into_iter().map(|i| i.recording.id).collect(), total)
    }

    #[tokio::test]
    async fn pages_newest_first_with_session_context() {
        let db = db().await;
        let web = target(&db, "prod-web").await;
        let mut expected = vec![];
        for minute in 0..5 {
            let (session, id) =
                recording(&db, "alice", web, "{}", RecordingKind::Terminal, minute).await;
            expected.push((session, id));
        }
        expected.reverse();

        let (page, total) = list_recordings(&db, 0, 2, None, None).await.unwrap();
        assert_eq!(total, 5);
        assert_eq!(
            page.iter().map(|i| i.recording.id).collect::<Vec<_>>(),
            [expected[0].1, expected[1].1]
        );
        let first = &page[0];
        assert_eq!(first.user_session_id, expected[0].0);
        assert_eq!(first.username.as_deref(), Some("alice"));
        assert_eq!(first.target_id, web);
        assert_eq!(first.target_name.as_deref(), Some("prod-web"));
        assert_eq!(first.target_kind, Some(TargetKind::Ssh));
        assert_eq!(first.session_started, at(4));
        assert_eq!(first.session_ended, Some(at(9)));

        let (page, total) = list_recordings(&db, 4, 2, None, None).await.unwrap();
        assert_eq!(total, 5);
        assert_eq!(
            page.iter().map(|i| i.recording.id).collect::<Vec<_>>(),
            [expected[4].1]
        );
    }

    #[tokio::test]
    async fn search_matches_user_target_and_detected_commands() {
        let db = db().await;
        let web = target(&db, "prod-web").await;
        let pg = target(&db, "billing-db").await;
        let (_, by_alice) = recording(&db, "alice", web, "{}", RecordingKind::Terminal, 1).await;
        let (bob_session, by_bob) =
            recording(&db, "Bob", pg, "{}", RecordingKind::Traffic, 2).await;
        let (carol_session, by_carol) =
            recording(&db, "carol", web, "{}", RecordingKind::Terminal, 3).await;
        log_command(
            &db,
            carol_session,
            "Shell command",
            "sudo systemctl restart nginx",
        )
        .await;
        // Not a detected command, so not searched
        log_command(&db, bob_session, "Channel closed", "systemctl").await;

        assert_eq!(ids(&db, Some("BOB")).await, (vec![by_bob], 1));
        assert_eq!(ids(&db, Some("billing")).await, (vec![by_bob], 1));
        assert_eq!(
            ids(&db, Some("prod-web")).await,
            (vec![by_carol, by_alice], 2)
        );
        assert_eq!(ids(&db, Some("systemctl")).await, (vec![by_carol], 1));
        assert_eq!(ids(&db, Some("nothing-like-this")).await, (vec![], 0));
        assert_eq!(ids(&db, Some("  ")).await.1, 3);

        let (items, total) = list_recordings(&db, 0, 100, None, Some(&RecordingKind::Traffic))
            .await
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(items[0].recording.id, by_bob);
        let (items, total) =
            list_recordings(&db, 0, 1, Some("prod-web"), Some(&RecordingKind::Terminal))
                .await
                .unwrap();
        assert_eq!((items.len(), total), (1, 2));
    }

    #[tokio::test]
    async fn a_deleted_target_is_described_and_searched_by_its_snapshot() {
        let db = db().await;
        // The shape `TargetSession` stores: a serialized `warpgate_common::Target`
        let snapshot = serde_json::json!({
            "id": Uuid::new_v4(),
            "name": "old-box",
            "description": "",
            "ssh": { "host": "10.0.0.1" },
            "ticket_requests_disabled": false,
            "ticket_require_approval": false,
            "require_approval": false,
        })
        .to_string();
        assert!(serde_json::from_str::<warpgate_common::Target>(&snapshot).is_ok());
        let (_, id) = recording(
            &db,
            "alice",
            Uuid::new_v4(),
            &snapshot,
            RecordingKind::Terminal,
            1,
        )
        .await;
        recording(
            &db,
            "alice",
            Uuid::new_v4(),
            "{}",
            RecordingKind::Terminal,
            2,
        )
        .await;

        let (items, _) = list_recordings(&db, 0, 100, Some("old-box"), None)
            .await
            .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].recording.id, id);
        assert_eq!(items[0].target_name.as_deref(), Some("old-box"));
        assert_eq!(items[0].target_kind, Some(TargetKind::Ssh));

        // Unparseable snapshot: nothing to describe the target with
        let (items, _) = list_recordings(&db, 0, 1, None, None).await.unwrap();
        assert_eq!(items[0].target_name, None);
        assert_eq!(items[0].target_kind, None);
    }
}
