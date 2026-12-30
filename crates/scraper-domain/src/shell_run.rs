//! `shell_run` — what a workflow step's `run:` script really executes.
//!
//! A `run:` block is a shell script, and a rule that searched it as TEXT would
//! read a comment, an echoed sentence or a commented-out line as a command the
//! runner executes. It does not (ADR-015 D3). This module turns one script
//! into the commands a runner would really start, so a rule can ask "does this
//! step RUN that" instead of "does this file MENTION it".
//!
//! PURE + total: any text in, a (possibly empty) list of commands out.

/// Commands that only PRINT their arguments, so what follows one is text, not
/// a command (ADR-015 D3: "echo/printf arguments are not commands").
const PRINTERS: [&str; 6] = ["echo", "printf", "print", "cat", "true", ":"];

/// The commands a runner would start for `script`, in order. PURE + total.
///
/// Four things a shell does that a text search does not: a line ending in `\`
/// continues the next one; a `#` that starts a word begins a comment to the
/// end of the line; `&&`, `||`, `;`, `|` and a newline each end a command; and
/// quotes hold text, so none of the above counts inside them. A command that
/// only prints is dropped with its arguments.
pub fn commands_of(script: &str) -> Vec<String> {
    let joined = join_continuations(script);
    split_commands(&joined)
        .into_iter()
        .map(|command| normalized(&command))
        .filter(|command| !command.is_empty())
        .filter(|command| !only_prints(command))
        .collect()
}

