use crate::ai::OpenAiCompatibleProvider;
use crate::config::{self, Config, StructuredOutputMode};
use crate::context::{CommandContext, InvocationMode, ShellKind};
use crate::output::{self, OutputRequest};
use crate::protocol::AuthorizedAction;
use crate::shell::{self, ChangeKind, IntegrationState, ShellEnvironment};
use crate::ui::TerminalUi;
use crate::workflow::{Workflow, WorkflowError};
use std::fmt;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub enum CliOutcome {
    Complete,
    Action(AuthorizedAction),
    Exit(i32),
}

#[derive(Debug)]
pub struct CliError {
    message: String,
    exit_code: i32,
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 2,
        }
    }

    fn operational(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 1,
        }
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}

pub fn run(arguments: Vec<String>) -> Result<CliOutcome, CliError> {
    let Some(command) = arguments.first().map(String::as_str) else {
        print_help();
        return Ok(CliOutcome::Complete);
    };
    match command {
        "init" => run_init(&arguments[1..]),
        "shell" => run_shell(&arguments[1..]),
        "config" => run_config(&arguments[1..]),
        "doctor" => run_doctor(&arguments[1..]),
        "fix" => run_fix(&arguments[1..]),
        "generate" => run_generate(&arguments[1..]),
        "-h" | "--help" | "help" => {
            print_help();
            Ok(CliOutcome::Complete)
        }
        "-V" | "--version" | "version" => {
            println!("fxxkai {VERSION}");
            Ok(CliOutcome::Complete)
        }
        other => Err(CliError::usage(format!(
            "unknown command '{other}'; run `fxxkai --help`"
        ))),
    }
}

fn run_init(arguments: &[String]) -> Result<CliOutcome, CliError> {
    if arguments.len() != 1 {
        return Err(CliError::usage("usage: fxxkai init <bash|zsh|fish>"));
    }
    let shell = ShellKind::parse(&arguments[0]).map_err(CliError::usage)?;
    print!("{}", shell::integration(shell));
    Ok(CliOutcome::Complete)
}

fn run_shell(arguments: &[String]) -> Result<CliOutcome, CliError> {
    if arguments.len() != 2 {
        return Err(CliError::usage(
            "usage: fxxkai shell <install|uninstall> <bash|zsh|fish>",
        ));
    }
    let shell = ShellKind::parse(&arguments[1]).map_err(CliError::usage)?;
    let environment =
        ShellEnvironment::current().map_err(|error| CliError::operational(error.to_string()))?;
    let change = match arguments[0].as_str() {
        "install" => shell::install(shell, &environment),
        "uninstall" => shell::uninstall(shell, &environment),
        other => {
            return Err(CliError::usage(format!(
                "unknown shell action '{other}'; use install or uninstall"
            )))
        }
    }
    .map_err(|error| CliError::operational(error.to_string()))?;
    let action = match change.kind {
        ChangeKind::Installed => "installed",
        ChangeKind::AlreadyInstalled => "already installed",
        ChangeKind::Uninstalled => "uninstalled",
        ChangeKind::AlreadyAbsent => "already absent",
    };
    println!(
        "{} integration is {action}: {}",
        shell,
        change.path.display()
    );
    if let Some(backup) = change.backup {
        println!("backup: {}", backup.display());
    }
    Ok(CliOutcome::Complete)
}

