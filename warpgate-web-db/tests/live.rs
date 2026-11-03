//! Against real databases. Skipped unless pointed at them, e.g.:
//!
//! ```sh
//! docker run -d --rm -e POSTGRES_PASSWORD=pgpass -p 127.0.0.1:55432:5432 postgres:16-alpine
//! docker run -d --rm -e MYSQL_ROOT_PASSWORD=mypass -e MYSQL_DATABASE=shop -p 127.0.0.1:53306:3306 mysql:8.4
//! WARPGATE_WEB_DB_TEST_PG=127.0.0.1:55432:postgres:pgpass \
//! WARPGATE_WEB_DB_TEST_MYSQL=127.0.0.1:53306:root:mypass \
//!     cargo test -p warpgate-web-db --test live
//! ```
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use warpgate_common::{Secret, SecretError, SecretRef, SecretResolver};
use warpgate_web_db::classify::{Dialect, analyze};
use warpgate_web_db::conn::{
    DbConnection, DbTarget, ELLIPSIS, MAX_CELL_BYTES, ReadOnlyRun, StatementOutput,
};
use warpgate_web_db::redact::redact_secrets;
use warpgate_web_db::types::{DbCell, DbColumnKey, DbTableKind};

struct NoBackend;

#[async_trait::async_trait]
impl SecretResolver for NoBackend {
    async fn resolve(&self, reference: &SecretRef) -> Result<Secret<String>, SecretError> {
        panic!("unexpected secret reference {reference}")
    }
}

fn target_from_env(var: &str, kind: &str, tls: &str) -> Option<DbTarget> {
    let Ok(spec) = std::env::var(var) else {
        eprintln!("{var} not set, skipping");
        return None;
    };
    let [host, port, username, password]: [&str; 4] =
        spec.splitn(4, ':').collect::<Vec<_>>().try_into().unwrap();
    let options = serde_json::json!({
        kind: {
            "host": host,
            "port": port.parse::<u16>().unwrap(),
            "username": username,
            "auth": { "kind": "password", "password": password },
            "tls": serde_json::from_str::<serde_json::Value>(tls).unwrap(),
        }
    });
    DbTarget::from_options(&serde_json::from_value(options).unwrap())
}

fn cell(s: &str) -> DbCell {
    DbCell(Some(s.to_owned()))
}

