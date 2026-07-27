use fxxkai::context::ShellKind;
use fxxkai::shell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn temporary_directory(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = env::temp_dir().join(format!(
        "fxxkai-shell-smoke-{}-{nonce}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn shell_command(
    executable: &Path,
    shell: ShellKind,
    code: &str,
    root: &Path,
    mode: &str,
) -> Output {
    let fake_bin = root.join("bin");
    let log = root.join("arguments.log");
    let target = root.join("target");
    let start = root.join("start");
    let result = root.join("result.txt");
    fs::create_dir_all(&target).unwrap();
    fs::create_dir_all(&start).unwrap();
    let integration = root.join(format!("integration.{}", shell.as_str()));
    fs::write(&integration, shell::integration(shell)).unwrap();
    let path = format!(
        "{}:{}",
        fake_bin.display(),
        env::var("PATH").unwrap_or_default()
    );
    Command::new(executable)
        .args(["-c", code])
        .env("PATH", path)
        .env("FXXKAI_INTEGRATION", integration)
        .env("FXXKAI_ARG_LOG", log)
        .env("FXXKAI_TARGET", target)
        .env("FXXKAI_START", start)
        .env("FXXKAI_RESULT", result)
        .env("FXXKAI_FAKE_MODE", mode)
        .env(
            "FXXKAI_LANG",
            if mode.ends_with("-zh") { "zh-CN" } else { "en" },
        )
        .env(
            "fish_history",
            format!("fxxkai_test_{}", std::process::id()),
        )
        .output()
        .unwrap()
}

fn install_fake_binary(root: &Path) {
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let executable = bin.join("fxxkai");
    fs::write(
        &executable,
        r#"#!/bin/sh
if [ "${1:-}" = "__shell-action-rejected" ]; then
    if [ "${FXXKAI_LANG:-en}" = "zh-CN" ]; then
        printf '%s\n' 'fxxkai: 已拒绝无效的 Shell 操作' >&2
    else
        printf '%s\n' 'fxxkai: rejected an invalid shell action' >&2
    fi
    exit 0
fi
: > "$FXXKAI_ARG_LOG"
for argument in "$@"; do
    printf '%s\n' "$argument" >> "$FXXKAI_ARG_LOG"
done
case "$FXXKAI_FAKE_MODE" in
    cancel|cancel-zh)
        exit 130
        ;;
    pollution|pollution-zh)
        printf '%s\n%s' 'echo this-is-ui' "cd '$FXXKAI_TARGET'"
        exit 0
        ;;
    control)
        printf "cd '%s'\033[2J" "$FXXKAI_TARGET"
        exit 0
        ;;
    status)
        printf '%s' 'false'
        exit 0
        ;;
esac
printf "cd '%s'" "$FXXKAI_TARGET"
"#,
    )
    .unwrap();
    make_executable(&executable);
}

fn runtime_code(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Bash | ShellKind::Zsh => {
            r#". "$FXXKAI_INTEGRATION"
cd "$FXXKAI_START"
fuck --leading "unicode 值"
__fxxkai_test_status=$?
pwd > "$FXXKAI_RESULT"
exit "$__fxxkai_test_status"
"#
        }
        ShellKind::Fish => {
            r#"source "$FXXKAI_INTEGRATION"
cd "$FXXKAI_START"
fuck --leading "unicode 值"
set __fxxkai_test_status $status
pwd > "$FXXKAI_RESULT"
exit $__fxxkai_test_status
"#
        }
    }
}

fn fix_history_code(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Bash => {
            r#". "$FXXKAI_INTEGRATION"
set -o history
history -s 'definitely-failed'
false
fuck
exit $?
"#
        }
        ShellKind::Zsh => {
            r#". "$FXXKAI_INTEGRATION"
fc -p
print -s 'definitely-failed'
false
fuck
exit $?
"#
        }
        ShellKind::Fish => {
            r#"source "$FXXKAI_INTEGRATION"
false
fuck
exit $status
"#
        }
    }
}

