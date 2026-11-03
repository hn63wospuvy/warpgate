//! The upstream connection of a web database session: one sqlx connection (not a
//! pool) per session, opened with the target's credentials and TLS settings.

use std::sync::LazyLock;
use std::time::Duration;

use futures::TryStreamExt;
use futures::future::BoxFuture;
use sqlx::mysql::{MySqlConnectOptions, MySqlRow, MySqlSslMode};
use sqlx::postgres::{PgConnectOptions, PgRow, PgSslMode, PgValueFormat};
use sqlx::{
    Column, ConnectOptions, Connection, Decode, Either, Executor, MySql, MySqlConnection,
    PgConnection, Row, TypeInfo, ValueRef,
};
use tracing::{debug, warn};
use warpgate_common::{
    DatabaseTargetAuth, Protocol, SecretResolver, TargetMySqlOptions, TargetOptions,
    TargetPostgresOptions, Tls, WarpgateError,
};
use warpgate_tls::TlsMode;

use crate::classify::Dialect;
use crate::error::WebDbError;
use crate::types::{
    DbCell, DbColumn, DbColumnKey, DbKind, DbResultColumn, DbSchemaColumn, DbTable, DbTableKind,
    DbTableStructure,
};

/// Server-side statement timeout requested at connect (best effort)
pub const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);

/// How long draining the rest of a truncated result may take before the
/// connection is dropped instead
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Longest text returned for one cell, in bytes; longer values are cut and end
/// with [`ELLIPSIS`]. Binary values show the hex of their first
/// `MAX_CELL_BYTES / 2` bytes.
pub const MAX_CELL_BYTES: usize = 64 * 1024;

/// Approximate cap on the JSON size of a result's rows; rows past it are left
/// out as if `max_rows` had been reached
pub const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;

pub const ELLIPSIS: char = '…';

/// Most columns returned by a schema overview
pub const MAX_SCHEMA_COLUMNS: usize = 20_000;

/// Postgres: "cannot execute … in a read-only transaction"; MySQL 1792
/// (`ER_CANT_EXECUTE_IN_READ_ONLY_TRANSACTION`) has the same SQLSTATE
const SQLSTATE_READ_ONLY_TRANSACTION: &str = "25006";

/// Postgres: "current transaction is aborted"
const SQLSTATE_IN_FAILED_TRANSACTION: &str = "25P02";

/// A MySQL or Postgres target's options
#[derive(Debug, Clone)]
pub enum DbTarget {
    MySql(TargetMySqlOptions),
    Postgres(TargetPostgresOptions),
}

impl DbTarget {
    pub fn from_options(options: &TargetOptions) -> Option<Self> {
        match options {
            TargetOptions::MySql(o) => Some(Self::MySql(o.clone())),
            TargetOptions::Postgres(o) => Some(Self::Postgres(o.clone())),
            _ => None,
        }
    }

    pub const fn kind(&self) -> DbKind {
        match self {
            Self::MySql(_) => DbKind::MySql,
            Self::Postgres(_) => DbKind::Postgres,
        }
    }

    pub const fn protocol(&self) -> Protocol {
        match self {
            Self::MySql(_) => Protocol::MySql,
            Self::Postgres(_) => Protocol::Postgres,
        }
    }

    pub const fn dialect(&self) -> Dialect {
        match self {
            Self::MySql(_) => Dialect::MySql,
            Self::Postgres(_) => Dialect::Postgres,
        }
    }

    pub const fn production(&self) -> bool {
        match self {
            Self::MySql(o) => o.production,
            Self::Postgres(o) => o.production,
        }
    }

    pub fn default_database(&self) -> Option<String> {
        match self {
            Self::MySql(o) => o.default_database_name.clone(),
            Self::Postgres(o) => o.default_database_name.clone(),
        }
        .filter(|db| !db.is_empty())
    }
}

/// The current database / schema and server version
#[derive(Debug, Clone, Default)]
pub struct ConnectionInfo {
    pub database: String,
    pub schema: Option<String>,
    pub server_version: Option<String>,
}

/// What a statement produced
pub struct StatementOutput {
    pub columns: Option<Vec<DbResultColumn>>,
    pub rows: Vec<Vec<DbCell>>,
    /// Rows were left out (`max_rows` or [`MAX_RESULT_BYTES`])
    pub truncated: bool,
    /// Some values were cut at [`MAX_CELL_BYTES`]
    pub cells_truncated: bool,
    pub rows_affected: u64,
    /// The connection can no longer be trusted to be idle (a truncated result
    /// could not be drained in time, or session settings could not be restored)
    pub connection_dirty: bool,
    /// Ran in a read-only transaction ([`DbConnection::run_read_only`])
    pub read_only_enforced: bool,
}

/// Outcome of [`DbConnection::run_read_only`]
pub enum ReadOnlyRun {
    Done(StatementOutput),
    /// The database refused the statement because it writes; nothing was changed
    WouldWrite,
}

fn sql_state(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(e) => e.code().map(|c| c.into_owned()),
        _ => None,
    }
}

pub enum DbConnection {
    Postgres(PgConnection),
    MySql(MySqlConnection),
}

/// TLS handling derived from the target's `tls` settings.
///
/// The password only goes over plaintext when the target says TLS is
/// `Disabled`. `Preferred` doesn't fall back: sqlx lets the server pick the
/// auth method, so a TLS-stripping middlebox could ask for the password in the
/// clear (the protocol clients refuse that per auth method instead).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TlsPlan {
    Plain,
    /// TLS, any certificate
    RequireUnverified,
    /// TLS with CA + hostname verification
    Verified,
}