#[tokio::test]
async fn postgres() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_PG",
        "postgres",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("postgres"), &NoBackend)
        .await
        .unwrap();

    let info = conn.info().await.unwrap();
    assert_eq!(info.database, "postgres");
    assert_eq!(info.schema.as_deref(), Some("public"));
    assert!(info.server_version.is_some());

    conn.run("DROP VIEW IF EXISTS wg_v", 10, false)
        .await
        .unwrap();
    conn.run("DROP TABLE IF EXISTS wg_t", 10, false)
        .await
        .unwrap();
    let created = conn
        .run(
            "CREATE TABLE wg_t (id serial PRIMARY KEY, name text UNIQUE, data bytea, n numeric, \
             ts timestamptz NOT NULL DEFAULT now(), ref_id int REFERENCES wg_t(id))",
            10,
            false,
        )
        .await
        .unwrap();
    assert!(created.columns.is_none());

    let inserted = conn
        .run(
            r"INSERT INTO wg_t (name, data, n) VALUES ('a', '\x0102', 1.50), ('b', NULL, NULL), ('c', '', 3)",
            10,
            false,
        )
        .await
        .unwrap();
    assert!(inserted.columns.is_none());
    assert_eq!(inserted.rows_affected, 3);

    let selected = conn
        .run("SELECT id, name, data, n FROM wg_t ORDER BY id", 2, true)
        .await
        .unwrap();
    let columns = selected.columns.unwrap();
    assert_eq!(
        columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["id", "name", "data", "n"]
    );
    assert_eq!(columns[2].data_type, "BYTEA");
    assert!(selected.truncated);
    assert!(!selected.connection_dirty);
    assert_eq!(
        selected.rows,
        vec![
            vec![cell("1"), cell("a"), cell("\\x0102"), cell("1.50")],
            vec![cell("2"), cell("b"), DbCell(None), DbCell(None)],
        ]
    );

    // the connection is usable after a truncated result
    let empty = conn
        .run("SELECT * FROM wg_t WHERE false", 10, true)
        .await
        .unwrap();
    assert!(empty.rows.is_empty());
    assert_eq!(empty.columns.unwrap().len(), 6);

    let returning = conn
        .run(
            "UPDATE wg_t SET n = 2 WHERE name = 'b' RETURNING id",
            10,
            false,
        )
        .await
        .unwrap();
    assert_eq!(returning.rows, vec![vec![cell("2")]]);
    assert_eq!(returning.rows_affected, 1);

    conn.run("CREATE VIEW wg_v AS SELECT id FROM wg_t", 10, false)
        .await
        .unwrap();
    conn.run("ANALYZE wg_t", 10, false).await.unwrap();
    let tables = conn.list_tables().await.unwrap();
    let t = tables.iter().find(|t| t.name == "wg_t").unwrap();
    assert_eq!(t.schema.as_deref(), Some("public"));
    assert_eq!(t.kind, DbTableKind::Table);
    assert_eq!(t.row_estimate, Some(3));
    let v = tables.iter().find(|t| t.name == "wg_v").unwrap();
    assert_eq!(v.kind, DbTableKind::View);
    assert_eq!(v.row_estimate, None);
    assert!(
        !tables
            .iter()
            .any(|t| t.schema.as_deref() == Some("pg_catalog"))
    );

    let structure = conn.table_structure("wg_t", None).await.unwrap().unwrap();
    assert_eq!(structure.schema.as_deref(), Some("public"));
    let col = |name: &str| structure.columns.iter().find(|c| c.name == name).unwrap();
    assert_eq!(col("id").key, Some(DbColumnKey::Primary));
    assert!(!col("id").nullable);
    assert!(
        col("id")
            .default_value
            .as_deref()
            .unwrap()
            .starts_with("nextval(")
    );
    assert_eq!(col("name").key, Some(DbColumnKey::Unique));
    assert_eq!(col("ref_id").key, Some(DbColumnKey::Foreign));
    assert_eq!(col("ts").data_type, "timestamp with time zone");
    assert!(!col("ts").nullable);
    assert!(col("n").nullable);
    assert_eq!(col("n").key, None);
    let qualified = conn
        .table_structure("wg_t", Some("public"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(qualified.columns.len(), 6);
    assert!(conn.table_structure("nope", None).await.unwrap().is_none());
    assert!(
        conn.table_structure("wg_t", Some("nope"))
            .await
            .unwrap()
            .is_none()
    );

    let error = conn.run("SELECT * FROM nope", 10, true).await;
    let Err(sqlx::Error::Database(error)) = error else {
        panic!("expected a database error");
    };
    assert!(error.message().contains("does not exist"));

    let shown = conn.run("SHOW statement_timeout", 10, true).await.unwrap();
    assert_eq!(shown.rows, vec![vec![cell("30s")]]);

    let databases = conn.list_databases().await.unwrap();
    assert!(databases.iter().any(|d| d == "postgres"));
    assert!(!databases.iter().any(|d| d.starts_with("template")));
    conn.run("CREATE SCHEMA IF NOT EXISTS wg_s", 10, false)
        .await
        .unwrap();
    conn.run("CREATE TABLE wg_s.other (k varchar(12))", 10, false)
        .await
        .unwrap();
    let overview = conn.schema_overview().await.unwrap();
    let ids: Vec<_> = overview
        .iter()
        .filter(|c| c.table == "wg_t")
        .map(|c| (c.schema.as_deref(), c.column.as_str()))
        .collect();
    assert_eq!(ids.first(), Some(&(Some("public"), "id")));
    assert_eq!(ids.len(), 6);
    let other = overview.iter().find(|c| c.table == "other").unwrap();
    assert_eq!(other.schema.as_deref(), Some("wg_s"));
    assert_eq!(other.data_type, "character varying(12)");
    assert!(
        !overview
            .iter()
            .any(|c| c.schema.as_deref() == Some("pg_catalog"))
    );
    conn.run("DROP SCHEMA wg_s CASCADE", 10, false)
        .await
        .unwrap();

    conn.run("DROP VIEW wg_v", 10, false).await.unwrap();
    conn.run("DROP TABLE wg_t", 10, false).await.unwrap();
    conn.close().await;
}

#[tokio::test]
async fn postgres_verified_tls_falls_back_to_plaintext_when_preferred() {
    // the test server has no TLS: "preferred" falls back, "required" fails
    let Some(preferred) = target_from_env(
        "WARPGATE_WEB_DB_TEST_PG",
        "postgres",
        r#"{"mode": "preferred", "verify": true}"#,
    ) else {
        return;
    };
    let conn = DbConnection::connect(&preferred, Some("postgres"), &NoBackend).await;
    assert!(conn.is_ok());

    let required = target_from_env(
        "WARPGATE_WEB_DB_TEST_PG",
        "postgres",
        r#"{"mode": "required", "verify": true}"#,
    )
    .unwrap();
    let conn = DbConnection::connect(&required, Some("postgres"), &NoBackend).await;
    assert!(conn.is_err());
}

#[tokio::test]
async fn mysql() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_MYSQL",
        "mysql",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("shop"), &NoBackend)
        .await
        .unwrap();

    let info = conn.info().await.unwrap();
    assert_eq!(info.database, "shop");
    assert_eq!(info.schema, None);
    assert!(info.server_version.is_some());

    conn.run("DROP VIEW IF EXISTS wg_v", 10, false)
        .await
        .unwrap();
    conn.run("DROP TABLE IF EXISTS wg_child", 10, false)
        .await
        .unwrap();
    conn.run("DROP TABLE IF EXISTS wg_t", 10, false)
        .await
        .unwrap();
    conn.run(
        "CREATE TABLE wg_t (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(20) UNIQUE, \
         data VARBINARY(10), blobby BLOB, n DECIMAL(5,2), status VARCHAR(10) NOT NULL DEFAULT 'new')",
        10,
        false,
    )
    .await
    .unwrap();
    conn.run(
        "CREATE TABLE wg_child (id INT PRIMARY KEY, parent_id INT, FOREIGN KEY (parent_id) REFERENCES wg_t(id))",
        10,
        false,
    )
    .await
    .unwrap();

    let inserted = conn
        .run(
            "INSERT INTO wg_t (name, data, blobby, n) VALUES ('a', 0x0102, 'hi', 1.5), ('b', NULL, NULL, NULL), ('c;d', '', 0xff, 3)",
            10,
            false,
        )
        .await
        .unwrap();
    assert!(inserted.columns.is_none());
    assert_eq!(inserted.rows_affected, 3);

    let selected = conn
        .run(
            "SELECT id, name, data, blobby, n, status FROM wg_t ORDER BY id",
            2,
            true,
        )
        .await
        .unwrap();
    assert!(selected.truncated);
    assert_eq!(
        selected.rows,
        vec![
            vec![
                cell("1"),
                cell("a"),
                cell("\\x0102"),
                cell("\\x6869"),
                cell("1.50"),
                cell("new")
            ],
            vec![
                cell("2"),
                cell("b"),
                DbCell(None),
                DbCell(None),
                DbCell(None),
                cell("new")
            ],
        ]
    );

    let empty = conn
        .run("SELECT * FROM wg_t WHERE 1 = 0", 10, true)
        .await
        .unwrap();
    assert!(empty.rows.is_empty());
    assert_eq!(empty.columns.unwrap().len(), 6);

    conn.run("CREATE VIEW wg_v AS SELECT id FROM wg_t", 10, false)
        .await
        .unwrap();
    let tables = conn.list_tables().await.unwrap();
    let t = tables.iter().find(|t| t.name == "wg_t").unwrap();
    assert_eq!(t.kind, DbTableKind::Table);
    assert_eq!(t.schema, None);
    assert!(t.row_estimate.is_some());
    let v = tables.iter().find(|t| t.name == "wg_v").unwrap();
    assert_eq!(v.kind, DbTableKind::View);

    let structure = conn.table_structure("wg_t", None).await.unwrap().unwrap();
    let col = |name: &str| structure.columns.iter().find(|c| c.name == name).unwrap();
    assert_eq!(col("id").key, Some(DbColumnKey::Primary));
    assert!(!col("id").nullable);
    assert_eq!(col("name").key, Some(DbColumnKey::Unique));
    assert_eq!(col("name").data_type, "varchar(20)");
    assert_eq!(col("status").default_value.as_deref(), Some("new"));
    assert!(!col("status").nullable);
    assert!(col("n").nullable);
    let child = conn
        .table_structure("wg_child", Some("shop"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        child
            .columns
            .iter()
            .find(|c| c.name == "parent_id")
            .unwrap()
            .key,
        Some(DbColumnKey::Foreign)
    );
    assert!(conn.table_structure("nope", None).await.unwrap().is_none());

    let error = conn.run("SELECT * FROM nope", 10, true).await;
    assert!(matches!(error, Err(sqlx::Error::Database(_))));

    // `USE` moves the session; info follows
    conn.run("USE mysql", 10, false).await.unwrap();
    assert_eq!(conn.info().await.unwrap().database, "mysql");
    assert!(conn.table_structure("wg_t", None).await.unwrap().is_none());
    assert!(
        !conn
            .list_tables()
            .await
            .unwrap()
            .iter()
            .any(|t| t.name == "wg_t")
    );
    conn.run("USE shop", 10, false).await.unwrap();

    let databases = conn.list_databases().await.unwrap();
    assert!(databases.iter().any(|d| d == "shop"));
    assert!(databases.iter().any(|d| d == "mysql"));
    let overview = conn.schema_overview().await.unwrap();
    let wg_t: Vec<_> = overview.iter().filter(|c| c.table == "wg_t").collect();
    assert_eq!(wg_t.first().map(|c| c.column.as_str()), Some("id"));
    assert!(
        wg_t.iter()
            .all(|c| c.schema.is_none() && !c.data_type.is_empty())
    );
    assert!(overview.iter().any(|c| c.table == "wg_v"));

    conn.run("DROP VIEW wg_v", 10, false).await.unwrap();
    conn.run("DROP TABLE wg_child", 10, false).await.unwrap();
    conn.run("DROP TABLE wg_t", 10, false).await.unwrap();
    conn.close().await;
}

