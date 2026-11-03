//! Lexical SQL classification for the web database console: how many top-level
//! statements a request holds, and whether its statement is read-only.
//!
//! This is deliberately a tokenizer, not a parser. It only has to find statement
//! boundaries, keywords and function calls outside of string literals, quoted
//! identifiers and comments, and it errs on the side of "not read-only" whenever
//! it is unsure: a false "write" costs the user one confirmation click on a
//! production target, a false "read-only" runs a write without one.
//!
//! The classifier is the first of two guards: on production targets a statement
//! classified read-only also runs in a read-only transaction (see
//! [`crate::conn::DbConnection::run_read_only`]), which catches what a lexical
//! check cannot see (user-defined functions that write, triggers, views over
//! volatile functions). Side effects a read-only transaction does *not* stop
//! (signalling backends, advisory locks, sequences, `set_config`, sleeping,
//! reading server files) are what [`SIDE_EFFECT_FUNCTIONS`] is for.
//!
//! String literal lexing depends on server settings that the session can change
//! (`standard_conforming_strings`, `NO_BACKSLASH_ESCAPES`, `ANSI_QUOTES`), so the
//! input is lexed under every plausible setting and the most cautious answer wins.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    MySql,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Analysis {
    /// Non-empty top-level statements
    pub statement_count: usize,
    /// Every statement is read-only (vacuously true for no statements)
    pub read_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnalysisError {
    #[error("Unterminated string literal, quoted identifier or comment")]
    Unterminated,
}

/// Leading keywords of statements that can be read-only.
const READ_ONLY_LEADERS: &[&str] = &[
    "SELECT", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "WITH", "VALUES", "TABLE",
];

/// Words that make a SELECT-like statement a write: data-modifying CTEs,
/// `SELECT ... INTO` (creates a table / writes a file) and row locks
/// (`FOR UPDATE`, `FOR NO KEY UPDATE`).
const WRITE_MARKERS: &[&str] = &["INSERT", "UPDATE", "DELETE", "MERGE", "INTO"];

/// Statement keywords that can follow `EXPLAIN ANALYZE` and execute a write.
const EXPLAIN_WRITE_TARGETS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "CREATE", "EXECUTE", "DECLARE", "REPLACE", "CALL",
];

/// Built-in functions with side effects, for both dialects (a name that only
/// exists in one of them is harmless in the other). A call to any of them makes
/// a statement a write, however it is spelled: case-insensitively, as a quoted
/// identifier (`"nextval"(…)`) and schema-qualified (`pg_catalog.nextval(…)`,
/// only the last name part is matched). A trailing `*` matches a name prefix.
///
/// Most of these are *not* stopped by a read-only transaction, so this list is
/// the only guard against them; functions that write table data (or anything
/// user-defined) are caught by the read-only transaction instead.
pub const SIDE_EFFECT_FUNCTIONS: &[&str] = &[
    // --- PostgreSQL ---
    // Other sessions and the server process
    "PG_TERMINATE_BACKEND",
    "PG_CANCEL_BACKEND",
    "PG_RELOAD_CONF",
    "PG_ROTATE_LOGFILE",
    "PG_LOG_BACKEND_MEMORY_CONTEXTS",
    "PG_PROMOTE",
    // Session settings
    "SET_CONFIG",
    // Sequences (`nextval` also fails in a read-only transaction, `setval` too,
    // but both are listed so they need confirmation everywhere)
    "NEXTVAL",
    "SETVAL",
    // Transaction IDs (assigning one is a write of sorts)
    "TXID_CURRENT",
    "PG_CURRENT_XACT_ID",
    // Advisory locks: pg_advisory_lock*, pg_advisory_xact_lock*, *_unlock*,
    // pg_try_advisory_*
    "PG_ADVISORY_*",
    "PG_TRY_ADVISORY_*",
    // Large objects: lo_import / lo_export touch server files, the rest create,
    // write or delete objects
    "LO_*",
    // Remote connections / remote statements
    "DBLINK*",
    // WAL, backups, replication slots and origins
    "PG_SWITCH_WAL",
    "PG_SWITCH_XLOG",
    "PG_CREATE_*", // pg_create_{physical,logical}_replication_slot, pg_create_restore_point
    "PG_COPY_*",   // pg_copy_{physical,logical}_replication_slot
    "PG_DROP_REPLICATION_SLOT",
    "PG_REPLICATION_SLOT_ADVANCE",
    "PG_REPLICATION_ORIGIN_*",
    "PG_LOGICAL_SLOT_GET_*", // consumes changes from the slot
    "PG_LOGICAL_EMIT_MESSAGE",
    "PG_WAL_REPLAY_*",
    "PG_XLOG_REPLAY_*",
    "PG_START_BACKUP",
    "PG_STOP_BACKUP",
    "PG_BACKUP_START",
    "PG_BACKUP_STOP",
    // Statistics resets
    "PG_STAT_RESET*",
    "PG_STAT_STATEMENTS_RESET",
    // Server files (pg_ls_dir, pg_ls_logdir, …; adminpack's pg_file_write, …)
    "PG_READ_FILE",
    "PG_READ_BINARY_FILE",
    "PG_LS_*",
    "PG_STAT_FILE",
    "PG_FILE_*",
    // Holding the connection
    "PG_SLEEP*",
    // Notifications to other sessions
    "PG_NOTIFY",
    // Run their argument as a query, which may be a write
    "QUERY_TO_XML*",
    "CURSOR_TO_XML*",
    // Catalog maintenance
    "PG_IMPORT_SYSTEM_COLLATIONS",
    "BINARY_UPGRADE_*",
    // --- MySQL / MariaDB ---
    // User-level locks
    "GET_LOCK",
    "RELEASE_LOCK",
    "RELEASE_ALL_LOCKS",
    "SERVICE_GET_READ_LOCKS",
    "SERVICE_GET_WRITE_LOCKS",
    "SERVICE_RELEASE_LOCKS",
    // Holding the connection / burning server CPU
    "SLEEP",
    "BENCHMARK",
    // Server files
    "LOAD_FILE",
    // Waiting on replication
    "MASTER_POS_WAIT",
    "SOURCE_POS_WAIT",
    "WAIT_FOR_EXECUTED_GTID_SET",
    "WAIT_UNTIL_SQL_THREAD_AFTER_GTIDS",
    // Server administration UDFs
    "GROUP_REPLICATION_*",
    "ASYNCHRONOUS_CONNECTION_FAILOVER_*",
    "AUDIT_LOG_*",
    "KEYRING_KEY_*",
    "VERSION_TOKENS_*",
    // MariaDB sequences use NEXTVAL / SETVAL above, and `NEXT VALUE FOR s`
    // (handled separately)
];

