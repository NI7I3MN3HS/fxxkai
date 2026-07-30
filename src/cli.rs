use crate::adaptive::AdaptiveSettings;
use crate::ai::OpenAiCompatibleProvider;
use crate::cache;
use crate::completion;
use crate::config::{self, Config, ConfigError, StructuredOutputMode};
use crate::context::{CommandContext, InvocationMode, ShellKind};
use crate::i18n::{
    best_effort_language, LanguagePreference, Message, ShellChangeLabel, Translator,
};
use crate::output::{self, OutputRequest, OutputWarning};
use crate::protocol::AuthorizedAction;
use crate::shell::{self, ChangeKind, IntegrationState, ShellEnvironment};
use crate::ui::{TerminalUi, UiError};
use crate::uninstall::{
    SystemProcessRunner, UninstallAction, UninstallEnvironment, UninstallOptions, UninstallPlan,
};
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

pub fn translator_for_process() -> Result<Translator, CliError> {
    let environment = config::dedicated_environment();
    let fallback = Translator::for_language(best_effort_language(&environment));
    config::load_language_context()
        .map(Translator::new)
        .map_err(|error| CliError::operational(fallback.config_error(&error)))
}

pub fn best_effort_translator_for_process() -> Translator {
    let environment = config::dedicated_environment();
    config::load_language_context()
        .map(Translator::new)
        .unwrap_or_else(|_| Translator::for_language(best_effort_language(&environment)))
}

pub fn translator_for_arguments(arguments: &[String]) -> Result<Translator, CliError> {
    if arguments.first().map(String::as_str) == Some("uninstall") {
        Ok(best_effort_translator_for_process())
    } else {
        translator_for_process()
    }
}

pub fn run(arguments: Vec<String>) -> Result<CliOutcome, CliError> {
    let translator = translator_for_arguments(&arguments)?;
    run_with_translator(arguments, translator)
}

pub fn run_with_translator(
    arguments: Vec<String>,
    translator: Translator,
) -> Result<CliOutcome, CliError> {
    let Some(command) = arguments.first().map(String::as_str) else {
        print_help(translator);
        return Ok(CliOutcome::Complete);
    };
    match command {
        "init" => run_init(&arguments[1..], translator),
        "shell" => run_shell(&arguments[1..], translator),
        "uninstall" => run_uninstall(&arguments[1..], translator),
        "config" => run_config(&arguments[1..], translator),
        "doctor" => run_doctor(&arguments[1..], translator),
        "fix" => run_fix(&arguments[1..], translator),
        "generate" => run_generate(&arguments[1..], translator),
        "__shell-action-rejected" if arguments.len() == 1 => {
            eprintln!(
                "fxxkai: {}",
                translator.message(Message::ShellActionRejected)
            );
            Ok(CliOutcome::Complete)
        }
        "-h" | "--help" | "help" => {
            print_help(translator);
            Ok(CliOutcome::Complete)
        }
        "-V" | "--version" | "version" => {
            println!("fxxkai {VERSION}");
            Ok(CliOutcome::Complete)
        }
        other => Err(CliError::usage(
            translator.message(Message::UnknownCommand(other)),
        )),
    }
}