#[tokio::test]
async fn mysql_verified_tls_rejects_a_self_signed_server() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_MYSQL",
        "mysql",
        r#"{"mode": "required", "verify": true}"#,
    ) else {
        return;
    };
    let conn = DbConnection::connect(&target, Some("shop"), &NoBackend).await;
    assert!(conn.is_err());

    let unverified = target_from_env(
        "WARPGATE_WEB_DB_TEST_MYSQL",
        "mysql",
        r#"{"mode": "required", "verify": false}"#,
    )
    .unwrap();
    let conn = DbConnection::connect(&unverified, Some("shop"), &NoBackend).await;
    assert!(conn.is_ok());
}

fn rows_of(run: ReadOnlyRun) -> StatementOutput {
    match run {
        ReadOnlyRun::Done(output) => output,
        ReadOnlyRun::WouldWrite => panic!("unexpectedly refused as a write"),
    }
}

fn would_write(run: Result<ReadOnlyRun, sqlx::Error>) -> bool {
    matches!(run.unwrap(), ReadOnlyRun::WouldWrite)
}

#[tokio::test]
async fn postgres_read_only_guard() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_PG",
        "postgres",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("postgres"), &NoBackend)
        .await
        .unwrap();
    let pg = |sql: &str| analyze(sql, Dialect::Postgres).unwrap().read_only;

    for sql in [
        "DROP FUNCTION IF EXISTS wg_bump()",
        "DROP TABLE IF EXISTS wg_counter",
        "DROP SEQUENCE IF EXISTS wg_seq",
        "CREATE TABLE wg_counter (n int)",
        "INSERT INTO wg_counter VALUES (0)",
        "CREATE SEQUENCE wg_seq",
        "CREATE FUNCTION wg_bump() RETURNS int LANGUAGE sql AS \
         $$ UPDATE wg_counter SET n = n + 1 RETURNING n $$",
    ] {
        conn.run(sql, 10, false).await.unwrap();
    }

    // The classifier: side-effecting built-ins need a confirmation
    assert!(!pg("SELECT pg_terminate_backend(pg_backend_pid())"));
    assert!(!pg("SELECT pg_catalog.pg_terminate_backend(1)"));
    assert!(!pg("SELECT nextval('wg_seq')"));
    // ...and the read-only transaction backs it up for nextval
    assert!(would_write(
        conn.run_read_only("SELECT nextval('wg_seq')", 10).await
    ));

    // A plain read returns its rows through the guard
    let out = rows_of(
        conn.run_read_only("SELECT n, 'x' AS s FROM wg_counter", 10)
            .await
            .unwrap(),
    );
    assert!(out.read_only_enforced);
    assert_eq!(out.rows, vec![vec![cell("0"), cell("x")]]);
    let out = rows_of(
        conn.run_read_only("SELECT * FROM wg_counter WHERE false", 10)
            .await
            .unwrap(),
    );
    assert_eq!(out.columns.unwrap().len(), 1);
    let out = rows_of(
        conn.run_read_only("SHOW statement_timeout", 10)
            .await
            .unwrap(),
    );
    assert_eq!(out.rows, vec![vec![cell("30s")]]);
    let out = rows_of(
        conn.run_read_only("EXPLAIN SELECT * FROM wg_counter", 10)
            .await
            .unwrap(),
    );
    assert!(!out.rows.is_empty());

    // A function that writes looks read-only to the classifier but is refused
    assert!(pg("SELECT wg_bump()"));
    assert!(would_write(
        conn.run_read_only("SELECT wg_bump()", 10).await
    ));
    // nothing changed, and the session is writable again afterwards
    let counter = conn
        .run("SELECT n FROM wg_counter", 10, true)
        .await
        .unwrap();
    assert_eq!(counter.rows, vec![vec![cell("0")]]);
    let mode = conn
        .run("SHOW default_transaction_read_only", 10, true)
        .await
        .unwrap();
    assert_eq!(mode.rows, vec![vec![cell("off")]]);
    // confirmed, it runs normally
    let bumped = conn.run("SELECT wg_bump()", 10, false).await.unwrap();
    assert_eq!(bumped.rows, vec![vec![cell("1")]]);

    // An error inside the guard is the statement's own and the mode is restored
    let error = conn.run_read_only("SELECT * FROM nope", 10).await;
    assert!(matches!(error, Err(sqlx::Error::Database(_))));
    let mode = conn
        .run("SHOW default_transaction_read_only", 10, true)
        .await
        .unwrap();
    assert_eq!(mode.rows, vec![vec![cell("off")]]);

    // A transaction the user opened is left alone: not committed, not rolled
    // back, and the guard doesn't apply inside it
    conn.run("BEGIN", 10, false).await.unwrap();
    conn.run("UPDATE wg_counter SET n = 100", 10, false)
        .await
        .unwrap();
    let inside = rows_of(
        conn.run_read_only("SELECT n FROM wg_counter", 10)
            .await
            .unwrap(),
    );
    assert!(!inside.read_only_enforced);
    assert_eq!(inside.rows, vec![vec![cell("100")]]);
    conn.run("ROLLBACK", 10, false).await.unwrap();
    let counter = conn
        .run("SELECT n FROM wg_counter", 10, true)
        .await
        .unwrap();
    assert_eq!(counter.rows, vec![vec![cell("1")]]);

    // ...including a failed one
    conn.run("BEGIN", 10, false).await.unwrap();
    assert!(conn.run("SELECT 1/0", 10, true).await.is_err());
    let failed = conn.run_read_only("SELECT 1", 10).await;
    assert!(matches!(failed, Err(sqlx::Error::Database(_))));
    conn.run("ROLLBACK", 10, false).await.unwrap();

    // A session already set to read-only by the user stays that way
    conn.run("SET default_transaction_read_only = on", 10, false)
        .await
        .unwrap();
    let out = rows_of(conn.run_read_only("SELECT 1", 10).await.unwrap());
    assert!(out.read_only_enforced);
    let mode = conn
        .run("SHOW default_transaction_read_only", 10, true)
        .await
        .unwrap();
    assert_eq!(mode.rows, vec![vec![cell("on")]]);
    conn.run("SET default_transaction_read_only = off", 10, false)
        .await
        .unwrap();

    for sql in [
        "DROP FUNCTION wg_bump()",
        "DROP TABLE wg_counter",
        "DROP SEQUENCE wg_seq",
    ] {
        conn.run(sql, 10, false).await.unwrap();
    }
    conn.close().await;
}

