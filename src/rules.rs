use crate::candidate::{deduplicate_and_rank, CandidateSource, CommandCandidate, RiskLevel};
use crate::context::CommandContext;
use crate::i18n::{Message, Translator};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct RuleDefinition {
    pub id: &'static str,
    pub requires_output: bool,
    pub priority: i32,
    pub confidence: u16,
    pub risk_hint: RiskLevel,
    kind: RuleKind,
}

#[derive(Clone, Copy)]
enum RuleKind {
    ExecutableTypo,
    GitSubcommandTypo,
    GitMissingUpstream,
    CdSiblingTypo,
    CdCreateMissing,
    DuplicateToken,
    PackagePermission,
    MissingExecutableBit,
    ExactOutputSuggestion,
}

pub const BUILTIN_RULES: &[RuleDefinition] = &[
    RuleDefinition {
        id: "git-missing-upstream",
        requires_output: true,
        priority: 120,
        confidence: 995,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::GitMissingUpstream,
    },
    RuleDefinition {
        id: "git-subcommand-typo",
        requires_output: true,
        priority: 115,
        confidence: 990,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::GitSubcommandTypo,
    },
    RuleDefinition {
        id: "exact-output-suggestion",
        requires_output: true,
        priority: 110,
        confidence: 985,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::ExactOutputSuggestion,
    },
    RuleDefinition {
        id: "missing-executable-bit",
        requires_output: true,
        priority: 105,
        confidence: 980,
        risk_hint: RiskLevel::High,
        kind: RuleKind::MissingExecutableBit,
    },
    RuleDefinition {
        id: "package-manager-permission",
        requires_output: true,
        priority: 100,
        confidence: 970,
        risk_hint: RiskLevel::High,
        kind: RuleKind::PackagePermission,
    },
    RuleDefinition {
        id: "cd-sibling-typo",
        requires_output: false,
        priority: 95,
        confidence: 970,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::CdSiblingTypo,
    },
    RuleDefinition {
        id: "duplicate-command-token",
        requires_output: false,
        priority: 90,
        confidence: 965,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::DuplicateToken,
    },
    RuleDefinition {
        id: "executable-typo",
        requires_output: false,
        priority: 80,
        confidence: 940,
        risk_hint: RiskLevel::Normal,
        kind: RuleKind::ExecutableTypo,
    },
    RuleDefinition {
        id: "cd-create-missing",
        requires_output: true,
        priority: 60,
        confidence: 910,
        risk_hint: RiskLevel::High,
        kind: RuleKind::CdCreateMissing,
    },
];

pub fn evaluate(context: &CommandContext) -> Vec<CommandCandidate> {
    evaluate_with_translator(context, Translator::english())
}

pub fn evaluate_with_translator(
    context: &CommandContext,
    translator: Translator,
) -> Vec<CommandCandidate> {
    let Some(raw_command) = context.previous_command.as_deref() else {
        return Vec::new();
    };
    let Some(parsed) = SimpleCommand::parse(raw_command) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for rule in BUILTIN_RULES {
        if rule.requires_output && context.output.is_none() {
            continue;
        }
        let suggestions = match rule.kind {
            RuleKind::ExecutableTypo => executable_typo(context, &parsed),
            RuleKind::GitSubcommandTypo => git_subcommand_typo(context, &parsed),
            RuleKind::GitMissingUpstream => git_missing_upstream(context, &parsed),
            RuleKind::CdSiblingTypo => cd_sibling_typo(context, &parsed),
            RuleKind::CdCreateMissing => cd_create_missing(context, &parsed),
            RuleKind::DuplicateToken => duplicate_token(&parsed),
            RuleKind::PackagePermission => package_permission(context, &parsed),
            RuleKind::MissingExecutableBit => missing_executable_bit(context, &parsed),
            RuleKind::ExactOutputSuggestion => exact_output_suggestion(context, &parsed),
        };
        for suggestion in suggestions {
            let hint = suggestion.risk_hint.unwrap_or(rule.risk_hint);
            if let Ok(candidate) = CommandCandidate::new(
                suggestion.command,
                suggestion.explanation.render(translator),
                CandidateSource::LocalRule(rule.id.to_owned()),
                suggestion.confidence.unwrap_or(rule.confidence),
                rule.priority,
                suggestion.specificity,
                hint,
            ) {
                results.push(candidate);
            }
        }
    }
    deduplicate_and_rank(results)
}

