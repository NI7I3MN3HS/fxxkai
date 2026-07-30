use crate::context::{OsFamily, ShellKind};
use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const INTEGRATION_VERSION: u32 = 1;
const MANAGED_BEGIN: &str = "# >>> fxxkai managed integration v1 >>>";
const MANAGED_END: &str = "# <<< fxxkai managed integration v1 <<<";

pub fn integration(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Bash => BASH_INTEGRATION,
        ShellKind::Zsh => ZSH_INTEGRATION,
        ShellKind::Fish => FISH_INTEGRATION,
    }
}

const BASH_INTEGRATION: &str = r#"# fxxkai shell integration v1 (bash)
fuck() {
    local __fxxkai_previous_status=$?
    local __fxxkai_action __fxxkai_cli_status __fxxkai_previous_command
    if (( $# > 0 )); then
        __fxxkai_action="$(command fxxkai generate --shell bash -- "$@")"
        __fxxkai_cli_status=$?
    else
        __fxxkai_previous_command="$(builtin fc -ln -1 2>/dev/null)"
        __fxxkai_previous_command="${__fxxkai_previous_command#"${__fxxkai_previous_command%%[![:space:]]*}"}"
        case "$__fxxkai_previous_command" in
            fuck|fuck\ *|command\ fuck|command\ fuck\ *)
                __fxxkai_previous_command="$(builtin fc -ln -2 -2 2>/dev/null)"
                __fxxkai_previous_command="${__fxxkai_previous_command#"${__fxxkai_previous_command%%[![:space:]]*}"}"
                ;;
        esac
        local -a __fxxkai_args=(fix --shell bash --exit-code "$__fxxkai_previous_status" --command "$__fxxkai_previous_command")
        if [[ -n ${FXXKAI_OUTPUT_FILE:-} ]]; then
            __fxxkai_args+=(--output-file "$FXXKAI_OUTPUT_FILE")
        fi
        __fxxkai_action="$(command fxxkai "${__fxxkai_args[@]}")"
        __fxxkai_cli_status=$?
    fi
    if (( __fxxkai_cli_status != 0 )); then
        return "$__fxxkai_cli_status"
    fi
    if [[ -z "$__fxxkai_action" || "$__fxxkai_action" == *$'\n'* || "$__fxxkai_action" == *$'\r'* || "$__fxxkai_action" == *[[:cntrl:]]* ]]; then
        command fxxkai __shell-action-rejected >/dev/null
        return 125
    fi
    builtin eval -- "$__fxxkai_action"
}
"#;

const ZSH_INTEGRATION: &str = r#"# fxxkai shell integration v1 (zsh)
fuck() {
    local __fxxkai_previous_status=$?
    local __fxxkai_action __fxxkai_cli_status __fxxkai_previous_command
    if (( $# > 0 )); then
        __fxxkai_action="$(command fxxkai generate --shell zsh -- "$@")"
        __fxxkai_cli_status=$?
    else
        __fxxkai_previous_command="$(builtin fc -ln -1 2>/dev/null)"
        __fxxkai_previous_command="${__fxxkai_previous_command#"${__fxxkai_previous_command%%[![:space:]]*}"}"
        case "$__fxxkai_previous_command" in
            fuck|fuck\ *|command\ fuck|command\ fuck\ *)
                __fxxkai_previous_command="$(builtin fc -ln -2 -2 2>/dev/null)"
                __fxxkai_previous_command="${__fxxkai_previous_command#"${__fxxkai_previous_command%%[![:space:]]*}"}"
                ;;
        esac
        local -a __fxxkai_args
        __fxxkai_args=(fix --shell zsh --exit-code "$__fxxkai_previous_status" --command "$__fxxkai_previous_command")
        if [[ -n ${FXXKAI_OUTPUT_FILE:-} ]]; then
            __fxxkai_args+=(--output-file "$FXXKAI_OUTPUT_FILE")
        fi
        __fxxkai_action="$(command fxxkai "${__fxxkai_args[@]}")"
        __fxxkai_cli_status=$?
    fi
    if (( __fxxkai_cli_status != 0 )); then
        return "$__fxxkai_cli_status"
    fi
    if [[ -z "$__fxxkai_action" || "$__fxxkai_action" == *$'\n'* || "$__fxxkai_action" == *$'\r'* || "$__fxxkai_action" == *[[:cntrl:]]* ]]; then
        command fxxkai __shell-action-rejected >/dev/null
        return 125
    fi
    builtin eval -- "$__fxxkai_action"
}
"#;

const FISH_INTEGRATION: &str = r#"# fxxkai shell integration v1 (fish)
function fuck
    set -l __fxxkai_previous_status $status
    set -l __fxxkai_action
    set -l __fxxkai_cli_status
    if test (count $argv) -gt 0
        set __fxxkai_action (command fxxkai generate --shell fish -- $argv)
        set __fxxkai_cli_status $status
    else
        set -l __fxxkai_history (history --max=2)
        set -l __fxxkai_previous_command
        if test (count $__fxxkai_history) -ge 1
            set __fxxkai_previous_command (string trim -- "$__fxxkai_history[1]")
        end
        if string match -rq '^(command )?fuck( |$)' -- "$__fxxkai_previous_command"
            if test (count $__fxxkai_history) -ge 2
                set __fxxkai_previous_command (string trim -- "$__fxxkai_history[2]")
            end
        end
        set -l __fxxkai_args fix --shell fish --exit-code "$__fxxkai_previous_status" --command "$__fxxkai_previous_command"
        if set -q FXXKAI_OUTPUT_FILE; and test -n "$FXXKAI_OUTPUT_FILE"
            set -a __fxxkai_args --output-file "$FXXKAI_OUTPUT_FILE"
        end
        set __fxxkai_action (command fxxkai $__fxxkai_args)
        set __fxxkai_cli_status $status
    end
    if test "$__fxxkai_cli_status" -ne 0
        return "$__fxxkai_cli_status"
    end
    if test (count $__fxxkai_action) -ne 1; or test -z "$__fxxkai_action"; or string match -rq '[[:cntrl:]]' -- "$__fxxkai_action"
        command fxxkai __shell-action-rejected >/dev/null
        return 125
    end
    eval "$__fxxkai_action"
end
"#;

#[derive(Clone, Debug)]
pub struct ShellEnvironment {
    pub home: PathBuf,
    pub xdg_config_home: Option<PathBuf>,
    pub os: OsFamily,
}

impl ShellEnvironment {
    pub fn current() -> Result<Self, ShellInstallError> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(ShellInstallError::MissingHome)?;
        let xdg_config_home = env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let os = OsFamily::current().map_err(ShellInstallError::Unsupported)?;
        Ok(Self {
            home,
            xdg_config_home,
            os,
        })
    }

    pub fn startup_path(&self, shell: ShellKind) -> PathBuf {
        match shell {
            ShellKind::Bash if self.os == OsFamily::MacOs => self.home.join(".bash_profile"),
            ShellKind::Bash => self.home.join(".bashrc"),
            ShellKind::Zsh => self.home.join(".zshrc"),
            ShellKind::Fish => self
                .xdg_config_home
                .clone()
                .unwrap_or_else(|| self.home.join(".config"))
                .join("fish")
                .join("conf.d")
                .join("fxxkai.fish"),
        }
    }

    fn fish_config_root(&self) -> PathBuf {
        self.xdg_config_home
            .clone()
            .unwrap_or_else(|| self.home.join(".config"))
            .join("fish")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    Installed,
    AlreadyInstalled,
    Uninstalled,
    AlreadyAbsent,
}

#[derive(Clone, Debug)]
pub struct ShellChange {
    pub kind: ChangeKind,
    pub path: PathBuf,
    pub backup: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellUninstallKind {
    AlreadyAbsent,
    RemoveManagedBlock,
    RemoveOwnedFile,
}

#[derive(Clone, Debug)]
pub struct ShellUninstallPlan {
    shell: ShellKind,
    path: PathBuf,
    kind: ShellUninstallKind,
    original: PathSnapshot,
    replacement: Option<Vec<u8>>,
    backup: Option<PathBuf>,
}

impl ShellUninstallPlan {
    pub fn shell(&self) -> ShellKind {
        self.shell
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kind(&self) -> ShellUninstallKind {
        self.kind
    }

    pub fn backup(&self) -> Option<&Path> {
        self.backup.as_deref()
    }

    pub(crate) fn revalidate(&self) -> Result<(), ShellInstallError> {
        ensure_snapshot(&self.path, &self.original)
    }

    pub(crate) fn apply(&self) -> Result<ShellChange, ShellInstallError> {
        self.revalidate()?;
        if self.kind == ShellUninstallKind::AlreadyAbsent {
            return Ok(ShellChange {
                kind: ChangeKind::AlreadyAbsent,
                path: self.path.clone(),
                backup: None,
            });
        }

        let backup = self
            .backup
            .as_ref()
            .expect("a mutating shell uninstall plan always has a backup");
        create_backup_at(&self.path, backup)?;
        self.revalidate()?;
        match &self.replacement {
            Some(content) => write_atomic(&self.path, content)?,
            None => fs::remove_file(&self.path)
                .map_err(|error| ShellInstallError::Io(self.path.clone(), error))?,
        }
        Ok(ShellChange {
            kind: ChangeKind::Uninstalled,
            path: self.path.clone(),
            backup: Some(backup.clone()),
        })
    }

    pub(crate) fn rollback(&self) -> Result<(), ShellInstallError> {
        if self.kind == ShellUninstallKind::AlreadyAbsent {
            return Ok(());
        }
        ensure_post_state(&self.path, self.replacement.as_deref())?;
        let PathSnapshot::File {
            content,
            permissions,
            ..
        } = &self.original
        else {
            return Err(ShellInstallError::SnapshotChanged(self.path.clone()));
        };
        write_atomic(&self.path, content)?;
        fs::set_permissions(&self.path, permissions.clone())
            .map_err(|error| ShellInstallError::Io(self.path.clone(), error))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegrationState {
    Installed,
    Absent,
    ConflictingDefinition,
    ModifiedManagedContent,
}

pub fn inspect(
    shell: ShellKind,
    environment: &ShellEnvironment,
) -> Result<IntegrationState, ShellInstallError> {
    let path = environment.startup_path(shell);
    refuse_symlink(&path)?;
    if !path.exists() {
        if shell == ShellKind::Fish && find_fish_conflict(environment)?.is_some() {
            return Ok(IntegrationState::ConflictingDefinition);
        }
        return Ok(IntegrationState::Absent);
    }
    let content =
        fs::read_to_string(&path).map_err(|error| ShellInstallError::Io(path.clone(), error))?;
    if shell == ShellKind::Fish {
        return Ok(if content == integration(shell) {
            if find_fish_conflict(environment)?.is_some() {
                IntegrationState::ConflictingDefinition
            } else {
                IntegrationState::Installed
            }
        } else {
            IntegrationState::ModifiedManagedContent
        });
    }
    if contains_any_marker(&content) {
        let managed = match locate_managed_block(&content, shell, &path) {
            Ok(managed) => managed,
            Err(_) => return Ok(IntegrationState::ModifiedManagedContent),
        };
        return Ok(
            if contains_conflicting_definition(&unmanaged_content(&content, &managed), shell) {
                IntegrationState::ConflictingDefinition
            } else {
                IntegrationState::Installed
            },
        );
    }
    Ok(if contains_conflicting_definition(&content, shell) {
        IntegrationState::ConflictingDefinition
    } else {
        IntegrationState::Absent
    })
}

pub fn install(
    shell: ShellKind,
    environment: &ShellEnvironment,
) -> Result<ShellChange, ShellInstallError> {
    if shell == ShellKind::Fish {
        return install_fish(environment);
    }
    let path = environment.startup_path(shell);
    refuse_symlink(&path)?;
    let existed = path.exists();
    let original = if existed {
        fs::read_to_string(&path).map_err(|error| ShellInstallError::Io(path.clone(), error))?
    } else {
        String::new()
    };
    if contains_any_marker(&original) {
        let managed = locate_managed_block(&original, shell, &path)?;
        if contains_conflicting_definition(&unmanaged_content(&original, &managed), shell) {
            return Err(ShellInstallError::FunctionConflict(path));
        }
        return Ok(ShellChange {
            kind: ChangeKind::AlreadyInstalled,
            path,
            backup: None,
        });
    }
    if contains_conflicting_definition(&original, shell) {
        return Err(ShellInstallError::FunctionConflict(path));
    }
    let added_separator = !original.is_empty() && !original.ends_with('\n');
    let block = managed_block(shell, added_separator, !existed);
    let mut updated = original;
    if added_separator {
        updated.push('\n');
    }
    updated.push_str(&block);
    let backup = if existed {
        Some(create_backup(&path)?)
    } else {
        None
    };
    write_atomic(&path, updated.as_bytes())?;
    Ok(ShellChange {
        kind: ChangeKind::Installed,
        path,
        backup,
    })
}

pub fn uninstall(
    shell: ShellKind,
    environment: &ShellEnvironment,
) -> Result<ShellChange, ShellInstallError> {
    plan_uninstall(shell, environment)?.apply()
}

pub fn plan_uninstall(
    shell: ShellKind,
    environment: &ShellEnvironment,
) -> Result<ShellUninstallPlan, ShellInstallError> {
    if shell == ShellKind::Fish {
        return plan_uninstall_fish(environment);
    }
    let path = environment.startup_path(shell);
    let original = capture_snapshot(&path)?;
    let PathSnapshot::File { content, .. } = &original else {
        return Ok(ShellUninstallPlan {
            shell,
            path,
            backup: None,
            kind: ShellUninstallKind::AlreadyAbsent,
            original,
            replacement: None,
        });
    };
    let content = std::str::from_utf8(content).map_err(|error| {
        ShellInstallError::Io(
            path.clone(),
            io::Error::new(io::ErrorKind::InvalidData, error),
        )
    })?;
    if !contains_any_marker(content) {
        return Ok(ShellUninstallPlan {
            shell,
            path,
            backup: None,
            kind: ShellUninstallKind::AlreadyAbsent,
            original,
            replacement: None,
        });
    }
    let managed = locate_managed_block(content, shell, &path)?;
    let suffix = &content[managed.end..];
    let mut restored = content[..managed.start].to_owned();
    if managed.metadata.added_separator && suffix.is_empty() {
        if !restored.ends_with('\n') {
            return Err(ShellInstallError::ManagedConflict(path));
        }
        restored.pop();
    }
    restored.push_str(suffix);
    let replacement = if managed.metadata.created_file && restored.is_empty() {
        None
    } else {
        Some(restored.into_bytes())
    };
    let backup = planned_backup_path(&path)?;
    Ok(ShellUninstallPlan {
        shell,
        path,
        backup: Some(backup),
        kind: ShellUninstallKind::RemoveManagedBlock,
        original,
        replacement,
    })
}

fn install_fish(environment: &ShellEnvironment) -> Result<ShellChange, ShellInstallError> {
    let path = environment.startup_path(ShellKind::Fish);
    refuse_symlink(&path)?;
    if path.exists() {
        let content = fs::read_to_string(&path)
            .map_err(|error| ShellInstallError::Io(path.clone(), error))?;
        if content == integration(ShellKind::Fish) {
            if let Some(conflict) = find_fish_conflict(environment)? {
                return Err(ShellInstallError::FunctionConflict(conflict));
            }
            return Ok(ShellChange {
                kind: ChangeKind::AlreadyInstalled,
                path,
                backup: None,
            });
        }
        return Err(ShellInstallError::OwnedFileConflict(path));
    }
    if let Some(conflict) = find_fish_conflict(environment)? {
        return Err(ShellInstallError::FunctionConflict(conflict));
    }
    write_atomic(&path, integration(ShellKind::Fish).as_bytes())?;
    Ok(ShellChange {
        kind: ChangeKind::Installed,
        path,
        backup: None,
    })
}

fn plan_uninstall_fish(
    environment: &ShellEnvironment,
) -> Result<ShellUninstallPlan, ShellInstallError> {
    let path = environment.startup_path(ShellKind::Fish);
    let original = capture_snapshot(&path)?;
    let PathSnapshot::File { content, .. } = &original else {
        return Ok(ShellUninstallPlan {
            shell: ShellKind::Fish,
            path,
            backup: None,
            kind: ShellUninstallKind::AlreadyAbsent,
            original,
            replacement: None,
        });
    };
    if content.as_slice() != integration(ShellKind::Fish).as_bytes() {
        return Err(ShellInstallError::OwnedFileConflict(path));
    }
    let backup = planned_backup_path(&path)?;
    Ok(ShellUninstallPlan {
        shell: ShellKind::Fish,
        path,
        backup: Some(backup),
        kind: ShellUninstallKind::RemoveOwnedFile,
        original,
        replacement: None,
    })
}

fn find_fish_conflict(
    environment: &ShellEnvironment,
) -> Result<Option<PathBuf>, ShellInstallError> {
    let root = environment.fish_config_root();
    for path in [root.join("config.fish"), root.join("functions/fuck.fish")] {
        if path.exists() {
            let content = fs::read_to_string(&path)
                .map_err(|error| ShellInstallError::Io(path.clone(), error))?;
            if contains_conflicting_definition(&content, ShellKind::Fish) {
                return Ok(Some(path));
            }
        }
    }
    let directory = root.join("conf.d");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ShellInstallError::Io(directory, error)),
    };
    for entry in entries {
        let entry = entry.map_err(|error| ShellInstallError::Io(directory.clone(), error))?;
        let path = entry.path();
        if path.file_name().and_then(|name| name.to_str()) == Some("fxxkai.fish")
            || path.extension().and_then(|extension| extension.to_str()) != Some("fish")
        {
            continue;
        }
        let content = fs::read_to_string(&path)
            .map_err(|error| ShellInstallError::Io(path.clone(), error))?;
        if contains_conflicting_definition(&content, ShellKind::Fish) {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct ManagedMetadata {
    added_separator: bool,
    created_file: bool,
}

struct LocatedManagedBlock {
    metadata: ManagedMetadata,
    start: usize,
    end: usize,
}

fn locate_managed_block(
    content: &str,
    shell: ShellKind,
    path: &Path,
) -> Result<LocatedManagedBlock, ShellInstallError> {
    if content.matches(MANAGED_BEGIN).count() != 1 || content.matches(MANAGED_END).count() != 1 {
        return Err(ShellInstallError::ManagedConflict(path.to_path_buf()));
    }
    let start = content
        .find(MANAGED_BEGIN)
        .ok_or_else(|| ShellInstallError::ManagedConflict(path.to_path_buf()))?;
    let suffix = &content[start..];
    for added_separator in [false, true] {
        for created_file in [false, true] {
            let expected = managed_block(shell, added_separator, created_file);
            if suffix.starts_with(&expected) {
                return Ok(LocatedManagedBlock {
                    metadata: ManagedMetadata {
                        added_separator,
                        created_file,
                    },
                    start,
                    end: start + expected.len(),
                });
            }
        }
    }
    Err(ShellInstallError::ManagedConflict(path.to_path_buf()))
}

fn unmanaged_content(content: &str, managed: &LocatedManagedBlock) -> String {
    let mut unmanaged =
        String::with_capacity(content.len().saturating_sub(managed.end - managed.start));
    unmanaged.push_str(&content[..managed.start]);
    unmanaged.push_str(&content[managed.end..]);
    unmanaged
}

fn refuse_symlink(path: &Path) -> Result<(), ShellInstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(ShellInstallError::SymlinkUnsupported(path.to_path_buf()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(ShellInstallError::Io(path.to_path_buf(), error)),
    }
}

fn managed_block(shell: ShellKind, added_separator: bool, created_file: bool) -> String {
    format!(
        "{MANAGED_BEGIN}\n# fxxkai-shell: {}\n# fxxkai-added-separator: {added_separator}\n# fxxkai-created-file: {created_file}\n{}{MANAGED_END}\n",
        shell.as_str(),
        integration(shell),
    )
}

fn contains_any_marker(content: &str) -> bool {
    content.contains(MANAGED_BEGIN) || content.contains(MANAGED_END)
}

pub fn contains_conflicting_definition(content: &str, shell: ShellKind) -> bool {
    content.lines().any(|line| {
        let line = line.trim_start();
        if line.starts_with('#') {
            return false;
        }
        match shell {
            ShellKind::Bash | ShellKind::Zsh => {
                let words: Vec<&str> = line.split_whitespace().take(3).collect();
                line.starts_with("fuck()")
                    || (words.first() == Some(&"fuck") && words.get(1) == Some(&"()"))
                    || (words.first() == Some(&"function")
                        && words
                            .get(1)
                            .map(|name| name.trim_end_matches("()") == "fuck")
                            .unwrap_or(false))
                    || alias_defines_fuck(line)
            }
            ShellKind::Fish => {
                let words: Vec<&str> = line.split_whitespace().collect();
                (words.first() == Some(&"function")
                    && words.iter().skip(1).any(|word| *word == "fuck"))
                    || alias_defines_fuck(line)
            }
        }
    })
}

fn alias_defines_fuck(line: &str) -> bool {
    let Some(remainder) = line.strip_prefix("alias") else {
        return false;
    };
    let remainder = remainder.trim_start();
    remainder == "fuck" || remainder.starts_with("fuck=") || remainder.starts_with("fuck ")
}

#[derive(Clone, Debug)]
enum PathSnapshot {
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

fn capture_snapshot(path: &Path) -> Result<PathSnapshot, ShellInstallError> {
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(ShellInstallError::SymlinkUnsupported(path.to_path_buf()))
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(ShellInstallError::Unsupported(format!(
                "{} is not a regular file",
                path.display()
            )))
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(PathSnapshot::Absent),
        Err(error) => return Err(ShellInstallError::Io(path.to_path_buf(), error)),
    };
    let content =
        fs::read(path).map_err(|error| ShellInstallError::Io(path.to_path_buf(), error))?;
    let after = fs::symlink_metadata(path)
        .map_err(|error| ShellInstallError::Io(path.to_path_buf(), error))?;
    if after.file_type().is_symlink()
        || !after.is_file()
        || FileStamp::from_metadata(&before) != FileStamp::from_metadata(&after)
    {
        return Err(ShellInstallError::SnapshotChanged(path.to_path_buf()));
    }
    Ok(PathSnapshot::File {
        content,
        permissions: after.permissions(),
        stamp: FileStamp::from_metadata(&after),
    })
}

fn ensure_snapshot(path: &Path, expected: &PathSnapshot) -> Result<(), ShellInstallError> {
    let current = capture_snapshot(path)?;
    let matches = match (expected, current) {
        (PathSnapshot::Absent, PathSnapshot::Absent) => true,
        (
            PathSnapshot::File {
                content: expected_content,
                stamp: expected_stamp,
                ..
            },
            PathSnapshot::File { content, stamp, .. },
        ) => expected_content == &content && expected_stamp == &stamp,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(ShellInstallError::SnapshotChanged(path.to_path_buf()))
    }
}

fn ensure_post_state(path: &Path, expected: Option<&[u8]>) -> Result<(), ShellInstallError> {
    let current = capture_snapshot(path)?;
    let matches = match (expected, current) {
        (None, PathSnapshot::Absent) => true,
        (Some(expected), PathSnapshot::File { content, .. }) => expected == content,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(ShellInstallError::SnapshotChanged(path.to_path_buf()))
    }
}

fn create_backup(path: &Path) -> Result<PathBuf, ShellInstallError> {
    let backup = planned_backup_path(path)?;
    create_backup_at(path, &backup)?;
    Ok(backup)
}

fn planned_backup_path(path: &Path) -> Result<PathBuf, ShellInstallError> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("shell-config");
    for attempt in 0..1024_u32 {
        let suffix = if attempt == 0 {
            nonce.to_string()
        } else {
            format!("{nonce}.{attempt}")
        };
        let backup = path.with_file_name(format!("{name}.fxxkai.bak.{suffix}"));
        match fs::symlink_metadata(&backup) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(backup),
            Ok(_) => {}
            Err(error) => return Err(ShellInstallError::Io(backup, error)),
        }
    }
    Err(ShellInstallError::Unsupported(format!(
        "cannot choose a unique backup path for {}",
        path.display()
    )))
}

fn create_backup_at(path: &Path, backup: &Path) -> Result<(), ShellInstallError> {
    let permissions = fs::metadata(path)
        .map_err(|error| ShellInstallError::Io(path.to_path_buf(), error))?
        .permissions();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(permissions.mode() & 0o777);
    }
    let mut target = options
        .open(backup)
        .map_err(|error| ShellInstallError::Io(backup.to_path_buf(), error))?;
    fs::set_permissions(backup, permissions)
        .map_err(|error| ShellInstallError::Io(backup.to_path_buf(), error))?;
    let content =
        fs::read(path).map_err(|error| ShellInstallError::Io(path.to_path_buf(), error))?;
    target
        .write_all(&content)
        .and_then(|_| target.sync_all())
        .map_err(|error| ShellInstallError::Io(backup.to_path_buf(), error))
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<(), ShellInstallError> {
    refuse_symlink(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| ShellInstallError::Unsupported("path has no parent".to_owned()))?;
    fs::create_dir_all(parent)
        .map_err(|error| ShellInstallError::Io(parent.to_path_buf(), error))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("shell-config");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temporary =
        path.with_file_name(format!("{name}.fxxkai.tmp.{}-{nonce}", std::process::id()));
    let previous_permissions = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(
            previous_permissions
                .as_ref()
                .map(PermissionsExt::mode)
                .unwrap_or(0o644)
                & 0o777,
        );
    }
    let result = (|| {
        let mut file = options
            .open(&temporary)
            .map_err(|error| ShellInstallError::Io(temporary.clone(), error))?;
        file.write_all(content)
            .and_then(|_| file.sync_all())
            .map_err(|error| ShellInstallError::Io(temporary.clone(), error))?;
        if let Some(permissions) = previous_permissions {
            fs::set_permissions(&temporary, permissions)
                .map_err(|error| ShellInstallError::Io(temporary.clone(), error))?;
        }
        fs::rename(&temporary, path)
            .map_err(|error| ShellInstallError::Io(path.to_path_buf(), error))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[derive(Debug)]
pub enum ShellInstallError {
    MissingHome,
    Unsupported(String),
    Io(PathBuf, io::Error),
    FunctionConflict(PathBuf),
    ManagedConflict(PathBuf),
    OwnedFileConflict(PathBuf),
    SymlinkUnsupported(PathBuf),
    SnapshotChanged(PathBuf),
}

impl fmt::Display for ShellInstallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHome => formatter.write_str("HOME is not set"),
            Self::Unsupported(message) => formatter.write_str(message),
            Self::Io(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::FunctionConflict(path) => write!(
                formatter,
                "{} already defines a `fuck` function or alias; resolve that conflict before installing",
                path.display()
            ),
            Self::ManagedConflict(path) => write!(
                formatter,
                "the managed fxxkai block in {} is missing, duplicated, or edited; refusing automated changes—remove it manually after reviewing the file",
                path.display()
            ),
            Self::OwnedFileConflict(path) => write!(
                formatter,
                "{} exists but does not exactly match the fxxkai-owned Fish integration; refusing to overwrite or remove it",
                path.display()
            ),
            Self::SymlinkUnsupported(path) => write!(
                formatter,
                "{} is a symbolic link; refusing automated changes so the link is not replaced—use `fxxkai init <shell>` from the linked configuration instead",
                path.display()
            ),
            Self::SnapshotChanged(path) => write!(
                formatter,
                "{} changed after the shell uninstall plan was created; refusing to overwrite newer content",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ShellInstallError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_environment(name: &str, os: OsFamily) -> ShellEnvironment {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = env::temp_dir().join(format!(
            "fxxkai-shell-test-{}-{nonce}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&home).unwrap();
        ShellEnvironment {
            home,
            xdg_config_home: None,
            os,
        }
    }

    #[test]
    fn generated_integrations_have_action_guard_and_parent_eval() {
        for shell in [ShellKind::Bash, ShellKind::Zsh, ShellKind::Fish] {
            let code = integration(shell);
            assert!(code.contains("command fxxkai"));
            assert!(code.contains("eval"));
            assert!(code.contains("__shell-action-rejected"));
            assert!(code.contains("--exit-code"));
        }
    }

    #[test]
    fn startup_paths_follow_platform_conventions() {
        let mac = temporary_environment("mac-path", OsFamily::MacOs);
        assert!(mac.startup_path(ShellKind::Bash).ends_with(".bash_profile"));
        assert!(mac.startup_path(ShellKind::Zsh).ends_with(".zshrc"));
        fs::remove_dir_all(mac.home).unwrap();

        let linux = temporary_environment("linux-path", OsFamily::Linux);
        assert!(linux.startup_path(ShellKind::Bash).ends_with(".bashrc"));
        fs::remove_dir_all(linux.home).unwrap();
    }

    #[test]
    fn install_uninstall_preserves_unrelated_bytes_without_final_newline() {
        let environment = temporary_environment("roundtrip", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Bash);
        let original = b"# user configuration\nexport EXAMPLE=1";
        fs::write(&path, original).unwrap();

        let installed = install(ShellKind::Bash, &environment).unwrap();
        assert_eq!(installed.kind, ChangeKind::Installed);
        assert!(installed.backup.as_ref().unwrap().exists());
        assert_eq!(
            install(ShellKind::Bash, &environment).unwrap().kind,
            ChangeKind::AlreadyInstalled
        );

        let removed = uninstall(ShellKind::Bash, &environment).unwrap();
        assert_eq!(removed.kind, ChangeKind::Uninstalled);
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[test]
    fn a_file_created_by_install_is_removed_by_uninstall() {
        let environment = temporary_environment("created", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Zsh);
        assert!(!path.exists());
        install(ShellKind::Zsh, &environment).unwrap();
        assert!(path.exists());
        uninstall(ShellKind::Zsh, &environment).unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[test]
    fn uninstall_preserves_unrelated_content_added_after_the_managed_block() {
        let environment = temporary_environment("later-content", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Zsh);
        let original = "# before\nexport BEFORE=1\n";
        let later = "# added later\nexport AFTER=1\n";
        fs::write(&path, original).unwrap();
        install(ShellKind::Zsh, &environment).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(later.as_bytes()).unwrap();

        assert_eq!(
            inspect(ShellKind::Zsh, &environment).unwrap(),
            IntegrationState::Installed
        );
        uninstall(ShellKind::Zsh, &environment).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{original}{later}")
        );
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[test]
    fn conflicting_or_edited_blocks_fail_closed() {
        let environment = temporary_environment("conflict", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Zsh);
        fs::write(&path, "alias fuck='something-else'\n").unwrap();
        assert!(matches!(
            install(ShellKind::Zsh, &environment),
            Err(ShellInstallError::FunctionConflict(_))
        ));

        fs::write(&path, format!("{MANAGED_BEGIN}\nedited\n{MANAGED_END}\n")).unwrap();
        assert!(matches!(
            uninstall(ShellKind::Zsh, &environment),
            Err(ShellInstallError::ManagedConflict(_))
        ));
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[test]
    fn fish_uses_an_exact_owned_conf_d_file() {
        let environment = temporary_environment("fish", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Fish);
        install(ShellKind::Fish, &environment).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            integration(ShellKind::Fish)
        );
        assert_eq!(
            install(ShellKind::Fish, &environment).unwrap().kind,
            ChangeKind::AlreadyInstalled
        );
        uninstall(ShellKind::Fish, &environment).unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[test]
    fn fish_detects_an_autoloaded_fuck_function() {
        let environment = temporary_environment("fish-function-conflict", OsFamily::Linux);
        let function = environment
            .fish_config_root()
            .join("functions")
            .join("fuck.fish");
        fs::create_dir_all(function.parent().unwrap()).unwrap();
        fs::write(&function, "function fuck\n    echo conflict\nend\n").unwrap();
        assert!(matches!(
            install(ShellKind::Fish, &environment),
            Err(ShellInstallError::FunctionConflict(path)) if path == function
        ));
        fs::remove_dir_all(environment.home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn startup_file_symlinks_are_never_replaced() {
        use std::os::unix::fs::symlink;

        let environment = temporary_environment("symlink", OsFamily::Linux);
        let path = environment.startup_path(ShellKind::Bash);
        let target = environment.home.join("managed-bashrc");
        let original = b"# managed elsewhere\n";
        fs::write(&target, original).unwrap();
        symlink(&target, &path).unwrap();

        assert!(matches!(
            install(ShellKind::Bash, &environment),
            Err(ShellInstallError::SymlinkUnsupported(found)) if found == path
        ));
        assert!(fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).unwrap(), original);
        fs::remove_dir_all(environment.home).unwrap();
    }
}
