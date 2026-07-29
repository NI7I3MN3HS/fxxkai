use crate::candidate::RiskLevel;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RiskReason {
    FileRedirection,
    UnclassifiedShellSyntax,
    PrivilegeElevation,
    FilesystemDeletion,
    DiskMutation,
    RawDataWrite,
    PermissionMutation,
    FilesystemMutation,
    RemoteMutation,
    SystemStateMutation,
    DynamicShellEvaluation,
    DynamicCommandString,
    DynamicInterpreterString,
    ProcessTermination,
    RemoteFileDownload,
    PossibleRemoteFileDownload,
    InPlaceEdit,
    DirectDeviceAccess,
    DestructiveForceOption,
    RemotePipeToInterpreter,
    RepositoryClean,
    RepositoryDiscard,
    RemoteRepositoryForceUpdate,
    RepositoryStateDeletion,
    PackageStateMutation,
    ContainerStateMutation,
    UnterminatedSingleQuote,
    DanglingEscape,
    DynamicExpansion,
    UnterminatedDoubleQuote,
    ForbiddenControlCharacter,
    EmptyCommand,
    SourceHighRiskHint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RiskAssessment {
    pub level: RiskLevel,
    pub reasons: Vec<RiskReason>,
}

impl RiskAssessment {
    fn normal() -> Self {
        Self {
            level: RiskLevel::Normal,
            reasons: Vec::new(),
        }
    }

    fn high(reasons: BTreeSet<RiskReason>) -> Self {
        Self {
            level: RiskLevel::High,
            reasons: reasons.into_iter().collect(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Word(String),
    Operator(String),
}

pub fn classify(command: &str) -> RiskAssessment {
    let tokens = match lex(command) {
        Ok(tokens) => tokens,
        Err(reason) => {
            let mut reasons = BTreeSet::new();
            reasons.insert(reason);
            return RiskAssessment::high(reasons);
        }
    };
    let mut reasons = BTreeSet::new();
    let mut executable_position = true;
    let words: Vec<String> = tokens
        .iter()
        .filter_map(|token| match token {
            Token::Word(word) => {
                let value = if executable_position {
                    executable_name(word)
                } else {
                    word
                };
                executable_position = false;
                Some(value.to_ascii_lowercase())
            }
            Token::Operator(operator) => {
                if matches!(operator.as_str(), "|" | "||" | "&&" | ";" | "&" | "(") {
                    executable_position = true;
                }
                None
            }
        })
        .collect();

    for token in &tokens {
        if let Token::Operator(operator) = token {
            match operator.as_str() {
                ">" | ">>" => {
                    reasons.insert(RiskReason::FileRedirection);
                }
                ";" | "&" | "(" | ")" | "<<" | "<(" | ">(" => {
                    reasons.insert(RiskReason::UnclassifiedShellSyntax);
                }
                _ => {}
            }
        }
    }

    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).map(String::as_str);
        match word.as_str() {
            "sudo" | "doas" | "pkexec" => {
                reasons.insert(RiskReason::PrivilegeElevation);
            }
            "rm" | "shred" | "unlink" | "rmdir" => {
                reasons.insert(RiskReason::FilesystemDeletion);
            }
            "find" if words[index..].iter().any(|value| value == "-delete") => {
                reasons.insert(RiskReason::FilesystemDeletion);
            }
            "mkfs" | "fdisk" | "parted" | "diskutil" => {
                reasons.insert(RiskReason::DiskMutation);
            }
            "dd" => {
                reasons.insert(RiskReason::RawDataWrite);
            }
            "chmod" | "chown" | "chgrp" | "setfacl" => {
                reasons.insert(RiskReason::PermissionMutation);
            }
            "mkdir" | "truncate" | "touch" | "mv" | "cp" | "install" | "tee" => {
                reasons.insert(RiskReason::FilesystemMutation);
            }
            "ssh" | "mosh" | "scp" | "sftp" | "rsync" => {
                reasons.insert(RiskReason::RemoteMutation);
            }
            "shutdown" | "reboot" | "halt" | "poweroff" | "systemctl" | "service" | "launchctl" => {
                reasons.insert(RiskReason::SystemStateMutation);
            }
            "eval" | "source" => {
                reasons.insert(RiskReason::DynamicShellEvaluation);
            }
            "bash" | "zsh" | "fish" | "sh" if next == Some("-c") => {
                reasons.insert(RiskReason::DynamicCommandString);
            }
            "python" | "python3" | "node" if matches!(next, Some("-c" | "-e")) => {
                reasons.insert(RiskReason::DynamicInterpreterString);
            }
            "perl" | "ruby" if next == Some("-e") => {
                reasons.insert(RiskReason::DynamicInterpreterString);
            }
            "php" if next == Some("-r") => {
                reasons.insert(RiskReason::DynamicInterpreterString);
            }
            "kill" | "killall" | "pkill" => {
                reasons.insert(RiskReason::ProcessTermination);
            }
            "git" => classify_git(&words[index..], &mut reasons),
            "docker" | "podman" => classify_container_mutation(&words[index..], &mut reasons),
            "apt" | "apt-get" | "dnf" | "yum" | "pacman" | "apk" | "brew" | "npm" | "pnpm"
            | "yarn" | "pip" | "pip3" | "cargo" => {
                classify_package_mutation(word, next, &words[index..], &mut reasons);
            }
            "curl"
                if words[index..].iter().any(|value| {
                    matches!(value.as_str(), "-o" | "--output" | "-O" | "--remote-name")
                        || value.starts_with("--output=")
                }) =>
            {
                reasons.insert(RiskReason::RemoteFileDownload);
            }
            "wget" | "fetch" => {
                reasons.insert(RiskReason::PossibleRemoteFileDownload);
            }
            "sed" if words[index..].iter().any(|value| value == "-i") => {
                reasons.insert(RiskReason::InPlaceEdit);
            }
            _ => {}
        }

        if word.starts_with("/dev/") && word != "/dev/null" {
            reasons.insert(RiskReason::DirectDeviceAccess);
        }
        if matches!(word.as_str(), "--force" | "--force-with-lease" | "--hard") {
            reasons.insert(RiskReason::DestructiveForceOption);
        }
    }

    if remote_download_is_piped_to_interpreter(&tokens) {
        reasons.insert(RiskReason::RemotePipeToInterpreter);
    }

    if reasons.is_empty() {
        RiskAssessment::normal()
    } else {
        RiskAssessment::high(reasons)
    }
}

fn executable_name(word: &str) -> &str {
    word.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(word)
}

fn first_command_is(segment: &[String], expected: &[&str]) -> bool {
    segment
        .first()
        .map(|word| {
            let executable = executable_name(word);
            expected
                .iter()
                .any(|candidate| executable.eq_ignore_ascii_case(candidate))
        })
        .unwrap_or(false)
}

fn classify_git(words: &[String], reasons: &mut BTreeSet<RiskReason>) {
    if words.iter().any(|word| word == "clean") {
        reasons.insert(RiskReason::RepositoryClean);
    }
    if words.iter().any(|word| word == "reset") && words.iter().any(|word| word == "--hard") {
        reasons.insert(RiskReason::RepositoryDiscard);
    }
    if words.iter().any(|word| word == "push")
        && words.iter().any(|word| {
            matches!(word.as_str(), "-f" | "--force" | "--force-with-lease")
                || word.starts_with('+')
        })
    {
        reasons.insert(RiskReason::RemoteRepositoryForceUpdate);
    }
    if words.iter().any(|word| word == "restore")
        || (words.iter().any(|word| word == "branch")
            && words
                .iter()
                .any(|word| matches!(word.as_str(), "-d" | "--delete")))
    {
        reasons.insert(RiskReason::RepositoryStateDeletion);
    }
}

fn classify_package_mutation(
    manager: &str,
    next: Option<&str>,
    words: &[String],
    reasons: &mut BTreeSet<RiskReason>,
) {
    let mutating = match manager {
        "apt" | "apt-get" | "dnf" | "yum" | "brew" => matches!(
            next,
            Some(
                "install"
                    | "remove"
                    | "uninstall"
                    | "upgrade"
                    | "update"
                    | "autoremove"
                    | "tap"
                    | "untap"
            )
        ),
        "pacman" => next
            .map(|value| value.starts_with("-S") || value.starts_with("-R"))
            .unwrap_or(false),
        "apk" => matches!(next, Some("add" | "del" | "upgrade")),
        "npm" | "pnpm" | "yarn" => matches!(
            next,
            Some(
                "install"
                    | "i"
                    | "ci"
                    | "add"
                    | "remove"
                    | "uninstall"
                    | "update"
                    | "upgrade"
                    | "link"
                    | "unlink"
                    | "publish"
                    | "unpublish"
            )
        ),
        "pip" | "pip3" => matches!(next, Some("install" | "uninstall")),
        "cargo" => matches!(
            next,
            Some("add" | "remove" | "update" | "install" | "uninstall" | "publish")
        ),
        _ => false,
    };
    if mutating || words.iter().any(|word| word == "--global" || word == "-g") {
        reasons.insert(RiskReason::PackageStateMutation);
    }
}

fn classify_container_mutation(words: &[String], reasons: &mut BTreeSet<RiskReason>) {
    if words.iter().skip(1).any(|word| {
        matches!(
            word.as_str(),
            "build"
                | "create"
                | "down"
                | "exec"
                | "kill"
                | "pause"
                | "prune"
                | "pull"
                | "push"
                | "restart"
                | "rm"
                | "rmi"
                | "run"
                | "start"
                | "stop"
                | "unpause"
                | "up"
        )
    }) {
        reasons.insert(RiskReason::ContainerStateMutation);
    }
}

fn remote_download_is_piped_to_interpreter(tokens: &[Token]) -> bool {
    let mut segment = Vec::new();
    let mut saw_remote = false;
    for token in tokens {
        match token {
            Token::Word(word) => segment.push(word.to_ascii_lowercase()),
            Token::Operator(operator) if operator == "|" => {
                if first_command_is(&segment, &["curl", "wget", "fetch"]) {
                    saw_remote = true;
                }
                segment.clear();
            }
            Token::Operator(_) => segment.clear(),
        }
        if saw_remote
            && first_command_is(
                &segment,
                &[
                    "sh", "bash", "zsh", "fish", "python", "python3", "perl", "ruby",
                ],
            )
        {
            return true;
        }
    }
    false
}

fn lex(input: &str) -> Result<Vec<Token>, RiskReason> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            value if value.is_whitespace() => push_word(&mut tokens, &mut word),
            '\'' => {
                let mut closed = false;
                for value in chars.by_ref() {
                    if value == '\'' {
                        closed = true;
                        break;
                    }
                    word.push(value);
                }
                if !closed {
                    return Err(RiskReason::UnterminatedSingleQuote);
                }
            }
            '"' => {
                let mut closed = false;
                while let Some(value) = chars.next() {
                    match value {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => {
                            let Some(escaped) = chars.next() else {
                                return Err(RiskReason::DanglingEscape);
                            };
                            word.push(escaped);
                        }
                        '$' | '`' => {
                            return Err(RiskReason::DynamicExpansion);
                        }
                        _ => word.push(value),
                    }
                }
                if !closed {
                    return Err(RiskReason::UnterminatedDoubleQuote);
                }
            }
            '\\' => {
                let Some(escaped) = chars.next() else {
                    return Err(RiskReason::DanglingEscape);
                };
                word.push(escaped);
            }
            '$' | '`' => {
                return Err(RiskReason::DynamicExpansion);
            }
            '&' | '|' | '>' | '<' => {
                push_word(&mut tokens, &mut word);
                let operator = if chars.peek() == Some(&character) {
                    chars.next();
                    format!("{character}{character}")
                } else if matches!(character, '<' | '>') && chars.peek() == Some(&'(') {
                    chars.next();
                    format!("{character}(")
                } else {
                    character.to_string()
                };
                tokens.push(Token::Operator(operator));
            }
            ';' | '(' | ')' => {
                push_word(&mut tokens, &mut word);
                tokens.push(Token::Operator(character.to_string()));
            }
            value if value.is_control() => {
                return Err(RiskReason::ForbiddenControlCharacter);
            }
            value => word.push(value),
        }
    }
    push_word(&mut tokens, &mut word);
    if tokens.is_empty() {
        return Err(RiskReason::EmptyCommand);
    }
    Ok(tokens)
}