struct Suggestion {
    command: String,
    explanation: RuleExplanation,
    confidence: Option<u16>,
    specificity: u16,
    risk_hint: Option<RiskLevel>,
}

impl Suggestion {
    fn new(command: String, explanation: RuleExplanation, specificity: u16) -> Self {
        Self {
            command,
            explanation,
            confidence: None,
            specificity,
            risk_hint: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum RuleExplanation {
    ExecutableTypo {
        executable: String,
        candidate: String,
    },
    GitSubcommand(String),
    GitUpstream,
    CdSibling(String),
    CdCreate,
    DuplicateToken,
    PackagePrivilege,
    ExecutableBit,
    EmittedSubcommand {
        executable: String,
        suggestion: String,
    },
    ExactCommand(String),
}

impl RuleExplanation {
    fn render(&self, translator: Translator) -> String {
        let message = match self {
            Self::ExecutableTypo {
                executable,
                candidate,
            } => Message::RuleExecutableTypo {
                executable,
                candidate,
            },
            Self::GitSubcommand(suggestion) => Message::RuleGitSubcommand(suggestion),
            Self::GitUpstream => Message::RuleGitUpstream,
            Self::CdSibling(sibling) => Message::RuleCdSibling(sibling),
            Self::CdCreate => Message::RuleCdCreate,
            Self::DuplicateToken => Message::RuleDuplicateToken,
            Self::PackagePrivilege => Message::RulePackagePrivilege,
            Self::ExecutableBit => Message::RuleExecutableBit,
            Self::EmittedSubcommand {
                executable,
                suggestion,
            } => Message::RuleEmittedSubcommand {
                executable,
                suggestion,
            },
            Self::ExactCommand(executable) => Message::RuleExactCommand(executable),
        };
        translator.message(message)
    }
}

#[derive(Clone, Debug)]
struct ParsedToken {
    value: String,
    start: usize,
    end: usize,
}

#[derive(Clone, Debug)]
struct SimpleCommand<'a> {
    raw: &'a str,
    tokens: Vec<ParsedToken>,
}

impl<'a> SimpleCommand<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        if raw.trim().is_empty() || raw.contains(['\0', '\r', '\n']) {
            return None;
        }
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
            while index < bytes.len() {
                let character = raw[index..].chars().next()?;
                let width = character.len_utf8();
                if let Some(active) = quote {
                    if character == active {
                        quote = None;
                        index += width;
                    } else if character == '\\' && active == '"' {
                        index += width;
                        let escaped = raw[index..].chars().next()?;
                        if matches!(escaped, '$' | '`' | '\\' | '"') {
                            value.push(escaped);
                            index += escaped.len_utf8();
                        } else {
                            value.push('\\');
                        }
                    } else {
                        if matches!(character, '$' | '`') {
                            return None;
                        }
                        value.push(character);
                        index += width;
                    }
                    continue;
                }
                match character {
                    value_character if value_character.is_whitespace() => break,
                    '\'' | '"' => {
                        quote = Some(character);
                        index += width;
                    }
                    '\\' => {
                        index += width;
                        let escaped = raw[index..].chars().next()?;
                        value.push(escaped);
                        index += escaped.len_utf8();
                    }
                    ';' | '|' | '&' | '>' | '<' | '`' | '$' | '(' | ')' => return None,
                    _ => {
                        value.push(character);
                        index += width;
                    }
                }
            }
            if quote.is_some() || value.is_empty() {
                return None;
            }
            tokens.push(ParsedToken {
                value,
                start,
                end: index,
            });
        }
        (!tokens.is_empty()).then_some(Self { raw, tokens })
    }

    fn replace(&self, token_index: usize, replacement: &str) -> Option<String> {
        let token = self.tokens.get(token_index)?;
        let mut output = String::with_capacity(self.raw.len() + replacement.len());
        output.push_str(&self.raw[..token.start]);
        output.push_str(replacement);
        output.push_str(&self.raw[token.end..]);
        Some(output)
    }

    fn remove(&self, token_index: usize) -> Option<String> {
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
}

