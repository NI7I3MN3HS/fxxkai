use std::fmt;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WrapperKind {
    Command,
    Env,
    Sudo,
    Doas,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Wrapper {
    pub kind: WrapperKind,
    pub token_range: Range<usize>,
    signature: Vec<String>,
}

impl Wrapper {
    pub fn signature(&self) -> &[String] {
        &self.signature
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenSpan<'a> {
    pub value: String,
    pub raw: &'a str,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedExecutable {
    pub token_index: usize,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResolvedExecutionPrefix {
    pub(crate) wrappers: Vec<ResolvedPrefixWrapper>,
    pub(crate) executable_index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResolvedPrefixWrapper {
    pub(crate) kind: WrapperKind,
    pub(crate) token_range: Range<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedInvocation<'a> {
    pub raw: &'a str,
    pub executable: ResolvedExecutable,
    pub wrappers: Vec<Wrapper>,
    pub tokens: Vec<TokenSpan<'a>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseError {
    Empty,
    ControlCharacter,
    UnsupportedSyntax,
    UnterminatedQuote,
    DanglingEscape,
    UnknownWrapperSyntax,
    MissingExecutable,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("command is empty"),
            Self::ControlCharacter => {
                formatter.write_str("command contains a forbidden control character")
            }
            Self::UnsupportedSyntax => formatter.write_str("command uses unsupported shell syntax"),
            Self::UnterminatedQuote => formatter.write_str("command has an unterminated quote"),
            Self::DanglingEscape => formatter.write_str("command has a dangling escape"),
            Self::UnknownWrapperSyntax => {
                formatter.write_str("command uses unsupported wrapper syntax")
            }
            Self::MissingExecutable => formatter.write_str("command has no resolved executable"),
        }
    }
}

impl std::error::Error for ParseError {}

impl<'a> ParsedInvocation<'a> {
    pub fn parse(raw: &'a str) -> Result<Self, ParseError> {
        if raw.trim().is_empty() {
            return Err(ParseError::Empty);
        }
        if raw.chars().any(char::is_control) {
            return Err(ParseError::ControlCharacter);
        }
        let tokens = lex(raw)?;
        let (wrappers, executable_index) = resolve_wrappers(&tokens)?;
        let executable = tokens
            .get(executable_index)
            .filter(|token| !token.value.is_empty() && !is_assignment(&token.value))
            .ok_or(ParseError::MissingExecutable)?;
        Ok(Self {
            raw,
            executable: ResolvedExecutable {
                token_index: executable_index,
                name: executable.value.clone(),
            },
            wrappers,
            tokens,
        })
    }

    pub fn replace(&self, token_index: usize, replacement: &str) -> Option<String> {
        let token = self.tokens.get(token_index)?;
        let mut output = String::with_capacity(self.raw.len() + replacement.len());
        output.push_str(&self.raw[..token.start]);
        output.push_str(replacement);
        output.push_str(&self.raw[token.end..]);
        Some(output)
    }

    pub fn remove(&self, token_index: usize) -> Option<String> {
        let token = self.tokens.get(token_index)?;
        let (start, end) = if let Some(next) = self.tokens.get(token_index + 1) {
            (token.start, next.start)
        } else if token_index > 0 {
            (self.tokens[token_index - 1].end, token.end)
        } else {
            (token.start, token.end)
        };
        let mut output = self.raw.to_owned();
        output.replace_range(start..end, "");
        Some(output)
    }

    pub fn insert_before(&self, token_index: usize, value: &str) -> Option<String> {
        let token = self.tokens.get(token_index)?;
        let mut output = String::with_capacity(self.raw.len() + value.len() + 1);
        output.push_str(&self.raw[..token.start]);
        output.push_str(value);
        output.push(' ');
        output.push_str(&self.raw[token.start..]);
        Some(output)
    }

    pub fn insert_after(&self, token_index: usize, value: &str) -> Option<String> {
        let token = self.tokens.get(token_index)?;
        let mut output = String::with_capacity(self.raw.len() + value.len() + 1);
        output.push_str(&self.raw[..token.end]);
        output.push(' ');
        output.push_str(value);
        output.push_str(&self.raw[token.end..]);
        Some(output)
    }

    pub fn relocate_before(&self, token_index: usize, destination: usize) -> Option<String> {
        if token_index == destination || token_index + 1 == destination {
            return None;
        }
        let token = self.tokens.get(token_index)?;
        let moved = token.raw.to_owned();
        let (remove_start, remove_end) = if let Some(previous) = token_index
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
        {
            (previous.end, token.end)
        } else if let Some(next) = self.tokens.get(token_index + 1) {
            (token.start, next.start)
        } else {
            (token.start, token.end)
        };
        let mut without = self.raw.to_owned();
        without.replace_range(remove_start..remove_end, "");
        let parsed = ParsedInvocation::parse(&without).ok()?;
        let adjusted = if token_index < destination {
            destination.checked_sub(1)?
        } else {
            destination
        };
        if adjusted > parsed.tokens.len() {
            return None;
        }
        let (insert_at, insertion) = if adjusted == 0 {
            (parsed.tokens.first()?.start, format!("{moved} "))
        } else {
            (parsed.tokens.get(adjusted - 1)?.end, format!(" {moved}"))
        };
        without.insert_str(insert_at, &insertion);
        Some(without)
    }

    pub fn wrapper_signature(&self) -> Vec<(WrapperKind, Vec<String>)> {
        self.wrappers
            .iter()
            .map(|wrapper| (wrapper.kind, wrapper.signature.clone()))
            .collect()
    }

    pub fn same_execution_target(&self, other: &Self) -> bool {
        self.executable.name == other.executable.name
            && self.wrapper_signature() == other.wrapper_signature()
    }
}

fn lex(raw: &str) -> Result<Vec<TokenSpan<'_>>, ParseError> {
    let bytes = raw.as_bytes();
    let mut index = 0;
    let mut tokens = Vec::new();
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index == bytes.len() {
            break;
        }
        let start = index;
        let mut value = String::new();
        let mut quote = None;
        let mut saw_component = false;
        while index < bytes.len() {
            let character = raw[index..]
                .chars()
                .next()
                .ok_or(ParseError::UnsupportedSyntax)?;
            let width = character.len_utf8();
            if let Some(active) = quote {
                if character == active {
                    quote = None;
                    saw_component = true;
                    index += width;
                } else if active == '"' && character == '\\' {
                    index += width;
                    let escaped = raw[index..]
                        .chars()
                        .next()
                        .ok_or(ParseError::DanglingEscape)?;
                    if matches!(escaped, '$' | '`' | '\\' | '"') {
                        value.push(escaped);
                        index += escaped.len_utf8();
                    } else {
                        value.push('\\');
                    }
                } else {
                    if active == '"' && matches!(character, '$' | '`') {
                        return Err(ParseError::UnsupportedSyntax);
                    }
                    value.push(character);
                    saw_component = true;
                    index += width;
                }
                continue;
            }
            match character {
                value_character if value_character.is_whitespace() => break,
                '\'' | '"' => {
                    quote = Some(character);
                    saw_component = true;
                    index += width;
                }
                '\\' => {
                    index += width;
                    let escaped = raw[index..]
                        .chars()
                        .next()
                        .ok_or(ParseError::DanglingEscape)?;
                    value.push(escaped);
                    saw_component = true;
                    index += escaped.len_utf8();
                }
                ';' | '|' | '&' | '>' | '<' | '`' | '$' | '(' | ')' => {
                    return Err(ParseError::UnsupportedSyntax)
                }
                '#' if index == start => return Err(ParseError::UnsupportedSyntax),
                _ => {
                    value.push(character);
                    saw_component = true;
                    index += width;
                }
            }
        }
        if quote.is_some() {
            return Err(ParseError::UnterminatedQuote);
        }
        if !saw_component {
            return Err(ParseError::UnsupportedSyntax);
        }
        tokens.push(TokenSpan {
            value,
            raw: &raw[start..index],
            start,
            end: index,
        });
    }
    if tokens.is_empty() {
        Err(ParseError::Empty)
    } else {
        Ok(tokens)
    }
}

