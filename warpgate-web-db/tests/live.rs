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
use warpgate_web_db::conn::{DbConnection, DbTarget};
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