#[tokio::test]
async fn mysql_read_only_guard() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_MYSQL",
        "mysql",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("shop"), &NoBackend)
        .await
        .unwrap();
    let my = |sql: &str| analyze(sql, Dialect::MySql).unwrap().read_only;

    for sql in [
        "DROP FUNCTION IF EXISTS wg_bump",
        "DROP TABLE IF EXISTS wg_counter",
        "CREATE TABLE wg_counter (n INT) ENGINE=InnoDB",
        "INSERT INTO wg_counter VALUES (0)",
        "CREATE FUNCTION wg_bump() RETURNS INT DETERMINISTIC MODIFIES SQL DATA \
         BEGIN UPDATE wg_counter SET n = n + 1; RETURN (SELECT n FROM wg_counter); END",
    ] {
        conn.run(sql, 10, false).await.unwrap();
    }

    assert!(!my("SELECT GET_LOCK('x', 1)"));
    assert!(!my("SELECT SLEEP(1)"));
    assert!(!my("SELECT LOAD_FILE('/etc/passwd')"));

    let out = rows_of(
        conn.run_read_only("SELECT n, 'x' AS s FROM wg_counter", 10)
            .await
            .unwrap(),
    );
    assert!(out.read_only_enforced);
    assert_eq!(out.rows, vec![vec![cell("0"), cell("x")]]);

    assert!(my("SELECT wg_bump()"));
    assert!(would_write(
        conn.run_read_only("SELECT wg_bump()", 10).await
    ));
    let counter = conn
        .run("SELECT n FROM wg_counter", 10, true)
        .await
        .unwrap();
    assert_eq!(counter.rows, vec![vec![cell("0")]]);
    let mode = conn
        .run("SELECT @@SESSION.transaction_read_only", 10, true)
        .await
        .unwrap();
    assert_eq!(mode.rows, vec![vec![cell("0")]]);
    let bumped = conn.run("SELECT wg_bump()", 10, false).await.unwrap();
    assert_eq!(bumped.rows, vec![vec![cell("1")]]);

    // A transaction the user opened is not committed by the guard
    conn.run("START TRANSACTION", 10, false).await.unwrap();
    conn.run("UPDATE wg_counter SET n = 100", 10, false)
        .await
        .unwrap();
    let inside = rows_of(
        conn.run_read_only("SELECT n FROM wg_counter", 10)
            .await
            .unwrap(),
    );
    assert_eq!(inside.rows, vec![vec![cell("100")]]);
    conn.run("ROLLBACK", 10, false).await.unwrap();
    let counter = conn
        .run("SELECT n FROM wg_counter", 10, true)
        .await
        .unwrap();
    assert_eq!(counter.rows, vec![vec![cell("1")]]);

    // With autocommit off the guard stays out of the way
    conn.run("SET autocommit = 0", 10, false).await.unwrap();
    let out = rows_of(conn.run_read_only("SELECT 1", 10).await.unwrap());
    assert!(!out.read_only_enforced);
    conn.run("UPDATE wg_counter SET n = 5", 10, false)
        .await
        .unwrap();
    conn.run("COMMIT", 10, false).await.unwrap();
    conn.run("SET autocommit = 1", 10, false).await.unwrap();
    let counter = conn
        .run("SELECT n FROM wg_counter", 10, true)
        .await
        .unwrap();
    assert_eq!(counter.rows, vec![vec![cell("5")]]);

    for sql in ["DROP FUNCTION wg_bump", "DROP TABLE wg_counter"] {
        conn.run(sql, 10, false).await.unwrap();
    }
    conn.close().await;
}

