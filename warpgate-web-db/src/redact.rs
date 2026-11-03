//! Keeps passwords out of the logs: statement text is logged, so literal
//! passwords in it are replaced with `'***'` first.
//!
//! Covered: `CREATE / ALTER USER | ROLE ... [ENCRYPTED] PASSWORD '…'`,
//! MySQL `IDENTIFIED BY '…'` / `IDENTIFIED WITH plugin BY | AS '…'` (every
//! literal after `IDENTIFIED` is masked, so a typo there doesn't leak either),
//! `… REPLACE '<current password>'`, `SET PASSWORD [FOR u] = '…'` / `PASSWORD('…')`,
//! `… OPTIONS (password '…')` (user mappings, servers), `SOURCE_PASSWORD = '…'` /
//! `MASTER_PASSWORD = '…'`, a literal compared with a `password` column, and
//! connection strings with `password=…` in them. Secrets passed to other
//! functions (`pgp_sym_encrypt(…, 'key')`) are not.
//!
//! The text is lexed like [`crate::classify`] does, under every plausible quoting
//! mode, and the union of what each reading considers a secret is replaced.

use crate::classify::{Dialect, Lexing, Spanned, Token, tokenize};

const MASK: &str = "'***'";

/// Statement text that is safe to log
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    /// The secrets that were masked, as written in the statement (without
    /// quotes), to mask them in error messages that echo the statement
    secrets: Vec<String>,
}

impl Redacted {
    /// Masks the statement's secrets in other text (e.g. a server error message
    /// quoting part of the statement)
    pub fn scrub(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for secret in &self.secrets {
            if secret.chars().count() >= 2 {
                text = text.replace(secret.as_str(), "***");
            }
        }
        text
    }
}

impl std::fmt::Display for Redacted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

/// Words that suggest a statement carries a password, for input that can't be
/// lexed at all
const SUSPICIOUS: &[&str] = &["PASSWORD", "IDENTIFIED"];

pub fn redact_secrets(sql: &str, dialect: Dialect) -> Redacted {
    let chars: Vec<char> = sql.chars().collect();
    let mut ranges: Vec<(usize, usize)> = vec![];
    let mut lexed = false;
    for lexing in Lexing::all(dialect) {
        let Ok(tokens) = tokenize(sql, dialect, *lexing) else {
            continue;
        };
        lexed = true;
        for statement in tokens.split(|t| t.token == Token::Semicolon) {
            ranges.extend(secret_ranges(statement, &chars));
        }
    }

    if !lexed {
        let upper = sql.to_ascii_uppercase();
        if SUSPICIOUS.iter().any(|w| upper.contains(w)) {
            return Redacted {
                text: "<not logged: unterminated statement that may contain a password>".to_owned(),
                secrets: vec![],
            };
        }
        return Redacted {
            text: sql.to_owned(),
            secrets: vec![],
        };
    }
    if ranges.is_empty() {
        return Redacted {
            text: sql.to_owned(),
            secrets: vec![],
        };
    }

    // Readings may disagree on where a literal ends; mask the union
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = vec![];
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start < last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }

    let slice = |start: usize, end: usize| -> String {
        chars.get(start..end).unwrap_or_default().iter().collect()
    };
    let mut text = String::with_capacity(sql.len());
    let mut secrets = vec![];
    let mut pos = 0;
    for (start, end) in merged {
        text.push_str(&slice(pos, start));
        text.push_str(MASK);
        secrets.push(literal_body(&slice(start, end)));
        pos = end;
    }
    text.push_str(&slice(pos, chars.len()));
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    Redacted { text, secrets }
}

/// A literal's text without its delimiters (and `E` / `U&` prefix)
fn literal_body(literal: &str) -> String {
    let rest = literal
        .strip_prefix(['E', 'e'])
        .filter(|r| r.starts_with('\''))
        .or_else(|| {
            literal
                .strip_prefix("U&")
                .or_else(|| literal.strip_prefix("u&"))
        })
        .unwrap_or(literal);
    if rest.starts_with('$')
        && let Some(tag_end) = rest.get(1..).and_then(|r| r.find('$'))
    {
        let tag_len = tag_end + 2;
        if rest.len() >= tag_len * 2 {
            return rest
                .get(tag_len..rest.len() - tag_len)
                .unwrap_or_default()
                .to_owned();
        }
    }
    let mut body = rest.chars();
    body.next();
    body.next_back();
    body.as_str().to_owned()
}

/// Tokens that may sit between a keyword and its literal: `=`, `(`, charset
/// introducers (`_utf8mb4'…'`, `N'…'`)
fn is_filler(token: &Token) -> bool {
    match token {
        Token::Op('=') | Token::LParen => true,
        Token::Word(w) => w == "N" || w.starts_with('_'),
        _ => false,
    }
}

fn is_word(token: &Token, word: &str) -> bool {
    matches!(token, Token::Word(w) if w == word)
}

