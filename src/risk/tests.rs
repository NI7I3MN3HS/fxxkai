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