fn run_uninstall(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    let keep_config = match arguments {
        [] => false,
        [flag] if flag == "--keep-config" => true,
        _ => {
            return Err(CliError::usage(
                translator.message(Message::Usage("fxxkai uninstall [--keep-config]")),
            ))
        }
    };
    let environment = UninstallEnvironment::current()
        .map_err(|error| CliError::operational(translator.uninstall_error(&error)))?;
    let runner = SystemProcessRunner;
    let plan = UninstallPlan::build(UninstallOptions { keep_config }, &environment, &runner)
        .map_err(|error| CliError::operational(translator.uninstall_error(&error)))?;

    eprintln!("{}", translator.message(Message::UninstallPreviewHeading));
    for action in plan.actions() {
        let message = match &action {
            UninstallAction::ShellAlreadyAbsent { shell, path } => Message::UninstallShellAbsent {
                shell: shell.as_str(),
                path,
            },
            UninstallAction::RemoveShellIntegration {
                shell,
                path,
                backup,
            } => Message::UninstallShellRemove {
                shell: shell.as_str(),
                path,
                backup,
            },
            UninstallAction::RemoveConfig(path) => Message::UninstallConfigRemove(path),
            UninstallAction::KeepConfig(path) => Message::UninstallConfigKeep(path),
            UninstallAction::ConfigAlreadyAbsent(path) => Message::UninstallConfigAbsent(path),
            UninstallAction::RemoveCapabilityCache(path) => Message::UninstallCacheRemove(path),
            UninstallAction::CapabilityCacheAlreadyAbsent(path) => {
                Message::UninstallCacheAbsent(path)
            }
            UninstallAction::RemoveReceipt(path) => Message::UninstallReceiptRemove(path),
            UninstallAction::RemoveAppDirectory(path) => Message::UninstallAppDirectoryRemove(path),
            UninstallAction::RemoveExecutable(path) => Message::UninstallExecutableRemove(path),
            UninstallAction::RunHomebrew {
                program,
                executable,
                ..
            } => Message::UninstallHomebrewRemove {
                program,
                executable,
            },
        };
        eprintln!("{}", translator.message(message));
    }

    let mut ui = TerminalUi::new(translator);
    let confirmed = match ui.confirm_management(&translator.message(Message::ConfirmUninstall)) {
        Ok(confirmed) => confirmed,
        Err(UiError::Unavailable) => {
            eprintln!(
                "fxxkai: {}",
                translator.message(Message::UninstallUnavailable)
            );
            return Ok(CliOutcome::Exit(130));
        }
        Err(error) => {
            return Err(CliError::operational(translator.ui_error(&error)));
        }
    };
    if !confirmed {
        eprintln!(
            "fxxkai: {}",
            translator.message(Message::UninstallCancelled)
        );
        return Ok(CliOutcome::Exit(130));
    }

    let report = plan
        .apply(&runner)
        .map_err(|error| CliError::operational(translator.uninstall_error(&error)))?;
    println!("{}", translator.message(Message::UninstallSuccess));
    for backup in &report.backups {
        println!("{}", translator.message(Message::Backup(backup)));
    }
    if report.kept_config {
        if let Some(path) = plan.actions().into_iter().find_map(|action| match action {
            UninstallAction::KeepConfig(path) => Some(path),
            _ => None,
        }) {
            println!(
                "{}",
                translator.message(Message::UninstallKeptConfig(&path))
            );
        }
    }
    Ok(CliOutcome::Complete)
}

fn run_init(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    if arguments.len() != 1 {
        return Err(CliError::usage(
            translator.message(Message::Usage("fxxkai init <bash|zsh|fish>")),
        ));
    }
    let shell = parse_shell(&arguments[0], translator)?;
    print!("{}", shell::integration(shell));
    Ok(CliOutcome::Complete)
}

fn run_shell(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    if arguments.len() != 2 {
        return Err(CliError::usage(translator.message(Message::Usage(
            "fxxkai shell <install|uninstall> <bash|zsh|fish>",
        ))));
    }
    let shell = parse_shell(&arguments[1], translator)?;
    let environment = ShellEnvironment::current()
        .map_err(|error| CliError::operational(translator.shell_error(&error)))?;
    let change = match arguments[0].as_str() {
        "install" => shell::install(shell, &environment),
        "uninstall" => shell::uninstall(shell, &environment),
        other => {
            return Err(CliError::usage(
                translator.message(Message::UnknownShellAction(other)),
            ))
        }
    }
    .map_err(|error| CliError::operational(translator.shell_error(&error)))?;
    let action = match change.kind {
        ChangeKind::Installed => ShellChangeLabel::Installed,
        ChangeKind::AlreadyInstalled => ShellChangeLabel::AlreadyInstalled,
        ChangeKind::Uninstalled => ShellChangeLabel::Uninstalled,
        ChangeKind::AlreadyAbsent => ShellChangeLabel::AlreadyAbsent,
    };
    println!(
        "{}",
        translator.message(Message::ShellChange {
            shell: shell.as_str(),
            action,
            path: &change.path,
        })
    );
    if let Some(backup) = change.backup {
        println!("{}", translator.message(Message::Backup(&backup)));
    }
    Ok(CliOutcome::Complete)
}

