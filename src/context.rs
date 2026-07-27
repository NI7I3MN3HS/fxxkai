use std::collections::BTreeSet;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InvocationMode {
    FixPrevious,
    Generate { intent: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
}

impl ShellKind {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bash" => Ok(Self::Bash),
            "zsh" => Ok(Self::Zsh),
            "fish" => Ok(Self::Fish),
            other => Err(format!(
                "unsupported shell '{other}'; supported shells are bash, zsh, and fish"
            )),
        }
    }

    pub fn detect() -> Result<Self, String> {
        let shell =
            env::var("SHELL").map_err(|_| "SHELL is not set; pass an explicit shell".to_owned())?;
        let name = Path::new(&shell)
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or(&shell);
        Self::parse(name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
        }
    }
}

impl fmt::Display for ShellKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OsFamily {
    MacOs,
    Linux,
}

impl OsFamily {
    pub fn current() -> Result<Self, String> {
        match env::consts::OS {
            "macos" => Ok(Self::MacOs),
            "linux" => Ok(Self::Linux),
            other => Err(format!(
                "unsupported operating system '{other}'; fxxkai supports macOS and Linux"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Linux => "linux",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputSource {
    ExplicitFile,
    ExplicitStdin,
    Tmux,
    Unavailable,
}

impl OutputSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExplicitFile => "explicit_file",
            Self::ExplicitStdin => "explicit_stdin",
            Self::Tmux => "tmux",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CommandContext {
    pub mode: InvocationMode,
    pub previous_command: Option<String>,
    pub previous_exit_code: Option<i32>,
    pub output: Option<String>,
    pub output_source: OutputSource,
    pub cwd: PathBuf,
    pub shell: ShellKind,
    pub os: OsFamily,
    pub package_manager: Option<String>,
    pub available_executables: Vec<String>,
}

impl CommandContext {
    pub fn collect(
        mode: InvocationMode,
        previous_command: Option<String>,
        previous_exit_code: Option<i32>,
        output: Option<String>,
        output_source: OutputSource,
        shell: ShellKind,
        cwd: Option<PathBuf>,
    ) -> Result<Self, String> {
        let os = OsFamily::current()?;
        let cwd = match cwd {
            Some(path) => path,
            None => env::current_dir()
                .map_err(|error| format!("cannot determine current directory: {error}"))?,
        };
        let available_executables = discover_executables();
        let package_manager = detect_package_manager(&available_executables);
        Ok(Self {
            mode,
            previous_command,
            previous_exit_code,
            output,
            output_source,
            cwd,
            shell,
            os,
            package_manager,
            available_executables,
        })
    }

    pub fn redacted_cwd(&self) -> String {
        redact_home(&self.cwd)
    }
}

fn discover_executables() -> Vec<String> {
    let mut commands = BTreeSet::new();
    for builtin in [
        "cd", "command", "echo", "export", "false", "printf", "pwd", "set", "test", "true", "unset",
    ] {
        commands.insert(builtin.to_owned());
    }

    let Some(path) = env::var_os("PATH") else {
        return commands.into_iter().collect();
    };

    for directory in env::split_paths(&path).take(128) {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten().take(4096) {
            if commands.len() >= 8192 {
                break;
            }
            let path = entry.path();
            if !is_executable_file(&path) {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                if !name.is_empty() && !name.contains('\n') && !name.contains('\r') {
                    commands.insert(name.to_owned());
                }
            }
        }
    }
    commands.into_iter().collect()
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.is_file()
        && fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn detect_package_manager(commands: &[String]) -> Option<String> {
    for candidate in ["brew", "apt", "apt-get", "dnf", "yum", "pacman", "apk"] {
        if commands
            .binary_search_by(|command| command.as_str().cmp(candidate))
            .is_ok()
        {
            return Some(candidate.to_owned());
        }
    }
    None
}

pub fn redact_home(path: &Path) -> String {
    let rendered = path.to_string_lossy();
    let Some(home) = env::var_os("HOME") else {
        return rendered.into_owned();
    };
    let home = PathBuf::from(home);
    if let Ok(relative) = path.strip_prefix(&home) {
        if relative.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", relative.to_string_lossy())
        }
    } else {
        rendered.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_names_are_strict() {
        assert_eq!(ShellKind::parse("bash"), Ok(ShellKind::Bash));
        assert!(ShellKind::parse("powershell").is_err());
    }

    #[test]
    fn output_source_has_stable_wire_names() {
        assert_eq!(OutputSource::ExplicitStdin.as_str(), "explicit_stdin");
        assert_eq!(OutputSource::Unavailable.as_str(), "unavailable");
    }
}
