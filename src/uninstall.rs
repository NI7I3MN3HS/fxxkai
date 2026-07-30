use crate::cache;
use crate::config;
use crate::context::ShellKind;
use crate::json::{self, JsonValue};
use crate::shell::{
    self, ShellEnvironment, ShellInstallError, ShellUninstallKind, ShellUninstallPlan,
};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

const APP_NAME: &str = "fxxkai";
const FORMULA: &str = "fxxkai";
const DIST_RECEIPT_NAME: &str = "fxxkai-receipt.json";
const DIST_PROVIDER_VERSION: &str = "0.32.0";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InstallChannel {
    DistShell {
        executable: PathBuf,
        receipt: PathBuf,
    },
    Homebrew {
        executable: PathBuf,
        brew_program: PathBuf,
        formula: &'static str,
    },
}

impl InstallChannel {
    pub fn executable(&self) -> &Path {
        match self {
            Self::DistShell { executable, .. } | Self::Homebrew { executable, .. } => executable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UninstallOptions {
    pub keep_config: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UninstallAction {
    ShellAlreadyAbsent {
        shell: ShellKind,
        path: PathBuf,
    },
    RemoveShellIntegration {
        shell: ShellKind,
        path: PathBuf,
        backup: PathBuf,
    },
    RemoveConfig(PathBuf),
    KeepConfig(PathBuf),
    ConfigAlreadyAbsent(PathBuf),
    RemoveCapabilityCache(PathBuf),
    CapabilityCacheAlreadyAbsent(PathBuf),
    RemoveReceipt(PathBuf),
    RemoveAppDirectory(PathBuf),
    RemoveExecutable(PathBuf),
    RunHomebrew {
        program: PathBuf,
        executable: PathBuf,
        arguments: [&'static str; 3],
    },
}

#[derive(Clone, Debug)]
pub struct UninstallEnvironment {
    shell: ShellEnvironment,
    config_path: PathBuf,
    cache_root: PathBuf,
    current_executable: PathBuf,
    brew_program: Option<PathBuf>,
}

impl UninstallEnvironment {
    pub fn current() -> Result<Self, UninstallError> {
        let shell = ShellEnvironment::current().map_err(UninstallError::Shell)?;
        let config_path = config::config_path()
            .map_err(|error| UninstallError::Environment(error.to_string()))?;
        let current_executable = env::current_exe()
            .map_err(|error| UninstallError::Io(PathBuf::from("current executable"), error))?;
        let cache_root =
            cache::cache_root().map_err(|error| UninstallError::Environment(error.to_string()))?;
        let brew_program = env::var_os("PATH").and_then(|path| find_program("brew", &path));
        Ok(
            Self::new(shell, config_path, current_executable, brew_program)
                .with_cache_root(cache_root),
        )
    }

    pub fn new(
        shell: ShellEnvironment,
        config_path: PathBuf,
        current_executable: PathBuf,
        brew_program: Option<PathBuf>,
    ) -> Self {
        let cache_root = shell
            .home
            .join(".cache")
            .join(APP_NAME)
            .join(cache::CACHE_DIRECTORY_NAME);
        Self {
            shell,
            config_path,
            cache_root,
            current_executable,
            brew_program,
        }
    }

    pub fn with_cache_root(mut self, cache_root: PathBuf) -> Self {
        self.cache_root = cache_root;
        self
    }

    pub fn shell(&self) -> &ShellEnvironment {
        &self.shell
    }
}

#[derive(Clone, Debug)]
pub struct ProcessOutput {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub trait ProcessRunner {
    fn output(&self, program: &Path, arguments: &[&str]) -> io::Result<ProcessOutput>;
    fn status(&self, program: &Path, arguments: &[&str]) -> io::Result<bool>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemProcessRunner;

impl ProcessRunner for SystemProcessRunner {
    fn output(&self, program: &Path, arguments: &[&str]) -> io::Result<ProcessOutput> {
        let output = Command::new(program).args(arguments).output()?;
        Ok(ProcessOutput {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    fn status(&self, program: &Path, arguments: &[&str]) -> io::Result<bool> {
        Command::new(program)
            .args(arguments)
            .status()
            .map(|status| status.success())
    }
}

#[derive(Clone, Debug)]
pub struct UninstallPlan {
    options: UninstallOptions,
    environment: UninstallEnvironment,
    channel: InstallChannel,
    shell_changes: Vec<ShellUninstallPlan>,
    app_root: PathBuf,
    app_root_snapshot: AppRootSnapshot,
    config: OwnedFileSnapshot,
    receipt: OwnedFileSnapshot,
    executable: OwnedFileSnapshot,
    cache: OwnedCacheSnapshot,
}

impl UninstallPlan {
    pub fn build<R: ProcessRunner>(
        options: UninstallOptions,
        environment: &UninstallEnvironment,
        runner: &R,
    ) -> Result<Self, UninstallError> {
        validate_environment(environment)?;

        let shell_changes = [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish]
            .into_iter()
            .map(|shell| shell::plan_uninstall(shell, &environment.shell))
            .collect::<Result<Vec<_>, _>>()
            .map_err(UninstallError::Shell)?;

        let app_root = environment
            .config_path
            .parent()
            .expect("validated configuration path has a parent")
            .to_path_buf();
        let receipt_path = app_root.join(DIST_RECEIPT_NAME);
        let app_root_snapshot = inspect_app_root(&app_root)?;
        let config_snapshot = capture_owned_file(&environment.config_path)?;
        let receipt_snapshot = capture_owned_file(&receipt_path)?;
        let executable_snapshot = capture_owned_file(&environment.current_executable)?;
        let cache_snapshot = capture_owned_cache(&environment.cache_root)?;
        if !executable_snapshot.exists() {
            return Err(UninstallError::UnsupportedChannel(
                environment.current_executable.clone(),
            ));
        }

        let channel = if receipt_snapshot.exists() {
            detect_dist_channel(
                &receipt_snapshot,
                &executable_snapshot,
                &environment.current_executable,
            )?
        } else {
            detect_homebrew_channel(
                environment,
                runner,
                &executable_snapshot,
                &environment.current_executable,
            )?
        };

        Ok(Self {
            options,
            environment: environment.clone(),
            channel,
            shell_changes,
            app_root,
            app_root_snapshot,
            config: config_snapshot,
            receipt: receipt_snapshot,
            executable: executable_snapshot,
            cache: cache_snapshot,
        })
    }

    pub fn channel(&self) -> &InstallChannel {
        &self.channel
    }

    pub fn shell_changes(&self) -> &[ShellUninstallPlan] {
        &self.shell_changes
    }

    pub fn actions(&self) -> Vec<UninstallAction> {
        let mut actions = Vec::new();
        for change in &self.shell_changes {
            match change.kind() {
                ShellUninstallKind::AlreadyAbsent => {
                    actions.push(UninstallAction::ShellAlreadyAbsent {
                        shell: change.shell(),
                        path: change.path().to_path_buf(),
                    });
                }
                ShellUninstallKind::RemoveManagedBlock | ShellUninstallKind::RemoveOwnedFile => {
                    actions.push(UninstallAction::RemoveShellIntegration {
                        shell: change.shell(),
                        path: change.path().to_path_buf(),
                        backup: change
                            .backup()
                            .expect("mutating shell plan has a backup")
                            .to_path_buf(),
                    });
                }
            }
        }
        if self.receipt.exists() {
            actions.push(UninstallAction::RemoveReceipt(self.receipt.path.clone()));
        }
        if self.config.exists() {
            if self.options.keep_config {
                actions.push(UninstallAction::KeepConfig(self.config.path.clone()));
            } else {
                actions.push(UninstallAction::RemoveConfig(self.config.path.clone()));
            }
        } else {
            actions.push(UninstallAction::ConfigAlreadyAbsent(
                self.config.path.clone(),
            ));
        }
        if self.cache.exists() {
            actions.push(UninstallAction::RemoveCapabilityCache(
                self.cache.path.clone(),
            ));
        } else {
            actions.push(UninstallAction::CapabilityCacheAlreadyAbsent(
                self.cache.path.clone(),
            ));
        }
        if self.will_remove_app_root() {
            actions.push(UninstallAction::RemoveAppDirectory(self.app_root.clone()));
        }
        match &self.channel {
            InstallChannel::DistShell { executable, .. } => {
                actions.push(UninstallAction::RemoveExecutable(executable.clone()));
            }
            InstallChannel::Homebrew {
                executable,
                brew_program,
                ..
            } => {
                actions.push(UninstallAction::RunHomebrew {
                    program: brew_program.clone(),
                    executable: executable.clone(),
                    arguments: ["uninstall", "--formula", FORMULA],
                });
            }
        }
        actions
    }

    fn will_remove_app_root(&self) -> bool {
        self.app_root_snapshot.exists() && !(self.options.keep_config && self.config.exists())
    }

    pub fn apply<R: ProcessRunner>(&self, runner: &R) -> Result<UninstallReport, UninstallError> {
        self.revalidate(runner)?;

        let mut applied_shells = Vec::new();
        let mut removed_files = Vec::new();
        let mut removed_app_root = false;
        let mut removed_cache = false;

        for (index, change) in self.shell_changes.iter().enumerate() {
            if change.kind() == ShellUninstallKind::AlreadyAbsent {
                continue;
            }
            if let Err(error) = change.apply() {
                return Err(self.apply_failure(
                    UninstallError::Shell(error),
                    &applied_shells,
                    &removed_files,
                    removed_app_root,
                    removed_cache,
                ));
            }
            applied_shells.push(index);
        }

        if self.receipt.exists() {
            if let Err(error) = remove_owned_file(&self.receipt) {
                return Err(self.apply_failure(
                    error,
                    &applied_shells,
                    &removed_files,
                    removed_app_root,
                    removed_cache,
                ));
            }
            removed_files.push(RemovedFile::Receipt);
        }
        if self.config.exists() && !self.options.keep_config {
            if let Err(error) = remove_owned_file(&self.config) {
                return Err(self.apply_failure(
                    error,
                    &applied_shells,
                    &removed_files,
                    removed_app_root,
                    removed_cache,
                ));
            }
            removed_files.push(RemovedFile::Config);
        }
        if self.app_root_snapshot.exists() {
            let remaining = match inspect_app_root(&self.app_root) {
                Ok(AppRootSnapshot::Directory { entries, .. }) => entries,
                Ok(AppRootSnapshot::Absent) => {
                    return Err(self.apply_failure(
                        UninstallError::SnapshotChanged(self.app_root.clone()),
                        &applied_shells,
                        &removed_files,
                        removed_app_root,
                        removed_cache,
                    ))
                }
                Err(error) => {
                    return Err(self.apply_failure(
                        error,
                        &applied_shells,
                        &removed_files,
                        removed_app_root,
                        removed_cache,
                    ))
                }
            };
            let expected_remaining = if self.options.keep_config && self.config.exists() {
                BTreeSet::from(["config.toml".to_owned()])
            } else {
                BTreeSet::new()
            };
            if remaining != expected_remaining {
                return Err(self.apply_failure(
                    UninstallError::SnapshotChanged(self.app_root.clone()),
                    &applied_shells,
                    &removed_files,
                    removed_app_root,
                    removed_cache,
                ));
            }
            if remaining.is_empty() {
                if let Err(error) = fs::remove_dir(&self.app_root) {
                    return Err(self.apply_failure(
                        UninstallError::Io(self.app_root.clone(), error),
                        &applied_shells,
                        &removed_files,
                        removed_app_root,
                        removed_cache,
                    ));
                }
                removed_app_root = true;
            }
        }
        if self.cache.exists() {
            removed_cache = true;
            if let Err(error) = remove_owned_cache(&self.cache) {
                return Err(self.apply_failure(
                    error,
                    &applied_shells,
                    &removed_files,
                    removed_app_root,
                    removed_cache,
                ));
            }
        }

        let channel_result = match &self.channel {
            InstallChannel::DistShell { executable, .. } => fs::remove_file(executable)
                .map_err(|error| UninstallError::Io(executable.clone(), error)),
            InstallChannel::Homebrew { brew_program, .. } => runner
                .status(brew_program, &["uninstall", "--formula", FORMULA])
                .map_err(|error| UninstallError::Process {
                    program: brew_program.clone(),
                    arguments: vec![
                        "uninstall".to_owned(),
                        "--formula".to_owned(),
                        FORMULA.to_owned(),
                    ],
                    detail: error.to_string(),
                })
                .and_then(|success| {
                    if success {
                        Ok(())
                    } else {
                        Err(UninstallError::HomebrewFailed)
                    }
                }),
        };
        if let Err(error) = channel_result {
            return Err(self.apply_failure(
                error,
                &applied_shells,
                &removed_files,
                removed_app_root,
                removed_cache,
            ));
        }

        Ok(UninstallReport {
            channel: self.channel.clone(),
            backups: applied_shells
                .into_iter()
                .filter_map(|index| self.shell_changes[index].backup().map(Path::to_path_buf))
                .collect(),
            kept_config: self.options.keep_config && self.config.exists(),
        })
    }

    fn revalidate<R: ProcessRunner>(&self, runner: &R) -> Result<(), UninstallError> {
        for change in &self.shell_changes {
            change.revalidate().map_err(UninstallError::Shell)?;
        }
        ensure_app_root_snapshot(&self.app_root, &self.app_root_snapshot)?;
        ensure_owned_snapshot(&self.config)?;
        ensure_owned_snapshot(&self.receipt)?;
        ensure_owned_snapshot(&self.executable)?;
        ensure_owned_cache_snapshot(&self.cache)?;

        match &self.channel {
            InstallChannel::DistShell {
                executable,
                receipt: _,
            } => {
                let detected = detect_dist_channel(&self.receipt, &self.executable, executable)?;
                if detected != self.channel {
                    return Err(UninstallError::SnapshotChanged(executable.clone()));
                }
            }
            InstallChannel::Homebrew { executable, .. } => {
                let detected = detect_homebrew_channel(
                    &self.environment,
                    runner,
                    &self.executable,
                    executable,
                )?;
                if detected != self.channel {
                    return Err(UninstallError::SnapshotChanged(executable.clone()));
                }
            }
        }
        Ok(())
    }

    fn apply_failure(
        &self,
        primary: UninstallError,
        applied_shells: &[usize],
        removed_files: &[RemovedFile],
        removed_app_root: bool,
        removed_cache: bool,
    ) -> UninstallError {
        let mut rollback = Vec::new();
        if removed_cache {
            if let Err(error) = restore_owned_cache(&self.cache) {
                rollback.push(error);
            }
        }
        if removed_app_root {
            if let Err(error) = restore_app_root(&self.app_root, &self.app_root_snapshot) {
                rollback.push(error);
            }
        }
        for removed in removed_files.iter().rev() {
            let snapshot = match removed {
                RemovedFile::Config => &self.config,
                RemovedFile::Receipt => &self.receipt,
            };
            if let Err(error) = restore_owned_file(snapshot) {
                rollback.push(error);
            }
        }
        for index in applied_shells.iter().rev() {
            if let Err(error) = self.shell_changes[*index].rollback() {
                rollback.push(UninstallError::Shell(error));
            }
        }
        UninstallError::Apply {
            primary: Box::new(primary),
            rollback,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallReport {
    pub channel: InstallChannel,
    pub backups: Vec<PathBuf>,
    pub kept_config: bool,
}

#[derive(Clone, Copy, Debug)]
enum RemovedFile {
    Config,
    Receipt,
}

#[derive(Clone, Debug)]
struct OwnedFileSnapshot {
    path: PathBuf,
    state: OwnedFileState,
}

#[derive(Clone, Debug)]
struct OwnedCacheSnapshot {
    path: PathBuf,
    state: OwnedCacheState,
}

impl OwnedCacheSnapshot {
    fn exists(&self) -> bool {
        matches!(self.state, OwnedCacheState::Directory { .. })
    }
}

#[derive(Clone, Debug)]
enum OwnedCacheState {
    Absent,
    Directory {
        entries: Vec<OwnedFileSnapshot>,
        permissions: fs::Permissions,
        stamp: DirectoryStamp,
    },
}

impl OwnedFileSnapshot {
    fn exists(&self) -> bool {
        matches!(self.state, OwnedFileState::File { .. })
    }
}

#[derive(Clone, Debug)]
enum OwnedFileState {
    Absent,
    File {
        content: Vec<u8>,
        permissions: fs::Permissions,
        stamp: FileStamp,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    readonly: bool,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    mode: u32,
}

impl FileStamp {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;

        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            readonly: metadata.permissions().readonly(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            mode: metadata.mode(),
        }
    }
}

#[derive(Clone, Debug)]
enum AppRootSnapshot {
    Absent,
    Directory {
        entries: BTreeSet<String>,
        permissions: fs::Permissions,
        stamp: DirectoryStamp,
    },
}

impl AppRootSnapshot {
    fn exists(&self) -> bool {
        matches!(self, Self::Directory { .. })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DirectoryStamp {
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    mode: u32,
}

impl DirectoryStamp {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;

        Self {
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            mode: metadata.mode(),
        }
    }
}

#[derive(Debug)]
pub enum UninstallError {
    Environment(String),
    Shell(ShellInstallError),
    UnsafePath(PathBuf),
    Symlink(PathBuf),
    NotRegularFile(PathBuf),
    NotDirectory(PathBuf),
    InvalidCacheMarker(PathBuf),
    UnknownEntry(PathBuf),
    Receipt {
        path: PathBuf,
        detail: String,
    },
    ReceiptMismatch {
        recorded: PathBuf,
        current: PathBuf,
    },
    UnsupportedChannel(PathBuf),
    HomebrewPrefixMismatch {
        prefix: PathBuf,
        executable: PathBuf,
    },
    HomebrewFailed,
    Process {
        program: PathBuf,
        arguments: Vec<String>,
        detail: String,
    },
    SnapshotChanged(PathBuf),
    Io(PathBuf, io::Error),
    Apply {
        primary: Box<UninstallError>,
        rollback: Vec<UninstallError>,
    },
}

impl fmt::Display for UninstallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Environment(detail) => write!(formatter, "cannot prepare uninstall: {detail}"),
            Self::Shell(error) => write!(formatter, "shell preflight failed: {error}"),
            Self::UnsafePath(path) => write!(
                formatter,
                "{} is outside the exact supported uninstall layout",
                path.display()
            ),
            Self::Symlink(path) => {
                write!(formatter, "{} is a symbolic link; refusing removal", path.display())
            }
            Self::NotRegularFile(path) => {
                write!(formatter, "{} is not a regular owned file", path.display())
            }
            Self::NotDirectory(path) => {
                write!(formatter, "{} is not the expected owned directory", path.display())
            }
            Self::InvalidCacheMarker(path) => write!(
                formatter,
                "{} does not contain the exact fxxkai capability-cache owner marker",
                path.display()
            ),
            Self::UnknownEntry(path) => write!(
                formatter,
                "{} is not a known fxxkai-owned entry; refusing all cleanup",
                path.display()
            ),
            Self::Receipt { path, detail } => {
                write!(formatter, "invalid dist receipt {}: {detail}", path.display())
            }
            Self::ReceiptMismatch { recorded, current } => write!(
                formatter,
                "dist receipt records {}, but the running executable is {}; refusing self-removal",
                recorded.display(),
                current.display()
            ),
            Self::UnsupportedChannel(path) => write!(
                formatter,
                "cannot prove that {} belongs to a supported curl or Homebrew installation; remove this copied/source/Cargo binary manually",
                path.display()
            ),
            Self::HomebrewPrefixMismatch { prefix, executable } => write!(
                formatter,
                "Homebrew formula prefix {} does not own {}; refusing package removal",
                prefix.display(),
                executable.display()
            ),
            Self::HomebrewFailed => {
                formatter.write_str("`brew uninstall --formula fxxkai` failed")
            }
            Self::Process {
                program,
                arguments,
                detail,
            } => write!(
                formatter,
                "cannot run {} with fixed arguments {:?}: {detail}",
                program.display(),
                arguments
            ),
            Self::SnapshotChanged(path) => write!(
                formatter,
                "{} changed after uninstall preflight; refusing mutation",
                path.display()
            ),
            Self::Io(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::Apply { primary, rollback } if rollback.is_empty() => {
                write!(formatter, "uninstall failed and all prior changes were rolled back: {primary}")
            }
            Self::Apply { primary, rollback } => write!(
                formatter,
                "uninstall failed: {primary}; rollback also failed: {}",
                rollback
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }
}

impl std::error::Error for UninstallError {}

fn validate_environment(environment: &UninstallEnvironment) -> Result<(), UninstallError> {
    validate_absolute_path(&environment.shell.home)?;
    if let Some(root) = &environment.shell.xdg_config_home {
        validate_absolute_path(root)?;
    }
    validate_absolute_path(&environment.config_path)?;
    validate_absolute_path(&environment.cache_root)?;
    validate_absolute_path(&environment.current_executable)?;

    let expected_root = environment
        .shell
        .xdg_config_home
        .clone()
        .unwrap_or_else(|| environment.shell.home.join(".config"))
        .join(APP_NAME);
    if environment.config_path != expected_root.join("config.toml") {
        return Err(UninstallError::UnsafePath(environment.config_path.clone()));
    }
    if environment
        .cache_root
        .file_name()
        .and_then(|name| name.to_str())
        != Some(cache::CACHE_DIRECTORY_NAME)
        || environment
            .cache_root
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            != Some(APP_NAME)
    {
        return Err(UninstallError::UnsafePath(environment.cache_root.clone()));
    }
    let config_boundary = environment
        .shell
        .xdg_config_home
        .as_deref()
        .unwrap_or(&environment.shell.home);
    refuse_symlink_at_or_below(config_boundary, &environment.config_path)?;
    let cache_boundary = environment
        .cache_root
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| UninstallError::UnsafePath(environment.cache_root.clone()))?;
    refuse_symlink_at_or_below(cache_boundary, &environment.cache_root)?;
    for shell in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
        let path = environment.shell.startup_path(shell);
        let boundary = if shell == ShellKind::Fish {
            environment
                .shell
                .xdg_config_home
                .as_deref()
                .unwrap_or(&environment.shell.home)
        } else {
            &environment.shell.home
        };
        refuse_symlink_at_or_below(boundary, &path)?;
    }
    Ok(())
}

fn validate_absolute_path(path: &Path) -> Result<(), UninstallError> {
    if !path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::CurDir | Component::ParentDir | Component::Prefix(_)
            )
        })
    {
        return Err(UninstallError::UnsafePath(path.to_path_buf()));
    }
    Ok(())
}

fn inspect_app_root(path: &Path) -> Result<AppRootSnapshot, UninstallError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(UninstallError::Symlink(path.to_path_buf()))
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(UninstallError::NotDirectory(path.to_path_buf()))
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(AppRootSnapshot::Absent)
        }
        Err(error) => return Err(UninstallError::Io(path.to_path_buf(), error)),
    };
    let mut entries = BTreeSet::new();
    for entry in
        fs::read_dir(path).map_err(|error| UninstallError::Io(path.to_path_buf(), error))?
    {
        let entry = entry.map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(UninstallError::UnknownEntry(entry.path()));
        };
        if !matches!(name.as_str(), "config.toml" | DIST_RECEIPT_NAME) {
            return Err(UninstallError::UnknownEntry(entry.path()));
        }
        entries.insert(name);
    }
    Ok(AppRootSnapshot::Directory {
        entries,
        permissions: metadata.permissions(),
        stamp: DirectoryStamp::from_metadata(&metadata),
    })
}

fn ensure_app_root_snapshot(path: &Path, expected: &AppRootSnapshot) -> Result<(), UninstallError> {
    let current = inspect_app_root(path)?;
    let matches = match (expected, current) {
        (AppRootSnapshot::Absent, AppRootSnapshot::Absent) => true,
        (
            AppRootSnapshot::Directory {
                entries: expected_entries,
                stamp: expected_stamp,
                ..
            },
            AppRootSnapshot::Directory { entries, stamp, .. },
        ) => expected_entries == &entries && expected_stamp == &stamp,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(UninstallError::SnapshotChanged(path.to_path_buf()))
    }
}

fn refuse_symlink_at_or_below(boundary: &Path, path: &Path) -> Result<(), UninstallError> {
    let relative = path
        .strip_prefix(boundary)
        .map_err(|_| UninstallError::UnsafePath(path.to_path_buf()))?;
    let mut current = boundary.to_path_buf();
    for component in std::iter::once(Component::CurDir).chain(relative.components()) {
        if component != Component::CurDir {
            current.push(component.as_os_str());
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(UninstallError::Symlink(current))
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(UninstallError::Io(current, error)),
        }
    }
    Ok(())
}

fn capture_owned_cache(path: &Path) -> Result<OwnedCacheSnapshot, UninstallError> {
    let diagnostics = cache::diagnose(path).map_err(cache_uninstall_error)?;
    if !diagnostics.exists {
        return Ok(OwnedCacheSnapshot {
            path: path.to_path_buf(),
            state: OwnedCacheState::Absent,
        });
    }
    let before = fs::symlink_metadata(path)
        .map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
    let before_names = cache_entry_names(path)?;
    let mut entries = Vec::with_capacity(before_names.len());
    for name in &before_names {
        let entry_path = path.join(name);
        let snapshot = capture_owned_file(&entry_path)?;
        if !snapshot.exists() {
            return Err(UninstallError::SnapshotChanged(entry_path));
        }
        entries.push(snapshot);
    }
    let after = fs::symlink_metadata(path)
        .map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
    if after.file_type().is_symlink()
        || !after.is_dir()
        || DirectoryStamp::from_metadata(&before) != DirectoryStamp::from_metadata(&after)
        || before_names != cache_entry_names(path)?
    {
        return Err(UninstallError::SnapshotChanged(path.to_path_buf()));
    }
    Ok(OwnedCacheSnapshot {
        path: path.to_path_buf(),
        state: OwnedCacheState::Directory {
            entries,
            permissions: after.permissions(),
            stamp: DirectoryStamp::from_metadata(&after),
        },
    })
}

fn cache_entry_names(path: &Path) -> Result<BTreeSet<String>, UninstallError> {
    let mut names = BTreeSet::new();
    for entry in
        fs::read_dir(path).map_err(|error| UninstallError::Io(path.to_path_buf(), error))?
    {
        let entry = entry.map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(UninstallError::UnknownEntry(entry.path()));
        };
        if !cache::is_owned_cache_entry_name(&name) {
            return Err(UninstallError::UnknownEntry(entry.path()));
        }
        names.insert(name);
    }
    Ok(names)
}

fn cache_uninstall_error(error: cache::CacheError) -> UninstallError {
    match error {
        cache::CacheError::Unsafe(path, _) => UninstallError::UnsafePath(path),
        cache::CacheError::InvalidMarker(path) => UninstallError::InvalidCacheMarker(path),
        cache::CacheError::Symlink(path) => UninstallError::Symlink(path),
        cache::CacheError::UnknownEntry(path) => UninstallError::UnknownEntry(path),
        cache::CacheError::Io(path, error) => UninstallError::Io(path, error),
        cache::CacheError::MissingHome
        | cache::CacheError::Malformed(_)
        | cache::CacheError::Capability(_) => {
            UninstallError::UnsafePath(PathBuf::from("<capability-cache>"))
        }
    }
}

fn ensure_owned_cache_snapshot(expected: &OwnedCacheSnapshot) -> Result<(), UninstallError> {
    let current = capture_owned_cache(&expected.path)?;
    if owned_cache_matches(expected, &current) {
        Ok(())
    } else {
        Err(UninstallError::SnapshotChanged(expected.path.clone()))
    }
}

fn owned_cache_matches(expected: &OwnedCacheSnapshot, current: &OwnedCacheSnapshot) -> bool {
    match (&expected.state, &current.state) {
        (OwnedCacheState::Absent, OwnedCacheState::Absent) => true,
        (
            OwnedCacheState::Directory {
                entries: expected_entries,
                stamp: expected_stamp,
                ..
            },
            OwnedCacheState::Directory { entries, stamp, .. },
        ) => {
            expected_stamp == stamp
                && expected_entries.len() == entries.len()
                && expected_entries
                    .iter()
                    .zip(entries)
                    .all(|(expected, current)| owned_file_matches(expected, current))
        }
        _ => false,
    }
}

fn owned_file_matches(expected: &OwnedFileSnapshot, current: &OwnedFileSnapshot) -> bool {
    if expected.path != current.path {
        return false;
    }
    match (&expected.state, &current.state) {
        (OwnedFileState::Absent, OwnedFileState::Absent) => true,
        (
            OwnedFileState::File {
                content: expected_content,
                stamp: expected_stamp,
                ..
            },
            OwnedFileState::File { content, stamp, .. },
        ) => expected_content == content && expected_stamp == stamp,
        _ => false,
    }
}

fn remove_owned_cache(snapshot: &OwnedCacheSnapshot) -> Result<(), UninstallError> {
    ensure_owned_cache_snapshot(snapshot)?;
    let OwnedCacheState::Directory { entries, .. } = &snapshot.state else {
        return Ok(());
    };
    for entry in entries {
        remove_owned_file(entry)?;
    }
    fs::remove_dir(&snapshot.path).map_err(|error| UninstallError::Io(snapshot.path.clone(), error))
}

fn restore_owned_cache(snapshot: &OwnedCacheSnapshot) -> Result<(), UninstallError> {
    let OwnedCacheState::Directory {
        entries,
        permissions,
        ..
    } = &snapshot.state
    else {
        return Ok(());
    };
    match fs::symlink_metadata(&snapshot.path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&snapshot.path)
                .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?;
            fs::set_permissions(&snapshot.path, permissions.clone())
                .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?;
        }
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err(UninstallError::SnapshotChanged(snapshot.path.clone())),
        Err(error) => return Err(UninstallError::Io(snapshot.path.clone(), error)),
    }
    let expected_paths = entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect::<BTreeSet<_>>();
    for existing in fs::read_dir(&snapshot.path)
        .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?
    {
        let existing =
            existing.map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?;
        if !expected_paths.contains(&existing.path()) {
            return Err(UninstallError::SnapshotChanged(existing.path()));
        }
    }
    for entry in entries {
        match fs::symlink_metadata(&entry.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => restore_owned_file(entry)?,
            Ok(_) => {
                let current = capture_owned_file(&entry.path)?;
                if !owned_file_matches(entry, &current) {
                    return Err(UninstallError::SnapshotChanged(entry.path.clone()));
                }
            }
            Err(error) => return Err(UninstallError::Io(entry.path.clone(), error)),
        }
    }
    Ok(())
}

fn capture_owned_file(path: &Path) -> Result<OwnedFileSnapshot, UninstallError> {
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(UninstallError::Symlink(path.to_path_buf()))
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(UninstallError::NotRegularFile(path.to_path_buf()))
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(OwnedFileSnapshot {
                path: path.to_path_buf(),
                state: OwnedFileState::Absent,
            })
        }
        Err(error) => return Err(UninstallError::Io(path.to_path_buf(), error)),
    };
    let content = fs::read(path).map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
    let after = fs::symlink_metadata(path)
        .map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
    if after.file_type().is_symlink()
        || !after.is_file()
        || FileStamp::from_metadata(&before) != FileStamp::from_metadata(&after)
    {
        return Err(UninstallError::SnapshotChanged(path.to_path_buf()));
    }
    Ok(OwnedFileSnapshot {
        path: path.to_path_buf(),
        state: OwnedFileState::File {
            content,
            permissions: after.permissions(),
            stamp: FileStamp::from_metadata(&after),
        },
    })
}