#[tokio::test]
async fn postgres_cell_and_result_caps() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_PG",
        "postgres",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("postgres"), &NoBackend)
        .await
        .unwrap();

    let out = conn
        .run(
            "SELECT repeat('x', 100000) AS long, 'short' AS short, \
             decode(repeat('ab', 100000), 'hex') AS bin",
            10,
            true,
        )
        .await
        .unwrap();
    assert!(out.cells_truncated);
    assert!(!out.truncated);
    let row = &out.rows[0];
    let long = row[0].0.as_deref().unwrap();
    assert_eq!(long.len(), MAX_CELL_BYTES + ELLIPSIS.len_utf8());
    assert!(long.ends_with(ELLIPSIS));
    assert_eq!(row[1], cell("short"));
    let bin = row[2].0.as_deref().unwrap();
    assert!(bin.starts_with("\\xabab"));
    assert!(bin.ends_with(ELLIPSIS));
    assert!(bin.len() <= MAX_CELL_BYTES + ELLIPSIS.len_utf8());

    let small = conn.run("SELECT 'a'", 10, true).await.unwrap();
    assert!(!small.cells_truncated);

    // ~60 KB rows: the result stops around 8 MiB, short of max_rows
    let big = conn
        .run(
            "SELECT i, repeat('y', 60000) FROM generate_series(1, 1000) i",
            5000,
            true,
        )
        .await
        .unwrap();
    assert!(big.truncated);
    assert!(!big.cells_truncated);
    let n = big.rows.len();
    assert!((100..200).contains(&n), "{n} rows");
    // and the connection is fine afterwards
    let after = conn.run("SELECT 1", 10, true).await.unwrap();
    assert_eq!(after.rows, vec![vec![cell("1")]]);
    conn.close().await;
}