/// `name` (any case) is in [`SIDE_EFFECT_FUNCTIONS`]
pub fn is_side_effect_function(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    SIDE_EFFECT_FUNCTIONS
        .iter()
        .any(|entry| match entry.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => name == *entry,
        })
}

pub fn analyze(sql: &str, dialect: Dialect) -> Result<Analysis, AnalysisError> {
    let mut combined: Option<Analysis> = None;
    for lexing in Lexing::all(dialect) {
        // A lexing under which the input does not even tokenize is one the server
        // would reject as well, so it cannot run anything.
        let Ok(tokens) = tokenize(sql, dialect, *lexing) else {
            continue;
        };
        let tokens: Vec<Token> = tokens.into_iter().map(|t| t.token).collect();
        let analysis = analyze_tokens(&tokens);
        combined = Some(match combined {
            None => analysis,
            Some(previous) => Analysis {
                statement_count: previous.statement_count.max(analysis.statement_count),
                read_only: previous.read_only && analysis.read_only,
            },
        });
    }
    combined.ok_or(AnalysisError::Unterminated)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    /// Unquoted identifier or keyword, uppercased
    Word(String),
    /// A quoted identifier (`"x"`, `` `x` ``; also MySQL's `"x"` strings, which
    /// are identifiers under `ANSI_QUOTES`), uppercased, or `None` when the name
    /// can't be known lexically (`U&"…"` escapes)
    QuotedIdent(Option<String>),
    /// String literal: `'…'`, `E'…'`, `U&'…'`, `$tag$…$tag$`
    Literal,
    Semicolon,
    LParen,
    RParen,
    /// Single-character operator or punctuation
    Op(char),
    /// Numbers, parameters
    Other,
    /// Code whose meaning depends on the server version (MySQL `/*! ... */`)
    Opaque,
}

/// A token and its char range in the input
#[derive(Debug, Clone)]
pub(crate) struct Spanned {
    pub token: Token,
    pub start: usize,
    pub end: usize,
}

/// How backslashes behave inside quotes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lexing {
    /// Backslash escapes inside `'...'`
    single_quote_escapes: bool,
    /// Backslash escapes inside `"..."`
    double_quote_escapes: bool,
}

impl Lexing {
    pub(crate) const fn all(dialect: Dialect) -> &'static [Self] {
        match dialect {
            // standard_conforming_strings on / off; "..." is always an identifier
            Dialect::Postgres => &[
                Self {
                    single_quote_escapes: false,
                    double_quote_escapes: false,
                },
                Self {
                    single_quote_escapes: true,
                    double_quote_escapes: false,
                },
            ],
            // default; ANSI_QUOTES ("..." is an identifier); NO_BACKSLASH_ESCAPES
            Dialect::MySql => &[
                Self {
                    single_quote_escapes: true,
                    double_quote_escapes: true,
                },
                Self {
                    single_quote_escapes: true,
                    double_quote_escapes: false,
                },
                Self {
                    single_quote_escapes: false,
                    double_quote_escapes: false,
                },
            ],
        }
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

struct Lexer<'a> {
    chars: &'a [char],
    pos: usize,
}