fn ensure_owned_snapshot(expected: &OwnedFileSnapshot) -> Result<(), UninstallError> {
    let current = capture_owned_file(&expected.path)?;
    let matches = match (&expected.state, current.state) {
        (OwnedFileState::Absent, OwnedFileState::Absent) => true,
        (
            OwnedFileState::File {
                content: expected_content,
                stamp: expected_stamp,
                ..
            },
            OwnedFileState::File { content, stamp, .. },
        ) => expected_content == &content && expected_stamp == &stamp,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(UninstallError::SnapshotChanged(expected.path.clone()))
    }
}

fn remove_owned_file(snapshot: &OwnedFileSnapshot) -> Result<(), UninstallError> {
    ensure_owned_snapshot(snapshot)?;
    fs::remove_file(&snapshot.path)
        .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))
}

fn restore_owned_file(snapshot: &OwnedFileSnapshot) -> Result<(), UninstallError> {
    let OwnedFileState::File {
        content,
        permissions,
        ..
    } = &snapshot.state
    else {
        return Ok(());
    };
    match fs::symlink_metadata(&snapshot.path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Ok(_) => return Err(UninstallError::SnapshotChanged(snapshot.path.clone())),
        Err(error) => return Err(UninstallError::Io(snapshot.path.clone(), error)),
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(permissions.mode() & 0o777);
    }
    let mut file = options
        .open(&snapshot.path)
        .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?;
    file.write_all(content)
        .and_then(|_| file.sync_all())
        .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))?;
    fs::set_permissions(&snapshot.path, permissions.clone())
        .map_err(|error| UninstallError::Io(snapshot.path.clone(), error))
}