fn run_config(arguments: &[String]) -> Result<CliOutcome, CliError> {
    let Some(action) = arguments.first().map(String::as_str) else {
        return Err(CliError::usage(
            "usage: fxxkai config <path|show|init|set|set-key|unset-key>",
        ));
    };
    match action {
        "path" if arguments.len() == 1 => {
            println!(
                "{}",
                config::config_path()
                    .map_err(|error| CliError::operational(error.to_string()))?
                    .display()
            );
        }
        "show" if arguments.len() == 1 => {
            let config =
                Config::load().map_err(|error| CliError::operational(error.to_string()))?;
            println!("{}", config.redacted_summary());
        }
        "init" if arguments.len() == 1 => {
            let path =
                config::config_path().map_err(|error| CliError::operational(error.to_string()))?;
            if path.exists() {
                return Err(CliError::operational(format!(
                    "{} already exists; refusing to overwrite it",
                    path.display()
                )));
            }
            let config = Config::defaults(path.clone());
            config::save(&config).map_err(|error| CliError::operational(error.to_string()))?;
            println!("created owner-only configuration: {}", path.display());
            println!("set a key with `fxxkai config set-key` or FXXKAI_API_KEY");
        }
        "set" if arguments.len() == 3 => {
            let key = arguments[1].as_str();
            if matches!(key, "api_key" | "api-key" | "key") {
                return Err(CliError::usage(
                    "API keys are not accepted in argv; use `fxxkai config set-key` or FXXKAI_API_KEY",
                ));
            }
            let mut config =
                Config::load_file().map_err(|error| CliError::operational(error.to_string()))?;
            set_config_value(&mut config, key, &arguments[2])?;
            config::save(&config).map_err(|error| CliError::operational(error.to_string()))?;
            println!("updated {key} in {}", config.path.display());
        }
        "set-key" if arguments.len() == 1 => {
            let mut config =
                Config::load_file().map_err(|error| CliError::operational(error.to_string()))?;
            let key = read_secret("API key: ")?;
            config.api_key = Some(
                config::SecretString::new(key)
                    .map_err(|error| CliError::operational(error.to_string()))?,
            );
            config::save(&config).map_err(|error| CliError::operational(error.to_string()))?;
            println!(
                "stored API key in owner-only config: {}",
                config.path.display()
            );
        }
        "unset-key" if arguments.len() == 1 => {
            let mut config =
                Config::load_file().map_err(|error| CliError::operational(error.to_string()))?;
            config.api_key = None;
            config::save(&config).map_err(|error| CliError::operational(error.to_string()))?;
            println!("removed the stored API key from {}", config.path.display());
        }
        _ => {
            return Err(CliError::usage(
                "usage: fxxkai config <path|show|init|set <key> <value>|set-key|unset-key>",
            ))
        }
    }
    Ok(CliOutcome::Complete)
}

fn set_config_value(config: &mut Config, key: &str, value: &str) -> Result<(), CliError> {
    match key {
        "base_url" => config.base_url = value.to_owned(),
        "model" => config.model = value.to_owned(),
        "structured_output" => {
            config.structured_output = StructuredOutputMode::parse(value)
                .map_err(|error| CliError::usage(error.to_string()))?
        }
        "timeout_seconds" => {
            config.timeout_seconds = value
                .parse()
                .map_err(|_| CliError::usage("timeout_seconds must be an integer"))?
        }
        "ai_enabled" => {
            config.ai_enabled = parse_bool(value, "ai_enabled")?;
        }
        "tmux_capture" => {
            config.tmux_capture = parse_bool(value, "tmux_capture")?;
        }
        "max_output_bytes" => {
            config.max_output_bytes = value
                .parse()
                .map_err(|_| CliError::usage("max_output_bytes must be an integer"))?
        }
        "max_output_lines" => {
            config.max_output_lines = value
                .parse()
                .map_err(|_| CliError::usage("max_output_lines must be an integer"))?
        }
        other => {
            return Err(CliError::usage(format!(
                "unknown or immutable config key '{other}'"
            )))
        }
    }
    Ok(())
}

fn parse_bool(value: &str, name: &str) -> Result<bool, CliError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(format!("{name} must be true or false"))),
    }
}

