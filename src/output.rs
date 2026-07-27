use crate::config::Config;
use crate::context::OutputSource;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct OutputRequest {
    pub file: Option<PathBuf>,
    pub stdin: bool,
}

#[derive(Clone, Debug)]
pub struct AcquiredOutput {
    pub value: Option<String>,
    pub source: OutputSource,
    pub warnings: Vec<String>,
}

impl AcquiredOutput {
    fn unavailable(warnings: Vec<String>) -> Self {
        Self {
            value: None,
            source: OutputSource::Unavailable,
            warnings,
        }
    }
}

pub fn acquire(request: &OutputRequest, config: &Config) -> AcquiredOutput {
    let mut warnings = Vec::new();
    if let Some(path) = &request.file {
        match read_bounded_file(path, config.max_output_bytes) {
            Ok(bytes) => {
                return AcquiredOutput {
                    value: nonempty(bound_output(
                        &bytes,
                        config.max_output_bytes,
                        config.max_output_lines,
                    )),
                    source: OutputSource::ExplicitFile,
                    warnings,
                }
            }
            Err(error) => warnings.push(format!(
                "could not read explicit output file {} ({error}); continuing without it",
                path.display()
            )),
        }
    } else if request.stdin {
        let mut bytes = Vec::new();
        match io::stdin()
            .take(config.max_output_bytes.saturating_add(1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => {
                return AcquiredOutput {
                    value: nonempty(bound_output(
                        &bytes,
                        config.max_output_bytes,
                        config.max_output_lines,
                    )),
                    source: OutputSource::ExplicitStdin,
                    warnings,
                }
            }
            Err(error) => warnings.push(format!(
                "could not read explicit output from stdin ({error}); continuing without it"
            )),
        }
    }

    if config.tmux_capture && env::var_os("TMUX").is_some() {
        match capture_tmux(config.max_output_bytes, config.max_output_lines) {
            Ok(output) => {
                return AcquiredOutput {
                    value: nonempty(output),
                    source: OutputSource::Tmux,
                    warnings,
                }
            }
            Err(error) => warnings.push(format!(
                "optional tmux output capture is unavailable ({error}); continuing without output"
            )),
        }
    }

    AcquiredOutput::unavailable(warnings)
}

fn read_bounded_file(path: &Path, maximum_bytes: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(maximum_bytes.min(64 * 1024));
    File::open(path)?
        .take(maximum_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn capture_tmux(maximum_bytes: usize, maximum_lines: usize) -> Result<String, String> {
    let start = format!("-{}", maximum_lines.min(i32::MAX as usize));
    let output = Command::new("tmux")
        .args(["capture-pane", "-p", "-S", &start])
        .output()
        .map_err(|error| format!("cannot start tmux: {error}"))?;
    if !output.status.success() {
        return Err("tmux capture-pane returned a non-zero status".to_owned());
    }
    Ok(bound_output(&output.stdout, maximum_bytes, maximum_lines))
}

pub fn bound_output(bytes: &[u8], maximum_bytes: usize, maximum_lines: usize) -> String {
    let start = bytes.len().saturating_sub(maximum_bytes);
    let rendered = String::from_utf8_lossy(&bytes[start..]);
    let lines: Vec<&str> = rendered.lines().collect();
    let line_start = lines.len().saturating_sub(maximum_lines);
    lines[line_start..].join("\n")
}

fn nonempty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

pub fn command_on_path(command: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|directory| is_executable(&directory.join(command)))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_by_tail_bytes_and_lines() {
        let output = bound_output(b"one\ntwo\nthree\nfour\n", 1024, 2);
        assert_eq!(output, "three\nfour");
        let output = bound_output(b"0123456789", 4, 10);
        assert_eq!(output, "6789");
    }

    #[test]
    fn unavailable_output_has_no_replay_contract() {
        let config = Config::defaults(PathBuf::from("/tmp/not-used"));
        let acquired = acquire(&OutputRequest::default(), &config);
        assert_eq!(acquired.source, OutputSource::Unavailable);
        assert!(acquired.value.is_none());
    }
}