fn restore_app_root(path: &Path, snapshot: &AppRootSnapshot) -> Result<(), UninstallError> {
    let AppRootSnapshot::Directory { permissions, .. } = snapshot else {
        return Ok(());
    };
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|error| UninstallError::Io(path.to_path_buf(), error))?;
            fs::set_permissions(path, permissions.clone())
                .map_err(|error| UninstallError::Io(path.to_path_buf(), error))
        }
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(UninstallError::SnapshotChanged(path.to_path_buf())),
        Err(error) => Err(UninstallError::Io(path.to_path_buf(), error)),
    }
}

fn detect_dist_channel(
    receipt: &OwnedFileSnapshot,
    executable_snapshot: &OwnedFileSnapshot,
    current_executable: &Path,
) -> Result<InstallChannel, UninstallError> {
    let OwnedFileState::File { content, .. } = &receipt.state else {
        return Err(UninstallError::UnsupportedChannel(
            current_executable.to_path_buf(),
        ));
    };
    let decoded = decode_dist_receipt(&receipt.path, content)?;
    let recorded = match decoded.install_layout.as_str() {
        "flat" => decoded.install_prefix.join(APP_NAME),
        "cargo-home" | "hierarchical" => decoded.install_prefix.join("bin").join(APP_NAME),
        _ => {
            return Err(receipt_error(
                &receipt.path,
                "install_layout is not a supported pinned layout",
            ))
        }
    };
    validate_absolute_path(&recorded)?;
    let recorded_snapshot = capture_owned_file(&recorded)?;
    if !recorded_snapshot.exists() || !executable_snapshot.exists() {
        return Err(UninstallError::ReceiptMismatch {
            recorded,
            current: current_executable.to_path_buf(),
        });
    }
    let recorded_canonical =
        fs::canonicalize(&recorded).map_err(|error| UninstallError::Io(recorded.clone(), error))?;
    let current_canonical = fs::canonicalize(current_executable)
        .map_err(|error| UninstallError::Io(current_executable.to_path_buf(), error))?;
    if recorded_canonical != current_canonical {
        return Err(UninstallError::ReceiptMismatch {
            recorded,
            current: current_executable.to_path_buf(),
        });
    }
    Ok(InstallChannel::DistShell {
        executable: recorded_canonical,
        receipt: receipt.path.clone(),
    })
}