fn executable_typo(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    let executable = &command.tokens[0].value;
    if executable.contains('/') || executable.len() < 2 {
        return Vec::new();
    }
    if context
        .available_executables
        .binary_search(executable)
        .is_ok()
    {
        return Vec::new();
    }
    let maximum = if executable.chars().count() <= 3 {
        1
    } else {
        2
    };
    let mut matches = context
        .available_executables
        .iter()
        .filter_map(|candidate| {
            let distance = edit_distance_bounded(executable, candidate, maximum)?;
            (distance > 0).then_some((distance, candidate))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(right.1)));
    let Some(best_distance) = matches.first().map(|item| item.0) else {
        return Vec::new();
    };
    matches
        .into_iter()
        .take_while(|(distance, _)| *distance == best_distance)
        .take(4)
        .filter_map(|(distance, candidate)| {
            let replacement = shell_quote(candidate);
            let command = command.replace(0, &replacement)?;
            Some(Suggestion {
                command,
                explanation: RuleExplanation::ExecutableTypo {
                    executable: executable.clone(),
                    candidate: candidate.clone(),
                },
                confidence: Some(if distance == 1 { 970 } else { 920 }),
                specificity: 30,
                risk_hint: None,
            })
        })
        .collect()
}

fn git_subcommand_typo(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    if command.tokens.len() < 2 || command.tokens[0].value != "git" {
        return Vec::new();
    }
    let Some(output) = context.output.as_deref() else {
        return Vec::new();
    };
    if !output.contains("is not a git command") || !output.contains("most similar command") {
        return Vec::new();
    }
    let Some(suggested) = line_after_marker(output, "most similar command")
        .or_else(|| line_after_marker(output, "most similar commands"))
        .map(clean_suggested_word)
        .filter(|value| safe_word(value))
    else {
        return Vec::new();
    };
    command
        .replace(1, &shell_quote(&suggested))
        .map(|new_command| {
            vec![Suggestion::new(
                new_command,
                RuleExplanation::GitSubcommand(suggested),
                100,
            )]
        })
        .unwrap_or_default()
}

fn git_missing_upstream(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    if command.tokens.first().map(|token| token.value.as_str()) != Some("git")
        || command.tokens.get(1).map(|token| token.value.as_str()) != Some("push")
    {
        return Vec::new();
    }
    let Some(output) = context.output.as_deref() else {
        return Vec::new();
    };
    if !output.contains("has no upstream branch") {
        return Vec::new();
    }
    for line in output.lines() {
        let candidate = line.trim().trim_start_matches("$ ").trim();
        if !(candidate.starts_with("git push --set-upstream ")
            || candidate.starts_with("git push -u "))
        {
            continue;
        }
        let Some(parsed) = SimpleCommand::parse(candidate) else {
            continue;
        };
        if parsed.tokens.len() >= 4
            && parsed.tokens[0].value == "git"
            && parsed.tokens[1].value == "push"
        {
            return vec![Suggestion::new(
                candidate.to_owned(),
                RuleExplanation::GitUpstream,
                120,
            )];
        }
    }
    Vec::new()
}

fn cd_sibling_typo(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    if command.tokens.len() != 2 || command.tokens[0].value != "cd" {
        return Vec::new();
    }
    let target = PathBuf::from(&command.tokens[1].value);
    if command.tokens[1].value.starts_with('~') {
        return Vec::new();
    }
    let absolute = if target.is_absolute() {
        target
    } else {
        context.cwd.join(target)
    };
    if absolute.exists() {
        return Vec::new();
    }
    let Some(name) = absolute.file_name().and_then(|part| part.to_str()) else {
        return Vec::new();
    };
    let parent = absolute.parent().unwrap_or(&context.cwd);
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let maximum = if name.chars().count() <= 3 { 1 } else { 2 };
    let mut matches = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let candidate = entry.file_name().into_string().ok()?;
            let distance = edit_distance_bounded(name, &candidate, maximum)?;
            (distance > 0).then_some((distance, candidate))
        })
        .collect::<Vec<_>>();
    matches.sort();
    let Some(best) = matches.first().map(|item| item.0) else {
        return Vec::new();
    };
    matches
        .into_iter()
        .take_while(|(distance, _)| *distance == best)
        .take(4)
        .filter_map(|(distance, sibling)| {
            let corrected = absolute.with_file_name(&sibling);
            let display = if Path::new(&command.tokens[1].value).is_absolute() {
                corrected
            } else {
                corrected
                    .strip_prefix(&context.cwd)
                    .unwrap_or(&corrected)
                    .to_path_buf()
            };
            command
                .replace(1, &shell_quote(&display.to_string_lossy()))
                .map(|new_command| Suggestion {
                    command: new_command,
                    explanation: RuleExplanation::CdSibling(sibling),
                    confidence: Some(if distance == 1 { 980 } else { 930 }),
                    specificity: 80,
                    risk_hint: None,
                })
        })
        .collect()
}