impl Lexer<'_> {
    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek(0) {
            self.pos += 1;
            if c == '\n' {
                break;
            }
        }
    }

    /// Skips a quoted run that started at `self.pos` (the opening quote). A doubled
    /// quote is an escaped quote; with `backslash`, so is any backslashed char.
    fn skip_quoted(&mut self, quote: char, backslash: bool) -> Result<(), AnalysisError> {
        self.pos += 1;
        loop {
            match self.peek(0) {
                None => return Err(AnalysisError::Unterminated),
                Some('\\') if backslash => self.pos += 2,
                Some(c) if c == quote => {
                    if self.peek(1) == Some(quote) {
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                        return Ok(());
                    }
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    /// Skips a quoted identifier starting at `self.pos` and returns its name
    /// (doubled quotes collapsed), uppercased.
    fn quoted_ident(&mut self, quote: char, backslash: bool) -> Result<String, AnalysisError> {
        let start = self.pos;
        self.skip_quoted(quote, backslash)?;
        let inner: String = self
            .chars
            .get(start + 1..self.pos - 1)
            .unwrap_or_default()
            .iter()
            .collect();
        let doubled = format!("{quote}{quote}");
        Ok(inner
            .replace(&doubled, &quote.to_string())
            .to_ascii_uppercase())
    }

    /// Skips a `/* ... */` comment starting at `self.pos`.
    fn skip_block_comment(&mut self, nested: bool) -> Result<(), AnalysisError> {
        self.pos += 2;
        let mut depth = 1usize;
        while depth > 0 {
            if self.peek(0).is_none() {
                return Err(AnalysisError::Unterminated);
            }
            if self.starts_with("*/") {
                depth -= 1;
                self.pos += 2;
            } else if nested && self.starts_with("/*") {
                depth += 1;
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        Ok(())
    }

    /// Postgres dollar quote tag (`$$` or `$tag$`) at `self.pos`, if any.
    fn dollar_tag(&self) -> Option<String> {
        let mut tag = String::from("$");
        let mut i = 1;
        loop {
            match self.peek(i) {
                Some('$') => {
                    tag.push('$');
                    return Some(tag);
                }
                Some(c) if (i == 1 && is_ident_start(c)) || (i > 1 && is_ident_char(c)) => {
                    tag.push(c);
                    i += 1;
                }
                _ => return None,
            }
        }
    }
}

pub(crate) fn tokenize(
    sql: &str,
    dialect: Dialect,
    lexing: Lexing,
) -> Result<Vec<Spanned>, AnalysisError> {
    let chars: Vec<char> = sql.chars().collect();
    let mut lx = Lexer {
        chars: &chars,
        pos: 0,
    };
    let mut tokens = vec![];
    // Inside a MySQL executable comment, whose body is code
    let mut in_executable_comment = false;

    while let Some(c) = lx.peek(0) {
        let start = lx.pos;
        let token = match c {
            c if c.is_whitespace() => {
                lx.pos += 1;
                None
            }
            '-' if lx.peek(1) == Some('-') => {
                // MySQL requires whitespace (or a control char) after `--`;
                // `1--1` is arithmetic there
                let is_comment = match dialect {
                    Dialect::Postgres => true,
                    Dialect::MySql => lx
                        .peek(2)
                        .is_none_or(|c| c.is_whitespace() || c.is_control()),
                };
                if is_comment {
                    lx.skip_line();
                    None
                } else {
                    lx.pos += 1;
                    Some(Token::Op('-'))
                }
            }
            '#' if dialect == Dialect::MySql => {
                lx.skip_line();
                None
            }
            '*' if in_executable_comment && lx.peek(1) == Some('/') => {
                in_executable_comment = false;
                lx.pos += 2;
                None
            }
            '/' if lx.peek(1) == Some('*') => {
                if dialect == Dialect::MySql && (lx.starts_with("/*!") || lx.starts_with("/*M!")) {
                    if in_executable_comment {
                        // MySQL doesn't nest them; don't guess
                        return Err(AnalysisError::Unterminated);
                    }
                    lx.pos += if lx.starts_with("/*!") { 3 } else { 4 };
                    while lx.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                        lx.pos += 1;
                    }
                    in_executable_comment = true;
                    Some(Token::Opaque)
                } else {
                    lx.skip_block_comment(dialect == Dialect::Postgres)?;
                    None
                }
            }
            '\'' => {
                lx.skip_quoted('\'', lexing.single_quote_escapes)?;
                Some(Token::Literal)
            }
            '"' => {
                let backslash = dialect == Dialect::MySql && lexing.double_quote_escapes;
                Some(Token::QuotedIdent(Some(lx.quoted_ident('"', backslash)?)))
            }
            '`' if dialect == Dialect::MySql => {
                Some(Token::QuotedIdent(Some(lx.quoted_ident('`', false)?)))
            }
            '$' if dialect == Dialect::Postgres => {
                if let Some(tag) = lx.dollar_tag() {
                    lx.pos += tag.chars().count();
                    loop {
                        if lx.peek(0).is_none() {
                            return Err(AnalysisError::Unterminated);
                        }
                        if lx.starts_with(&tag) {
                            lx.pos += tag.chars().count();
                            break;
                        }
                        lx.pos += 1;
                    }
                    Some(Token::Literal)
                } else {
                    // positional parameter or a lone `$`
                    lx.pos += 1;
                    while lx.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                        lx.pos += 1;
                    }
                    Some(Token::Other)
                }
            }
            ';' => {
                lx.pos += 1;
                Some(Token::Semicolon)
            }
            '(' => {
                lx.pos += 1;
                Some(Token::LParen)
            }
            ')' => {
                lx.pos += 1;
                Some(Token::RParen)
            }
            c if is_ident_start(c) => {
                while lx.peek(0).is_some_and(is_ident_char) {
                    lx.pos += 1;
                }
                let word: String = chars
                    .get(start..lx.pos)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                if dialect == Dialect::Postgres
                    && word.eq_ignore_ascii_case("e")
                    && lx.peek(0) == Some('\'')
                {
                    // Escape string: E'...' always honors backslashes
                    lx.skip_quoted('\'', true)?;
                    Some(Token::Literal)
                } else if dialect == Dialect::Postgres
                    && word.eq_ignore_ascii_case("u")
                    && lx.peek(0) == Some('&')
                    && matches!(lx.peek(1), Some('\'' | '"'))
                {
                    // Unicode escapes: U&'...' / U&"..."; backslash starts an
                    // escape sequence, never escapes the quote
                    lx.pos += 1;
                    if lx.peek(0) == Some('\'') {
                        lx.skip_quoted('\'', false)?;
                        Some(Token::Literal)
                    } else {
                        lx.skip_quoted('"', false)?;
                        Some(Token::QuotedIdent(None))
                    }
                } else {
                    Some(Token::Word(word.to_ascii_uppercase()))
                }
            }
            c if c.is_ascii_digit() => {
                while lx
                    .peek(0)
                    .is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '_')
                {
                    lx.pos += 1;
                }
                Some(Token::Other)
            }
            c => {
                lx.pos += 1;
                Some(Token::Op(c))
            }
        };
        if let Some(token) = token {
            tokens.push(Spanned {
                token,
                start,
                end: lx.pos,
            });
        }
    }

    if in_executable_comment {
        return Err(AnalysisError::Unterminated);
    }
    Ok(tokens)
}

fn analyze_tokens(tokens: &[Token]) -> Analysis {
    let statements: Vec<&[Token]> = tokens
        .split(|t| *t == Token::Semicolon)
        .filter(|s| !s.is_empty())
        .collect();
    Analysis {
        statement_count: statements.len(),
        read_only: statements.iter().all(|s| statement_is_read_only(s)),
    }
}

fn is_word(token: &Token, words: &[&str]) -> bool {
    matches!(token, Token::Word(w) if words.contains(&w.as_str()))
}

fn statement_is_read_only(tokens: &[Token]) -> bool {
    if tokens.contains(&Token::Opaque) {
        return false;
    }
    // `(SELECT ...) UNION (SELECT ...)`
    let tokens = match tokens.iter().position(|t| *t != Token::LParen) {
        Some(start) => tokens.get(start..).unwrap_or_default(),
        None => return false,
    };
    let Some(Token::Word(first)) = tokens.first() else {
        return false;
    };
    if !READ_ONLY_LEADERS.contains(&first.as_str()) {
        return false;
    }
    let rest = tokens.get(1..).unwrap_or_default();
    match first.as_str() {
        "SHOW" => true,
        "EXPLAIN" | "DESCRIBE" | "DESC" => explained_statement_is_read_only(rest),
        _ => !has_write_marker(rest),
    }
}

/// A call (`name(`) of a function in [`SIDE_EFFECT_FUNCTIONS`], or of a function
/// whose name can't be known lexically
fn is_side_effect_call(token: &Token, next: Option<&Token>) -> bool {
    match token {
        Token::Word(name) | Token::QuotedIdent(Some(name)) => {
            next == Some(&Token::LParen) && is_side_effect_function(name)
        }
        // `U&"…"(…)` or `U&"…" UESCAPE '!' (…)`
        Token::QuotedIdent(None) => {
            next == Some(&Token::LParen) || next.is_some_and(|t| is_word(t, &["UESCAPE"]))
        }
        _ => false,
    }
}

fn has_write_marker(tokens: &[Token]) -> bool {
    tokens.iter().enumerate().any(|(i, token)| {
        let next = |n: usize| tokens.get(i + n);
        is_word(token, WRITE_MARKERS)
            || is_side_effect_call(token, next(1))
            // MariaDB `NEXT VALUE FOR seq`
            || (is_word(token, &["NEXT"])
                && next(1).is_some_and(|t| is_word(t, &["VALUE"]))
                && next(2).is_some_and(|t| is_word(t, &["FOR"])))
            // FOR SHARE / FOR KEY SHARE
            || (is_word(token, &["FOR"])
                && (next(1).is_some_and(|t| is_word(t, &["SHARE"]))
                    || (next(1).is_some_and(|t| is_word(t, &["KEY"]))
                        && next(2).is_some_and(|t| is_word(t, &["SHARE"])))))
            // LOCK IN SHARE MODE
            || (is_word(token, &["LOCK"])
                && next(1).is_some_and(|t| is_word(t, &["IN"]))
                && next(2).is_some_and(|t| is_word(t, &["SHARE"])))
    })
}

/// Plain `EXPLAIN` only plans; `EXPLAIN ANALYZE` executes its statement.
fn explained_statement_is_read_only(tokens: &[Token]) -> bool {
    if !tokens.iter().any(|t| is_word(t, &["ANALYZE", "ANALYSE"])) {
        return true;
    }
    let Some(start) = tokens
        .iter()
        .position(|t| is_word(t, &["SELECT", "WITH", "VALUES", "TABLE"]))
    else {
        return false;
    };
    if tokens
        .get(..start)
        .unwrap_or_default()
        .iter()
        .any(|t| is_word(t, EXPLAIN_WRITE_TARGETS))
    {
        return false;
    }
    statement_is_read_only(tokens.get(start..).unwrap_or_default())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pg(sql: &str) -> Analysis {
        analyze(sql, Dialect::Postgres).unwrap()
    }

    fn my(sql: &str) -> Analysis {
        analyze(sql, Dialect::MySql).unwrap()
    }

    fn both(sql: &str) -> (Analysis, Analysis) {
        (pg(sql), my(sql))
    }

    fn read_only_in_both(sql: &str) -> bool {
        let (p, m) = both(sql);
        assert_eq!(p.statement_count, 1, "pg statement count for {sql:?}");
        assert_eq!(m.statement_count, 1, "mysql statement count for {sql:?}");
        assert_eq!(p.read_only, m.read_only, "dialects disagree on {sql:?}");
        p.read_only
    }

    #[test]
    fn plain_reads() {
        for sql in [
            "SELECT 1",
            "select * from users",
            "SeLeCt now()",
            "SHOW TABLES",
            "show search_path",
            "EXPLAIN SELECT * FROM t",
            "DESCRIBE users",
            "DESC users",
            "VALUES (1, 2), (3, 4)",
            "TABLE users",
            "(SELECT 1) UNION (SELECT 2)",
            "SELECT * FROM t WHERE name = 'x' ORDER BY id LIMIT 10",
            "SELECT replace(name, 'a', 'b') FROM t",
            "SELECT substring(name FROM 1 FOR 3) FROM t",
        ] {
            assert!(read_only_in_both(sql), "{sql}");
        }
    }

    #[test]
    fn plain_writes() {
        for sql in [
            "INSERT INTO t VALUES (1)",
            "update t set a = 1",
            "DELETE FROM t",
            "DROP TABLE t",
            "TRUNCATE t",
            "CREATE TABLE t (id int)",
            "ALTER TABLE t ADD COLUMN x int",
            "GRANT ALL ON t TO bob",
            "SET search_path = foo",
            "BEGIN",
            "COMMIT",
            "CALL proc()",
            "VACUUM",
            "COPY t FROM STDIN",
            "REPLACE INTO t VALUES (1)",
            "USE otherdb",
            "MERGE INTO t USING s ON t.id = s.id WHEN MATCHED THEN DELETE",
            "LOCK TABLE t",
        ] {
            assert!(!read_only_in_both(sql), "{sql}");
        }
    }

    #[test]
    fn leading_whitespace_and_comments_are_skipped() {
        assert!(read_only_in_both("   \n\t  SELECT 1"));
        assert!(read_only_in_both("-- hello\nSELECT 1"));
        assert!(read_only_in_both("/* hello */ SELECT 1"));
        assert!(read_only_in_both(
            "/* multi\nline */\n-- and more\n  select 1"
        ));
        assert!(!read_only_in_both("-- SELECT\nDELETE FROM t"));
        assert!(!read_only_in_both("/* SELECT */ DELETE FROM t"));
        assert!(read_only_in_both("SELECT 1 -- DELETE FROM t"));
        assert!(read_only_in_both("SELECT /* ; DELETE FROM t; */ 1"));
    }

    #[test]
    fn mysql_hash_comments() {
        let m = my("# comment ; DELETE\nSELECT 1");
        assert_eq!(m.statement_count, 1);
        assert!(m.read_only);
        // `#` is an operator in Postgres, not a comment
        let p = pg("SELECT 1 # 2");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
    }

    #[test]
    fn mysql_double_dash_needs_whitespace() {
        // MySQL: `1--1` is arithmetic, so the `;` ends a statement
        let m = my("SELECT 1--1; DELETE FROM t");
        assert_eq!(m.statement_count, 2);
        assert!(!m.read_only);
        // Postgres: `--` always starts a comment
        let p = pg("SELECT 1--1; DELETE FROM t");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
    }

    #[test]
    fn postgres_nested_comments() {
        let p = pg("/* outer /* inner */ still comment; DELETE */ SELECT 1");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
        // MySQL comments don't nest: the comment ends at the first `*/`
        let m = my("/* outer /* inner */ SELECT 1");
        assert!(m.read_only);
    }

    #[test]
    fn mysql_executable_comments_are_code() {
        let m = my("SELECT 1 /*!50000 ; DELETE FROM t */");
        assert_eq!(m.statement_count, 2);
        assert!(!m.read_only);
        assert!(!my("SELECT /*!40001 SQL_NO_CACHE */ 1").read_only);
        // optimizer hints are just comments
        assert!(my("SELECT /*+ MAX_EXECUTION_TIME(1000) */ 1").read_only);
        assert!(analyze("SELECT /*! 1", Dialect::MySql).is_err());
    }

    #[test]
    fn case_insensitive_keywords() {
        assert!(read_only_in_both("sElEcT 1"));
        assert!(!read_only_in_both("dElEtE from t"));
        assert!(!read_only_in_both("select * from t for UpDaTe"));
    }

    #[test]
    fn ctes() {
        assert!(read_only_in_both(
            "WITH a AS (SELECT 1 AS x) SELECT * FROM a"
        ));
        assert!(read_only_in_both(
            "with recursive r(n) as (select 1 union all select n + 1 from r where n < 5) select * from r"
        ));
        assert!(!read_only_in_both(
            "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d"
        ));
        assert!(!read_only_in_both(
            "WITH a AS (SELECT 1) INSERT INTO t SELECT * FROM a"
        ));
        assert!(!read_only_in_both(
            "WITH a AS (SELECT 1) UPDATE t SET x = 1"
        ));
        assert!(!read_only_in_both(
            "WITH a AS (SELECT id FROM s) DELETE FROM t WHERE id IN (SELECT id FROM a)"
        ));
        assert!(!read_only_in_both(
            "WITH a AS (SELECT 1) MERGE INTO t USING a ON true WHEN MATCHED THEN DO NOTHING"
        ));
        // keywords inside literals don't count
        assert!(read_only_in_both(
            "WITH a AS (SELECT 'DELETE' AS x) SELECT * FROM a"
        ));
    }

    #[test]
    fn locking_reads_are_writes() {
        for sql in [
            "SELECT * FROM t FOR UPDATE",
            "SELECT * FROM t WHERE id = 1 FOR UPDATE NOWAIT",
            "SELECT * FROM t FOR NO KEY UPDATE",
            "SELECT * FROM t FOR SHARE",
            "SELECT * FROM t FOR KEY SHARE SKIP LOCKED",
            "SELECT * FROM t LOCK IN SHARE MODE",
            "(SELECT * FROM t FOR UPDATE)",
            "WITH a AS (SELECT * FROM t FOR UPDATE) SELECT * FROM a",
        ] {
            assert!(!read_only_in_both(sql), "{sql}");
        }
    }

    #[test]
    fn select_into_is_a_write() {
        assert!(!read_only_in_both("SELECT * INTO new_table FROM t"));
        assert!(!read_only_in_both("SELECT * FROM t INTO OUTFILE '/tmp/x'"));
        assert!(!read_only_in_both("SELECT 1 INTO @x"));
    }

    #[test]
    fn explain_analyze_executes() {
        assert!(read_only_in_both("EXPLAIN DELETE FROM t"));
        assert!(read_only_in_both("EXPLAIN ANALYZE SELECT * FROM t"));
        assert!(read_only_in_both(
            "EXPLAIN (ANALYZE, BUFFERS) SELECT * FROM t"
        ));
        assert!(!read_only_in_both("EXPLAIN ANALYZE DELETE FROM t"));
        assert!(!read_only_in_both("EXPLAIN (ANALYZE) UPDATE t SET x = 1"));
        assert!(!read_only_in_both(
            "EXPLAIN ANALYZE INSERT INTO t SELECT * FROM s"
        ));
        assert!(!read_only_in_both(
            "EXPLAIN ANALYZE CREATE TABLE x AS SELECT 1"
        ));
        assert!(!read_only_in_both(
            "EXPLAIN ANALYZE SELECT * FROM t FOR UPDATE"
        ));
        assert!(!read_only_in_both(
            "EXPLAIN ANALYZE WITH d AS (DELETE FROM t RETURNING 1) SELECT * FROM d"
        ));
        assert!(!read_only_in_both("EXPLAIN ANALYZE EXECUTE stmt"));
    }

    #[test]
    fn statement_counting() {
        assert_eq!(pg("SELECT 1").statement_count, 1);
        assert_eq!(pg("SELECT 1;").statement_count, 1);
        assert_eq!(pg("SELECT 1 ;  \n -- trailing\n").statement_count, 1);
        assert_eq!(pg(";;SELECT 1;;").statement_count, 1);
        assert_eq!(pg("SELECT 1; SELECT 2").statement_count, 2);
        assert_eq!(my("SELECT 1; SELECT 2;").statement_count, 2);
        assert_eq!(pg("").statement_count, 0);
        assert_eq!(pg("   ").statement_count, 0);
        assert_eq!(pg("-- only a comment").statement_count, 0);
        assert_eq!(my("/* nothing */ ;").statement_count, 0);
        let multi = pg("SELECT 1; DELETE FROM t");
        assert_eq!(multi.statement_count, 2);
        assert!(!multi.read_only);
    }

    #[test]
    fn semicolons_inside_literals() {
        for sql in [
            "SELECT 'a;b'",
            "SELECT 'it''s; fine'",
            "SELECT \"weird;column\" FROM t",
            "SELECT 'DELETE FROM t; DROP TABLE t'",
        ] {
            assert!(read_only_in_both(sql), "{sql}");
        }
        let m = my("SELECT `semi;colon` FROM t");
        assert_eq!(m.statement_count, 1);
        assert!(m.read_only);
        let m = my("SELECT 'a\\'; still in the string'");
        assert_eq!(m.statement_count, 1);
    }

    #[test]
    fn postgres_dollar_quotes() {
        let p = pg("SELECT $$; DELETE FROM t; $$");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
        let p = pg("SELECT $body$ it's $$ nested; $body$");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
        // `$1` is a parameter, not a quote
        let p = pg("SELECT $1; DELETE FROM t");
        assert_eq!(p.statement_count, 2);
        // a `$` inside an identifier doesn't start a quote
        let p = pg("SELECT a$b$ FROM t; DELETE FROM t");
        assert_eq!(p.statement_count, 2);
        assert!(analyze("SELECT $x$ unterminated", Dialect::Postgres).is_err());
    }

    #[test]
    fn postgres_escape_strings() {
        // E'' always honors backslashes, so the quote is escaped
        let p = pg(r"SELECT E'\'; DELETE FROM t; --'");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
    }

    #[test]
    fn backslash_ambiguity_takes_the_cautious_reading() {
        // With backslash escapes this is one string; without, the string ends at
        // `\'` and a DELETE follows. Either reading may be what the server does.
        let sql = r"SELECT 'a\'; DELETE FROM t; -- '";
        let m = my(sql);
        assert_eq!(m.statement_count, 2);
        assert!(!m.read_only);
        let p = pg(sql);
        assert_eq!(p.statement_count, 2);
        assert!(!p.read_only);
        // MySQL "..." as a string with escapes vs an ANSI_QUOTES identifier
        let m = my(r#"SELECT "a\"; DELETE FROM t; -- ""#);
        assert_eq!(m.statement_count, 2);
        // a trailing backslash is fine where backslashes are literal
        let p = pg(r"SELECT 'C:\'");
        assert_eq!(p.statement_count, 1);
        assert!(p.read_only);
    }

    #[test]
    fn unterminated_input() {
        assert!(analyze("SELECT 'abc", Dialect::Postgres).is_err());
        assert!(analyze("SELECT 'abc", Dialect::MySql).is_err());
        assert!(analyze("SELECT \"abc", Dialect::Postgres).is_err());
        assert!(analyze("SELECT `abc", Dialect::MySql).is_err());
        assert!(analyze("SELECT 1 /* abc", Dialect::Postgres).is_err());
        assert!(analyze("SELECT 1 /* /* */", Dialect::Postgres).is_err());
    }

    #[test]
    fn statement_not_starting_with_a_keyword_is_a_write() {
        assert!(!read_only_in_both("'abc'"));
        assert!(!read_only_in_both("(DELETE FROM t)"));
        assert!(!read_only_in_both("((("));
    }

    #[test]
    fn side_effect_functions_are_writes() {
        for sql in [
            "SELECT pg_terminate_backend(123)",
            "SELECT pg_cancel_backend(pid) FROM pg_stat_activity",
            "SELECT nextval('s')",
            "SELECT setval('s', 10)",
            "SELECT pg_advisory_lock(1)",
            "SELECT pg_try_advisory_xact_lock(1)",
            "SELECT pg_advisory_unlock_all()",
            "SELECT lo_import('/etc/passwd')",
            "SELECT lo_unlink(1234)",
            "SELECT dblink_exec('dbname=x', 'DELETE FROM t')",
            "SELECT * FROM dblink('dbname=x', 'SELECT 1') AS t(a int)",
            "SELECT pg_reload_conf()",
            "SELECT pg_rotate_logfile()",
            "SELECT set_config('search_path', 'x', false)",
            "SELECT pg_switch_wal()",
            "SELECT pg_create_logical_replication_slot('s', 'pgoutput')",
            "SELECT pg_create_physical_replication_slot('s')",
            "SELECT pg_drop_replication_slot('s')",
            "SELECT pg_promote()",
            "SELECT pg_sleep(10)",
            "SELECT pg_sleep_for('1 minute')",
            "SELECT pg_read_file('/etc/passwd')",
            "SELECT pg_read_binary_file('x')",
            "SELECT pg_ls_dir('.')",
            "SELECT query_to_xml('DELETE FROM t RETURNING *', true, false, '')",
            "SELECT pg_notify('ch', 'x')",
            "SELECT GET_LOCK('l', 10)",
            "SELECT release_lock('l')",
            "SELECT SLEEP(5)",
            "SELECT BENCHMARK(1000000, MD5('x'))",
            "SELECT LOAD_FILE('/etc/passwd')",
            "SELECT NEXT VALUE FOR s",
            // spellings
            "SELECT PG_TERMINATE_BACKEND(1)",
            "SELECT pg_catalog.pg_terminate_backend(1)",
            "SELECT \"pg_catalog\".\"pg_terminate_backend\"(1)",
            "SELECT \"nextval\"('s')",
            "SELECT nextval ('s')",
            "SELECT nextval /* hi */ ('s')",
            // anywhere in the statement
            "SELECT * FROM t WHERE id = nextval('s')",
            "WITH x AS (SELECT pg_sleep(1)) SELECT * FROM x",
            "VALUES (nextval('s'))",
            "(SELECT 1) UNION (SELECT pg_terminate_backend(2))",
            "EXPLAIN ANALYZE SELECT pg_sleep(1)",
        ] {
            assert!(!read_only_in_both(sql), "{sql}");
        }
        // MySQL backticks
        assert!(!my("SELECT `sleep`(1)").read_only);
        // Postgres U& identifiers can't be decoded lexically: any call is a write
        assert!(!pg(r#"SELECT U&"\006Eextval"('s')"#).read_only);
        assert!(!pg(r#"SELECT U&"!006Eextval" UESCAPE '!' ('s')"#).read_only);
        assert!(pg(r#"SELECT U&"col" FROM t"#).read_only);
    }

    #[test]
    fn side_effect_names_outside_calls_are_fine() {
        for sql in [
            "SELECT 'pg_terminate_backend(1)'",
            "SELECT nextval FROM t",
            "SELECT \"nextval\" FROM t",
            "SELECT currval('s')",
            "SELECT lastval()",
            "SELECT lower(name) FROM t",
            "SELECT * FROM pg_stat_activity",
            "SELECT * FROM t -- pg_sleep(1)",
            "SELECT pg_size_pretty(pg_database_size('x'))",
            // plain EXPLAIN doesn't run the call
            "EXPLAIN SELECT pg_terminate_backend(1)",
            "SHOW lock_timeout",
        ] {
            assert!(read_only_in_both(sql), "{sql}");
        }
        assert!(pg("SELECT $$pg_sleep(1)$$").read_only);
    }

    #[test]
    fn side_effect_list_matching() {
        assert!(is_side_effect_function("nextval"));
        assert!(is_side_effect_function("NextVal"));
        assert!(is_side_effect_function("pg_advisory_xact_lock_shared"));
        assert!(is_side_effect_function("lo_from_bytea"));
        assert!(is_side_effect_function("dblink"));
        assert!(!is_side_effect_function("lower"));
        assert!(!is_side_effect_function("currval"));
        assert!(!is_side_effect_function("pg_backend_pid"));
        assert!(!is_side_effect_function("next"));
    }

    #[test]
    fn copy_and_select_into_variants_are_writes() {
        for sql in [
            "COPY t TO PROGRAM 'rm -rf /'",
            "COPY (SELECT 1) TO '/tmp/x'",
            "SELECT * INTO TEMP t2 FROM t",
            "SELECT * FROM t INTO DUMPFILE '/tmp/x'",
            "SELECT 1 INTO OUTFILE '/tmp/x'",
        ] {
            assert!(!read_only_in_both(sql), "{sql}");
        }
    }
}