fn detect_homebrew_channel<R: ProcessRunner>(
    environment: &UninstallEnvironment,
    runner: &R,
    executable_snapshot: &OwnedFileSnapshot,
    current_executable: &Path,
) -> Result<InstallChannel, UninstallError> {
    if !executable_snapshot.exists() {
        return Err(UninstallError::UnsupportedChannel(
            current_executable.to_path_buf(),
        ));
    }
    let brew_program = environment
        .brew_program
        .as_ref()
        .ok_or_else(|| UninstallError::UnsupportedChannel(current_executable.to_path_buf()))?;
    let output = runner
        .output(brew_program, &["--prefix", FORMULA])
        .map_err(|error| UninstallError::Process {
            program: brew_program.clone(),
            arguments: vec!["--prefix".to_owned(), FORMULA.to_owned()],
            detail: error.to_string(),
        })?;
    if !output.success {
        return Err(UninstallError::UnsupportedChannel(
            current_executable.to_path_buf(),
        ));
    }
    let prefix_text = std::str::from_utf8(&output.stdout)
        .map_err(|_| UninstallError::HomebrewPrefixMismatch {
            prefix: PathBuf::from("<non-UTF-8>"),
            executable: current_executable.to_path_buf(),
        })?
        .trim();
    if prefix_text.is_empty() || prefix_text.lines().count() != 1 {
        return Err(UninstallError::HomebrewPrefixMismatch {
            prefix: PathBuf::from(prefix_text),
            executable: current_executable.to_path_buf(),
        });
    }
    let prefix = PathBuf::from(prefix_text);
    validate_absolute_path(&prefix)?;
    let canonical_prefix =
        fs::canonicalize(&prefix).map_err(|error| UninstallError::Io(prefix.clone(), error))?;
    let formula_executable = canonical_prefix.join("bin").join(APP_NAME);
    let formula_snapshot = capture_owned_file(&formula_executable)?;
    if !formula_snapshot.exists() {
        return Err(UninstallError::HomebrewPrefixMismatch {
            prefix: canonical_prefix,
            executable: current_executable.to_path_buf(),
        });
    }
    let formula_canonical = fs::canonicalize(&formula_executable)
        .map_err(|error| UninstallError::Io(formula_executable.clone(), error))?;
    let current_canonical = fs::canonicalize(current_executable)
        .map_err(|error| UninstallError::Io(current_executable.to_path_buf(), error))?;
    if formula_canonical != current_canonical {
        return Err(UninstallError::HomebrewPrefixMismatch {
            prefix: canonical_prefix,
            executable: current_executable.to_path_buf(),
        });
    }
    Ok(InstallChannel::Homebrew {
        executable: formula_canonical,
        brew_program: brew_program.clone(),
        formula: FORMULA,
    })
}