fn run_doctor(arguments: &[String]) -> Result<CliOutcome, CliError> {
    if !arguments.is_empty() {
        return Err(CliError::usage("usage: fxxkai doctor"));
    }
    let mut healthy = true;
    if output::command_on_path("fxxkai") {
        println!("[OK] fxxkai is available on PATH");
    } else {
        healthy = false;
        println!("[FAIL] fxxkai is not available on PATH; install or link the binary before enabling shell integration");
    }

    let environment = ShellEnvironment::current();
    match ShellKind::detect() {
        Ok(shell) => {
            println!("[OK] supported active shell: {shell}");
            match &environment {
                Ok(environment) => match shell::inspect(shell, environment) {
                    Ok(IntegrationState::Installed) => {
                        println!("[OK] {shell} integration is installed")
                    }
                    Ok(IntegrationState::Absent) => {
                        println!("[WARN] {shell} integration is not installed; run `fxxkai shell install {shell}`")
                    }
                    Ok(IntegrationState::ConflictingDefinition) => {
                        healthy = false;
                        println!(
                            "[FAIL] an existing `fuck` function or alias conflicts with fxxkai"
                        )
                    }
                    Ok(IntegrationState::ModifiedManagedContent) => {
                        healthy = false;
                        println!("[FAIL] managed integration content is modified or malformed")
                    }
                    Err(error) => {
                        healthy = false;
                        println!("[FAIL] cannot inspect shell integration: {error}")
                    }
                },
                Err(error) => {
                    healthy = false;
                    println!("[FAIL] cannot locate shell configuration: {error}");
                }
            }
        }
        Err(error) => {
            healthy = false;
            println!("[FAIL] {error}");
        }
    }

    match Config::load() {
        Ok(config) => {
            println!("[OK] configuration is valid: {}", config.path.display());
            if !config.ai_enabled {
                println!("[OK] AI fallback is disabled; only qualified local fixes can run");
            } else if config.api_key.is_some() {
                println!("[OK] an API key is configured (value redacted)");
            } else {
                println!("[WARN] no API key is configured; deterministic local fixes still work");
            }
            if config.tmux_capture {
                if output::command_on_path("tmux") {
                    println!("[OK] optional tmux output provider is available");
                } else {
                    healthy = false;
                    println!("[FAIL] tmux_capture is enabled but tmux is unavailable on PATH");
                }
            } else {
                println!("[OK] optional tmux output capture is disabled");
            }
        }
        Err(error) => {
            healthy = false;
            println!("[FAIL] invalid configuration: {error}");
        }
    }
    Ok(if healthy {
        CliOutcome::Complete
    } else {
        CliOutcome::Exit(1)
    })
}

fn run_fix(arguments: &[String]) -> Result<CliOutcome, CliError> {
    let options = FixOptions::parse(arguments)?;
    let config = Config::load().map_err(|error| CliError::operational(error.to_string()))?;
    let acquired = output::acquire(&options.output, &config);
    for warning in &acquired.warnings {
        eprintln!("fxxkai: warning: {warning}");
    }
    let context = CommandContext::collect(
        InvocationMode::FixPrevious,
        Some(options.command),
        Some(options.exit_code),
        acquired.value,
        acquired.source,
        options.shell,
        options.cwd,
    )
    .map_err(CliError::operational)?;
    run_workflow(config, context)
}

fn run_generate(arguments: &[String]) -> Result<CliOutcome, CliError> {
    let options = GenerateOptions::parse(arguments)?;
    let config = Config::load().map_err(|error| CliError::operational(error.to_string()))?;
    let context = CommandContext::collect(
        InvocationMode::Generate {
            intent: options.intent,
        },
        None,
        None,
        None,
        crate::context::OutputSource::Unavailable,
        options.shell,
        options.cwd,
    )
    .map_err(CliError::operational)?;
    run_workflow(config, context)
}

fn run_workflow(config: Config, context: CommandContext) -> Result<CliOutcome, CliError> {
    let provider = OpenAiCompatibleProvider::new(config);
    let mut ui = TerminalUi;
    match Workflow::new(&provider, &mut ui).run(&context) {
        Ok(action) => Ok(CliOutcome::Action(action)),
        Err(WorkflowError::Cancelled) => Err(CliError {
            message: WorkflowError::Cancelled.to_string(),
            exit_code: 130,
        }),
        Err(error) => Err(CliError::operational(error.to_string())),
    }
}

struct FixOptions {
    shell: ShellKind,
    command: String,
    exit_code: i32,
    output: OutputRequest,
    cwd: Option<PathBuf>,
}

