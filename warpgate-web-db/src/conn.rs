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
    DbCell, DbColumn, DbColumnKey, DbKind, DbResultColumn, DbTable, DbTableKind, DbTableStructure,
};

/// Server-side statement timeout requested at connect (best effort)
pub const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);

/// How long draining the rest of a truncated result may take before the
/// connection is dropped instead
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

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
    pub truncated: bool,
    pub rows_affected: u64,
    /// The connection can no longer be trusted to be idle (a truncated result
    /// could not be drained in time)
    pub connection_dirty: bool,
}

pub enum DbConnection {
    Postgres(PgConnection),
    MySql(MySqlConnection),
}

/// TLS handling derived from the target's `tls` settings, mirroring what the
/// MySQL / Postgres protocol clients do when connecting upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TlsPlan {
    Plain,
    /// Try TLS, any certificate
    PreferUnverified,
    /// TLS, any certificate
    RequireUnverified,
    /// TLS with CA + hostname verification
    Verified {
        /// Fall back to plaintext if the server doesn't do TLS at all
        plaintext_fallback: bool,
    },
}

impl TlsPlan {
    const fn new(tls: &Tls) -> Self {
        match (tls.mode, tls.verify) {
            (TlsMode::Disabled, _) => Self::Plain,
            (TlsMode::Preferred, false) => Self::PreferUnverified,
            (TlsMode::Preferred, true) => Self::Verified {
                plaintext_fallback: true,
            },
            (TlsMode::Required, false) => Self::RequireUnverified,
            (TlsMode::Required, true) => Self::Verified {
                plaintext_fallback: false,
            },
        }
    }

    const fn pg_mode(self) -> PgSslMode {
        match self {
            Self::Plain => PgSslMode::Disable,
            Self::PreferUnverified => PgSslMode::Prefer,
            Self::RequireUnverified => PgSslMode::Require,
            Self::Verified { .. } => PgSslMode::VerifyFull,
        }
    }

    const fn mysql_mode(self) -> MySqlSslMode {
        match self {
            Self::Plain => MySqlSslMode::Disabled,
            Self::PreferUnverified => MySqlSslMode::Preferred,
            Self::RequireUnverified => MySqlSslMode::Required,
            Self::Verified { .. } => MySqlSslMode::VerifyIdentity,
        }
    }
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

fn hex_cell(bytes: &[u8]) -> DbCell {
    DbCell(Some(format!(
        "\\x{}",
        data_encoding::HEXLOWER.encode(bytes)
    )))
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
                .ssl_mode(plan.pg_mode());
            if let Some(database) = database {
                options = options.database(database);
            }
            if matches!(plan, TlsPlan::Verified { .. }) && !NATIVE_ROOTS_PEM.is_empty() {
                options = options.ssl_root_cert_from_pem(NATIVE_ROOTS_PEM.clone());
            }
            options
        };

        let mut conn = match options(plan).connect().await {
            Err(error)
                if tls_unsupported(&error)
                    && plan
                        == (TlsPlan::Verified {
                            plaintext_fallback: true,
                        }) =>
            {
                warn!("TLS not supported by target");
                options(TlsPlan::Plain).connect().await?
            }
            other => other?,
        };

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
                .ssl_mode(plan.mysql_mode());
            if let Some(database) = database {
                options = options.database(database);
            }
            if matches!(plan, TlsPlan::Verified { .. }) && !NATIVE_ROOTS_PEM.is_empty() {
                options = options.ssl_ca_from_pem(NATIVE_ROOTS_PEM.clone());
            }
            options
        };

        let mut conn = match options(plan).connect().await {
            Err(error)
                if tls_unsupported(&error)
                    && plan
                        == (TlsPlan::Verified {
                            plaintext_fallback: true,
                        }) =>
            {
                warn!("TLS not supported by target");
                options(TlsPlan::Plain).connect().await?
            }
            other => other?,
        };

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
            rows_affected: 0,
            connection_dirty: false,
        };
        let mut result_set_done = false;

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
                            out.rows.push($render(&row));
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

fn render_pg_row(row: &PgRow) -> Vec<DbCell> {
    (0..row.len())
        .map(|i| match row.try_get_raw(i) {
            Ok(value) if value.is_null() => DbCell(None),
            Ok(value) => match value.format() {
                // bytea is already `\x…` (bytea_output = hex)
                PgValueFormat::Text => match value.as_str() {
                    Ok(text) => DbCell(Some(text.to_owned())),
                    Err(_) => value.as_bytes().map_or(DbCell(None), hex_cell),
                },
                PgValueFormat::Binary => value.as_bytes().map_or(DbCell(None), hex_cell),
            },
            Err(_) => DbCell(None),
        })
        .collect()
}

fn is_mysql_binary_type(name: &str) -> bool {
    name.contains("BINARY") || name.contains("BLOB") || name == "BIT" || name == "GEOMETRY"
}

fn render_mysql_row(row: &MySqlRow) -> Vec<DbCell> {
    row.columns()
        .iter()
        .enumerate()
        .map(|(i, column)| match row.try_get_raw(i) {
            Ok(value) if value.is_null() => DbCell(None),
            Ok(value) => match <&[u8] as Decode<MySql>>::decode(value) {
                Ok(bytes) if is_mysql_binary_type(column.type_info().name()) => hex_cell(bytes),
                Ok(bytes) => match std::str::from_utf8(bytes) {
                    Ok(text) => DbCell(Some(text.to_owned())),
                    Err(_) => hex_cell(bytes),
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