fn run_config(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    let Some(action) = arguments.first().map(String::as_str) else {
        return Err(CliError::usage(translator.message(Message::Usage(
            "fxxkai config <path|show|init|set|set-key|unset-key>",
        ))));
    };
    match action {
        "path" if arguments.len() == 1 => {
            println!(
                "{}",
                config::config_path()
                    .map_err(|error| { CliError::operational(translator.config_error(&error)) })?
                    .display()
            );
        }
        "show" if arguments.len() == 1 => {
            let config = load_config(translator)
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            println!("{}", translator.config_summary(&config));
        }
        "init" if arguments.len() == 1 => {
            let path = config::config_path()
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            if path.exists() {
                return Err(CliError::operational(
                    translator.message(Message::ConfigAlreadyExists(&path)),
                ));
            }
            let config = Config::defaults(path.clone());
            config::save(&config)
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            println!("{}", translator.message(Message::ConfigCreated(&path)));
            println!("{}", translator.message(Message::ConfigSetKeyHint));
        }
        "set" if arguments.len() == 3 => {
            let key = arguments[1].as_str();
            if matches!(key, "api_key" | "api-key" | "key") {
                return Err(CliError::usage(
                    translator.message(Message::ApiKeyArgvRejected),
                ));
            }
            let mut config = Config::load_file()
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            set_config_value(&mut config, key, &arguments[2], translator)?;
            config::save(&config)
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            println!(
                "{}",
                translator.message(Message::ConfigUpdated {
                    key,
                    path: &config.path,
                })
            );
        }
        "set-key" if arguments.len() == 1 => {
            let mut config = Config::load_file()
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            let key = read_secret(&translator.message(Message::ApiKeyPrompt), translator)?;
            config.api_key = Some(
                config::SecretString::new(key)
                    .map_err(|error| CliError::operational(translator.config_error(&error)))?,
            );
            config::save(&config)
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            println!(
                "{}",
                translator.message(Message::ApiKeyStored(&config.path))
            );
        }
        "unset-key" if arguments.len() == 1 => {
            let mut config = Config::load_file()
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            config.api_key = None;
            config::save(&config)
                .map_err(|error| CliError::operational(translator.config_error(&error)))?;
            println!(
                "{}",
                translator.message(Message::ApiKeyRemoved(&config.path))
            );
        }
        _ => {
            return Err(CliError::usage(translator.message(Message::Usage(
                "fxxkai config <path|show|init|set <key> <value>|set-key|unset-key>",
            ))))
        }
    }
    Ok(CliOutcome::Complete)
}

fn set_config_value(
    config: &mut Config,
    key: &str,
    value: &str,
    translator: Translator,
) -> Result<(), CliError> {
    match key {
        "base_url" => config.base_url = value.to_owned(),
        "model" => config.model = value.to_owned(),
        "structured_output" => {
            config.structured_output = StructuredOutputMode::parse(value)
                .map_err(|error| CliError::usage(translator.config_error(&error)))?
        }
        "language" => {
            config.language = LanguagePreference::parse(value)
                .map_err(|error| CliError::usage(translator.invalid_language(&error)))?
        }
        "timeout_seconds" => {
            config.timeout_seconds = value.parse().map_err(|_| {
                CliError::usage(translator.message(Message::MustBeInteger("timeout_seconds")))
            })?
        }
        "ai_enabled" => {
            config.ai_enabled = parse_bool(value, "ai_enabled", translator)?;
        }
        "adaptive_enabled" => {
            config.adaptive_enabled = parse_bool(value, "adaptive_enabled", translator)?;
        }
        "adaptive_completions" => {
            config.adaptive_completions = parse_bool(value, "adaptive_completions", translator)?;
        }
        "tmux_capture" => {
            config.tmux_capture = parse_bool(value, "tmux_capture", translator)?;
        }
        "max_output_bytes" => {
            config.max_output_bytes = value.parse().map_err(|_| {
                CliError::usage(translator.message(Message::MustBeInteger("max_output_bytes")))
            })?
        }
        "max_output_lines" => {
            config.max_output_lines = value.parse().map_err(|_| {
                CliError::usage(translator.message(Message::MustBeInteger("max_output_lines")))
            })?
        }
        other => {
            return Err(CliError::usage(
                translator.message(Message::UnknownConfigKey(other)),
            ))
        }
    }
    Ok(())
}