impl TlsPlan {
    const fn new(tls: &Tls) -> Self {
        match (tls.mode, tls.verify) {
            (TlsMode::Disabled, _) => Self::Plain,
            (TlsMode::Preferred | TlsMode::Required, false) => Self::RequireUnverified,
            (TlsMode::Preferred | TlsMode::Required, true) => Self::Verified,
        }
    }

    const fn pg_mode(self) -> PgSslMode {
        match self {
            Self::Plain => PgSslMode::Disable,
            Self::RequireUnverified => PgSslMode::Require,
            Self::Verified => PgSslMode::VerifyFull,
        }
    }

    const fn mysql_mode(self) -> MySqlSslMode {
        match self {
            Self::Plain => MySqlSslMode::Disabled,
            Self::RequireUnverified => MySqlSslMode::Required,
            Self::Verified => MySqlSslMode::VerifyIdentity,
        }
    }
}

/// Explains a refused TLS handshake when the target only prefers TLS
fn tls_error(error: sqlx::Error, tls: &Tls) -> WebDbError {
    if tls.mode == TlsMode::Preferred && tls_unsupported(&error) {
        warn!("TLS not supported by target");
        return WebDbError::PlaintextRefused;
    }
    error.into()
}

/// The system trust store as PEM, so sqlx verifies against the same roots as
/// Warpgate's own upstream TLS (sqlx itself only ships webpki roots).
static NATIVE_ROOTS_PEM: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let result = rustls_native_certs::load_native_certs();
    let mut pem = String::new();
    for cert in result.certs {
        // sqlx fails the handshake on a root it can't add, so skip those here
        if rustls::RootCertStore::empty().add(cert.clone()).is_err() {
            continue;
        }
        pem.push_str("-----BEGIN CERTIFICATE-----\n");
        let encoded = data_encoding::BASE64.encode(cert.as_ref());
        let mut rest = encoded.as_str();
        while !rest.is_empty() {
            let (line, tail) = rest.split_at(rest.len().min(64));
            pem.push_str(line);
            pem.push('\n');
            rest = tail;
        }
        pem.push_str("-----END CERTIFICATE-----\n");
    }
    pem.into_bytes()
});

fn tls_unsupported(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Tls(e) if e.to_string().contains("does not support TLS"))
}

/// Database errors are the user's; anything else means the link is gone or
/// in an unknown state.
pub const fn is_connection_error(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::Io(_)
            | sqlx::Error::Tls(_)
            | sqlx::Error::Protocol(_)
            | sqlx::Error::WorkerCrashed
            | sqlx::Error::PoolTimedOut
            | sqlx::Error::PoolClosed
    )
}

/// User-facing text of a sqlx error
pub fn describe_sql_error(error: &sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(e) => match e.code() {
            Some(code) => format!("{} ({code})", e.message()),
            None => e.message().to_owned(),
        },
        other => other.to_string(),
    }
}

async fn effective_password(
    auth: &DatabaseTargetAuth,
    host: &str,
    port: u16,
    username: &str,
    secrets: &dyn SecretResolver,
) -> Result<String, WarpgateError> {
    // An IAM role yields a short-lived token in place of a stored password
    Ok(match auth {
        DatabaseTargetAuth::Password(auth) => auth
            .password
            .resolve(secrets)
            .await?
            .expose_secret()
            .clone(),
        DatabaseTargetAuth::IamRole(_) => {
            warpgate_aws::generate_rds_auth_token(host, port, username)
                .await
                .map_err(WarpgateError::Aws)?
        }
    })
}

/// `\x…` hex of (at most the first `MAX_CELL_BYTES / 2` bytes of) a binary value
fn hex_cell(bytes: &[u8], cut: &mut bool) -> DbCell {
    let limit = MAX_CELL_BYTES / 2;
    let shown = bytes.get(..limit).unwrap_or(bytes);
    let mut text = format!("\\x{}", data_encoding::HEXLOWER.encode(shown));
    if shown.len() < bytes.len() {
        text.push(ELLIPSIS);
        *cut = true;
    }
    DbCell(Some(text))
}

/// Text cut to at most [`MAX_CELL_BYTES`] (on a char boundary)
fn text_cell(text: &str, cut: &mut bool) -> DbCell {
    if text.len() <= MAX_CELL_BYTES {
        return DbCell(Some(text.to_owned()));
    }
    let mut end = MAX_CELL_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    *cut = true;
    let mut cell = text.get(..end).unwrap_or_default().to_owned();
    cell.push(ELLIPSIS);
    DbCell(Some(cell))
}

/// Upper bound of a row's size as JSON (`["…",null],`)
fn json_row_size(row: &[DbCell]) -> usize {
    3 + row
        .iter()
        .map(|cell| match &cell.0 {
            None => 5,
            Some(text) => {
                3 + text.len()
                    + text
                        .bytes()
                        .map(|b| match b {
                            b'"' | b'\\' => 1,
                            0..0x20 => 5,
                            _ => 0,
                        })
                        .sum::<usize>()
            }
        })
        .sum::<usize>()
}

