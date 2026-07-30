use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static CLI_PROCESS_LOCK: Mutex<()> = Mutex::new(());

fn temporary_directory(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "fxxkai-cli-test-{}-{nonce}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn run(root: &Path, arguments: &[&str]) -> Output {
    run_language(root, arguments, "en")
}

fn run_language(root: &Path, arguments: &[&str], language: &str) -> Output {
    let _guard = CLI_PROCESS_LOCK.lock().unwrap();
    Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .args(arguments)
        .current_dir(root)
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env_remove("FXXKAI_API_KEY")
        .env_remove("FXXKAI_AI_ENABLED")
        .env("FXXKAI_LANG", language)
        .env("LC_ALL", "C")
        .env("LC_MESSAGES", "C")
        .env("LANG", "C")
        .output()
        .unwrap()
}

#[test]
fn qualified_local_fix_uses_stdout_only_for_the_exact_action() {
    let root = temporary_directory("local-action");
    let output = run(
        &root,
        &[
            "fix",
            "--shell",
            "bash",
            "--exit-code",
            "1",
            "--command",
            "gti status",
        ],
    );
    assert!(output.status.success());
    assert_eq!(output.stdout, b"git status");
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("Candidate 1"));
    assert!(diagnostics.contains("Applying local rule"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Candidate"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_credentials_fail_with_an_empty_action_channel() {
    let root = temporary_directory("missing-key");
    let output = run(
        &root,
        &[
            "generate", "--shell", "bash", "--", "--list", "所有", "files",
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no API key is configured"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unavailable_output_never_replays_the_previous_command() {
    let root = temporary_directory("no-replay");
    let config_dir = root.join("config").join("fxxkai");
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.toml"),
        "version = 1\nai_enabled = false\n",
    )
    .unwrap();
    let sentinel = root.join("must-not-exist");
    let failed_command = format!("touch {}", sentinel.display());
    let output = run(
        &root,
        &[
            "fix",
            "--shell",
            "bash",
            "--exit-code",
            "1",
            "--command",
            &failed_command,
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!sentinel.exists(), "the previous command was replayed");
    assert!(String::from_utf8_lossy(&output.stderr).contains("AI is disabled"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_failure_output_drives_a_relevant_local_correction() {
    let root = temporary_directory("output-rule");
    let captured = root.join("failure.txt");
    fs::write(
        &captured,
        "git: 'statsu' is not a git command.\n\nThe most similar command is\n\tstatus\n",
    )
    .unwrap();
    let output = run(
        &root,
        &[
            "fix",
            "--shell",
            "bash",
            "--exit-code",
            "1",
            "--command",
            "git statsu",
            "--output-file",
            captured.to_str().unwrap(),
        ],
    );
    assert!(output.status.success());
    assert_eq!(output.stdout, b"git status");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Git's emitted"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn chinese_help_config_and_doctor_are_localized() {
    let root = temporary_directory("chinese-management");

    let help = run_language(&root, &["--help"], "zh-CN");
    assert!(help.status.success());
    let help_stdout = String::from_utf8(help.stdout).unwrap();
    assert!(help_stdout.contains("本地规则优先"));
    assert!(help_stdout.contains("用法："));
    assert!(help.stderr.is_empty());

    let english_integration = run_language(&root, &["init", "bash"], "en");
    let chinese_integration = run_language(&root, &["init", "bash"], "zh-CN");
    assert_eq!(english_integration.stdout, chinese_integration.stdout);

    let init = run_language(&root, &["config", "init"], "zh-CN");
    assert!(init.status.success());
    assert!(String::from_utf8_lossy(&init.stdout).contains("已创建"));
    let show = run_language(&root, &["config", "show"], "zh-CN");
    assert!(show.status.success());
    let show_stdout = String::from_utf8(show.stdout).unwrap();
    assert!(show_stdout.contains("language: auto"));
    assert!(show_stdout.contains("effective_language: zh-CN"));
    assert!(show_stdout.contains("language_source: FXXKAI_LANG"));
    assert!(show_stdout.contains("adaptive_enabled: true"));
    assert!(show_stdout.contains("adaptive_completions: true"));

    let doctor = run_language(&root, &["doctor"], "zh-CN");
    let doctor_stdout = String::from_utf8(doctor.stdout).unwrap();
    assert!(doctor_stdout.contains("语言设置：auto"));
    assert!(doctor_stdout.contains("当前语言：zh-CN"));
    assert!(doctor_stdout.contains("配置有效"));
    assert!(doctor_stdout.contains("自适应引擎"));
    assert!(doctor_stdout.contains("能力缓存"));
    assert!(!doctor_stdout.contains("configuration is valid"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn chinese_action_protocol_matches_english_byte_for_byte() {
    let english_root = temporary_directory("english-action");
    let chinese_root = temporary_directory("chinese-action");
    let arguments = [
        "fix",
        "--shell",
        "bash",
        "--exit-code",
        "1",
        "--command",
        "gti status",
    ];

    let english = run_language(&english_root, &arguments, "en");
    let chinese = run_language(&chinese_root, &arguments, "zh-CN");
    assert!(english.status.success());
    assert!(chinese.status.success());
    assert_eq!(english.stdout, b"git status");
    assert_eq!(chinese.stdout, english.stdout);
    let diagnostics = String::from_utf8(chinese.stderr).unwrap();
    assert!(diagnostics.contains("候选命令 1"));
    assert!(diagnostics.contains("正在应用本地规则"));
    assert!(!diagnostics.contains("Candidate 1"));

    fs::remove_dir_all(english_root).unwrap();
    fs::remove_dir_all(chinese_root).unwrap();
}

#[test]
fn chinese_operational_errors_and_shell_guard_stay_off_stdout() {
    let root = temporary_directory("chinese-errors");
    let unknown = run_language(&root, &["unknown-command"], "zh-CN");
    assert_eq!(unknown.status.code(), Some(2));
    assert!(unknown.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("未知命令"));

    let missing_key = run_language(
        &root,
        &["generate", "--shell", "bash", "--", "列出所有文件"],
        "zh-CN",
    );
    assert!(!missing_key.status.success());
    assert!(missing_key.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing_key.stderr).contains("尚未配置 API 密钥"));

    assert!(run_language(&root, &["config", "init"], "zh-CN")
        .status
        .success());
    let invalid_endpoint = run_language(
        &root,
        &["config", "set", "base_url", "http://example.com/v1"],
        "zh-CN",
    );
    assert!(!invalid_endpoint.status.success());
    assert!(invalid_endpoint.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid_endpoint.stderr).contains("未加密的 base_url 仅允许"));

    let guard = run_language(&root, &["__shell-action-rejected"], "zh-CN");
    assert!(guard.status.success());
    assert!(guard.stdout.is_empty());
    assert!(String::from_utf8_lossy(&guard.stderr).contains("已拒绝无效的 Shell 操作"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_explicit_language_is_reported_in_best_effort_system_language() {
    let root = temporary_directory("invalid-language");
    let output = Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .arg("--help")
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("FXXKAI_LANG", "zh")
        .env("LC_ALL", "zh_CN.UTF-8")
        .env_remove("FXXKAI_API_KEY")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("FXXKAI_LANG 必须是 auto、zh-CN 或 en")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn uninstall_usage_bypasses_malformed_owned_config() {
    let root = temporary_directory("uninstall-malformed-config");
    let config_dir = root.join("config/fxxkai");
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.toml"),
        "malformed configuration that normal commands reject",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .args(["uninstall", "--unexpected"])
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env_remove("FXXKAI_LANG")
        .env("LC_ALL", "C")
        .env("LC_MESSAGES", "C")
        .env("LANG", "C")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("usage: fxxkai uninstall [--keep-config]"));
    assert!(!error.contains("invalid config"));
    assert!(config_dir.join("config.toml").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn non_utf8_explicit_language_is_rejected_instead_of_ignored() {
    use std::os::unix::ffi::OsStringExt;

    let root = temporary_directory("non-utf8-language");
    let output = Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .arg("--help")
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env(
            "FXXKAI_LANG",
            std::ffi::OsString::from_vec(vec![b'z', b'h', 0xff]),
        )
        .env("LC_ALL", "en_US.UTF-8")
        .env_remove("FXXKAI_API_KEY")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("FXXKAI_LANG"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn configured_language_applies_on_the_next_invocation() {
    let root = temporary_directory("configured-language");
    assert!(run_language(&root, &["config", "init"], "en")
        .status
        .success());
    assert!(
        run_language(&root, &["config", "set", "language", "zh-CN"], "en")
            .status
            .success()
    );

    let output = Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .arg("--help")
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env_remove("FXXKAI_LANG")
        .env("LC_ALL", "C")
        .env("LC_MESSAGES", "C")
        .env("LANG", "C")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("本地规则优先"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn chinese_shell_management_messages_are_localized() {
    let root = temporary_directory("chinese-shell-management");
    let install = run_language(&root, &["shell", "install", "bash"], "zh-CN");
    assert!(install.status.success());
    assert!(String::from_utf8_lossy(&install.stdout).contains("bash 集成已安装"));
    assert!(root.join(".bashrc").exists() || root.join(".bash_profile").exists());

    let uninstall = run_language(&root, &["shell", "uninstall", "bash"], "zh-CN");
    assert!(uninstall.status.success());
    assert!(String::from_utf8_lossy(&uninstall.stdout).contains("bash 集成已卸载"));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn unknown_usage_cli_gets_an_adaptive_fix_and_respects_the_kill_switch() {
    use std::os::unix::fs::PermissionsExt;

    let root = temporary_directory("adaptive-usage");
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let fixture = bin.join("fixture");
    fs::write(
        &fixture,
        "#!/bin/sh\nif [ \"$1\" = --usage-spec ]; then\n  printf '%s\\n' 'cmd \"build\" effect=\"read\"'\n  exit 0\nfi\nexit 2\n",
    )
    .unwrap();
    fs::set_permissions(&fixture, fs::Permissions::from_mode(0o700)).unwrap();
    let config_dir = root.join("config/fxxkai");
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.toml"),
        "version = 1\nai_enabled = false\n",
    )
    .unwrap();
    let path =
        std::env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
    let invoke = |adaptive_enabled: &str| {
        let _guard = CLI_PROCESS_LOCK.lock().unwrap();
        Command::new(env!("CARGO_BIN_EXE_fxxkai"))
            .args([
                "fix",
                "--shell",
                "bash",
                "--exit-code",
                "1",
                "--command",
                "fixture biuld",
            ])
            .current_dir(&root)
            .env("HOME", &root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("PATH", &path)
            .env("FXXKAI_LANG", "en")
            .env("FXXKAI_ADAPTIVE_ENABLED", adaptive_enabled)
            .env_remove("FXXKAI_API_KEY")
            .output()
            .unwrap()
    };

    let enabled = invoke("true");
    assert!(enabled.status.success(), "{enabled:?}");
    assert_eq!(enabled.stdout, b"fixture build");
    assert!(String::from_utf8_lossy(&enabled.stderr).contains("adaptive"));

    let disabled = invoke("false");
    assert!(!disabled.status.success());
    assert!(disabled.stdout.is_empty());
    assert!(String::from_utf8_lossy(&disabled.stderr).contains("AI is disabled"));
    fs::remove_dir_all(root).unwrap();
}
