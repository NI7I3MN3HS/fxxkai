use super::lexer::Token;
use super::RiskReason;
use std::collections::BTreeSet;

pub(super) fn classify(tokens: &[Token]) -> BTreeSet<RiskReason> {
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

    for token in tokens {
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

    if remote_download_is_piped_to_interpreter(tokens) {
        reasons.insert(RiskReason::RemotePipeToInterpreter);
    }

    reasons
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