struct DistReceipt {
    install_layout: String,
    install_prefix: PathBuf,
}

fn decode_dist_receipt(path: &Path, content: &[u8]) -> Result<DistReceipt, UninstallError> {
    let text = std::str::from_utf8(content)
        .map_err(|_| receipt_error(path, "receipt is not valid UTF-8"))?;
    let value = json::parse(text).map_err(|error| receipt_error(path, error.to_string()))?;
    let object = exact_object(
        path,
        &value,
        &[
            "binaries",
            "binary_aliases",
            "cdylibs",
            "cstaticlibs",
            "install_layout",
            "install_prefix",
            "modify_path",
            "provider",
            "source",
            "version",
        ],
        "top-level receipt",
    )?;
    exact_string_array(path, object.get("binaries"), &[APP_NAME], "binaries")?;
    exact_empty_object(path, object.get("binary_aliases"), "binary_aliases")?;
    exact_string_array(path, object.get("cdylibs"), &[], "cdylibs")?;
    exact_string_array(path, object.get("cstaticlibs"), &[], "cstaticlibs")?;
    if object.get("modify_path") != Some(&JsonValue::Bool(false)) {
        return Err(receipt_error(
            path,
            "modify_path must be false for the supported bootstrap channel",
        ));
    }

    let provider = exact_object(
        path,
        required(path, object.get("provider"), "provider")?,
        &["source", "version"],
        "provider",
    )?;
    exact_string(
        path,
        provider.get("source"),
        "cargo-dist",
        "provider.source",
    )?;
    exact_string(
        path,
        provider.get("version"),
        DIST_PROVIDER_VERSION,
        "provider.version",
    )?;

    let source = exact_object(
        path,
        required(path, object.get("source"), "source")?,
        &["app_name", "name", "owner", "release_type"],
        "source",
    )?;
    exact_string(path, source.get("app_name"), APP_NAME, "source.app_name")?;
    exact_string(path, source.get("name"), APP_NAME, "source.name")?;
    exact_string(path, source.get("owner"), "NI7I3MN3HS", "source.owner")?;
    exact_string(
        path,
        source.get("release_type"),
        "github",
        "source.release_type",
    )?;

    let version = required_string(path, object.get("version"), "version")?;
    if !is_stable_semver(version) {
        return Err(receipt_error(path, "version is not a stable SemVer value"));
    }
    let install_layout =
        required_string(path, object.get("install_layout"), "install_layout")?.to_owned();
    let install_prefix = PathBuf::from(required_string(
        path,
        object.get("install_prefix"),
        "install_prefix",
    )?);
    validate_absolute_path(&install_prefix)?;
    Ok(DistReceipt {
        install_layout,
        install_prefix,
    })
}

