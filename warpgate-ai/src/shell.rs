//! A small, forgiving lexer for POSIX-ish shell command lines.
//!
//! It is not a shell parser: it only recovers enough structure (simple
//! commands, pipelines, redirections, quoting, substitutions, here-documents)
//! for [`crate::risk`] to look at command names and arguments the way the
//! shell would see them. Anything it does not understand is kept as a plain
//! word, which makes the classifier err on the side of the unknown-command
//! rule rather than miss a command.
#![allow(
    clippy::match_same_arms,
    reason = "cases read in the order the shell grammar lists them"
)]

use std::fmt::Write as _;

/// A word with quotes removed
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Word {
    pub text: String,
    /// Contains an unquoted glob character (`*`, `?`, `[`)
    pub glob: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// The operator without a leading fd number: `>`, `>>`, `>|`, `&>`, `<`, `<<<`, …
    pub op: String,
    pub target: Word,
}

impl Redirect {
    pub fn writes(&self) -> bool {
        self.op.contains('>') && !self.op.ends_with('&')
    }

    pub fn appends(&self) -> bool {
        self.op.contains(">>")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SimpleCommand {
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
    /// stdout feeds the next command (`|`)
    pub piped_into_next: bool,
    /// stdin comes from the previous command (`|`)
    pub piped_from_prev: bool,
    /// Index of the pipeline this command belongs to
    pub pipeline: usize,
}

impl SimpleCommand {
    pub fn reads_stdin_redirect(&self) -> bool {
        self.redirects.iter().any(|r| r.op.starts_with('<'))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Lexed {
    pub commands: Vec<SimpleCommand>,
    /// Bodies of `$(…)`, `` `…` ``, `<(…)` and `>(…)`
    pub substitutions: Vec<String>,
    /// A command is sent to the background with `&`
    pub background: bool,
}

impl Lexed {
    /// Number of separate statements (pipelines) in the line
    pub fn statements(&self) -> usize {
        let mut pipelines: Vec<usize> = self.commands.iter().map(|c| c.pipeline).collect();
        pipelines.dedup();
        pipelines.len()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Sep {
    /// `;`, `&`, `&&`, `||`, newline, parentheses
    End,
    Pipe,
}

struct Lexer<'a> {
    chars: &'a [char],
    pos: usize,
    out: Lexed,
    current: SimpleCommand,
    word: Option<Word>,
    pending_redirect: Option<String>,
    pending_heredocs: Vec<(String, bool)>,
    heredoc_next_word: Option<bool>,
    pipeline: usize,
}

const MAX_SUBSTITUTIONS: usize = 64;

pub fn lex(input: &str) -> Lexed {
    let chars: Vec<char> = input.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        pos: 0,
        out: Lexed::default(),
        current: SimpleCommand::default(),
        word: None,
        pending_redirect: None,
        pending_heredocs: vec![],
        heredoc_next_word: None,
        pipeline: 0,
    };
    lexer.run();
    lexer.out
}

impl Lexer<'_> {
    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn word_mut(&mut self) -> &mut Word {
        self.word.get_or_insert_with(Word::default)
    }

    fn push_char(&mut self, c: char) {
        self.word_mut().text.push(c);
    }

    fn push_substitution(&mut self, body: String) {
        if self.out.substitutions.len() < MAX_SUBSTITUTIONS {
            self.out.substitutions.push(body);
        }
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else {
            return;
        };
        if let Some(strip_tabs) = self.heredoc_next_word.take() {
            self.pending_heredocs.push((word.text.clone(), strip_tabs));
        }
        if let Some(op) = self.pending_redirect.take() {
            self.current.redirects.push(Redirect { op, target: word });
        } else {
            self.current.words.push(word);
        }
    }

    fn end_command(&mut self, sep: &Sep) {
        self.end_word();
        // A redirection operator without a target is dropped
        self.pending_redirect = None;
        let piped = *sep == Sep::Pipe;
        let mut command = std::mem::take(&mut self.current);
        command.pipeline = self.pipeline;
        command.piped_into_next = piped;
        let has_content = !command.words.is_empty() || !command.redirects.is_empty();
        if has_content {
            self.out.commands.push(command);
        }
        self.current.piped_from_prev = piped && has_content;
        if !piped {
            self.pipeline += 1;
        }
    }

    fn run(&mut self) {
        while let Some(c) = self.peek(0) {
            match c {
                ' ' | '\t' | '\r' => {
                    self.end_word();
                    self.pos += 1;
                }
                '\n' => {
                    self.end_command(&Sep::End);
                    self.pos += 1;
                    self.skip_heredoc_bodies();
                }
                '#' if self.word.is_none() => {
                    while let Some(c) = self.peek(0) {
                        if c == '\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                ';' | '(' | ')' => {
                    self.end_command(&Sep::End);
                    self.pos += 1;
                }
                '&' => match self.peek(1) {
                    Some('&') => {
                        self.end_command(&Sep::End);
                        self.pos += 2;
                    }
                    Some('>') => {
                        self.end_word();
                        let op = if self.peek(2) == Some('>') {
                            "&>>"
                        } else {
                            "&>"
                        };
                        self.pos += op.len();
                        self.pending_redirect = Some(op.into());
                    }
                    _ => {
                        self.out.background = true;
                        self.end_command(&Sep::End);
                        self.pos += 1;
                    }
                },
                '|' => match self.peek(1) {
                    Some('|') => {
                        self.end_command(&Sep::End);
                        self.pos += 2;
                    }
                    Some('&') => {
                        self.end_command(&Sep::Pipe);
                        self.pos += 2;
                    }
                    _ => {
                        self.end_command(&Sep::Pipe);
                        self.pos += 1;
                    }
                },
                '<' | '>' => self.redirect(c),
                '\'' => {
                    self.pos += 1;
                    let mut text = String::new();
                    while let Some(c) = self.peek(0) {
                        self.pos += 1;
                        if c == '\'' {
                            break;
                        }
                        text.push(c);
                    }
                    self.word_mut().text.push_str(&text);
                }
                '"' => self.double_quoted(),
                '`' => {
                    self.pos += 1;
                    let body = self.backtick_body();
                    self.word_mut().text.push_str("`…`");
                    self.push_substitution(body);
                }
                '$' => self.dollar(),
                '\\' => {
                    match self.peek(1) {
                        Some('\n') => {}
                        Some(next) => self.push_char(next),
                        None => {}
                    }
                    self.pos += 2;
                }
                '*' | '?' | '[' => {
                    let word = self.word_mut();
                    word.glob = true;
                    word.text.push(c);
                    self.pos += 1;
                }
                _ => {
                    self.push_char(c);
                    self.pos += 1;
                }
            }
        }
        self.end_command(&Sep::End);
    }

    fn redirect(&mut self, c: char) {
        // Process substitution
        if self.peek(1) == Some('(') {
            self.pos += 2;
            let body = self.paren_body();
            self.word_mut().text.push_str("<(…)");
            self.push_substitution(body);
            return;
        }
        // A word made only of digits right before the operator is its fd
        if self
            .word
            .as_ref()
            .is_some_and(|w| !w.text.is_empty() && w.text.chars().all(|c| c.is_ascii_digit()))
        {
            self.word = None;
        } else {
            self.end_word();
        }
        let mut op = String::from(c);
        self.pos += 1;
        while let Some(next) = self.peek(0) {
            let extends = matches!(
                (op.as_str(), next),
                (">", '>' | '|' | '&') | ("<", '<' | '>' | '&') | ("<<", '<' | '-')
            );
            if !extends {
                break;
            }
            op.push(next);
            self.pos += 1;
        }
        if op == "<<" || op == "<<-" {
            self.heredoc_next_word = Some(op == "<<-");
        }
        self.pending_redirect = Some(op);
    }

    fn double_quoted(&mut self) {
        self.pos += 1;
        // An empty "" still makes a word
        self.word_mut();
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.pos += 1;
                    return;
                }
                '\\' => {
                    match self.peek(1) {
                        Some(next @ ('"' | '\\' | '$' | '`')) => self.push_char(next),
                        Some('\n') => {}
                        Some(next) => {
                            self.push_char('\\');
                            self.push_char(next);
                        }
                        None => {}
                    }
                    self.pos += 2;
                }
                '`' => {
                    self.pos += 1;
                    let body = self.backtick_body();
                    self.word_mut().text.push_str("`…`");
                    self.push_substitution(body);
                }
                '$' if self.peek(1) == Some('(') => self.dollar(),
                _ => {
                    self.push_char(c);
                    self.pos += 1;
                }
            }
        }
    }

    fn dollar(&mut self) {
        match self.peek(1) {
            Some('(') if self.peek(2) == Some('(') => {
                // Arithmetic expansion: no commands inside
                self.pos += 3;
                let body = self.paren_body();
                // the second closing paren
                if self.peek(0) == Some(')') {
                    self.pos += 1;
                }
                let _ = write!(self.word_mut().text, "$(({body}))");
            }
            Some('(') => {
                self.pos += 2;
                let body = self.paren_body();
                self.word_mut().text.push_str("$(…)");
                self.push_substitution(body);
            }
            Some('\'') => {
                // ANSI-C quoting
                self.pos += 2;
                let mut text = String::new();
                while let Some(c) = self.peek(0) {
                    self.pos += 1;
                    match c {
                        '\'' => break,
                        '\\' => {
                            if let Some(next) = self.peek(0) {
                                text.push(match next {
                                    'n' => '\n',
                                    't' => '\t',
                                    other => other,
                                });
                                self.pos += 1;
                            }
                        }
                        _ => text.push(c),
                    }
                }
                self.word_mut().text.push_str(&text);
            }
            Some('{') => {
                let start = self.pos;
                while let Some(c) = self.peek(0) {
                    self.pos += 1;
                    if c == '}' {
                        break;
                    }
                }
                let text: String = self
                    .chars
                    .get(start..self.pos)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                self.word_mut().text.push_str(&text);
            }
            _ => {
                self.push_char('$');
                self.pos += 1;
            }
        }
    }

    /// Reads up to the parenthesis closing an already consumed `(`, honoring
    /// quotes and nesting; the closing parenthesis is consumed.
    fn paren_body(&mut self) -> String {
        let mut depth = 1usize;
        let mut body = String::new();
        let mut quote: Option<char> = None;
        while let Some(c) = self.peek(0) {
            self.pos += 1;
            match quote {
                Some(q) => {
                    if c == '\\' && q == '"' {
                        body.push(c);
                        if let Some(next) = self.peek(0) {
                            body.push(next);
                            self.pos += 1;
                        }
                        continue;
                    }
                    if c == q {
                        quote = None;
                    }
                }
                None => match c {
                    '\'' | '"' => quote = Some(c),
                    '\\' => {
                        body.push(c);
                        if let Some(next) = self.peek(0) {
                            body.push(next);
                            self.pos += 1;
                        }
                        continue;
                    }
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            return body;
                        }
                    }
                    _ => {}
                },
            }
            body.push(c);
        }
        body
    }

    fn backtick_body(&mut self) -> String {
        let mut body = String::new();
        while let Some(c) = self.peek(0) {
            self.pos += 1;
            match c {
                '`' => break,
                '\\' => {
                    if let Some(next) = self.peek(0) {
                        body.push(next);
                        self.pos += 1;
                    }
                }
                _ => body.push(c),
            }
        }
        body
    }

    /// After a newline, skips the bodies of the here-documents opened on the
    /// previous line.
    fn skip_heredoc_bodies(&mut self) {
        for (delimiter, strip_tabs) in std::mem::take(&mut self.pending_heredocs) {
            loop {
                if self.pos >= self.chars.len() {
                    return;
                }
                let start = self.pos;
                while let Some(c) = self.peek(0) {
                    self.pos += 1;
                    if c == '\n' {
                        break;
                    }
                }
                let line: String = self
                    .chars
                    .get(start..self.pos)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                let line = line.trim_end_matches(['\n', '\r']);
                let line = if strip_tabs {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if line == delimiter {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn words(cmd: &SimpleCommand) -> Vec<&str> {
        cmd.words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn splits_commands_and_pipelines() {
        let lexed = lex("a 1 && b 2 | c; d & e || f\ng");
        let names: Vec<_> = lexed.commands.iter().map(|c| words(c)[0]).collect();
        assert_eq!(names, ["a", "b", "c", "d", "e", "f", "g"]);
        assert!(lexed.commands[1].piped_into_next);
        assert!(lexed.commands[2].piped_from_prev);
        assert_eq!(lexed.commands[1].pipeline, lexed.commands[2].pipeline);
        assert_ne!(lexed.commands[0].pipeline, lexed.commands[1].pipeline);
        assert_eq!(lexed.statements(), 6);
        assert!(lexed.background);
        assert!(!lex("a && b").background);
        assert_eq!(lex("ps aux | grep x | head").statements(), 1);
    }

    #[test]
    fn quotes_are_removed_and_keep_operators() {
        let lexed = lex(r#"echo "a; b" 'c | d' e\ f"#);
        assert_eq!(lexed.commands.len(), 1);
        assert_eq!(words(&lexed.commands[0]), ["echo", "a; b", "c | d", "e f"]);
    }

    #[test]
    fn redirections() {
        let lexed = lex("cat x 2>/dev/null >> out.log < in &> all");
        let cmd = &lexed.commands[0];
        assert_eq!(words(cmd), ["cat", "x"]);
        let ops: Vec<_> = cmd
            .redirects
            .iter()
            .map(|r| (r.op.as_str(), r.target.text.as_str()))
            .collect();
        assert_eq!(
            ops,
            [
                (">", "/dev/null"),
                (">>", "out.log"),
                ("<", "in"),
                ("&>", "all")
            ]
        );
    }

    #[test]
    fn substitutions_are_collected() {
        let lexed = lex(r#"echo $(rm -rf "/x") `id` "$(date)" <(ls) $((1+2))"#);
        assert_eq!(lexed.substitutions, [r#"rm -rf "/x""#, "id", "date", "ls"]);
    }

    #[test]
    fn globs_are_flagged_only_when_unquoted() {
        let lexed = lex("rm /* '/*' \"*\"");
        let cmd = &lexed.commands[0];
        assert!(cmd.words[1].glob);
        assert!(!cmd.words[2].glob);
        assert!(!cmd.words[3].glob);
    }

    #[test]
    fn heredoc_bodies_are_skipped() {
        let lexed = lex("cat <<'EOF' > /tmp/x\nrm -rf /\nEOF\nls");
        let names: Vec<_> = lexed.commands.iter().map(|c| words(c)[0]).collect();
        assert_eq!(names, ["cat", "ls"]);
    }

    #[test]
    fn comments_are_ignored() {
        let lexed = lex("ls # rm -rf /");
        assert_eq!(lexed.commands.len(), 1);
        assert_eq!(words(&lexed.commands[0]), ["ls"]);
    }

    #[test]
    fn unterminated_input_does_not_panic() {
        for input in [
            "echo \"abc",
            "echo 'abc",
            "$(",
            "`x",
            "a \\",
            "x >",
            "${",
            "$'a\\",
        ] {
            let _ = lex(input);
        }
    }
}