impl FixOptions {
    fn parse(arguments: &[String]) -> Result<Self, CliError> {
        let mut shell = None;
        let mut command = None;
        let mut exit_code = None;
        let mut output_file = None;
        let mut output_stdin = false;
        let mut cwd = None;
        let mut index = 0;
        while index < arguments.len() {
            let flag = arguments[index].as_str();
            match flag {
                "--shell" | "--command" | "--exit-code" | "--output-file" | "--cwd" => {
                    let value = arguments
                        .get(index + 1)
                        .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))?;
                    match flag {
                        "--shell" => {
                            set_once(
                                &mut shell,
                                ShellKind::parse(value).map_err(CliError::usage)?,
                                flag,
                            )?;
                        }
                        "--command" => set_once(&mut command, value.clone(), flag)?,
                        "--exit-code" => {
                            let parsed = value.parse::<i32>().map_err(|_| {
                                CliError::usage("--exit-code must be an integer from 0 to 255")
                            })?;
                            if !(0..=255).contains(&parsed) {
                                return Err(CliError::usage(
                                    "--exit-code must be an integer from 0 to 255",
                                ));
                            }
                            set_once(&mut exit_code, parsed, flag)?;
                        }
                        "--output-file" => set_once(&mut output_file, PathBuf::from(value), flag)?,
                        "--cwd" => set_once(&mut cwd, PathBuf::from(value), flag)?,
                        _ => unreachable!(),
                    }
                    index += 2;
                }
                "--output-stdin" => {
                    if output_stdin {
                        return Err(CliError::usage("--output-stdin was provided twice"));
                    }
                    output_stdin = true;
                    index += 1;
                }
                "--api-key" | "--api_key" => {
                    return Err(CliError::usage(
                        "API keys are not accepted in argv; use configuration or FXXKAI_API_KEY",
                    ))
                }
                other => return Err(CliError::usage(format!("unknown fix option '{other}'"))),
            }
        }
        if output_stdin && output_file.is_some() {
            return Err(CliError::usage(
                "--output-stdin and --output-file are mutually exclusive",
            ));
        }
        if let Some(path) = &cwd {
            if !path.is_dir() {
                return Err(CliError::usage(format!(
                    "--cwd is not a directory: {}",
                    path.display()
                )));
            }
        }
        Ok(Self {
            shell: shell.ok_or_else(|| CliError::usage("missing --shell"))?,
            command: command.ok_or_else(|| CliError::usage("missing --command"))?,
            exit_code: exit_code.ok_or_else(|| CliError::usage("missing --exit-code"))?,
            output: OutputRequest {
                file: output_file,
                stdin: output_stdin,
            },
            cwd,
        })
    }
}

struct GenerateOptions {
    shell: ShellKind,
    intent: String,
    cwd: Option<PathBuf>,
}

impl GenerateOptions {
    fn parse(arguments: &[String]) -> Result<Self, CliError> {
        let boundary = arguments
            .iter()
            .position(|argument| argument == "--")
            .ok_or_else(|| {
                CliError::usage(
                    "usage: fxxkai generate --shell <shell> [--cwd <dir>] -- <intent...>",
                )
            })?;
        let options = &arguments[..boundary];
        let intent_parts = &arguments[boundary + 1..];
        if intent_parts.is_empty() {
            return Err(CliError::usage("natural-language intent is empty"));
        }
        let mut shell = None;
        let mut cwd = None;
        let mut index = 0;
        while index < options.len() {
            let flag = options[index].as_str();
            let value = options
                .get(index + 1)
                .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))?;
            match flag {
                "--shell" => set_once(
                    &mut shell,
                    ShellKind::parse(value).map_err(CliError::usage)?,
                    flag,
                )?,
                "--cwd" => set_once(&mut cwd, PathBuf::from(value), flag)?,
                "--api-key" | "--api_key" => {
                    return Err(CliError::usage(
                        "API keys are not accepted in argv; use configuration or FXXKAI_API_KEY",
                    ))
                }
                other => {
                    return Err(CliError::usage(format!(
                        "unknown generate option '{other}'"
                    )))
                }
            }
            index += 2;
        }
        if let Some(path) = &cwd {
            if !path.is_dir() {
                return Err(CliError::usage(format!(
                    "--cwd is not a directory: {}",
                    path.display()
                )));
            }
        }
        let intent = intent_parts.join(" ");
        if intent.trim().is_empty() {
            return Err(CliError::usage("natural-language intent is empty"));
        }
        Ok(Self {
            shell: shell.ok_or_else(|| CliError::usage("missing --shell"))?,
            intent,
            cwd,
        })
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T, name: &str) -> Result<(), CliError> {
    if slot.replace(value).is_some() {
        return Err(CliError::usage(format!("{name} was provided twice")));
    }
    Ok(())
}