fn resolve_wrappers(tokens: &[TokenSpan<'_>]) -> Result<(Vec<Wrapper>, usize), ParseError> {
    let words = tokens
        .iter()
        .map(|token| token.value.as_str())
        .collect::<Vec<_>>();
    let resolved = resolve_execution_prefix(&words, false, false)?;
    let wrappers = resolved
        .wrappers
        .into_iter()
        .map(|wrapper| Wrapper {
            kind: wrapper.kind,
            signature: tokens[wrapper.token_range.clone()]
                .iter()
                .map(|token| token.value.clone())
                .collect(),
            token_range: wrapper.token_range,
        })
        .collect();
    Ok((wrappers, resolved.executable_index))
}

pub(crate) fn resolve_risk_execution_prefix(
    words: &[&str],
) -> Result<ResolvedExecutionPrefix, ParseError> {
    resolve_execution_prefix(words, true, true)
}

fn resolve_execution_prefix(
    words: &[&str],
    allow_leading_assignments: bool,
    normalize_wrapper_paths: bool,
) -> Result<ResolvedExecutionPrefix, ParseError> {
    let mut wrappers = Vec::new();
    let mut index = 0;
    if allow_leading_assignments {
        while words.get(index).is_some_and(|word| is_assignment(word)) {
            index += 1;
        }
    }
    loop {
        let word = *words.get(index).ok_or(ParseError::MissingExecutable)?;
        let start = index;
        let wrapper_name = if normalize_wrapper_paths {
            executable_basename(word)
        } else {
            word
        };
        let kind = match wrapper_name {
            "command" => {
                index += 1;
                if words.get(index).copied() == Some("--") {
                    index += 1;
                } else if words.get(index).is_some_and(|word| word.starts_with('-')) {
                    return Err(ParseError::UnknownWrapperSyntax);
                }
                WrapperKind::Command
            }
            "env" => {
                index += 1;
                parse_env_prefix(words, &mut index)?;
                WrapperKind::Env
            }
            "sudo" => {
                index += 1;
                parse_privilege_prefix(words, &mut index, WrapperKind::Sudo)?;
                WrapperKind::Sudo
            }
            "doas" => {
                index += 1;
                parse_privilege_prefix(words, &mut index, WrapperKind::Doas)?;
                WrapperKind::Doas
            }
            _ => break,
        };
        if index >= words.len() {
            return Err(ParseError::MissingExecutable);
        }
        wrappers.push(ResolvedPrefixWrapper {
            kind,
            token_range: start..index,
        });
    }
    if is_assignment(words[index]) {
        return Err(ParseError::UnknownWrapperSyntax);
    }
    Ok(ResolvedExecutionPrefix {
        wrappers,
        executable_index: index,
    })
}

fn parse_env_prefix(words: &[&str], index: &mut usize) -> Result<(), ParseError> {
    while let Some(word) = words.get(*index).copied() {
        match word {
            "--" => {
                *index += 1;
                return Ok(());
            }
            "-i" | "--ignore-environment" => *index += 1,
            "-u" | "--unset" => {
                *index += 1;
                let variable = words.get(*index).ok_or(ParseError::UnknownWrapperSyntax)?;
                if !is_variable_name(variable) {
                    return Err(ParseError::UnknownWrapperSyntax);
                }
                *index += 1;
            }
            value if value.starts_with("--unset=") => {
                if !is_variable_name(value.trim_start_matches("--unset=")) {
                    return Err(ParseError::UnknownWrapperSyntax);
                }
                *index += 1;
            }
            value if is_assignment(value) => *index += 1,
            value if value.starts_with('-') => return Err(ParseError::UnknownWrapperSyntax),
            _ => return Ok(()),
        }
    }
    Err(ParseError::MissingExecutable)
}

fn parse_privilege_prefix(
    words: &[&str],
    index: &mut usize,
    kind: WrapperKind,
) -> Result<(), ParseError> {
    let value_options: &[&str] = match kind {
        WrapperKind::Sudo => &[
            "-u", "--user", "-g", "--group", "-h", "--host", "-C", "--chdir", "-R", "--chroot",
            "-t", "--type",
        ],
        WrapperKind::Doas => &["-a", "-C", "-u"],
        _ => &[],
    };
    let flag_options: &[&str] = match kind {
        WrapperKind::Sudo => &[
            "-n",
            "--non-interactive",
            "-E",
            "--preserve-env",
            "-H",
            "--set-home",
            "-k",
            "--reset-timestamp",
            "-S",
            "--stdin",
            "-b",
            "--background",
        ],
        WrapperKind::Doas => &["-L", "-n", "-s"],
        _ => &[],
    };
    while let Some(word) = words.get(*index).copied() {
        if word == "--" {
            *index += 1;
            return Ok(());
        }
        if value_options.contains(&word) {
            *index += 1;
            if words.get(*index).is_none() {
                return Err(ParseError::UnknownWrapperSyntax);
            }
            *index += 1;
            continue;
        }
        if flag_options.contains(&word) {
            *index += 1;
            continue;
        }
        if word.starts_with('-') {
            return Err(ParseError::UnknownWrapperSyntax);
        }
        return Ok(());
    }
    Err(ParseError::MissingExecutable)
}

fn is_assignment(value: &str) -> bool {
    let Some((name, _)) = value.split_once('=') else {
        return false;
    };
    is_variable_name(name)
}

fn is_variable_name(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

pub(crate) fn executable_basename(value: &str) -> &str {
    value.rsplit('/').next().unwrap_or(value)
}

pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(
                    character,
                    '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-'
                )
        })
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_supported_bash_zsh_and_fish_quoting() {
        for raw in [
            "git commit -m 'hello world'",
            r#"printf "%s" "hello world""#,
            r"printf %s hello\ world",
            "printf '%s' '$HOME and `literal`'",
            "printf ''",
        ] {
            let parsed = ParsedInvocation::parse(raw).unwrap();
            let mut rebuilt = String::new();
            let mut cursor = 0;
            for token in &parsed.tokens {
                rebuilt.push_str(&raw[cursor..token.start]);
                rebuilt.push_str(token.raw);
                cursor = token.end;
            }
            rebuilt.push_str(&raw[cursor..]);
            assert_eq!(rebuilt, raw);
            assert_eq!(parsed.raw, raw);
        }
    }

    #[test]
    fn replacement_changes_only_one_raw_span() {
        let parsed = ParsedInvocation::parse("  git   statsu -m 'hello world'  ").unwrap();
        let corrected = parsed.replace(1, "status").unwrap();
        assert_eq!(corrected, "  git   status -m 'hello world'  ");
    }

    #[test]
    fn resolves_only_conservative_wrapper_forms() {
        let parsed = ParsedInvocation::parse("command env LANG=C sudo -n -- git status").unwrap();
        assert_eq!(parsed.executable.name, "git");
        assert_eq!(parsed.executable.token_index, 6);
        assert_eq!(
            parsed
                .wrappers
                .iter()
                .map(|wrapper| wrapper.kind)
                .collect::<Vec<_>>(),
            vec![WrapperKind::Command, WrapperKind::Env, WrapperKind::Sudo]
        );
        assert!(ParsedInvocation::parse("sudo -xyz git status").is_err());
        assert!(ParsedInvocation::parse("FOO=bar git status").is_err());
    }

    #[test]
    fn risk_prefix_resolution_does_not_expand_the_adaptive_parser() {
        let words = [
            "MODE=test",
            "/usr/bin/command",
            "--",
            "/usr/bin/env",
            "-u",
            "OLD_MODE",
            "LANG=C",
            "/usr/bin/sudo",
            "-n",
            "-u",
            "root",
            "--",
            "/bin/rm",
            "-rf",
            "./build",
        ];
        let resolved = resolve_risk_execution_prefix(&words).unwrap();
        assert_eq!(resolved.executable_index, 12);
        assert_eq!(
            resolved
                .wrappers
                .iter()
                .map(|wrapper| (wrapper.kind, wrapper.token_range.start))
                .collect::<Vec<_>>(),
            vec![
                (WrapperKind::Command, 1),
                (WrapperKind::Env, 3),
                (WrapperKind::Sudo, 7),
            ]
        );

        assert!(ParsedInvocation::parse(&words.join(" ")).is_err());
        assert!(matches!(
            resolve_risk_execution_prefix(&["/usr/bin/sudo", "--unknown", "/bin/rm"]),
            Err(ParseError::UnknownWrapperSyntax)
        ));
    }

    #[test]
    fn rejects_operators_substitutions_comments_controls_and_bad_quotes() {
        for raw in [
            "gti status | deploy",
            "gti status >out",
            "gti status && deploy",
            "echo $(gti status)",
            "echo `gti status`",
            "gti status; deploy",
            "gti status &",
            "gti status # hidden",
            "echo \"unterminated",
            "echo trailing\\",
            "echo ok\nnext",
        ] {
            assert!(ParsedInvocation::parse(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn edits_preserve_untouched_source_bytes() {
        let parsed = ParsedInvocation::parse("git   git commit -m 'hello world'").unwrap();
        assert_eq!(parsed.remove(1).unwrap(), "git   commit -m 'hello world'");
        assert_eq!(
            parsed.insert_after(0, "--no-pager").unwrap(),
            "git --no-pager   git commit -m 'hello world'"
        );
        assert_eq!(
            parsed.relocate_before(3, 1).unwrap(),
            "git -m   git commit 'hello world'"
        );
    }
}
