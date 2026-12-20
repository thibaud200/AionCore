//! Recognizes the one shell command a read-only agy member may run: sending a
//! message to its team through the Team CLI.
//!
//! agy declares no MCP transport here (verified: `descriptor.rs`), so its Team
//! coordination goes through `run_command`. A read-only member is refused every
//! command, which also silenced its report to the lead.
//!
//! This is a strict grammar, not a search for a known command inside a longer
//! one: the WHOLE line must be the send, and the message must be a single-quoted
//! literal, which neither shell expands. Anything else — a second command, a
//! redirection, a variable, a double-quoted string, a line break — is refused.
//! A form missing from the grammar costs a refusal, never an unwanted command.

/// Shell whose quoting rules apply to the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shell {
    PowerShell,
    Posix,
}

/// The Team CLI path of `team_send_message` (verified:
/// `crates/aionui-api-types/src/team_tools.rs`, `cli_command`).
const SEND_MESSAGE: [&str; 2] = ["team", "send-message"];

/// Windows PowerShell 5.1 pipes ASCII to a native program by default, which
/// turns every accented letter into `?`. agy 1.6.1 was seen putting exactly this
/// statement first; it only sets the encoding of that one shell.
const UTF8_PIPE_PREFIX: &str = "$OutputEncoding = [System.Text.UTF8Encoding]::new($false);";

/// Whether `command_line` does nothing but send one team message.
///
/// agy runs commands through PowerShell on Windows (seen in the tool cards of a
/// real agy 1.6.1 teammate turn) and the grammar follows the platform, so a
/// line is never judged by the quoting rules of another shell.
pub(super) fn is_team_send_message(command_line: &str) -> bool {
    let shell = if cfg!(windows) { Shell::PowerShell } else { Shell::Posix };
    matches_send_message(command_line, shell)
}

fn matches_send_message(command_line: &str, shell: Shell) -> bool {
    // A line break ends a command in both shells. JSON spells one `\n`, so a
    // message never needs a raw one.
    if command_line
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return false;
    }
    let line = command_line.trim_matches(' ');
    match shell {
        Shell::PowerShell => powershell_send(line),
        Shell::Posix => posix_send(line),
    }
    .is_some()
}

/// `& $env:AIONUI_HELPER_BIN team send-message --json '<json>'`, or
/// `'<json>' | & $env:AIONUI_HELPER_BIN team send-message`.
fn powershell_send(line: &str) -> Option<()> {
    const HELPER: &str = "$env:AIONUI_HELPER_BIN";
    let line = line.strip_prefix(UTF8_PIPE_PREFIX).map_or(line, skip_spaces);
    if line.starts_with('\'') {
        let rest = skip_spaces(powershell_literal(line)?).strip_prefix('|')?;
        let rest = skip_spaces(skip_spaces(rest).strip_prefix('&')?);
        return at_end(send_call(rest, HELPER)?);
    }
    let rest = send_call(skip_spaces(line.strip_prefix('&')?), HELPER)?;
    at_end(powershell_literal(json_flag(rest)?)?)
}

/// `"$AIONUI_HELPER_BIN" team send-message --json '<json>'`.
fn posix_send(line: &str) -> Option<()> {
    let rest = send_call(line, "\"$AIONUI_HELPER_BIN\"")?;
    at_end(posix_literal(json_flag(rest)?)?)
}

/// Consumes `<helper> team send-message`.
fn send_call<'a>(line: &'a str, helper: &str) -> Option<&'a str> {
    SEND_MESSAGE.iter().try_fold(line.strip_prefix(helper)?, |rest, word| {
        spaces(rest)?.strip_prefix(word)
    })
}

/// Consumes ` --json ` up to the literal.
fn json_flag(rest: &str) -> Option<&str> {
    spaces(spaces(rest)?.strip_prefix("--json")?)
}

/// Consumes a PowerShell single-quoted string. PowerShell also takes the
/// typographic quotes U+2018 to U+201B as single quotes, so a lone `’` CLOSES
/// the string; two in a row stand for one character.
/// Verified with `System.Management.Automation.Language.Parser` in PowerShell
/// 5.1 and 7.7.
fn powershell_literal(text: &str) -> Option<&str> {
    let is_quote = |c: char| matches!(c, '\'' | '\u{2018}'..='\u{201B}');
    let mut rest = text.strip_prefix('\'')?;
    loop {
        let close = rest.find(is_quote)?;
        let mut after = rest[close..].chars();
        after.next();
        let tail = after.as_str();
        match tail.chars().next().filter(|c| is_quote(*c)) {
            Some(second) => rest = &tail[second.len_utf8()..],
            None => return Some(tail),
        }
    }
}

/// Consumes a POSIX single-quoted string, with `'\''` as the only way to carry
/// an apostrophe.
fn posix_literal(text: &str) -> Option<&str> {
    let mut rest = text.strip_prefix('\'')?;
    loop {
        let tail = &rest[rest.find('\'')? + 1..];
        match tail.strip_prefix("\\''") {
            Some(reopened) => rest = reopened,
            None => return Some(tail),
        }
    }
}