/// Char ranges of the password literals in one statement
fn secret_ranges(statement: &[Spanned], chars: &[char]) -> Vec<(usize, usize)> {
    let identified = statement
        .iter()
        .position(|t| is_word(&t.token, "IDENTIFIED"));
    let mentions_password = statement
        .iter()
        .any(|t| matches!(&t.token, Token::Word(w) if w.ends_with("PASSWORD")));
    // SET PASSWORD [FOR user] = '…'
    let set_password = matches!(
        statement,
        [first, second, ..] if is_word(&first.token, "SET") && is_word(&second.token, "PASSWORD")
    );

    let mut ranges = vec![];
    for (i, spanned) in statement.iter().enumerate() {
        // MySQL "…" is a string unless ANSI_QUOTES is on
        if !matches!(spanned.token, Token::Literal | Token::QuotedIdent(_)) {
            continue;
        }
        let before = statement.get(..i).unwrap_or_default();
        let keyword = before
            .iter()
            .rev()
            .find(|t| !is_filler(&t.token))
            .map(|t| &t.token);
        let after_equals = before
            .iter()
            .rev()
            .find(|t| !matches!(&t.token, Token::Word(w) if w == "N" || w.starts_with('_')))
            .is_some_and(|t| t.token == Token::Op('='));
        let secret = identified.is_some_and(|at| at < i)
            || (set_password && after_equals)
            || match keyword {
                // PASSWORD, ENCRYPTED PASSWORD, SOURCE_PASSWORD, MASTER_PASSWORD
                Some(Token::Word(w)) if w.ends_with("PASSWORD") => true,
                // SET PASSWORD = '…' REPLACE '<current>'
                Some(Token::Word(w)) if w == "REPLACE" => mentions_password,
                _ => false,
            };
        let text: String = chars
            .get(spanned.start..spanned.end)
            .unwrap_or_default()
            .iter()
            .collect();
        if secret || is_connection_string(&text) {
            ranges.push((spanned.start, spanned.end));
        }
    }
    ranges
}