fn parse_bool(value: &str, name: &str, translator: Translator) -> Result<bool, CliError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(
            translator.message(Message::MustBeBoolean(name)),
        )),
    }
}

fn run_doctor(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    if !arguments.is_empty() {
        return Err(CliError::usage(
            translator.message(Message::Usage("fxxkai doctor")),
        ));
    }
    let mut healthy = true;
    if output::command_on_path("fxxkai") {
        println!("{}", translator.message(Message::DoctorPathOk));
    } else {
        healthy = false;
        println!("{}", translator.message(Message::DoctorPathFail));
    }

    let environment = ShellEnvironment::current();
    match ShellKind::detect() {
        Ok(shell) => {
            println!(
                "{}",
                translator.message(Message::DoctorShellOk(shell.as_str()))
            );
            match &environment {
                Ok(environment) => match shell::inspect(shell, environment) {
                    Ok(IntegrationState::Installed) => {
                        println!(
                            "{}",
                            translator.message(Message::DoctorIntegrationInstalled(shell.as_str()))
                        )
                    }
                    Ok(IntegrationState::Absent) => {
                        println!(
                            "{}",
                            translator.message(Message::DoctorIntegrationAbsent(shell.as_str()))
                        )
                    }
                    Ok(IntegrationState::ConflictingDefinition) => {
                        healthy = false;
                        println!("{}", translator.message(Message::DoctorFunctionConflict))
                    }
                    Ok(IntegrationState::ModifiedManagedContent) => {
                        healthy = false;
                        println!("{}", translator.message(Message::DoctorManagedConflict))
                    }
                    Err(error) => {
                        healthy = false;
                        let rendered = translator.shell_error(&error);
                        println!(
                            "{}",
                            translator.message(Message::DoctorInspectFailed(&rendered))
                        )
                    }
                },
                Err(error) => {
                    healthy = false;
                    let rendered = translator.shell_error(error);
                    println!(
                        "{}",
                        translator.message(Message::DoctorShellConfigFailed(&rendered))
                    );
                }
            }
        }
        Err(error) => {
            healthy = false;
            let rendered = translator.detail(&error);
            println!(
                "{}",
                translator.message(Message::DoctorGenericFail(&rendered))
            );
        }
    }

    match load_config(translator) {
        Ok(config) => {
            println!(
                "{}",
                translator.message(Message::DoctorConfigOk(&config.path))
            );
            println!(
                "{}",
                translator.message(Message::DoctorLanguage {
                    configured: config.language,
                    context: config.language_context,
                })
            );
            if !config.ai_enabled {
                println!("{}", translator.message(Message::DoctorAiDisabled));
            } else if config.api_key.is_some() {
                println!("{}", translator.message(Message::DoctorApiKeyConfigured));
            } else {
                println!("{}", translator.message(Message::DoctorApiKeyMissing));
            }
            println!(
                "{}",
                translator.message(Message::DoctorAdaptive {
                    enabled: config.adaptive_enabled,
                    source: config.adaptive_enabled_source.as_str(),
                    completions: config.adaptive_completions,
                    completions_source: config.adaptive_completions_source.as_str(),
                })
            );
            println!("{}", translator.message(Message::DoctorUsageProvider));
            println!("{}", translator.message(Message::DoctorHelpProvider));
            println!(
                "{}",
                translator.message(Message::DoctorFishProvider(
                    completion::find_program("fish").is_some()
                ))
            );
            match cache::cache_root() {
                Ok(root) => {
                    let redacted = cache::redacted_root(&root);
                    match cache::diagnose(&root) {
                        Ok(diagnostics) if diagnostics.exists => {
                            println!(
                                "{}",
                                translator.message(Message::DoctorCacheOk {
                                    path: &redacted,
                                    valid: diagnostics.valid_manifests,
                                    invalid: diagnostics.invalid_manifests,
                                    temporary: diagnostics.temporary_entries,
                                })
                            );
                        }
                        Ok(_) => {
                            println!(
                                "{}",
                                translator.message(Message::DoctorCacheAbsent(&redacted))
                            );
                        }
                        Err(_) => {
                            healthy = false;
                            println!(
                                "{}",
                                translator.message(Message::DoctorCacheInvalid(&redacted))
                            );
                        }
                    }
                }
                Err(_) => {
                    healthy = false;
                    println!(
                        "{}",
                        translator.message(Message::DoctorCacheInvalid("$XDG_CACHE_HOME/HOME"))
                    );
                }
            }
            if config.tmux_capture {
                if output::command_on_path("tmux") {
                    println!("{}", translator.message(Message::DoctorTmuxAvailable));
                } else {
                    healthy = false;
                    println!("{}", translator.message(Message::DoctorTmuxUnavailable));
                }
            } else {
                println!("{}", translator.message(Message::DoctorTmuxDisabled));
            }
        }
        Err(error) => {
            healthy = false;
            let rendered = translator.config_error(&error);
            println!(
                "{}",
                translator.message(Message::DoctorInvalidConfig(&rendered))
            );
        }
    }
    Ok(if healthy {
        CliOutcome::Complete
    } else {
        CliOutcome::Exit(1)
    })
}