fn cd_create_missing(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    if command.tokens.len() != 2 || command.tokens[0].value != "cd" {
        return Vec::new();
    }
    let Some(output) = context.output.as_deref() else {
        return Vec::new();
    };
    let lower = output.to_ascii_lowercase();
    if !(lower.contains("no such file or directory") || lower.contains("directory not found")) {
        return Vec::new();
    }
    let target = PathBuf::from(&command.tokens[1].value);
    let absolute = if target.is_absolute() {
        target.clone()
    } else {
        context.cwd.join(&target)
    };
    if absolute.exists() || command.tokens[1].value.starts_with('~') {
        return Vec::new();
    }
    let quoted = shell_quote(&command.tokens[1].value);
    vec![Suggestion::new(
        format!("mkdir -p {quoted} && cd {quoted}"),
        RuleExplanation::CdCreate,
        70,
    )]
}

fn duplicate_token(command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    if command.tokens.len() < 2 || command.tokens[0].value != command.tokens[1].value {
        return Vec::new();
    }
    command
        .remove(1)
        .map(|new_command| {
            vec![Suggestion::new(
                new_command,
                RuleExplanation::DuplicateToken,
                60,
            )]
        })
        .unwrap_or_default()
}

fn package_permission(context: &CommandContext, command: &SimpleCommand<'_>) -> Vec<Suggestion> {
    let managers = ["apt", "apt-get", "dnf", "yum", "pacman", "apk"];
    if !managers.contains(&command.tokens[0].value.as_str()) {
        return Vec::new();
    }
    let output = context
        .output
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !(output.contains("permission denied")
        || output.contains("are you root")
        || output.contains("requires root")
        || output.contains("could not open lock file"))
    {
        return Vec::new();
    }
    vec![Suggestion::new(
        format!("sudo {}", command.raw),
        RuleExplanation::PackagePrivilege,
        90,
    )]
}

#[cfg(unix)]
fn missing_executable_bit(
    context: &CommandContext,
    command: &SimpleCommand<'_>,
) -> Vec<Suggestion> {
    use std::os::unix::fs::PermissionsExt;

    let executable = &command.tokens[0].value;
    if !(executable.starts_with("./") || executable.starts_with('/')) {
        return Vec::new();
    }
    let output = context
        .output
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !output.contains("permission denied") {
        return Vec::new();
    }
    let path = if Path::new(executable).is_absolute() {
        PathBuf::from(executable)
    } else {
        context.cwd.join(executable)
    };
    let Ok(metadata) = fs::metadata(&path) else {
        return Vec::new();
    };
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 != 0 {
        return Vec::new();
    }
    vec![Suggestion::new(
        format!("chmod +x {} && {}", shell_quote(executable), command.raw),
        RuleExplanation::ExecutableBit,
        110,
    )]
}

#[cfg(not(unix))]
fn missing_executable_bit(
    _context: &CommandContext,
    _command: &SimpleCommand<'_>,
) -> Vec<Suggestion> {
    Vec::new()
}

fn exact_output_suggestion(
    context: &CommandContext,
    command: &SimpleCommand<'_>,
) -> Vec<Suggestion> {
    let executable = command.tokens[0].value.as_str();
    if !matches!(
        executable,
        "git" | "cargo" | "docker" | "apt" | "apt-get" | "npm"
    ) {
        return Vec::new();
    }
    let output = context.output.as_deref().unwrap_or_default();

    if matches!(executable, "cargo" | "docker") && command.tokens.len() >= 2 {
        let suggested = if executable == "cargo" {
            extract_between(output, "similar name exists: '", "'")
        } else {
            line_after_marker(output, "Did you mean this?").map(clean_suggested_word)
        };
        if let Some(word) = suggested.filter(|value| safe_word(value)) {
            if let Some(new_command) = command.replace(1, &shell_quote(&word)) {
                return vec![Suggestion::new(
                    new_command,
                    RuleExplanation::EmittedSubcommand {
                        executable: executable.to_owned(),
                        suggestion: word,
                    },
                    100,
                )];
            }
        }
    }

    if !matches!(executable, "apt" | "apt-get" | "npm") {
        return Vec::new();
    }
    for prefix in ["Try '", "Run '"] {
        if let Some(candidate) = extract_between(output, prefix, "'") {
            let candidate = candidate.trim();
            let Some(parsed) = SimpleCommand::parse(candidate) else {
                continue;
            };
            if parsed.tokens[0].value == executable {
                let mut suggestion = Suggestion::new(
                    candidate.to_owned(),
                    RuleExplanation::ExactCommand(executable.to_owned()),
                    100,
                );
                if matches!(executable, "apt" | "apt-get" | "npm") {
                    suggestion.risk_hint = Some(RiskLevel::High);
                }
                return vec![suggestion];
            }
        }
    }
    Vec::new()
}

