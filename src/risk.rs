use crate::candidate::RiskLevel;
use crate::command::{executable_basename, resolve_risk_execution_prefix};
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SegmentTerminator {
    Pipe,
    Control,
    End,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ResolvedSegment {
    executable: Option<String>,
    terminator: SegmentTerminator,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RemotePipelineRisk {
    None,
    Direct,
    DisconnectedByControl,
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

    for token in &tokens {
        match token {
            Token::Word(word) => {
                let word = word.to_ascii_lowercase();
                if word.starts_with("/dev/") && word != "/dev/null" {
                    reasons.insert(RiskReason::DirectDeviceAccess);
                }
            }
            Token::Operator(operator) => match operator.as_str() {
                ">" | ">>" => {
                    reasons.insert(RiskReason::FileRedirection);
                }
                ";" | "&" | "(" | ")" | "<<" | "<(" | ">(" => {
                    reasons.insert(RiskReason::UnclassifiedShellSyntax);
                }
                _ => {}
            },
        }
    }

    let (words, segments) = resolve_segments(&tokens, &mut reasons);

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

        if matches!(word.as_str(), "--force" | "--force-with-lease" | "--hard") {
            reasons.insert(RiskReason::DestructiveForceOption);
        }
    }

    match classify_remote_pipeline(&segments) {
        RemotePipelineRisk::Direct => {
            reasons.insert(RiskReason::RemotePipeToInterpreter);
        }
        RemotePipelineRisk::DisconnectedByControl => {
            reasons.insert(RiskReason::UnclassifiedShellSyntax);
        }
        RemotePipelineRisk::None => {}
    }

    if reasons.is_empty() {
        RiskAssessment::normal()
    } else {
        RiskAssessment::high(reasons)
    }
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

fn resolve_segments(
    tokens: &[Token],
    reasons: &mut BTreeSet<RiskReason>,
) -> (Vec<String>, Vec<ResolvedSegment>) {
    let mut words = Vec::new();
    let mut segments = Vec::new();
    let mut segment_words = Vec::new();
    let mut skip_redirection_target = false;

    for token in tokens {
        match token {
            Token::Word(word) => {
                let index = words.len();
                words.push(word.clone());
                if skip_redirection_target {
                    skip_redirection_target = false;
                } else {
                    segment_words.push(index);
                }
            }
            Token::Operator(operator) => {
                if is_redirection_operator(operator) {
                    skip_redirection_target = true;
                    continue;
                }
                let Some(terminator) = segment_terminator(operator) else {
                    continue;
                };
                resolve_segment(
                    &mut words,
                    &segment_words,
                    terminator,
                    &mut segments,
                    reasons,
                );
                segment_words.clear();
                skip_redirection_target = false;
            }
        }
    }
    resolve_segment(
        &mut words,
        &segment_words,
        SegmentTerminator::End,
        &mut segments,
        reasons,
    );

    for word in &mut words {
        word.make_ascii_lowercase();
    }
    (words, segments)
}

fn resolve_segment(
    words: &mut [String],
    segment_words: &[usize],
    terminator: SegmentTerminator,
    segments: &mut Vec<ResolvedSegment>,
    reasons: &mut BTreeSet<RiskReason>,
) {
    if segment_words.is_empty() {
        return;
    }

    let resolution = {
        let segment = segment_words
            .iter()
            .map(|index| words[*index].as_str())
            .collect::<Vec<_>>();
        resolve_risk_execution_prefix(&segment)
    };
    let executable = match resolution {
        Ok(resolved) => {
            for wrapper in resolved.wrappers {
                let index = segment_words[wrapper.token_range.start];
                words[index] = executable_basename(&words[index]).to_owned();
            }
            let index = segment_words[resolved.executable_index];
            words[index] = executable_basename(&words[index]).to_owned();
            Some(words[index].to_ascii_lowercase())
        }
        Err(_) => {
            reasons.insert(RiskReason::UnclassifiedShellSyntax);
            None
        }
    };
    segments.push(ResolvedSegment {
        executable,
        terminator,
    });
}

fn is_redirection_operator(operator: &str) -> bool {
    matches!(operator, ">" | ">>" | "<" | "<<" | "<(" | ">(")
}

fn segment_terminator(operator: &str) -> Option<SegmentTerminator> {
    match operator {
        "|" => Some(SegmentTerminator::Pipe),
        "||" | "&&" | ";" | "&" | "(" | ")" => Some(SegmentTerminator::Control),
        _ => None,
    }
}

fn classify_remote_pipeline(segments: &[ResolvedSegment]) -> RemotePipelineRisk {
    let mut saw_remote = false;
    let mut disconnected_remote = false;
    for segment in segments {
        let is_interpreter = segment.executable.as_deref().is_some_and(|executable| {
            matches!(
                executable,
                "sh" | "bash" | "zsh" | "fish" | "python" | "python3" | "perl" | "ruby"
            )
        });
        if saw_remote && is_interpreter {
            return RemotePipelineRisk::Direct;
        }
        if disconnected_remote && is_interpreter {
            return RemotePipelineRisk::DisconnectedByControl;
        }

        match segment.terminator {
            SegmentTerminator::Pipe => {
                saw_remote |= segment
                    .executable
                    .as_deref()
                    .is_some_and(|executable| matches!(executable, "curl" | "wget" | "fetch"));
            }
            SegmentTerminator::Control => {
                disconnected_remote |= saw_remote;
                saw_remote = false;
            }
            SegmentTerminator::End => saw_remote = false,
        }
    }
    RemotePipelineRisk::None
}

fn lex(input: &str) -> Result<Vec<Token>, RiskReason> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut word_has_quoted_or_escaped_component = false;
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            value if value.is_whitespace() => {
                push_word(&mut tokens, &mut word);
                word_has_quoted_or_escaped_component = false;
            }
            '\'' => {
                word_has_quoted_or_escaped_component = true;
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
                word_has_quoted_or_escaped_component = true;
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
                word_has_quoted_or_escaped_component = true;
                let Some(escaped) = chars.next() else {
                    return Err(RiskReason::DanglingEscape);
                };
                word.push(escaped);
            }
            '$' | '`' => {
                return Err(RiskReason::DynamicExpansion);
            }
            '&' | '|' | '>' | '<' => {
                let attached_io_number = matches!(character, '<' | '>')
                    && !word_has_quoted_or_escaped_component
                    && !word.is_empty()
                    && word.bytes().all(|byte| byte.is_ascii_digit());
                if attached_io_number {
                    word.clear();
                } else {
                    push_word(&mut tokens, &mut word);
                }
                word_has_quoted_or_escaped_component = false;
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
                word_has_quoted_or_escaped_component = false;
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

    #[test]
    fn path_qualified_executables_keep_specific_risk_reasons() {
        for (command, reason) in [
            ("/bin/rm -rf ./build", RiskReason::FilesystemDeletion),
            ("tools/rm -rf ./build", RiskReason::FilesystemDeletion),
            (
                "/usr/bin/git reset --hard HEAD~1",
                RiskReason::RepositoryDiscard,
            ),
            ("./sed -i config", RiskReason::InPlaceEdit),
            ("/usr/bin/apt install jq", RiskReason::PackageStateMutation),
            ("/bin/chmod +x script", RiskReason::PermissionMutation),
            (
                "/usr/bin/sudo -n /bin/echo ok",
                RiskReason::PrivilegeElevation,
            ),
            (
                "/usr/bin/doas -n /bin/echo ok",
                RiskReason::PrivilegeElevation,
            ),
        ] {
            let assessment = classify(command);
            assert_eq!(assessment.level, RiskLevel::High, "{command}");
            assert!(
                assessment.reasons.contains(&reason),
                "{command}: {assessment:?}"
            );
        }
    }

    #[test]
    fn executable_normalization_preserves_direct_device_risk() {
        let assessment = classify("/dev/sda");
        assert_eq!(assessment.level, RiskLevel::High);
        assert!(assessment.reasons.contains(&RiskReason::DirectDeviceAccess));
    }

    #[test]
    fn assignments_and_supported_wrappers_resolve_the_underlying_executable() {
        for command in [
            "VAR=value /bin/rm -rf ./build",
            "env /bin/rm -rf ./build",
            "command -- /bin/rm -rf ./build",
            "env -i -u OLD_MODE LANG=C /bin/rm -rf ./build",
            "sudo -n -u root -- /bin/rm -rf ./build",
            "/usr/bin/env /usr/bin/command -- tools/rm -rf ./build",
            "/usr/bin/doas -u root /bin/rm -rf ./build",
        ] {
            let assessment = classify(command);
            assert!(
                assessment.reasons.contains(&RiskReason::FilesystemDeletion),
                "{command}: {assessment:?}"
            );
        }
    }

    #[test]
    fn unsupported_wrapper_syntax_fails_closed() {
        for command in [
            "env --unknown /bin/echo ok",
            "command -v /bin/echo",
            "sudo --unknown /bin/echo ok",
            "/usr/bin/doas --unknown /bin/echo ok",
        ] {
            let assessment = classify(command);
            assert_eq!(assessment.level, RiskLevel::High, "{command}");
            assert!(
                assessment
                    .reasons
                    .contains(&RiskReason::UnclassifiedShellSyntax),
                "{command}: {assessment:?}"
            );
        }
    }

    #[test]
    fn wrapped_path_qualified_remote_pipelines_are_detected() {
        for command in [
            "/usr/bin/curl https://example.test/x | /bin/sh",
            "env /usr/bin/wget -qO- https://example.test/x | command -- /bin/bash",
            "MODE=test /usr/bin/fetch https://example.test/x | sudo -n /usr/bin/python3",
            "/usr/bin/curl https://example.test/x | /usr/bin/tee copy | /bin/sh",
        ] {
            let assessment = classify(command);
            assert!(
                assessment
                    .reasons
                    .contains(&RiskReason::RemotePipeToInterpreter),
                "{command}: {assessment:?}"
            );
        }
    }

    #[test]
    fn path_looking_arguments_are_not_executable_positions() {
        let assessment = classify("printf '%s' /bin/rm");
        assert_eq!(assessment, RiskAssessment::normal());

        let pipeline = classify("printf '%s' /usr/bin/curl | /bin/sh");
        assert!(!pipeline
            .reasons
            .contains(&RiskReason::RemotePipeToInterpreter));
    }

    #[test]
    fn redirection_targets_are_not_executable_positions() {
        for command in [
            "command > /bin/rm printf '%s' ok",
            "VAR=value > /bin/rm printf '%s' ok",
            "env > /bin/rm printf '%s' ok",
        ] {
            let assessment = classify(command);
            assert!(assessment.reasons.contains(&RiskReason::FileRedirection));
            assert!(
                !assessment.reasons.contains(&RiskReason::FilesystemDeletion),
                "{command}: {assessment:?}"
            );
        }

        assert!(classify("command > /tmp/output /bin/rm -rf ./build")
            .reasons
            .contains(&RiskReason::FilesystemDeletion));
    }

    #[test]
    fn attached_io_numbers_do_not_hide_executable_positions() {
        for command in [
            "0</tmp/input /bin/rm -rf ./build",
            "command 0</tmp/input /bin/rm -rf ./build",
        ] {
            let assessment = classify(command);
            assert!(
                assessment.reasons.contains(&RiskReason::FilesystemDeletion),
                "{command}: {assessment:?}"
            );
        }

        let quoted_number = classify("'0'</tmp/input /bin/rm -rf ./build");
        assert!(!quoted_number
            .reasons
            .contains(&RiskReason::FilesystemDeletion));
    }

    #[test]
    fn non_pipe_control_operators_reset_remote_pipeline_state() {
        for command in [
            "curl https://example.test/x | cat && sh",
            "curl https://example.test/x | cat || sh",
            "curl https://example.test/x | cat; sh",
        ] {
            let assessment = classify(command);
            assert_eq!(assessment.level, RiskLevel::High, "{command}");
            assert!(!assessment
                .reasons
                .contains(&RiskReason::RemotePipeToInterpreter));
        }

        assert_eq!(
            classify("printf ok && printf done"),
            RiskAssessment::normal()
        );
    }
}