fn exact_object<'a>(
    path: &Path,
    value: &'a JsonValue,
    keys: &[&str],
    field: &str,
) -> Result<&'a std::collections::BTreeMap<String, JsonValue>, UninstallError> {
    let object = value
        .as_object()
        .ok_or_else(|| receipt_error(path, format!("{field} must be an object")))?;
    let actual = object.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = keys.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(receipt_error(
            path,
            format!("{field} fields do not match the pinned schema"),
        ));
    }
    Ok(object)
}

fn exact_empty_object(
    path: &Path,
    value: Option<&JsonValue>,
    field: &str,
) -> Result<(), UninstallError> {
    let value = required(path, value, field)?;
    let object = value
        .as_object()
        .ok_or_else(|| receipt_error(path, format!("{field} must be an object")))?;
    if object.is_empty() {
        Ok(())
    } else {
        Err(receipt_error(path, format!("{field} must be empty")))
    }
}

fn exact_string_array(
    path: &Path,
    value: Option<&JsonValue>,
    expected: &[&str],
    field: &str,
) -> Result<(), UninstallError> {
    let array = required(path, value, field)?
        .as_array()
        .ok_or_else(|| receipt_error(path, format!("{field} must be an array")))?;
    if array.len() != expected.len()
        || array
            .iter()
            .zip(expected)
            .any(|(value, expected)| value.as_str() != Some(expected))
    {
        return Err(receipt_error(
            path,
            format!("{field} does not match the pinned receipt"),
        ));
    }
    Ok(())
}

fn exact_string(
    path: &Path,
    value: Option<&JsonValue>,
    expected: &str,
    field: &str,
) -> Result<(), UninstallError> {
    if required_string(path, value, field)? == expected {
        Ok(())
    } else {
        Err(receipt_error(
            path,
            format!("{field} does not match the supported release channel"),
        ))
    }
}

fn required<'a>(
    path: &Path,
    value: Option<&'a JsonValue>,
    field: &str,
) -> Result<&'a JsonValue, UninstallError> {
    value.ok_or_else(|| receipt_error(path, format!("missing {field}")))
}

fn required_string<'a>(
    path: &Path,
    value: Option<&'a JsonValue>,
    field: &str,
) -> Result<&'a str, UninstallError> {
    required(path, value, field)?
        .as_str()
        .ok_or_else(|| receipt_error(path, format!("{field} must be a string")))
}

fn receipt_error(path: &Path, detail: impl Into<String>) -> UninstallError {
    UninstallError::Receipt {
        path: path.to_path_buf(),
        detail: detail.into(),
    }
}

fn is_stable_semver(value: &str) -> bool {
    let mut parts = value.split('.');
    let valid = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
    });
    valid && parts.next().is_none()
}