// The public operations are boxed so that the futures' `Send`-ness is settled
// here: sqlx's executor impls are per-lifetime, and leaving the check to an
// outer higher-ranked context (poem-openapi handlers) fails with
// "implementation of `Executor` is not general enough".
impl DbConnection {
    pub fn connect<'a>(
        target: &'a DbTarget,
        database: Option<&'a str>,
        secrets: &'a dyn SecretResolver,
    ) -> BoxFuture<'a, Result<Self, WebDbError>> {
        Box::pin(Self::connect_impl(target, database, secrets))
    }

    pub fn close(self) -> BoxFuture<'static, ()> {
        Box::pin(self.close_impl())
    }

    pub fn info(&mut self) -> BoxFuture<'_, Result<ConnectionInfo, sqlx::Error>> {
        Box::pin(self.info_impl())
    }

    pub fn list_tables(&mut self) -> BoxFuture<'_, Result<Vec<DbTable>, sqlx::Error>> {
        Box::pin(self.list_tables_impl())
    }

    /// The databases the user may connect to (Postgres) or see (MySQL)
    pub fn list_databases(&mut self) -> BoxFuture<'_, Result<Vec<String>, sqlx::Error>> {
        Box::pin(self.list_databases_impl())
    }

    /// Every column of every table / view (as listed by [`Self::list_tables`]),
    /// in table and column order, capped at [`MAX_SCHEMA_COLUMNS`]
    pub fn schema_overview(&mut self) -> BoxFuture<'_, Result<Vec<DbSchemaColumn>, sqlx::Error>> {
        Box::pin(self.schema_overview_impl())
    }

    /// `None` if there is no such table
    pub fn table_structure<'a>(
        &'a mut self,
        name: &'a str,
        schema: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<DbTableStructure>, sqlx::Error>> {
        Box::pin(self.table_structure_impl(name, schema))
    }

    /// Runs one statement through the simple / text protocol, so every value
    /// arrives as text regardless of its type. With `describe_if_empty`, a
    /// result without rows still reports its columns.
    pub fn run<'a>(
        &'a mut self,
        sql: &'a str,
        max_rows: usize,
        describe_if_empty: bool,
    ) -> BoxFuture<'a, Result<StatementOutput, sqlx::Error>> {
        Box::pin(self.run_impl(sql, max_rows, describe_if_empty))
    }

    /// Like [`Self::run`] (with `describe_if_empty`), for a statement classified
    /// read-only, in a read-only transaction: if it writes after all (a
    /// user-defined function, a trigger, a view over `nextval`), the database
    /// refuses and nothing changes.
    ///
    /// Rather than `BEGIN READ ONLY … ROLLBACK`, this makes the session's
    /// *default* transaction access mode read-only for the duration of the
    /// statement (`default_transaction_read_only` / `SET SESSION TRANSACTION
    /// READ ONLY`), so the statement's own implicit transaction is read-only.
    /// That never touches a transaction the user opened themselves: a `BEGIN`
    /// / `ROLLBACK` pair of ours would roll back theirs (Postgres only warns on
    /// a nested `BEGIN`) and `START TRANSACTION` would commit it (MySQL), and
    /// tracking their `BEGIN`s / `COMMIT`s lexically misses implicit commits,
    /// procedures and `autocommit = 0`. Inside a transaction the user opened
    /// (or with MySQL `autocommit = 0`) the default doesn't apply, so there only
    /// the classifier guards.
    pub fn run_read_only<'a>(
        &'a mut self,
        sql: &'a str,
        max_rows: usize,
    ) -> BoxFuture<'a, Result<ReadOnlyRun, sqlx::Error>> {
        Box::pin(self.run_read_only_impl(sql, max_rows))
    }

    async fn connect_impl(
        target: &DbTarget,
        database: Option<&str>,
        secrets: &dyn SecretResolver,
    ) -> Result<Self, WebDbError> {
        match target {
            DbTarget::Postgres(o) => Self::connect_postgres(o, database, secrets).await,
            DbTarget::MySql(o) => Self::connect_mysql(o, database, secrets).await,
        }
    }

    async fn connect_postgres(
        o: &TargetPostgresOptions,
        database: Option<&str>,
        secrets: &dyn SecretResolver,
    ) -> Result<Self, WebDbError> {
        let password = effective_password(&o.auth, &o.host, o.port, &o.username, secrets).await?;
        let plan = TlsPlan::new(&o.tls);
        let options = |plan: TlsPlan| {
            let mut options = PgConnectOptions::new_without_pgpass()
                .host(&o.host)
                .port(o.port)
                .username(&o.username)
                .password(&password)
                .application_name("warpgate")
                .statement_cache_capacity(16)
                // statement text is logged by the session, with passwords masked
                .disable_statement_logging()
                .ssl_mode(plan.pg_mode());
            if let Some(database) = database {
                options = options.database(database);
            }
            if matches!(plan, TlsPlan::Verified) && !NATIVE_ROOTS_PEM.is_empty() {
                options = options.ssl_root_cert_from_pem(NATIVE_ROOTS_PEM.clone());
            }
            options
        };

        let mut conn = options(plan)
            .connect()
            .await
            .map_err(|error| tls_error(error, &o.tls))?;

        for setting in [
            format!("SET statement_timeout = '{}s'", STATEMENT_TIMEOUT.as_secs()),
            "SET bytea_output = 'hex'".to_owned(),
        ] {
            // a plain string runs through the simple protocol
            if let Err(error) = conn.execute(setting.as_str()).await {
                debug!(%error, %setting, "Could not apply session setting");
            }
        }
        Ok(Self::Postgres(conn))
    }

    async fn connect_mysql(
        o: &TargetMySqlOptions,
        database: Option<&str>,
        secrets: &dyn SecretResolver,
    ) -> Result<Self, WebDbError> {
        let password = effective_password(&o.auth, &o.host, o.port, &o.username, secrets).await?;
        let plan = TlsPlan::new(&o.tls);
        let options = |plan: TlsPlan| {
            let mut options = MySqlConnectOptions::new()
                .host(&o.host)
                .port(o.port)
                .username(&o.username)
                .password(&password)
                // A cached prepared statement keeps the database it was
                // prepared in: `DATABASE()` would go stale after a `USE`
                .statement_cache_capacity(0)
                // keep the server's own SQL mode and time zone
                .pipes_as_concat(false)
                .no_engine_substitution(false)
                .timezone(None)
                // RDS IAM tokens are sent with mysql_clear_password
                .enable_cleartext_plugin(matches!(o.auth, DatabaseTargetAuth::IamRole(_)))
                // statement text is logged by the session, with passwords masked
                .disable_statement_logging()
                .ssl_mode(plan.mysql_mode());
            if let Some(database) = database {
                options = options.database(database);
            }
            if matches!(plan, TlsPlan::Verified) && !NATIVE_ROOTS_PEM.is_empty() {
                options = options.ssl_ca_from_pem(NATIVE_ROOTS_PEM.clone());
            }
            options
        };

        let mut conn = options(plan)
            .connect()
            .await
            .map_err(|error| tls_error(error, &o.tls))?;

        // MySQL 5.7.8+ (SELECT only), then MariaDB 10.1+
        let ms = STATEMENT_TIMEOUT.as_millis();
        let secs = STATEMENT_TIMEOUT.as_secs();
        let mysql_timeout = format!("SET SESSION max_execution_time = {ms}");
        let mariadb_timeout = format!("SET SESSION max_statement_time = {secs}");
        if conn.execute(mysql_timeout.as_str()).await.is_err()
            && let Err(error) = conn.execute(mariadb_timeout.as_str()).await
        {
            debug!(%error, "Could not set a server-side statement timeout");
        }
        Ok(Self::MySql(conn))
    }

    async fn close_impl(self) {
        let _ = match self {
            Self::Postgres(conn) => conn.close().await,
            Self::MySql(conn) => conn.close().await,
        };
    }

    async fn info_impl(&mut self) -> Result<ConnectionInfo, sqlx::Error> {
        match self {
            Self::Postgres(conn) => {
                let row = sqlx::query(
                    "SELECT current_database()::text, current_schema()::text, current_setting('server_version')::text",
                )
                .fetch_one(&mut *conn)
                .await?;
                Ok(ConnectionInfo {
                    database: row
                        .try_get_unchecked::<Option<String>, _>(0)?
                        .unwrap_or_default(),
                    schema: row.try_get_unchecked(1)?,
                    server_version: row.try_get_unchecked(2)?,
                })
            }
            Self::MySql(conn) => {
                let row = sqlx::query("SELECT DATABASE(), VERSION()")
                    .fetch_one(&mut *conn)
                    .await?;
                Ok(ConnectionInfo {
                    database: row
                        .try_get_unchecked::<Option<String>, _>(0)?
                        .unwrap_or_default(),
                    schema: None,
                    server_version: row.try_get_unchecked(1)?,
                })
            }
        }
    }

    async fn list_tables_impl(&mut self) -> Result<Vec<DbTable>, sqlx::Error> {
        let (rows, has_schema) = match self {
            Self::Postgres(conn) => (
                text_rows_pg(
                    &sqlx::query(
                        r"SELECT n.nspname::text, c.relname::text,
                            CASE WHEN c.relkind IN ('v', 'm') THEN 'view' ELSE 'table' END,
                            CASE WHEN c.relkind <> 'v' AND c.reltuples >= 0
                                THEN c.reltuples::bigint::text END
                        FROM pg_catalog.pg_class c
                        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                        WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
                            AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                            AND n.nspname NOT LIKE 'pg\_toast%'
                            AND n.nspname NOT LIKE 'pg\_temp\_%'
                        ORDER BY 1, 2",
                    )
                    .fetch_all(&mut *conn)
                    .await?,
                )?,
                true,
            ),
            Self::MySql(conn) => (
                text_rows_mysql(
                    &sqlx::query(
                        "SELECT NULL, CAST(TABLE_NAME AS CHAR),
                            CASE WHEN TABLE_TYPE LIKE '%VIEW' THEN 'view' ELSE 'table' END,
                            CAST(TABLE_ROWS AS CHAR)
                        FROM information_schema.TABLES
                        WHERE TABLE_SCHEMA = DATABASE()
                        ORDER BY TABLE_NAME",
                    )
                    .fetch_all(&mut *conn)
                    .await?,
                )?,
                false,
            ),
        };
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut row = row.into_iter();
                let mut next = || row.next().flatten();
                let schema = next().filter(|_| has_schema);
                DbTable {
                    schema,
                    name: next().unwrap_or_default(),
                    kind: match next().as_deref() {
                        Some("view") => DbTableKind::View,
                        _ => DbTableKind::Table,
                    },
                    row_estimate: next().and_then(|n| n.parse().ok()),
                }
            })
            .collect())
    }

    async fn list_databases_impl(&mut self) -> Result<Vec<String>, sqlx::Error> {
        let rows = match self {
            Self::Postgres(conn) => text_rows_pg(
                &sqlx::query(
                    r"SELECT datname::text FROM pg_catalog.pg_database
                    WHERE datallowconn AND NOT datistemplate
                        AND has_database_privilege(datname, 'CONNECT')
                    ORDER BY 1",
                )
                .fetch_all(&mut *conn)
                .await?,
            )?,
            Self::MySql(conn) => text_rows_mysql(
                &sqlx::query(
                    "SELECT CAST(SCHEMA_NAME AS CHAR) FROM information_schema.SCHEMATA ORDER BY 1",
                )
                .fetch_all(&mut *conn)
                .await?,
            )?,
        };
        Ok(rows
            .into_iter()
            .filter_map(|row| row.into_iter().next().flatten())
            .collect())
    }

    async fn schema_overview_impl(&mut self) -> Result<Vec<DbSchemaColumn>, sqlx::Error> {
        let (rows, has_schema) = match self {
            Self::Postgres(conn) => (
                text_rows_pg(
                    &sqlx::query(
                        r"SELECT n.nspname::text, c.relname::text, a.attname::text,
                            pg_catalog.format_type(a.atttypid, a.atttypmod)
                        FROM pg_catalog.pg_attribute a
                        JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
                        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                        WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
                            AND a.attnum > 0 AND NOT a.attisdropped
                            AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                            AND n.nspname NOT LIKE 'pg\_toast%'
                            AND n.nspname NOT LIKE 'pg\_temp\_%'
                        ORDER BY 1, 2, a.attnum
                        LIMIT $1",
                    )
                    .bind(MAX_SCHEMA_COLUMNS as i64)
                    .fetch_all(&mut *conn)
                    .await?,
                )?,
                true,
            ),
            Self::MySql(conn) => (
                text_rows_mysql(
                    &sqlx::query(
                        "SELECT NULL, CAST(TABLE_NAME AS CHAR), CAST(COLUMN_NAME AS CHAR),
                            CAST(COLUMN_TYPE AS CHAR)
                        FROM information_schema.COLUMNS
                        WHERE TABLE_SCHEMA = DATABASE()
                        ORDER BY TABLE_NAME, ORDINAL_POSITION
                        LIMIT ?",
                    )
                    .bind(MAX_SCHEMA_COLUMNS as u64)
                    .fetch_all(&mut *conn)
                    .await?,
                )?,
                false,
            ),
        };
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut row = row.into_iter();
                let mut next = || row.next().flatten();
                DbSchemaColumn {
                    schema: next().filter(|_| has_schema),
                    table: next().unwrap_or_default(),
                    column: next().unwrap_or_default(),
                    data_type: next().unwrap_or_default(),
                }
            })
            .collect())
    }

    /// `None` if there is no such table
    async fn table_structure_impl(
        &mut self,
        name: &str,
        schema: Option<&str>,
    ) -> Result<Option<DbTableStructure>, sqlx::Error> {
        let (rows, resolved_schema) = match self {
            Self::Postgres(conn) => {
                let rows = text_rows_pg(
                    &sqlx::query(
                        r"SELECT n.nspname::text, a.attname::text,
                            pg_catalog.format_type(a.atttypid, a.atttypmod),
                            CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END,
                            COALESCE(pg_catalog.pg_get_expr(d.adbin, d.adrelid),
                                CASE a.attidentity
                                    WHEN 'a' THEN 'GENERATED ALWAYS AS IDENTITY'
                                    WHEN 'd' THEN 'GENERATED BY DEFAULT AS IDENTITY'
                                END),
                            (SELECT CASE
                                    WHEN bool_or(con.contype = 'p') THEN 'PK'
                                    WHEN bool_or(con.contype = 'f') THEN 'FK'
                                    WHEN bool_or(con.contype = 'u') THEN 'UNI'
                                END
                                FROM pg_catalog.pg_constraint con
                                WHERE con.conrelid = c.oid AND a.attnum = ANY (con.conkey))
                        FROM pg_catalog.pg_class c
                        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                        JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid
                        LEFT JOIN pg_catalog.pg_attrdef d
                            ON d.adrelid = c.oid AND d.adnum = a.attnum
                        WHERE c.oid = pg_catalog.to_regclass(CASE
                                WHEN $1::text IS NULL THEN pg_catalog.quote_ident($2)
                                ELSE pg_catalog.quote_ident($1) || '.' || pg_catalog.quote_ident($2)
                            END)
                            AND a.attnum > 0 AND NOT a.attisdropped
                        ORDER BY a.attnum",
                    )
                    .bind(schema)
                    .bind(name)
                    .fetch_all(&mut *conn)
                    .await?,
                )?;
                let resolved = rows.first().and_then(|row| row.first().cloned().flatten());
                (rows, resolved)
            }
            Self::MySql(conn) => {
                let rows = text_rows_mysql(
                    &sqlx::query(
                        "SELECT NULL, CAST(c.COLUMN_NAME AS CHAR), CAST(c.COLUMN_TYPE AS CHAR),
                            CAST(c.IS_NULLABLE AS CHAR), CAST(c.COLUMN_DEFAULT AS CHAR),
                            (SELECT CASE
                                    WHEN SUM(tc.CONSTRAINT_TYPE = 'PRIMARY KEY') > 0 THEN 'PK'
                                    WHEN SUM(tc.CONSTRAINT_TYPE = 'FOREIGN KEY') > 0 THEN 'FK'
                                    WHEN SUM(tc.CONSTRAINT_TYPE = 'UNIQUE') > 0 THEN 'UNI'
                                END
                                FROM information_schema.KEY_COLUMN_USAGE k
                                JOIN information_schema.TABLE_CONSTRAINTS tc
                                    ON tc.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA
                                    AND tc.TABLE_NAME = k.TABLE_NAME
                                    AND tc.CONSTRAINT_NAME = k.CONSTRAINT_NAME
                                WHERE k.TABLE_SCHEMA = c.TABLE_SCHEMA
                                    AND k.TABLE_NAME = c.TABLE_NAME
                                    AND k.COLUMN_NAME = c.COLUMN_NAME)
                        FROM information_schema.COLUMNS c
                        WHERE c.TABLE_SCHEMA = COALESCE(?, DATABASE()) AND c.TABLE_NAME = ?
                        ORDER BY c.ORDINAL_POSITION",
                    )
                    .bind(schema)
                    .bind(name)
                    .fetch_all(&mut *conn)
                    .await?,
                )?;
                (rows, schema.map(ToOwned::to_owned))
            }
        };

        if rows.is_empty() {
            return Ok(None);
        }

        let columns = rows
            .into_iter()
            .map(|row| {
                let mut row = row.into_iter().skip(1);
                let mut next = || row.next().flatten();
                DbColumn {
                    name: next().unwrap_or_default(),
                    data_type: next().unwrap_or_default(),
                    nullable: next().as_deref() != Some("NO"),
                    default_value: next(),
                    key: next().as_deref().and_then(DbColumnKey::parse),
                }
            })
            .collect();

        Ok(Some(DbTableStructure {
            name: name.to_owned(),
            schema: resolved_schema,
            columns,
        }))
    }

    /// Runs one statement through the simple / text protocol, so every value
    /// arrives as text regardless of its type.
    async fn run_impl(
        &mut self,
        sql: &str,
        max_rows: usize,
        describe_if_empty: bool,
    ) -> Result<StatementOutput, sqlx::Error> {
        let mut out = StatementOutput {
            columns: None,
            rows: vec![],
            truncated: false,
            cells_truncated: false,
            rows_affected: 0,
            connection_dirty: false,
            read_only_enforced: false,
        };
        let mut result_set_done = false;
        let mut result_bytes = 0usize;

        macro_rules! collect {
            ($conn:expr, $render:expr) => {{
                let mut stream = sqlx::raw_sql(sql).fetch_many(&mut *$conn);
                while let Some(item) = stream.try_next().await? {
                    match item {
                        Either::Left(result) => {
                            out.rows_affected += result.rows_affected();
                            // only the first result set is returned
                            result_set_done |= out.columns.is_some();
                        }
                        Either::Right(row) => {
                            if result_set_done {
                                continue;
                            }
                            if out.rows.len() >= max_rows {
                                out.truncated = true;
                                break;
                            }
                            if out.columns.is_none() {
                                out.columns = Some(result_columns(row.columns()));
                            }
                            let mut cut = false;
                            let rendered = $render(&row, &mut cut);
                            result_bytes += json_row_size(&rendered);
                            if result_bytes > MAX_RESULT_BYTES {
                                out.truncated = true;
                                break;
                            }
                            out.cells_truncated |= cut;
                            out.rows.push(rendered);
                        }
                    }
                }
            }};
        }

        match self {
            Self::Postgres(conn) => collect!(conn, render_pg_row),
            Self::MySql(conn) => collect!(conn, render_mysql_row),
        }

        if out.truncated {
            // sqlx drains the rest of the result before the next command
            let drained = match self {
                Self::Postgres(conn) => tokio::time::timeout(DRAIN_TIMEOUT, conn.ping()).await,
                Self::MySql(conn) => tokio::time::timeout(DRAIN_TIMEOUT, conn.ping()).await,
            };
            out.connection_dirty = !matches!(drained, Ok(Ok(())));
        }

        if out.columns.is_none() && describe_if_empty {
            // A read without rows still has columns; the simple protocol only
            // reports them alongside a row, so ask for a description.
            let described = match self {
                Self::Postgres(conn) => conn
                    .describe(sql)
                    .await
                    .map(|d| result_columns(d.columns())),
                Self::MySql(conn) => conn
                    .describe(sql)
                    .await
                    .map(|d| result_columns(d.columns())),
            };
            match described {
                Ok(columns) if !columns.is_empty() => out.columns = Some(columns),
                Ok(_) => {}
                Err(error) => debug!(%error, "Could not describe the statement"),
            }
        }

        Ok(out)
    }

    async fn run_read_only_impl(
        &mut self,
        sql: &str,
        max_rows: usize,
    ) -> Result<ReadOnlyRun, sqlx::Error> {
        let guard = self.enter_read_only().await?;
        let result = self.run(sql, max_rows, true).await;
        // A connection that couldn't be drained is dropped anyway
        let dirty = matches!(&result, Ok(out) if out.connection_dirty);
        let restored = if guard == ReadOnlyGuard::Changed && !dirty {
            self.leave_read_only().await?
        } else {
            true
        };

        match result {
            Ok(mut out) => {
                out.read_only_enforced = guard != ReadOnlyGuard::Unavailable;
                out.connection_dirty |= !restored;
                Ok(ReadOnlyRun::Done(out))
            }
            Err(error)
                if guard != ReadOnlyGuard::Unavailable
                    && sql_state(&error).as_deref() == Some(SQLSTATE_READ_ONLY_TRANSACTION) =>
            {
                if restored {
                    Ok(ReadOnlyRun::WouldWrite)
                } else {
                    Err(sqlx::Error::Protocol(
                        "Could not restore the session's transaction mode".into(),
                    ))
                }
            }
            // a protocol error drops the connection, along with the read-only default
            Err(error) if !restored => Err(sqlx::Error::Protocol(format!(
                "{}; the session's transaction mode could not be restored",
                describe_sql_error(&error)
            ))),
            Err(error) => Err(error),
        }
    }

    /// Makes the session's default transaction access mode read-only. Database
    /// errors mean it can't be done here (e.g. inside a failed transaction):
    /// the statement then runs unguarded and fails or succeeds on its own.
    fn enter_read_only(&mut self) -> BoxFuture<'_, Result<ReadOnlyGuard, sqlx::Error>> {
        Box::pin(self.enter_read_only_impl())
    }

    async fn enter_read_only_impl(&mut self) -> Result<ReadOnlyGuard, sqlx::Error> {
        let probe = match self {
            Self::Postgres(conn) => {
                // Simple protocol: outside a transaction block, the statement's
                // implicit transaction starts with the statement, so
                // now() = statement_timestamp(). OFFSET 0 keeps the subquery (and
                // the old value) evaluated before set_config.
                conn.fetch_one(sqlx::raw_sql(
                    "SELECT s.prev, s.in_tx::text,
                        CASE WHEN NOT s.in_tx AND s.prev <> 'on'
                            THEN pg_catalog.set_config('default_transaction_read_only', 'on', false)
                        END
                    FROM (SELECT pg_catalog.current_setting('default_transaction_read_only') AS prev,
                            pg_catalog.now() <> pg_catalog.statement_timestamp() AS in_tx
                        OFFSET 0) s",
                ))
                .await
                .and_then(|row| {
                    let previous: String = row.try_get_unchecked(0)?;
                    let in_tx: String = row.try_get_unchecked(1)?;
                    Ok(if in_tx == "true" {
                        ReadOnlyGuard::Unavailable
                    } else if previous == "on" {
                        ReadOnlyGuard::AlreadyReadOnly
                    } else {
                        ReadOnlyGuard::Changed
                    })
                })
            }
            Self::MySql(conn) => Self::enter_read_only_mysql(conn).await,
        };
        match probe {
            Ok(guard) => Ok(guard),
            Err(error) if is_connection_error(&error) => Err(error),
            Err(error) => {
                debug!(%error, "Could not make the transaction read-only");
                Ok(ReadOnlyGuard::Unavailable)
            }
        }
    }

    fn enter_read_only_mysql(
        conn: &mut MySqlConnection,
    ) -> BoxFuture<'_, Result<ReadOnlyGuard, sqlx::Error>> {
        Box::pin(Self::enter_read_only_mysql_impl(conn))
    }

    async fn enter_read_only_mysql_impl(
        conn: &mut MySqlConnection,
    ) -> Result<ReadOnlyGuard, sqlx::Error> {
        // `transaction_read_only` since MySQL 5.7.20 / MariaDB 11.1, `tx_read_only` before
        let mut state: Option<String> = None;
        for (variable, probe) in [
            (
                "transaction_read_only",
                "SELECT CONCAT(@@SESSION.autocommit, ',', @@SESSION.transaction_read_only)",
            ),
            (
                "tx_read_only",
                "SELECT CONCAT(@@SESSION.autocommit, ',', @@SESSION.tx_read_only)",
            ),
        ] {
            match conn.fetch_one(sqlx::raw_sql(probe)).await {
                Ok(row) => {
                    state = row.try_get_unchecked(0)?;
                    break;
                }
                Err(error) if is_connection_error(&error) => return Err(error),
                Err(error) => debug!(%error, variable, "Could not read the transaction mode"),
            }
        }
        match state.as_deref() {
            // With autocommit off the statement's transaction stays open after
            // it, read-only, until the user ends it
            Some("1,0") => {
                conn.execute("SET SESSION TRANSACTION READ ONLY").await?;
                Ok(ReadOnlyGuard::Changed)
            }
            Some("1,1") => Ok(ReadOnlyGuard::AlreadyReadOnly),
            _ => Ok(ReadOnlyGuard::Unavailable),
        }
    }

    /// Undoes [`Self::enter_read_only`]. `Ok(false)` if the mode may still be
    /// read-only (the connection should be dropped).
    fn leave_read_only(&mut self) -> BoxFuture<'_, Result<bool, sqlx::Error>> {
        Box::pin(self.leave_read_only_impl())
    }

    async fn leave_read_only_impl(&mut self) -> Result<bool, sqlx::Error> {
        let result = match self {
            Self::Postgres(conn) => conn
                .execute(
                    "SELECT pg_catalog.set_config('default_transaction_read_only', 'off', false)",
                )
                .await
                .map(|_| ()),
            Self::MySql(conn) => conn
                .execute("SET SESSION TRANSACTION READ WRITE")
                .await
                .map(|_| ()),
        };
        match result {
            Ok(()) => Ok(true),
            Err(error) if is_connection_error(&error) => Err(error),
            // In a failed transaction (the statement failed inside one the user
            // opened): the setting reverts when the user rolls it back
            Err(error) if sql_state(&error).as_deref() == Some(SQLSTATE_IN_FAILED_TRANSACTION) => {
                Ok(true)
            }
            Err(error) => {
                warn!(%error, "Could not restore the transaction mode");
                Ok(false)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadOnlyGuard {
    /// The default access mode was switched to read-only and must be restored
    Changed,
    /// It already was read-only
    AlreadyReadOnly,
    /// It can't apply to the statement (inside an open transaction, MySQL
    /// `autocommit = 0`, …)
    Unavailable,
}

fn result_columns<C: Column>(columns: &[C]) -> Vec<DbResultColumn> {
    columns
        .iter()
        .map(|column| DbResultColumn {
            name: column.name().to_owned(),
            data_type: column.type_info().name().to_owned(),
        })
        .collect()
}

fn render_pg_row(row: &PgRow, cut: &mut bool) -> Vec<DbCell> {
    (0..row.len())
        .map(|i| match row.try_get_raw(i) {
            Ok(value) if value.is_null() => DbCell(None),
            Ok(value) => match value.format() {
                // bytea is already `\x…` (bytea_output = hex)
                PgValueFormat::Text => match value.as_str() {
                    Ok(text) => text_cell(text, cut),
                    Err(_) => value
                        .as_bytes()
                        .map_or(DbCell(None), |bytes| hex_cell(bytes, cut)),
                },
                PgValueFormat::Binary => value
                    .as_bytes()
                    .map_or(DbCell(None), |bytes| hex_cell(bytes, cut)),
            },
            Err(_) => DbCell(None),
        })
        .collect()
}

fn is_mysql_binary_type(name: &str) -> bool {
    name.contains("BINARY") || name.contains("BLOB") || name == "BIT" || name == "GEOMETRY"
}

fn render_mysql_row(row: &MySqlRow, cut: &mut bool) -> Vec<DbCell> {
    row.columns()
        .iter()
        .enumerate()
        .map(|(i, column)| match row.try_get_raw(i) {
            Ok(value) if value.is_null() => DbCell(None),
            Ok(value) => match <&[u8] as Decode<MySql>>::decode(value) {
                Ok(bytes) if is_mysql_binary_type(column.type_info().name()) => {
                    hex_cell(bytes, cut)
                }
                Ok(bytes) => match std::str::from_utf8(bytes) {
                    Ok(text) => text_cell(text, cut),
                    Err(_) => hex_cell(bytes, cut),
                },
                Err(_) => DbCell(None),
            },
            Err(_) => DbCell(None),
        })
        .collect()
}

/// Every column of a metadata query, as optional text (the queries cast to text)
fn text_rows_pg(rows: &[PgRow]) -> Result<Vec<Vec<Option<String>>>, sqlx::Error> {
    rows.iter()
        .map(|row| {
            (0..row.len())
                .map(|i| row.try_get_unchecked::<Option<String>, _>(i))
                .collect()
        })
        .collect()
}

fn text_rows_mysql(rows: &[MySqlRow]) -> Result<Vec<Vec<Option<String>>>, sqlx::Error> {
    rows.iter()
        .map(|row| {
            (0..row.len())
                .map(|i| row.try_get_unchecked::<Option<String>, _>(i))
                .collect()
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn short_cells_are_untouched() {
        let mut cut = false;
        assert_eq!(text_cell("abc", &mut cut), DbCell(Some("abc".into())));
        assert_eq!(
            hex_cell(&[1, 0xff], &mut cut),
            DbCell(Some("\\x01ff".into()))
        );
        let exact = "x".repeat(MAX_CELL_BYTES);
        assert_eq!(text_cell(&exact, &mut cut).0.unwrap().len(), MAX_CELL_BYTES);
        assert!(!cut);
    }

    #[test]
    fn long_text_is_cut_on_a_char_boundary() {
        let mut cut = false;
        // 3-byte chars don't divide MAX_CELL_BYTES
        let long = "€".repeat(MAX_CELL_BYTES);
        let cell = text_cell(&long, &mut cut).0.unwrap();
        assert!(cut);
        let body = cell.strip_suffix(ELLIPSIS).unwrap();
        assert!(body.len() <= MAX_CELL_BYTES);
        assert!(body.len() > MAX_CELL_BYTES - 3);
        assert!(body.chars().all(|c| c == '€'));
    }

    #[test]
    fn long_binary_shows_a_prefix() {
        let mut cut = false;
        let bytes = vec![0xabu8; MAX_CELL_BYTES];
        let cell = hex_cell(&bytes, &mut cut).0.unwrap();
        assert!(cut);
        assert_eq!(cell.len(), 2 + MAX_CELL_BYTES + ELLIPSIS.len_utf8());
        assert!(cell.starts_with("\\xabab"));
    }

    #[test]
    fn json_row_size_is_an_upper_bound() {
        for row in [
            vec![],
            vec![DbCell(None)],
            vec![DbCell(Some("plain".into())), DbCell(None)],
            vec![DbCell(Some("q\"b\\\n\u{1}é".into()))],
        ] {
            let json = serde_json::to_string(
                &row.iter()
                    .map(|c| c.0.clone().map_or(serde_json::Value::Null, Into::into))
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            assert!(json_row_size(&row) > json.len(), "{json}");
        }
    }
}