#[test]
fn generated_integrations_pass_available_shell_syntax_checks() {
    for shell_kind in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
        let Some(executable) = find_on_path(shell_kind.as_str()) else {
            eprintln!("skipping {} syntax check: shell unavailable", shell_kind);
            continue;
        };
        let root = temporary_directory(&format!("syntax-{}", shell_kind.as_str()));
        let integration = root.join("integration");
        fs::write(&integration, shell::integration(shell_kind)).unwrap();
        let status = Command::new(executable)
            .args(["-n", integration.to_str().unwrap()])
            .status()
            .unwrap();
        assert!(status.success(), "{} syntax check failed", shell_kind);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn wrappers_preserve_arguments_mutate_parent_directory_and_return_action_status() {
    for shell_kind in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
        let Some(executable) = find_on_path(shell_kind.as_str()) else {
            eprintln!("skipping {} runtime smoke: shell unavailable", shell_kind);
            continue;
        };
        let root = temporary_directory(&format!("runtime-{}", shell_kind.as_str()));
        install_fake_binary(&root);

        let success = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "success",
        );
        assert!(
            success.status.success(),
            "{} wrapper failed: {}",
            shell_kind,
            String::from_utf8_lossy(&success.stderr)
        );
        let resulting_directory = fs::read_to_string(root.join("result.txt")).unwrap();
        assert_eq!(
            PathBuf::from(resulting_directory.trim()),
            root.join("target"),
            "{} did not preserve parent-shell cd",
            shell_kind
        );
        let arguments = fs::read_to_string(root.join("arguments.log")).unwrap();
        assert_eq!(
            arguments,
            format!(
                "generate\n--shell\n{}\n--\n--leading\nunicode 值\n",
                shell_kind.as_str()
            )
        );

        let action_status = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "status",
        );
        assert_eq!(action_status.status.code(), Some(1));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn wrappers_evaluate_nothing_on_cancel_or_stdout_pollution() {
    for shell_kind in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
        let Some(executable) = find_on_path(shell_kind.as_str()) else {
            eprintln!(
                "skipping {} cancellation smoke: shell unavailable",
                shell_kind
            );
            continue;
        };
        let root = temporary_directory(&format!("guard-{}", shell_kind.as_str()));
        install_fake_binary(&root);

        let cancelled = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "cancel",
        );
        assert_eq!(cancelled.status.code(), Some(130));
        assert_eq!(
            PathBuf::from(fs::read_to_string(root.join("result.txt")).unwrap().trim()),
            root.join("start")
        );

        let cancelled_chinese = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "cancel-zh",
        );
        assert_eq!(cancelled_chinese.status.code(), Some(130));
        assert_eq!(
            PathBuf::from(fs::read_to_string(root.join("result.txt")).unwrap().trim()),
            root.join("start")
        );

        let polluted_chinese = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "pollution-zh",
        );
        assert_eq!(polluted_chinese.status.code(), Some(125));
        assert!(
            String::from_utf8_lossy(&polluted_chinese.stderr).contains("已拒绝无效的 Shell 操作")
        );
        assert_eq!(
            PathBuf::from(fs::read_to_string(root.join("result.txt")).unwrap().trim()),
            root.join("start")
        );

        let polluted = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "pollution",
        );
        assert_eq!(polluted.status.code(), Some(125));
        assert!(
            String::from_utf8_lossy(&polluted.stderr).contains("rejected an invalid shell action")
        );
        assert_eq!(
            PathBuf::from(fs::read_to_string(root.join("result.txt")).unwrap().trim()),
            root.join("start")
        );

        let control_polluted = shell_command(
            &executable,
            shell_kind,
            runtime_code(shell_kind),
            &root,
            "control",
        );
        assert_eq!(control_polluted.status.code(), Some(125));
        assert!(String::from_utf8_lossy(&control_polluted.stderr)
            .contains("rejected an invalid shell action"));
        assert_eq!(
            PathBuf::from(fs::read_to_string(root.join("result.txt")).unwrap().trim()),
            root.join("start")
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn wrappers_capture_failed_status_and_available_history() {
    for shell_kind in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
        let Some(executable) = find_on_path(shell_kind.as_str()) else {
            eprintln!("skipping {} history smoke: shell unavailable", shell_kind);
            continue;
        };
        let root = temporary_directory(&format!("history-{}", shell_kind.as_str()));
        install_fake_binary(&root);
        let result = shell_command(
            &executable,
            shell_kind,
            fix_history_code(shell_kind),
            &root,
            "cancel",
        );
        assert_eq!(result.status.code(), Some(130));
        let arguments = fs::read_to_string(root.join("arguments.log")).unwrap();
        assert!(
            arguments.contains("--exit-code\n1\n"),
            "{} did not preserve the failed status: {arguments}",
            shell_kind
        );
        if shell_kind == ShellKind::Bash {
            assert!(
                arguments.contains("--command\nfalse\n"),
                "{} did not read the immediately preceding failed command: {arguments}",
                shell_kind
            );
        } else if shell_kind == ShellKind::Zsh {
            assert!(
                arguments.contains("--command\ndefinitely-failed\n"),
                "{} did not read the seeded history entry: {arguments}",
                shell_kind
            );
        } else {
            eprintln!(
                "fish status was exercised with isolated empty history; interactive history is covered by generated-adapter assertions"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
}
