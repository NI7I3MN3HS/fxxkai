use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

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
    Command::new(env!("CARGO_BIN_EXE_fxxkai"))
        .args(arguments)
        .current_dir(root)
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env_remove("FXXKAI_API_KEY")
        .env_remove("FXXKAI_AI_ENABLED")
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
            "git git status",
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