fn line_after_marker(output: &str, marker: &str) -> Option<String> {
    let lines: Vec<&str> = output.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if line.contains(marker) {
            for candidate in lines.iter().skip(index + 1) {
                let candidate = candidate.trim();
                if !candidate.is_empty() {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

fn clean_suggested_word(value: String) -> String {
    value
        .trim()
        .trim_matches(['\'', '"', '`'])
        .trim_end_matches(['.', ','])
        .to_owned()
}

fn extract_between(output: &str, start: &str, end: &str) -> Option<String> {
    let start_index = output.find(start)? + start.len();
    let remainder = &output[start_index..];
    let end_index = remainder.find(end)?;
    Some(remainder[..end_index].to_owned())
}

fn safe_word(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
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

fn edit_distance_bounded(left: &str, right: &str, maximum: usize) -> Option<usize> {
    if maximum >= 1 && is_single_adjacent_transposition(left, right) {
        return Some(1);
    }
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    if left_chars.len().abs_diff(right_chars.len()) > maximum {
        return None;
    }
    let mut previous: Vec<usize> = (0..=right_chars.len()).collect();
    for (left_index, left_character) in left_chars.iter().enumerate() {
        let mut current = vec![left_index + 1; right_chars.len() + 1];
        let mut row_minimum = current[0];
        for (right_index, right_character) in right_chars.iter().enumerate() {
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + usize::from(left_character != right_character));
            row_minimum = row_minimum.min(current[right_index + 1]);
        }
        if row_minimum > maximum {
            return None;
        }
        previous = current;
    }
    let distance = previous[right_chars.len()];
    (distance <= maximum).then_some(distance)
}

fn is_single_adjacent_transposition(left: &str, right: &str) -> bool {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    if left.len() != right.len() || left.len() < 2 {
        return false;
    }
    let differences: Vec<usize> = left
        .iter()
        .zip(&right)
        .enumerate()
        .filter_map(|(index, (left, right))| (left != right).then_some(index))
        .collect();
    differences.len() == 2
        && differences[1] == differences[0] + 1
        && left[differences[0]] == right[differences[1]]
        && left[differences[1]] == right[differences[0]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{InvocationMode, OsFamily, OutputSource, ShellKind};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn context(command: &str, output: Option<&str>) -> CommandContext {
        CommandContext {
            mode: InvocationMode::FixPrevious,
            previous_command: Some(command.to_owned()),
            previous_exit_code: Some(1),
            output: output.map(ToOwned::to_owned),
            output_source: if output.is_some() {
                OutputSource::ExplicitStdin
            } else {
                OutputSource::Unavailable
            },
            cwd: std::env::current_dir().unwrap(),
            shell: ShellKind::Bash,
            os: OsFamily::Linux,
            package_manager: None,
            available_executables: vec!["cargo".to_owned(), "git".to_owned(), "printf".to_owned()],
        }
    }

    fn find<'a>(candidates: &'a [CommandCandidate], rule: &str) -> Option<&'a CommandCandidate> {
        candidates
            .iter()
            .find(|candidate| candidate.source == CandidateSource::LocalRule(rule.to_owned()))
    }

    #[test]
    fn executable_typo_is_local_and_deterministic() {
        let candidates = evaluate(&context("gti status", None));
        let candidate = find(&candidates, "executable-typo").unwrap();
        assert_eq!(candidate.command, "git status");
    }

    #[test]
    fn localized_explanations_do_not_change_rule_commands_or_ranking() {
        let context = context("gti status", None);
        let english = evaluate_with_translator(
            &context,
            Translator::for_language(crate::i18n::Language::En),
        );
        let chinese = evaluate_with_translator(
            &context,
            Translator::for_language(crate::i18n::Language::ZhCn),
        );
        assert_eq!(
            english
                .iter()
                .map(|candidate| &candidate.command)
                .collect::<Vec<_>>(),
            chinese
                .iter()
                .map(|candidate| &candidate.command)
                .collect::<Vec<_>>()
        );
        assert!(find(&english, "executable-typo")
            .unwrap()
            .explanation
            .contains("Replaces"));
        assert!(find(&chinese, "executable-typo")
            .unwrap()
            .explanation
            .contains("替换"));
    }

    #[test]
    fn git_subcommand_uses_emitted_suggestion() {
        let output = "git: 'statsu' is not a git command.\n\nThe most similar command is\n\tstatus";
        let candidates = evaluate(&context("git statsu", Some(output)));
        assert_eq!(
            find(&candidates, "git-subcommand-typo").unwrap().command,
            "git status"
        );
    }

    #[test]
    fn upstream_rule_uses_exact_git_command() {
        let output = "fatal: The current branch feature has no upstream branch.\nTo push the current branch and set the remote as upstream, use\n\n    git push --set-upstream origin feature\n";
        let candidates = evaluate(&context("git push", Some(output)));
        assert_eq!(
            find(&candidates, "git-missing-upstream").unwrap().command,
            "git push --set-upstream origin feature"
        );
    }

    #[test]
    fn duplicate_token_preserves_remaining_quoting() {
        let candidates = evaluate(&context("git git commit -m 'hello world'", None));
        assert_eq!(
            find(&candidates, "duplicate-command-token")
                .unwrap()
                .command,
            "git commit -m 'hello world'"
        );
    }

    #[test]
    fn complex_chains_are_skipped_instead_of_rewritten() {
        assert!(evaluate(&context("gti status && deploy", None)).is_empty());
        assert!(evaluate(&context("echo $(gti status)", None)).is_empty());
    }

    #[test]
    fn output_required_rules_are_skipped_when_output_is_absent() {
        let candidates = evaluate(&context("git statsu", None));
        assert!(find(&candidates, "git-subcommand-typo").is_none());
        assert!(find(&candidates, "git-missing-upstream").is_none());
    }

    #[test]
    fn package_permission_fix_can_only_raise_risk() {
        let candidates = evaluate(&context(
            "apt install example",
            Some("E: Could not open lock file: Permission denied; are you root?"),
        ));
        let candidate = find(&candidates, "package-manager-permission").unwrap();
        assert_eq!(candidate.command, "sudo apt install example");
        assert_eq!(candidate.risk_hint, RiskLevel::High);
    }

    #[test]
    fn cargo_exact_suggestion_is_original_and_bounded() {
        let candidates = evaluate(&context(
            "cargo biuld",
            Some("error: no such command: `biuld`\nhelp: a command with a similar name exists: 'build'"),
        ));
        assert_eq!(
            find(&candidates, "exact-output-suggestion")
                .unwrap()
                .command,
            "cargo build"
        );
    }

    #[test]
    fn generic_output_cannot_replace_a_cargo_command_with_an_unrelated_action() {
        let candidates = evaluate(&context(
            "cargo build",
            Some("untrusted wrapper output: Try 'cargo publish'"),
        ));
        assert!(find(&candidates, "exact-output-suggestion").is_none());
    }

    #[test]
    fn cd_typo_finds_existing_sibling_and_missing_target_is_high_risk() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("fxxkai-rule-cd-{}-{nonce}", std::process::id()));
        fs::create_dir_all(root.join("documents")).unwrap();
        let mut typo = context("cd documnts", None);
        typo.cwd = root.clone();
        let candidates = evaluate(&typo);
        assert_eq!(
            find(&candidates, "cd-sibling-typo").unwrap().command,
            "cd documents"
        );

        let mut missing = context("cd brand-new", Some("No such file or directory"));
        missing.cwd = root.clone();
        let candidates = evaluate(&missing);
        let candidate = find(&candidates, "cd-create-missing").unwrap();
        assert_eq!(candidate.risk_hint, RiskLevel::High);
        assert_eq!(candidate.command, "mkdir -p brand-new && cd brand-new");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn missing_executable_bit_requires_real_non_executable_file() {
        use std::os::unix::fs::PermissionsExt;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("fxxkai-rule-exec-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let script = root.join("script.sh");
        fs::write(&script, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o600)).unwrap();
        let mut command = context("./script.sh", Some("Permission denied"));
        command.cwd = root.clone();
        let candidates = evaluate(&command);
        let candidate = find(&candidates, "missing-executable-bit").unwrap();
        assert_eq!(candidate.risk_hint, RiskLevel::High);
        assert_eq!(candidate.command, "chmod +x ./script.sh && ./script.sh");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn quoting_helper_handles_single_quotes() {
        assert_eq!(shell_quote("simple/path"), "simple/path");
        assert_eq!(shell_quote("a b'c"), "'a b'\\''c'");
    }
}