/// A libpq / dblink style connection string with a password
fn is_connection_string(literal: &str) -> bool {
    let lower = literal.to_ascii_lowercase();
    lower.match_indices("password").any(|(at, word)| {
        lower
            .get(at + word.len()..)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pg(sql: &str) -> String {
        redact_secrets(sql, Dialect::Postgres).text
    }

    fn my(sql: &str) -> String {
        redact_secrets(sql, Dialect::MySql).text
    }

    #[test]
    fn postgres_role_passwords() {
        assert_eq!(
            pg("CREATE USER bob PASSWORD 'hunter2'"),
            "CREATE USER bob PASSWORD '***'"
        );
        assert_eq!(
            pg("alter role bob with encrypted password 'md5abc' valid until '2030-01-01'"),
            "alter role bob with encrypted password '***' valid until '2030-01-01'"
        );
        assert_eq!(
            pg("CREATE ROLE r LOGIN PASSWORD 'it''s; a -- secret'; SELECT 1"),
            "CREATE ROLE r LOGIN PASSWORD '***'; SELECT 1"
        );
        assert_eq!(
            pg("ALTER USER bob PASSWORD $$dollar's$$"),
            "ALTER USER bob PASSWORD '***'"
        );
        assert_eq!(
            pg("ALTER USER bob PASSWORD $pw$a$$b$pw$ VALID UNTIL 'infinity'"),
            "ALTER USER bob PASSWORD '***' VALID UNTIL 'infinity'"
        );
        assert_eq!(
            pg(r"ALTER USER bob PASSWORD E'a\'b'"),
            "ALTER USER bob PASSWORD '***'"
        );
        assert_eq!(
            pg("ALTER USER bob PASSWORD U&'d\\0061t\\+000061'"),
            "ALTER USER bob PASSWORD '***'"
        );
        assert_eq!(
            pg("ALTER USER bob PASSWORD NULL"),
            "ALTER USER bob PASSWORD NULL"
        );
    }

    #[test]
    fn backslash_ambiguity_masks_the_longest_reading() {
        // Only the standard_conforming_strings reading lexes at all
        let sql = r"ALTER USER bob PASSWORD 'a\' VALID UNTIL 'x'";
        assert_eq!(pg(sql), "ALTER USER bob PASSWORD '***' VALID UNTIL 'x'");
        // Both readings lex; the backslash one has the longer literal
        assert_eq!(
            my(r"SET PASSWORD = 'a\'b' -- '"),
            "SET PASSWORD = '***' -- '"
        );
        assert_eq!(
            pg(r"ALTER USER bob PASSWORD 'a\'b' -- '"),
            "ALTER USER bob PASSWORD '***' -- '"
        );
        let out = my(r"CREATE USER u IDENTIFIED BY 'p\'w'");
        assert_eq!(out, "CREATE USER u IDENTIFIED BY '***'");
    }

    #[test]
    fn mysql_identified_by() {
        assert_eq!(
            my("CREATE USER 'u'@'%' IDENTIFIED BY 's3cret'"),
            "CREATE USER 'u'@'%' IDENTIFIED BY '***'"
        );
        assert_eq!(
            my("ALTER USER u@localhost IDENTIFIED BY \"dq\" PASSWORD EXPIRE"),
            "ALTER USER u@localhost IDENTIFIED BY '***' PASSWORD EXPIRE"
        );
        assert_eq!(
            my("CREATE USER u IDENTIFIED WITH caching_sha2_password BY 'pw'"),
            "CREATE USER u IDENTIFIED WITH caching_sha2_password BY '***'"
        );
        assert_eq!(
            my("CREATE USER u IDENTIFIED WITH mysql_native_password AS '*ABCDEF'"),
            "CREATE USER u IDENTIFIED WITH mysql_native_password AS '***'"
        );
        assert_eq!(
            my("ALTER USER u IDENTIFIED BY 'new' REPLACE 'old' RETAIN CURRENT PASSWORD"),
            "ALTER USER u IDENTIFIED BY '***' REPLACE '***' RETAIN CURRENT PASSWORD"
        );
        assert_eq!(
            my("CREATE USER u IDENTIFIED BY _utf8mb4'pw' , v IDENTIFIED BY N'pw2'"),
            "CREATE USER u IDENTIFIED BY _utf8mb4'***' , v IDENTIFIED BY N'***'"
        );
        // a typo doesn't leak it
        assert_eq!(
            my("CREATE USER u IDENTIFIED BYE 'pw'"),
            "CREATE USER u IDENTIFIED BYE '***'"
        );
        assert_eq!(
            my("CREATE USER u IDENTIFIED BY 'a', 'v'@'h' IDENTIFIED BY 'b'"),
            "CREATE USER u IDENTIFIED BY '***', '***'@'***' IDENTIFIED BY '***'"
        );
        assert_eq!(
            my("GRANT SELECT ON *.* TO u IDENTIFIED BY 'x' # comment 'no'"),
            "GRANT SELECT ON *.* TO u IDENTIFIED BY '***' # comment 'no'"
        );
    }

    #[test]
    fn mysql_set_password() {
        assert_eq!(my("SET PASSWORD = 'abc'"), "SET PASSWORD = '***'");
        assert_eq!(
            my("SET PASSWORD FOR 'u'@'h' = 'abc' REPLACE 'old'"),
            "SET PASSWORD FOR 'u'@'h' = '***' REPLACE '***'"
        );
        assert_eq!(
            my("SET PASSWORD FOR u = PASSWORD('abc')"),
            "SET PASSWORD FOR u = PASSWORD('***')"
        );
        assert_eq!(
            my("CHANGE REPLICATION SOURCE TO SOURCE_USER='r', SOURCE_PASSWORD='pw'"),
            "CHANGE REPLICATION SOURCE TO SOURCE_USER='r', SOURCE_PASSWORD='***'"
        );
        assert_eq!(my(r"SET PASSWORD = 'it\'s'"), "SET PASSWORD = '***'");
    }

    #[test]
    fn options_and_connection_strings() {
        assert_eq!(
            pg("CREATE USER MAPPING FOR bob SERVER s OPTIONS (user 'bob', password 'pw')"),
            "CREATE USER MAPPING FOR bob SERVER s OPTIONS (user 'bob', password '***')"
        );
        assert_eq!(
            pg("SELECT dblink_connect('host=db user=u password=pw dbname=x')"),
            "SELECT dblink_connect('***')"
        );
        assert_eq!(
            pg("CREATE SUBSCRIPTION s CONNECTION 'host=x password = pw' PUBLICATION p"),
            "CREATE SUBSCRIPTION s CONNECTION '***' PUBLICATION p"
        );
        assert_eq!(
            pg("SELECT * FROM users WHERE password = 'hash'"),
            "SELECT * FROM users WHERE password = '***'"
        );
    }

    #[test]
    fn leaves_other_statements_alone() {
        for sql in [
            "SELECT 'password' AS x",
            "SELECT * FROM t WHERE name = 'bob' ORDER BY 'x'",
            "SELECT replace(password, 'a', 'b') FROM t",
            "INSERT INTO t (a) VALUES ('IDENTIFIED BY x')",
            "-- PASSWORD 'x'\nSELECT 1",
            "",
        ] {
            assert_eq!(pg(sql), sql);
            assert_eq!(my(sql), sql);
        }
    }

    #[test]
    fn unterminated_input() {
        assert_eq!(
            pg("ALTER USER bob PASSWORD 'oops"),
            "<not logged: unterminated statement that may contain a password>"
        );
        assert_eq!(pg("SELECT 'oops"), "SELECT 'oops");
    }

    #[test]
    fn scrubs_error_messages() {
        let r = redact_secrets("ALTER USER u IDENTIFIED BY 'hunter2' BOGUS", Dialect::MySql);
        assert_eq!(
            r.scrub("You have an error near 'BOGUS' ... 'hunter2' BOGUS' at line 1"),
            "You have an error near 'BOGUS' ... '***' BOGUS' at line 1"
        );
        let r = redact_secrets("ALTER USER bob PASSWORD $x$pa$$ss$x$ x", Dialect::Postgres);
        assert_eq!(r.scrub("near pa$$ss"), "near ***");
        let r = redact_secrets("SELECT 1", Dialect::Postgres);
        assert_eq!(r.scrub("anything"), "anything");
    }
}