fn run_fix(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    let options = FixOptions::parse(arguments, translator)?;
    let config = load_config(translator)
        .map_err(|error| CliError::operational(translator.config_error(&error)))?;
    let acquired = output::acquire(&options.output, &config);
    for warning in &acquired.warnings {
        let warning = match warning {
            OutputWarning::ExplicitFile { path, error } => {
                translator.message(Message::OutputFileWarning { path, error })
            }
            OutputWarning::ExplicitStdin(error) => {
                translator.message(Message::OutputStdinWarning(error))
            }
            OutputWarning::Tmux(error) => {
                let detail = translator.detail(error);
                translator.message(Message::TmuxWarning(&detail))
            }
        };
        eprintln!("fxxkai: {}", translator.message(Message::Warning(&warning)));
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
    .map_err(|error| CliError::operational(translator.detail(&error)))?;
    run_workflow(config, context, translator)
}

fn run_generate(arguments: &[String], translator: Translator) -> Result<CliOutcome, CliError> {
    let options = GenerateOptions::parse(arguments, translator)?;
    let config = load_config(translator)
        .map_err(|error| CliError::operational(translator.config_error(&error)))?;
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
    .map_err(|error| CliError::operational(translator.detail(&error)))?;
    run_workflow(config, context, translator)
}

fn run_workflow(
    config: Config,
    context: CommandContext,
    translator: Translator,
) -> Result<CliOutcome, CliError> {
    let adaptive_settings = AdaptiveSettings {
        enabled: config.adaptive_enabled,
        completions: config.adaptive_completions,
    };
    let provider = OpenAiCompatibleProvider::with_language(config, translator.language());
    let mut ui = TerminalUi::new(translator);
    match Workflow::with_translator_and_adaptive(&provider, &mut ui, translator, adaptive_settings)
        .run(&context)
    {
        Ok(action) => Ok(CliOutcome::Action(action)),
        Err(WorkflowError::Cancelled) => Err(CliError {
            message: translator.workflow_error(&WorkflowError::Cancelled),
            exit_code: 130,
        }),
        Err(error) => Err(CliError::operational(translator.workflow_error(&error))),
    }
}

fn load_config(translator: Translator) -> Result<Config, ConfigError> {
    let mut config = Config::load()?;
    config.language_context = translator.context();
    Ok(config)
}

struct FixOptions {
    shell: ShellKind,
    command: String,
    exit_code: i32,
    output: OutputRequest,
    cwd: Option<PathBuf>,
}

impl FixOptions {
    fn parse(arguments: &[String], translator: Translator) -> Result<Self, CliError> {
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
                    let value = arguments.get(index + 1).ok_or_else(|| {
                        CliError::usage(translator.message(Message::FlagRequiresValue(flag)))
                    })?;
                    match flag {
                        "--shell" => {
                            set_once(
                                &mut shell,
                                parse_shell(value, translator)?,
                                flag,
                                translator,
                            )?;
                        }
                        "--command" => set_once(&mut command, value.clone(), flag, translator)?,
                        "--exit-code" => {
                            let parsed = value.parse::<i32>().map_err(|_| {
                                CliError::usage(translator.message(Message::ExitCodeInteger))
                            })?;
                            if !(0..=255).contains(&parsed) {
                                return Err(CliError::usage(
                                    translator.message(Message::ExitCodeInteger),
                                ));
                            }
                            set_once(&mut exit_code, parsed, flag, translator)?;
                        }
                        "--output-file" => {
                            set_once(&mut output_file, PathBuf::from(value), flag, translator)?
                        }
                        "--cwd" => set_once(&mut cwd, PathBuf::from(value), flag, translator)?,
                        _ => unreachable!(),
                    }
                    index += 2;
                }
                "--output-stdin" => {
                    if output_stdin {
                        return Err(CliError::usage(
                            translator.message(Message::FlagProvidedTwice("--output-stdin")),
                        ));
                    }
                    output_stdin = true;
                    index += 1;
                }
                "--api-key" | "--api_key" => {
                    return Err(CliError::usage(
                        translator.message(Message::ApiKeyArgvRejected),
                    ))
                }
                other => {
                    return Err(CliError::usage(
                        translator.message(Message::UnknownFixOption(other)),
                    ))
                }
            }
        }
        if output_stdin && output_file.is_some() {
            return Err(CliError::usage(
                translator.message(Message::OutputInputsExclusive),
            ));
        }
        if let Some(path) = &cwd {
            if !path.is_dir() {
                return Err(CliError::usage(
                    translator.message(Message::CwdNotDirectory(path)),
                ));
            }
        }
        Ok(Self {
            shell: shell.ok_or_else(|| {
                CliError::usage(translator.message(Message::MissingFlag("--shell")))
            })?,
            command: command.ok_or_else(|| {
                CliError::usage(translator.message(Message::MissingFlag("--command")))
            })?,
            exit_code: exit_code.ok_or_else(|| {
                CliError::usage(translator.message(Message::MissingFlag("--exit-code")))
            })?,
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
    fn parse(arguments: &[String], translator: Translator) -> Result<Self, CliError> {
        let boundary = arguments
            .iter()
            .position(|argument| argument == "--")
            .ok_or_else(|| {
                CliError::usage(translator.message(Message::Usage(
                    "fxxkai generate --shell <shell> [--cwd <dir>] -- <intent...>",
                )))
            })?;
        let options = &arguments[..boundary];
        let intent_parts = &arguments[boundary + 1..];
        if intent_parts.is_empty() {
            return Err(CliError::usage(translator.message(Message::IntentEmpty)));
        }
        let mut shell = None;
        let mut cwd = None;
        let mut index = 0;
        while index < options.len() {
            let flag = options[index].as_str();
            let value = options.get(index + 1).ok_or_else(|| {
                CliError::usage(translator.message(Message::FlagRequiresValue(flag)))
            })?;
            match flag {
                "--shell" => set_once(
                    &mut shell,
                    parse_shell(value, translator)?,
                    flag,
                    translator,
                )?,
                "--cwd" => set_once(&mut cwd, PathBuf::from(value), flag, translator)?,
                "--api-key" | "--api_key" => {
                    return Err(CliError::usage(
                        translator.message(Message::ApiKeyArgvRejected),
                    ))
                }
                other => {
                    return Err(CliError::usage(
                        translator.message(Message::UnknownGenerateOption(other)),
                    ))
                }
            }
            index += 2;
        }
        if let Some(path) = &cwd {
            if !path.is_dir() {
                return Err(CliError::usage(
                    translator.message(Message::CwdNotDirectory(path)),
                ));
            }
        }
        let intent = intent_parts.join(" ");
        if intent.trim().is_empty() {
            return Err(CliError::usage(translator.message(Message::IntentEmpty)));
        }
        Ok(Self {
            shell: shell.ok_or_else(|| {
                CliError::usage(translator.message(Message::MissingFlag("--shell")))
            })?,
            intent,
            cwd,
        })
    }
}

fn set_once<T>(
    slot: &mut Option<T>,
    value: T,
    name: &str,
    translator: Translator,
) -> Result<(), CliError> {
    if slot.replace(value).is_some() {
        return Err(CliError::usage(
            translator.message(Message::FlagProvidedTwice(name)),
        ));
    }
    Ok(())
}

fn parse_shell(value: &str, translator: Translator) -> Result<ShellKind, CliError> {
    ShellKind::parse(value)
        .map_err(|_| CliError::usage(translator.message(Message::UnsupportedShell(value))))
}

fn read_secret(prompt: &str, translator: Translator) -> Result<String, CliError> {
    let mut terminal = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|_| {
            CliError::operational(translator.detail(
                "set-key requires an interactive controlling terminal; use FXXKAI_API_KEY instead",
            ))
        })?;
    let restore_terminal = terminal.try_clone().map_err(|error| {
        CliError::operational(translator.detail(&format!("cannot access terminal: {error}")))
    })?;
    let stty_input = terminal.try_clone().map_err(|error| {
        CliError::operational(translator.detail(&format!("cannot access terminal: {error}")))
    })?;
    let disabled = Command::new("stty")
        .arg("-echo")
        .stdin(Stdio::from(stty_input))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| {
            CliError::operational(
                translator.detail(&format!("cannot disable terminal echo: {error}")),
            )
        })?;
    if !disabled.success() {
        return Err(CliError::operational(
            translator.detail("cannot disable terminal echo; API key was not read"),
        ));
    }
    let mut guard = EchoGuard {
        terminal: Some(restore_terminal),
        active: true,
    };
    terminal
        .write_all(prompt.as_bytes())
        .and_then(|_| terminal.flush())
        .map_err(|error| {
            CliError::operational(translator.detail(&format!("cannot prompt for API key: {error}")))
        })?;
    let reader_file = terminal.try_clone().map_err(|error| {
        CliError::operational(translator.detail(&format!("cannot read terminal: {error}")))
    })?;
    let mut reader = BufReader::new(reader_file);
    let mut value = String::new();
    let bytes = reader.read_line(&mut value).map_err(|error| {
        CliError::operational(translator.detail(&format!("cannot read API key: {error}")))
    })?;
    guard.restore();
    let _ = terminal.write_all(b"\n");
    if bytes == 0 {
        return Err(CliError::operational(
            translator.detail("no API key was read"),
        ));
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

fn print_help(translator: Translator) {
    println!("{}", translator.help(VERSION));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_preserves_leading_dashes_unicode_and_argument_order() {
        let options = GenerateOptions::parse(
            &[
                "--shell".to_owned(),
                "bash".to_owned(),
                "--".to_owned(),
                "--list".to_owned(),
                "所有 文件".to_owned(),
            ],
            Translator::english(),
        )
        .unwrap();
        assert_eq!(options.intent, "--list 所有 文件");
        assert_eq!(options.shell, ShellKind::Bash);
    }

    #[test]
    fn fix_accepts_a_leading_dash_command_value() {
        let options = FixOptions::parse(
            &[
                "--shell".to_owned(),
                "zsh".to_owned(),
                "--exit-code".to_owned(),
                "127".to_owned(),
                "--command".to_owned(),
                "--missing".to_owned(),
            ],
            Translator::english(),
        )
        .unwrap();
        assert_eq!(options.command, "--missing");
    }

    #[test]
    fn api_key_is_never_accepted_as_an_argument() {
        let result = GenerateOptions::parse(
            &[
                "--api-key".to_owned(),
                "secret".to_owned(),
                "--shell".to_owned(),
                "bash".to_owned(),
                "--".to_owned(),
                "list".to_owned(),
            ],
            Translator::english(),
        );
        assert!(result.is_err());
        let mut config = Config::defaults(PathBuf::from("/tmp/config"));
        assert!(set_config_value(&mut config, "api_key", "secret", Translator::english()).is_err());
    }

    #[test]
    fn adaptive_config_values_are_settable_and_strict_booleans() {
        let mut config = Config::defaults(PathBuf::from("/tmp/config.toml"));
        set_config_value(
            &mut config,
            "adaptive_enabled",
            "false",
            Translator::english(),
        )
        .unwrap();
        set_config_value(
            &mut config,
            "adaptive_completions",
            "false",
            Translator::english(),
        )
        .unwrap();
        assert!(!config.adaptive_enabled);
        assert!(!config.adaptive_completions);
        assert!(set_config_value(
            &mut config,
            "adaptive_enabled",
            "yes",
            Translator::english(),
        )
        .is_err());
    }
}