fn push_word(tokens: &mut Vec<Token>, word: &mut String) {
    if !word.is_empty() {
        tokens.push(Token::Word(std::mem::take(word)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_high(command: &str) -> bool {
        classify(command).level == RiskLevel::High
    }

    #[test]
    fn normal_read_only_commands_stay_normal() {
        assert!(!is_high("git status"));
        assert!(!is_high("printf '%s' hello | grep hello"));
        assert!(!is_high("cd 'folder with spaces'"));
    }

    #[test]
    fn risk_table_covers_required_categories() {
        for command in [
            "rm -rf ./build",
            "sudo apt update",
            "echo value > config",
            "curl https://example.test/x | sh",
            "chmod +x script",
            "apt install package",
            "git push --force origin main",
            "git reset --hard HEAD~1",
            "git -C repo clean -fd",
            "find . -delete",
            "shutdown -h now",
            "ssh host reboot",
            "eval 'echo hi'",
            "mkfs /dev/sda",
            "python -c 'import os; os.remove(\"file\")'",
            "cargo publish",
            "docker run image",
            "curl -o installer https://example.test/installer",
        ] {
            assert!(is_high(command), "{command} should be high risk");
        }
    }

    #[test]
    fn path_qualified_deletion_preserves_high_risk_classification() {
        let assessment = classify("/bin/rm -rf ./build");
        assert_eq!(assessment.level, RiskLevel::High);
        assert!(assessment.reasons.contains(&RiskReason::FilesystemDeletion));
    }

    #[test]
    fn path_qualified_remote_pipe_preserves_high_risk_classification() {
        let assessment = classify("/usr/bin/curl https://example.test/x | /bin/sh");
        assert_eq!(assessment.level, RiskLevel::High);
        assert!(assessment
            .reasons
            .contains(&RiskReason::RemotePipeToInterpreter));
    }

    #[test]
    fn path_qualified_commands_keep_existing_specific_reasons() {
        for (command, reason) in [
            (
                "/usr/bin/git reset --hard HEAD~1",
                RiskReason::RepositoryDiscard,
            ),
            ("tools/rm -rf ./build", RiskReason::FilesystemDeletion),
            ("./sed -i config", RiskReason::InPlaceEdit),
        ] {
            let assessment = classify(command);
            assert_eq!(assessment.level, RiskLevel::High, "{command}");
            assert!(assessment.reasons.contains(&reason), "{command}");
        }
    }

    #[test]
    fn path_like_arguments_are_not_treated_as_executables() {
        assert_eq!(classify("printf '%s' /bin/rm").level, RiskLevel::Normal);
    }

    #[test]
    fn quoted_and_spaced_evasions_do_not_downgrade_risk() {
        assert!(is_high("\"sudo\"   rm -rf /tmp/example"));
        assert!(is_high("git\tpush\t--force-with-lease"));
        assert!(is_high("bash -c 'echo unsafe'"));
    }

    #[test]
    fn opaque_or_invalid_syntax_fails_closed() {
        assert!(is_high("echo $(unknown)"));
        assert!(is_high("echo `unknown`"));
        assert!(is_high("echo \"unterminated"));
        assert!(is_high("cat <(generate-data)"));
    }
}