fn read_secret(prompt: &str) -> Result<String, CliError> {
    let mut terminal = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|_| {
            CliError::operational(
                "set-key requires an interactive controlling terminal; use FXXKAI_API_KEY instead",
            )
        })?;
    let restore_terminal = terminal
        .try_clone()
        .map_err(|error| CliError::operational(format!("cannot access terminal: {error}")))?;
    let stty_input = terminal
        .try_clone()
        .map_err(|error| CliError::operational(format!("cannot access terminal: {error}")))?;
    let disabled = Command::new("stty")
        .arg("-echo")
        .stdin(Stdio::from(stty_input))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| CliError::operational(format!("cannot disable terminal echo: {error}")))?;
    if !disabled.success() {
        return Err(CliError::operational(
            "cannot disable terminal echo; API key was not read",
        ));
    }
    let mut guard = EchoGuard {
        terminal: Some(restore_terminal),
        active: true,
    };
    terminal
        .write_all(prompt.as_bytes())
        .and_then(|_| terminal.flush())
        .map_err(|error| CliError::operational(format!("cannot prompt for API key: {error}")))?;
    let reader_file = terminal
        .try_clone()
        .map_err(|error| CliError::operational(format!("cannot read terminal: {error}")))?;
    let mut reader = BufReader::new(reader_file);
    let mut value = String::new();
    let bytes = reader
        .read_line(&mut value)
        .map_err(|error| CliError::operational(format!("cannot read API key: {error}")))?;
    guard.restore();
    let _ = terminal.write_all(b"\n");
    if bytes == 0 {
        return Err(CliError::operational("no API key was read"));
    }
    while value.ends_with(['\n', '\r']) {
        value.pop();
    }
    Ok(value)
}

struct EchoGuard {
    terminal: Option<std::fs::File>,
    active: bool,
}

impl EchoGuard {
    fn restore(&mut self) {
        if !self.active {
            return;
        }
        if let Some(terminal) = self.terminal.take() {
            let _ = Command::new("stty")
                .arg("echo")
                .stdin(Stdio::from(terminal))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        self.active = false;
    }
}

impl Drop for EchoGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

fn print_help() {
    println!(
        "fxxkai {VERSION}
Local-first, AI-assisted shell command correction and generation.

The installed shell function is `fuck`; the management binary is `fxxkai`.

Usage:
  fxxkai init <bash|zsh|fish>
  fxxkai shell <install|uninstall> <bash|zsh|fish>
  fxxkai config <path|show|init|set|set-key|unset-key>
  fxxkai doctor

Internal shell interface:
  fxxkai fix --shell <shell> --exit-code <code> --command <command>
  fxxkai generate --shell <shell> -- <natural-language intent>

Run `fxxkai init <shell>` to inspect the non-mutating integration."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_preserves_leading_dashes_unicode_and_argument_order() {
        let options = GenerateOptions::parse(&[
            "--shell".to_owned(),
            "bash".to_owned(),
            "--".to_owned(),
            "--list".to_owned(),
            "所有 文件".to_owned(),
        ])
        .unwrap();
        assert_eq!(options.intent, "--list 所有 文件");
        assert_eq!(options.shell, ShellKind::Bash);
    }

    #[test]
    fn fix_accepts_a_leading_dash_command_value() {
        let options = FixOptions::parse(&[
            "--shell".to_owned(),
            "zsh".to_owned(),
            "--exit-code".to_owned(),
            "127".to_owned(),
            "--command".to_owned(),
            "--missing".to_owned(),
        ])
        .unwrap();
        assert_eq!(options.command, "--missing");
    }

    #[test]
    fn api_key_is_never_accepted_as_an_argument() {
        let result = GenerateOptions::parse(&[
            "--api-key".to_owned(),
            "secret".to_owned(),
            "--shell".to_owned(),
            "bash".to_owned(),
            "--".to_owned(),
            "list".to_owned(),
        ]);
        assert!(result.is_err());
        let mut config = Config::defaults(PathBuf::from("/tmp/config"));
        assert!(set_config_value(&mut config, "api_key", "secret").is_err());
    }
}