#[tokio::test]
async fn mysql_cell_caps_and_redaction() {
    let Some(target) = target_from_env(
        "WARPGATE_WEB_DB_TEST_MYSQL",
        "mysql",
        r#"{"mode": "preferred", "verify": false}"#,
    ) else {
        return;
    };
    let mut conn = DbConnection::connect(&target, Some("shop"), &NoBackend)
        .await
        .unwrap();

    let out = conn
        .run(
            "SELECT REPEAT('x', 100000) AS t, UNHEX(REPEAT('ab', 100000)) AS b",
            10,
            true,
        )
        .await
        .unwrap();
    assert!(out.cells_truncated);
    let t = out.rows[0][0].0.as_deref().unwrap();
    assert_eq!(t.len(), MAX_CELL_BYTES + ELLIPSIS.len_utf8());
    let b = out.rows[0][1].0.as_deref().unwrap();
    assert!(b.starts_with("\\xabab") && b.ends_with(ELLIPSIS));

    // A server error that quotes the password is scrubbed for the log
    let sql = "CREATE USER wg_u IDENTIFIED BYE 'hunter2secret'";
    let redacted = redact_secrets(sql, Dialect::MySql);
    assert_eq!(redacted.text, "CREATE USER wg_u IDENTIFIED BYE '***'");
    let error = conn.run(sql, 10, false).await.err().unwrap();
    let message = warpgate_web_db::conn::describe_sql_error(&error);
    assert!(message.contains("hunter2secret"), "{message}");
    assert!(!redacted.scrub(&message).contains("hunter2secret"));

    // and a real one runs while its log line doesn't carry the password
    let sql = "CREATE USER wg_u IDENTIFIED BY 'hunter2secret'";
    conn.run("DROP USER IF EXISTS wg_u", 10, false)
        .await
        .unwrap();
    conn.run(sql, 10, false).await.unwrap();
    assert!(
        !redact_secrets(sql, Dialect::MySql)
            .text
            .contains("hunter2secret")
    );
    conn.run("DROP USER wg_u", 10, false).await.unwrap();
    conn.close().await;
}
