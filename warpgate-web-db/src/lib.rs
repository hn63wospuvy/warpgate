//! Browser database console for MySQL / PostgreSQL targets: a "web-db" session
//! holds one upstream connection, admitted like any other web client session
//! (target authorization, approval gate, a registered Warpgate session with its
//! own log), and runs one statement per request.

pub mod classify;
pub mod conn;
pub mod error;
pub mod manager;
pub mod redact;
pub mod session;
pub mod types;

pub use error::WebDbError;
pub use manager::WebDbClientManager;
pub use session::WebDbSession;