/// Join the lines a trailing `\` continues, so one command written over four
/// lines is read as one command.
fn join_continuations(script: &str) -> String {
    let mut out = String::with_capacity(script.len());
    let mut lines = script.lines().peekable();
    while let Some(line) = lines.next() {
        match line.strip_suffix('\\') {
            Some(head) if lines.peek().is_some() => {
                out.push_str(head);
                out.push(' ');
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Split a script into its commands, honouring quotes and comments.
fn split_commands(script: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = script.chars().peekable();
    let mut previous = '\n';
    while let Some(c) = chars.next() {
        match quote {
            Some(open) => {
                // Inside quotes nothing separates and nothing comments; a
                // backslash in double quotes escapes the next character.
                if c == '\\' && open == '"' {
                    current.push(c);
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                        previous = escaped;
                    }
                    continue;
                }
                if c == open {
                    quote = None;
                }
                current.push(c);
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    current.push(c);
                }
                // A `#` that STARTS a word begins a comment; one inside a word
                // (`build#1`) does not.
                '#' if previous.is_whitespace() || previous == '\n' => {
                    for skipped in chars.by_ref() {
                        if skipped == '\n' {
                            break;
                        }
                    }
                    commands.push(std::mem::take(&mut current));
                }
                '\n' | ';' => commands.push(std::mem::take(&mut current)),
                '&' | '|' => {
                    // `&&`, `||` and a single `|` all end the command before
                    // them; `2>&1` has no `&` at a command boundary.
                    if chars.peek() == Some(&c) {
                        chars.next();
                    }
                    commands.push(std::mem::take(&mut current));
                }
                _ => current.push(c),
            },
        }
        previous = c;
    }
    commands.push(current);
    commands
}

/// One command with its whitespace collapsed, so a command written over
/// several lines reads as the one line a reader would write.
fn normalized(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a command only prints its arguments (ADR-015 D3). The leading
/// `VAR=value` assignments a shell accepts are stepped over first, so
/// `LANG=C echo cargo test` prints just as plainly.
fn only_prints(command: &str) -> bool {
    let Some(word) = first_word(command) else {
        return true;
    };
    let name = word.rsplit('/').next().unwrap_or(word);
    PRINTERS.contains(&name.to_lowercase().as_str())
}

/// The first word a shell would run: the leading environment assignments are
/// not the command.
pub fn first_word(command: &str) -> Option<&str> {
    command
        .split_whitespace()
        .find(|word| !is_assignment(word))
        .filter(|word| !word.is_empty())
}

/// Whether a word is a `VAR=value` assignment rather than a command.
fn is_assignment(word: &str) -> bool {
    match word.split_once('=') {
        None => false,
        Some((name, _)) => {
            !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && name.chars().next().is_some_and(|c| !c.is_ascii_digit())
        }
    }
}

#[cfg(test)]
mod tests {
    /// ADR-015 D3: a comment ends at its line, a `#` inside a word is not one,
    /// and a trailing `\\` with nothing after it continues nothing.
    #[test]
    fn a_comment_ends_with_its_line_and_starts_only_a_word() {
        assert_eq!(
            commands_of("make a # cargo test\ncargo doc"),
            ["make a", "cargo doc"]
        );
        assert_eq!(commands_of("make build#1 all"), ["make build#1 all"]);
        assert_eq!(commands_of("make \\\n  all"), ["make all"]);
        assert_eq!(
            commands_of("make 'a\\' ; cargo doc"),
            ["make 'a\\'", "cargo doc"]
        );
        assert_eq!(commands_of("make \"a\\\" ; b\""), ["make \"a\\\" ; b\""]);
    }

    /// ADR-015 D3: every separator a shell runs commands apart with splits
    /// them here too — a test command after any of them still runs.
    #[test]
    fn each_separator_starts_a_new_command() {
        for script in [
            "cargo build && cargo test",
            "cargo build || cargo test",
            "cargo build ; cargo test",
            "cargo build | cargo test",
            "cargo build\ncargo test",
            "cargo build \\\n  && cargo test",
        ] {
            assert!(
                commands_of(script)
                    .iter()
                    .any(|command| command == "cargo test"),
                "{script:?}"
            );
        }
        assert_eq!(
            commands_of("echo cargo test"),
            Vec::<String>::new(),
            "what a script PRINTS is not what it runs"
        );
    }

    use super::*;

    /// ADR-015 D3: the shell's own separators end a command — `&&`, `||`, `;`,
    /// a pipe, a newline — and a line continued with `\` is ONE command.
    #[test]
    fn a_script_reads_as_the_commands_a_runner_would_start() {
        assert_eq!(
            commands_of("cargo build --locked && cargo test --locked"),
            vec!["cargo build --locked", "cargo test --locked"]
        );
        assert_eq!(
            commands_of("rustup show\ncargo test --locked\n"),
            vec!["rustup show", "cargo test --locked"]
        );
        assert_eq!(
            commands_of("ls ; cargo test || exit 1"),
            vec!["ls", "cargo test", "exit 1"]
        );
        assert_eq!(
            commands_of("cargo test \\\n  --locked \\\n  --all-features\n"),
            vec!["cargo test --locked --all-features"]
        );
        assert_eq!(
            commands_of("grep -q x out.txt | cargo test"),
            vec!["grep -q x out.txt", "cargo test"]
        );
    }

    /// ADR-015 D3: a shell comment runs nothing, and neither do the arguments
    /// of a command that only prints.
    #[test]
    fn a_comment_and_an_echoed_sentence_run_nothing() {
        assert_eq!(commands_of("# cargo test --locked\nls\n"), vec!["ls"]);
        assert_eq!(commands_of("ls # cargo test\n"), vec!["ls"]);
        assert!(commands_of("echo \"cargo test is not run here\"").is_empty());
        assert!(commands_of("printf 'cargo test\\n'").is_empty());
        assert!(commands_of("/bin/echo cargo test").is_empty());
        assert!(commands_of("LANG=C echo cargo test").is_empty());
        // A `#` inside a word is part of it, not a comment.
        assert_eq!(commands_of("gh run view 12#1"), vec!["gh run view 12#1"]);
        // What a comment hides is gone, but the command before it stays.
        assert_eq!(
            commands_of("cargo test # and then\nmake docs"),
            vec!["cargo test", "make docs"]
        );
    }

    /// Quotes hold text: a separator or a `#` inside them belongs to the
    /// argument, and the command around them is still one command.
    #[test]
    fn quotes_hold_text_a_shell_does_not_read_as_syntax() {
        assert_eq!(
            commands_of("grep -q 'a && b' file.txt"),
            vec!["grep -q 'a && b' file.txt"]
        );
        assert_eq!(
            commands_of("sed -i \"s/#.*//\" file.txt"),
            vec!["sed -i \"s/#.*//\" file.txt"]
        );
        assert_eq!(
            commands_of("cargo test --features \"a;b\""),
            vec!["cargo test --features \"a;b\""]
        );
    }

    /// The command a shell runs is the first word that is not an environment
    /// assignment.
    #[test]
    fn the_command_is_the_first_word_that_is_not_an_assignment() {
        assert_eq!(first_word("SOURCE_DATE_EPOCH=0 make release"), Some("make"));
        assert_eq!(first_word("cargo test"), Some("cargo"));
        assert_eq!(first_word("  "), None);
        // Not an assignment: a flag that carries an `=`.
        assert_eq!(first_word("--features=a cargo"), Some("--features=a"));
    }

    /// TOTAL: no script makes the reader panic, whatever it holds.
    #[test]
    fn no_script_panics() {
        for script in [
            "",
            "\n\n\n",
            "\"unterminated",
            "'unterminated",
            "a\\",
            "&&&&",
            "||| ;;; ###",
            "\u{feff}cargo test",
        ] {
            let _ = commands_of(script);
        }
    }
}