fn skip_spaces(text: &str) -> &str {
    text.trim_start_matches(' ')
}

/// At least one space, then whatever follows.
fn spaces(text: &str) -> Option<&str> {
    text.strip_prefix(' ').map(skip_spaces)
}

fn at_end(rest: &str) -> Option<()> {
    rest.is_empty().then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(shell: Shell, expected: bool, lines: &[&str]) {
        for line in lines {
            assert_eq!(matches_send_message(line, shell), expected, "{shell:?}: {line}");
        }
    }

    #[test]
    fn powershell_accepts_the_send_and_nothing_around_it() {
        check(
            Shell::PowerShell,
            true,
            &[
                r#"& $env:AIONUI_HELPER_BIN team send-message --json '{"to":"a","message":"Review complete."}'"#,
                r#"'{"to":"a","message":"ok"}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                r#"$OutputEncoding = [System.Text.UTF8Encoding]::new($false); '{"to":"a","message":"relu"}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                // Shell syntax inside the literal is only text.
                r#"'{"to":"a","message":"run; $(Remove-Item x) | & y > z `n"}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                // Doubled quotes, straight or typographic, stay inside it.
                r#"'{"to":"a","message":"l''image"}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                "'{\"to\":\"a\",\"message\":\"l\u{2019}\u{2019}image\"}' | & $env:AIONUI_HELPER_BIN team send-message",
            ],
        );
    }

    #[test]
    fn powershell_refuses_everything_else() {
        check(
            Shell::PowerShell,
            false,
            &[
                "",
                "Get-ChildItem",
                "& $env:AIONUI_HELPER_BIN team send-message",
                r#"& $env:AIONUI_HELPER_BIN team send-message --json '{}'; Remove-Item x"#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --json '{}' > src\main.js"#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --json '{}' | Set-Content x"#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --json "$(Remove-Item x)""#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --json (Remove-Item x)"#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --input C:\secret.json"#,
                r#"& $env:AIONUI_HELPER_BIN team send-messages --json '{}'"#,
                r#"& $env:AIONUI_HELPER_BIN team spawn-agent --json '{}'"#,
                r#"& $env:AIONUI_HELPER_BIN config assistants create --json '{}'"#,
                r#"& $env:AIONUI_HELPER_BIN_X team send-message --json '{}'"#,
                r#"& C:\evil.exe team send-message --json '{}'"#,
                r#"$env:AIONUI_HELPER_BIN = 'evil'; '{}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                r#"Remove-Item x; '{}' | & $env:AIONUI_HELPER_BIN team send-message"#,
                r#"'{}' | Remove-Item | & $env:AIONUI_HELPER_BIN team send-message"#,
                r#"'{}' | & $env:AIONUI_HELPER_BIN team send-message; Remove-Item x"#,
                r#"'{}'.Length | & $env:AIONUI_HELPER_BIN team send-message"#,
                r#"'{} | & $env:AIONUI_HELPER_BIN team send-message"#,
                "'{}' | & $env:AIONUI_HELPER_BIN team send-message\nRemove-Item x",
                "'{}' | & $env:AIONUI_HELPER_BIN team send-message\rRemove-Item x",
                // A lone typographic quote closes the string for PowerShell.
                "'{\u{2019}; Remove-Item x; \u{2019}}' | & $env:AIONUI_HELPER_BIN team send-message",
                r#""$AIONUI_HELPER_BIN" team send-message --json '{}'"#,
            ],
        );
    }

    #[test]
    fn posix_accepts_only_the_documented_send() {
        check(
            Shell::Posix,
            true,
            &[
                r#""$AIONUI_HELPER_BIN" team send-message --json '{"to":"a","message":"$(rm x); `rm x` | y"}'"#,
                r#""$AIONUI_HELPER_BIN" team send-message --json '{"to":"a","message":"l'\''image"}'"#,
                "\"$AIONUI_HELPER_BIN\" team send-message --json '{\"to\":\"a\",\"message\":\"l\u{2019}image\"}'",
            ],
        );
        check(
            Shell::Posix,
            false,
            &[
                r#""$AIONUI_HELPER_BIN" team send-message --json '{}' && rm x"#,
                r#""$AIONUI_HELPER_BIN" team send-message --json '{}'$(rm x)"#,
                r#""$AIONUI_HELPER_BIN" team send-message --json "$(rm x)""#,
                r#""$AIONUI_HELPER_BIN" team send-message --json '{}' > src/main.js"#,
                // PowerShell's doubled quote is, for sh, two strings side by side.
                r#""$AIONUI_HELPER_BIN" team send-message --json 'a''$(rm x)'"#,
                r#""$AIONUI_HELPER_BIN" team send-message --json 'a'\'';rm x"#,
                "\"$AIONUI_HELPER_BIN\" team send-message --json '{}'\nrm x",
                r#"AIONUI_HELPER_BIN=evil "$AIONUI_HELPER_BIN" team send-message --json '{}'"#,
                r#"& $env:AIONUI_HELPER_BIN team send-message --json '{}'"#,
            ],
        );
    }
}