fn find_program(name: &str, path: &OsString) -> Option<PathBuf> {
    env::split_paths(path).find_map(|directory| {
        let candidate = directory.join(name);
        let metadata = fs::metadata(&candidate).ok()?;
        if !metadata.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        Some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::OsFamily;
    use crate::shell::{self, IntegrationState};
    use std::cell::RefCell;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture {
        root: PathBuf,
        environment: UninstallEnvironment,
        config: PathBuf,
        cache: PathBuf,
        receipt: PathBuf,
        executable: PathBuf,
    }

    impl Fixture {
        fn dist(name: &str) -> Self {
            let root = temporary_root(name);
            let home = root.join("home");
            let install_prefix = root.join("install");
            let executable = install_prefix.join("bin").join(APP_NAME);
            let config = home.join(".config/fxxkai/config.toml");
            let receipt = home.join(".config/fxxkai/fxxkai-receipt.json");
            let cache = home.join(".cache/fxxkai/capabilities-v1");
            fs::create_dir_all(executable.parent().unwrap()).unwrap();
            fs::create_dir_all(config.parent().unwrap()).unwrap();
            fs::write(&executable, b"fixture binary").unwrap();
            make_executable(&executable);
            fs::write(
                &config,
                b"this is deliberately malformed\napi_key = \"secret\"\n",
            )
            .unwrap();
            set_mode(&config, 0o600);
            fs::write(&receipt, dist_receipt(&install_prefix)).unwrap();
            set_mode(&receipt, 0o600);
            let shell = ShellEnvironment {
                home,
                xdg_config_home: None,
                os: OsFamily::Linux,
            };
            Self {
                root,
                environment: UninstallEnvironment::new(
                    shell,
                    config.clone(),
                    executable.clone(),
                    None,
                ),
                config,
                cache,
                receipt,
                executable,
            }
        }

        fn homebrew(name: &str) -> (Self, FakeRunner) {
            let root = temporary_root(name);
            let home = root.join("home");
            let prefix = root.join("Cellar/fxxkai/0.1.0");
            let executable = prefix.join("bin/fxxkai");
            let config = home.join(".config/fxxkai/config.toml");
            let receipt = home.join(".config/fxxkai/fxxkai-receipt.json");
            let cache = home.join(".cache/fxxkai/capabilities-v1");
            let brew = root.join("bin/brew");
            fs::create_dir_all(executable.parent().unwrap()).unwrap();
            fs::create_dir_all(config.parent().unwrap()).unwrap();
            fs::create_dir_all(brew.parent().unwrap()).unwrap();
            fs::write(&executable, b"homebrew fixture").unwrap();
            fs::write(&brew, b"#!/bin/sh\n").unwrap();
            make_executable(&executable);
            make_executable(&brew);
            fs::write(&config, b"api_key = \"secret\"\n").unwrap();
            set_mode(&config, 0o600);
            let shell = ShellEnvironment {
                home,
                xdg_config_home: None,
                os: OsFamily::Linux,
            };
            (
                Self {
                    root,
                    environment: UninstallEnvironment::new(
                        shell,
                        config.clone(),
                        executable.clone(),
                        Some(brew),
                    ),
                    config,
                    cache,
                    receipt,
                    executable,
                },
                FakeRunner::new(prefix),
            )
        }

        fn install_all_shells(&self) -> Vec<(PathBuf, Vec<u8>)> {
            let bash = self.environment.shell.startup_path(ShellKind::Bash);
            let zsh = self.environment.shell.startup_path(ShellKind::Zsh);
            fs::write(&bash, b"# bash user bytes").unwrap();
            fs::write(&zsh, b"# zsh user bytes\n").unwrap();
            let originals = vec![
                (bash.clone(), fs::read(&bash).unwrap()),
                (zsh.clone(), fs::read(&zsh).unwrap()),
            ];
            for shell in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
                shell::install(shell, &self.environment.shell).unwrap();
            }
            originals
        }

        fn create_cache(&self) {
            cache::CacheStore::open(self.cache.clone()).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[derive(Default)]
    struct FakeRunner {
        prefix: PathBuf,
        uninstall_success: bool,
        output_calls: RefCell<Vec<(PathBuf, Vec<String>)>>,
        status_calls: RefCell<Vec<(PathBuf, Vec<String>)>>,
    }

    impl FakeRunner {
        fn new(prefix: PathBuf) -> Self {
            Self {
                prefix,
                uninstall_success: true,
                ..Self::default()
            }
        }
    }

    impl ProcessRunner for FakeRunner {
        fn output(&self, program: &Path, arguments: &[&str]) -> io::Result<ProcessOutput> {
            self.output_calls.borrow_mut().push((
                program.to_path_buf(),
                arguments.iter().map(|value| (*value).to_owned()).collect(),
            ));
            Ok(ProcessOutput {
                success: true,
                stdout: format!("{}\n", self.prefix.display()).into_bytes(),
                stderr: Vec::new(),
            })
        }

        fn status(&self, program: &Path, arguments: &[&str]) -> io::Result<bool> {
            self.status_calls.borrow_mut().push((
                program.to_path_buf(),
                arguments.iter().map(|value| (*value).to_owned()).collect(),
            ));
            Ok(self.uninstall_success)
        }
    }

    #[test]
    fn dist_uninstall_removes_exact_owned_state_and_preserves_unrelated_shell_bytes() {
        let fixture = Fixture::dist("dist-default");
        let originals = fixture.install_all_shells();
        let runner = FakeRunner::default();
        let plan = UninstallPlan::build(UninstallOptions::default(), &fixture.environment, &runner)
            .unwrap();
        let app_root = fixture.config.parent().unwrap().to_path_buf();
        assert!(plan.actions().iter().any(
            |action| matches!(action, UninstallAction::RemoveAppDirectory(path) if path == &app_root)
        ));

        let report = plan.apply(&runner).unwrap();

        assert!(!fixture.executable.exists());
        assert!(!fixture.config.exists());
        assert!(!fixture.receipt.exists());
        assert!(!fixture.config.parent().unwrap().exists());
        for (path, original) in originals {
            assert_eq!(fs::read(path).unwrap(), original);
        }
        assert_eq!(
            shell::inspect(ShellKind::Fish, fixture.environment.shell()).unwrap(),
            IntegrationState::Absent
        );
        assert_eq!(report.backups.len(), 3);
        assert!(report.backups.iter().all(|backup| backup.exists()));
    }

    #[test]
    fn keep_config_preserves_malformed_bytes_key_and_permissions() {
        let fixture = Fixture::dist("keep-config");
        fixture.create_cache();
        let original = fs::read(&fixture.config).unwrap();
        let original_mode = mode(&fixture.config);
        let runner = FakeRunner::default();
        let plan = UninstallPlan::build(
            UninstallOptions { keep_config: true },
            &fixture.environment,
            &runner,
        )
        .unwrap();

        let report = plan.apply(&runner).unwrap();

        assert!(report.kept_config);
        assert_eq!(fs::read(&fixture.config).unwrap(), original);
        assert_eq!(mode(&fixture.config), original_mode);
        assert!(!fixture.cache.exists());
        assert!(!fixture.receipt.exists());
        assert!(!fixture.executable.exists());
    }

    #[test]
    fn unknown_app_entry_fails_closed_before_any_mutation() {
        let fixture = Fixture::dist("unknown-entry");
        let originals = fixture.install_all_shells();
        let unknown = fixture.config.parent().unwrap().join("notes.txt");
        fs::write(&unknown, b"user owned").unwrap();
        let executable = fs::read(&fixture.executable).unwrap();

        let error = UninstallPlan::build(
            UninstallOptions::default(),
            &fixture.environment,
            &FakeRunner::default(),
        )
        .unwrap_err();

        assert!(matches!(error, UninstallError::UnknownEntry(path) if path == unknown));
        assert_eq!(fs::read(&fixture.executable).unwrap(), executable);
        assert!(fixture.config.exists());
        for (path, _) in originals {
            assert_eq!(
                shell::inspect(
                    if path.ends_with(".bashrc") {
                        ShellKind::Bash
                    } else {
                        ShellKind::Zsh
                    },
                    fixture.environment.shell(),
                )
                .unwrap(),
                IntegrationState::Installed
            );
        }
    }

    #[test]
    fn changed_third_shell_invalidates_complete_plan_before_first_mutation() {
        let fixture = Fixture::dist("changed-fish");
        fixture.install_all_shells();
        let runner = FakeRunner::default();
        let plan = UninstallPlan::build(UninstallOptions::default(), &fixture.environment, &runner)
            .unwrap();
        let fish = fixture.environment.shell.startup_path(ShellKind::Fish);
        fs::write(&fish, b"edited after preview").unwrap();
        let bash = fixture.environment.shell.startup_path(ShellKind::Bash);
        let bash_before = fs::read(&bash).unwrap();

        let error = plan.apply(&runner).unwrap_err();

        assert!(matches!(
            error,
            UninstallError::Shell(ShellInstallError::SnapshotChanged(path)) if path == fish
        ));
        assert_eq!(fs::read(bash).unwrap(), bash_before);
        assert!(fixture.config.exists());
        assert!(fixture.executable.exists());
    }

    #[test]
    fn receipt_mismatch_never_self_deletes() {
        let fixture = Fixture::dist("receipt-mismatch");
        let wrong_prefix = fixture.root.join("other");
        fs::write(&fixture.receipt, dist_receipt(&wrong_prefix)).unwrap();
        let before = fs::read(&fixture.executable).unwrap();

        let error = UninstallPlan::build(
            UninstallOptions::default(),
            &fixture.environment,
            &FakeRunner::default(),
        )
        .unwrap_err();

        assert!(matches!(error, UninstallError::ReceiptMismatch { .. }));
        assert_eq!(fs::read(&fixture.executable).unwrap(), before);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_config_receipt_and_executable_are_each_refused() {
        use std::os::unix::fs::symlink;

        for target in ["config", "receipt", "executable"] {
            let fixture = Fixture::dist(&format!("symlink-{target}"));
            let path = match target {
                "config" => &fixture.config,
                "receipt" => &fixture.receipt,
                "executable" => &fixture.executable,
                _ => unreachable!(),
            };
            let real = fixture.root.join(format!("{target}-real"));
            fs::rename(path, &real).unwrap();
            symlink(&real, path).unwrap();

            let error = UninstallPlan::build(
                UninstallOptions::default(),
                &fixture.environment,
                &FakeRunner::default(),
            )
            .unwrap_err();

            assert!(matches!(error, UninstallError::Symlink(found) if found == *path));
            assert!(real.exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_owned_parent_directory_is_refused_before_cleanup() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::dist("symlink-parent");
        let config_root = fixture.config.parent().unwrap();
        let real_root = fixture.root.join("external-config-root");
        fs::rename(config_root, &real_root).unwrap();
        symlink(&real_root, config_root).unwrap();

        let error = UninstallPlan::build(
            UninstallOptions::default(),
            &fixture.environment,
            &FakeRunner::default(),
        )
        .unwrap_err();

        assert!(matches!(error, UninstallError::Symlink(path) if path == config_root));
        assert!(real_root.join("config.toml").exists());
        assert!(real_root.join(DIST_RECEIPT_NAME).exists());
        assert!(fixture.executable.exists());
    }

    #[test]
    fn homebrew_prefix_mismatch_is_rejected() {
        let (fixture, mut runner) = Fixture::homebrew("brew-mismatch");
        runner.prefix = fixture.root.join("Cellar/other/0.1.0");
        fs::create_dir_all(runner.prefix.join("bin")).unwrap();
        fs::write(runner.prefix.join("bin/fxxkai"), b"other").unwrap();

        let error =
            UninstallPlan::build(UninstallOptions::default(), &fixture.environment, &runner)
                .unwrap_err();

        assert!(matches!(
            error,
            UninstallError::HomebrewPrefixMismatch { .. }
        ));
        assert!(fixture.executable.exists());
    }

    #[test]
    fn homebrew_uses_fixed_argv_and_failure_rolls_back() {
        let (fixture, mut runner) = Fixture::homebrew("brew-rollback");
        runner.uninstall_success = false;
        fixture.install_all_shells();
        fixture.create_cache();
        let marker_before = fs::read(fixture.cache.join(cache::CACHE_OWNER_MARKER)).unwrap();
        let config_before = fs::read(&fixture.config).unwrap();
        let plan = UninstallPlan::build(UninstallOptions::default(), &fixture.environment, &runner)
            .unwrap();
        let canonical_executable = fs::canonicalize(&fixture.executable).unwrap();
        assert!(plan.actions().iter().any(|action| matches!(
            action,
            UninstallAction::RunHomebrew {
                executable,
                arguments,
                ..
            } if executable == &canonical_executable
                && arguments == &["uninstall", "--formula", "fxxkai"]
        )));

        let error = plan.apply(&runner).unwrap_err();

        assert!(matches!(error, UninstallError::Apply { .. }));
        assert_eq!(fs::read(&fixture.config).unwrap(), config_before);
        assert_eq!(
            fs::read(fixture.cache.join(cache::CACHE_OWNER_MARKER)).unwrap(),
            marker_before
        );
        assert!(fixture.executable.exists());
        for shell in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
            assert_eq!(
                shell::inspect(shell, fixture.environment.shell()).unwrap(),
                IntegrationState::Installed
            );
        }
        let calls = runner.status_calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, vec!["uninstall", "--formula", "fxxkai"]);
    }

    #[test]
    fn cache_preview_is_non_mutating_and_snapshot_changes_abort_everything() {
        let fixture = Fixture::dist("cache-snapshot");
        fixture.create_cache();
        let runner = FakeRunner::default();
        let plan = UninstallPlan::build(UninstallOptions::default(), &fixture.environment, &runner)
            .unwrap();
        assert!(plan.actions().iter().any(|action| matches!(
            action,
            UninstallAction::RemoveCapabilityCache(path) if path == &fixture.cache
        )));
        assert!(fixture.cache.exists());

        let changed = fixture.cache.join("manifest-0000000000000000.json");
        fs::write(&changed, b"changed after preview").unwrap();
        set_mode(&changed, 0o600);
        let error = plan.apply(&runner).unwrap_err();
        assert!(matches!(error, UninstallError::SnapshotChanged(path) if path == fixture.cache));
        assert!(fixture.config.exists());
        assert!(fixture.executable.exists());
        assert!(fixture.cache.exists());
    }

    #[test]
    fn unsafe_cache_marker_and_unknown_entry_fail_before_mutation() {
        for case in ["marker", "unknown"] {
            let fixture = Fixture::dist(&format!("unsafe-cache-{case}"));
            fixture.create_cache();
            let unsafe_path = if case == "marker" {
                let marker = fixture.cache.join(cache::CACHE_OWNER_MARKER);
                fs::write(&marker, b"not owned").unwrap();
                marker
            } else {
                let unknown = fixture.cache.join("user-notes.txt");
                fs::write(&unknown, b"user data").unwrap();
                unknown
            };
            let error = UninstallPlan::build(
                UninstallOptions::default(),
                &fixture.environment,
                &FakeRunner::default(),
            )
            .unwrap_err();
            assert!(matches!(
                error,
                UninstallError::InvalidCacheMarker(_) | UninstallError::UnknownEntry(_)
            ));
            assert!(unsafe_path.exists());
            assert!(fixture.config.exists());
            assert!(fixture.executable.exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_cache_entry_is_refused_before_mutation() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::dist("cache-symlink");
        fixture.create_cache();
        let external = fixture.root.join("external-cache-data");
        fs::write(&external, b"external").unwrap();
        let link = fixture.cache.join("manifest-0000000000000000.json");
        symlink(&external, &link).unwrap();

        let error = UninstallPlan::build(
            UninstallOptions::default(),
            &fixture.environment,
            &FakeRunner::default(),
        )
        .unwrap_err();
        assert!(matches!(error, UninstallError::Symlink(path) if path == link));
        assert_eq!(fs::read(external).unwrap(), b"external");
        assert!(fixture.executable.exists());
    }

    #[test]
    fn receipt_decoder_rejects_unknown_fields_and_path_escape() {
        let path = Path::new("/tmp/fxxkai-receipt.json");
        let prefix = Path::new("/tmp/fxxkai");
        let receipt = dist_receipt(prefix);
        let with_unknown =
            receipt.replacen(r#"{"binaries""#, r#"{"unexpected":true,"binaries""#, 1);
        assert!(decode_dist_receipt(path, with_unknown.as_bytes()).is_err());
        let escaped = receipt.replace(
            &format!(r#""install_prefix":"{}""#, prefix.display()),
            r#""install_prefix":"/tmp/../etc""#,
        );
        assert!(decode_dist_receipt(path, escaped.as_bytes()).is_err());
    }

    fn dist_receipt(prefix: &Path) -> String {
        format!(
            r#"{{"binaries":["fxxkai"],"binary_aliases":{{}},"cdylibs":[],"cstaticlibs":[],"install_layout":"cargo-home","install_prefix":"{}","modify_path":false,"provider":{{"source":"cargo-dist","version":"0.32.0"}},"source":{{"app_name":"fxxkai","name":"fxxkai","owner":"NI7I3MN3HS","release_type":"github"}},"version":"0.1.0"}}"#,
            prefix.display()
        )
    }

    fn temporary_root(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "fxxkai-uninstall-test-{}-{nonce}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, value: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(value)).unwrap();
    }

    #[cfg(not(unix))]
    fn set_mode(_path: &Path, _value: u32) {}

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        set_mode(path, 0o755);
    }

    #[cfg(not(unix))]
    fn make_executable(_path: &Path) {}

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(not(unix))]
    fn mode(path: &Path) -> u32 {
        u32::from(fs::metadata(path).unwrap().permissions().readonly())
    }
}
