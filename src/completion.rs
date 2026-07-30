use crate::context::ShellKind;
use crate::probe::{ProbeRequest, ProbeResult, ProbeRunner};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FISH_COMPLETION_SOURCE: &str = r#"complete -C "$argv[1]""#;
const COMPLETION_DEADLINE: Duration = Duration::from_millis(300);
const MAX_COMPLETION_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_COMPLETION_CANDIDATES: usize = 256;
const MAX_COMPLETION_VALUE_BYTES: usize = 512;
const MAX_COMPLETION_DESCRIPTION_BYTES: usize = 1_024;

#[derive(Clone, Debug)]
pub struct CompletionRequest {
    pub shell: ShellKind,
    pub command_line: String,
    pub cwd: PathBuf,
    pub enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionCandidate {
    pub value: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompletionResult {
    Candidates(Vec<CompletionCandidate>),
    Disabled,
    Unavailable,
    TimedOut,
    Oversized,
    Malformed,
    Failed,
}

pub trait ContextualCompletionProvider {
    fn complete(&self, request: &CompletionRequest) -> CompletionResult;
}

pub struct FishCompletionProvider<'a, R> {
    runner: &'a R,
    fish_program: Option<PathBuf>,
}

impl<'a, R> FishCompletionProvider<'a, R>
where
    R: ProbeRunner,
{
    pub fn new(runner: &'a R, fish_program: Option<PathBuf>) -> Self {
        Self {
            runner,
            fish_program,
        }
    }

    pub fn detect(runner: &'a R) -> Self {
        Self::new(runner, find_program("fish"))
    }
}

impl<R> ContextualCompletionProvider for FishCompletionProvider<'_, R>
where
    R: ProbeRunner,
{
    fn complete(&self, request: &CompletionRequest) -> CompletionResult {
        if !request.enabled {
            return CompletionResult::Disabled;
        }
        if request.shell != ShellKind::Fish {
            return CompletionResult::Unavailable;
        }
        if request.command_line.is_empty()
            || request.command_line.len() > crate::candidate::MAX_COMMAND_BYTES
            || request.command_line.chars().any(char::is_control)
            || !request.cwd.is_absolute()
        {
            return CompletionResult::Malformed;
        }
        let Some(program) = &self.fish_program else {
            return CompletionResult::Unavailable;
        };
        let mut probe = ProbeRequest::capability(
            program.clone(),
            [
                OsString::from("-c"),
                OsString::from(FISH_COMPLETION_SOURCE),
                OsString::from("--"),
                OsString::from(&request.command_line),
            ],
            request.cwd.clone(),
        );
        probe.deadline = COMPLETION_DEADLINE;
        probe.max_output_bytes = MAX_COMPLETION_OUTPUT_BYTES;
        match self.runner.run(&probe) {
            ProbeResult::Success(output) => parse_completion_output(&output.stdout),
            ProbeResult::Unsupported(_) | ProbeResult::SpawnFailed => CompletionResult::Failed,
            ProbeResult::TimedOut => CompletionResult::TimedOut,
            ProbeResult::OutputLimitExceeded => CompletionResult::Oversized,
        }
    }
}

fn parse_completion_output(output: &[u8]) -> CompletionResult {
    let Ok(text) = std::str::from_utf8(output) else {
        return CompletionResult::Malformed;
    };
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if candidates.len() >= MAX_COMPLETION_CANDIDATES {
            return CompletionResult::Oversized;
        }
        let (raw_value, raw_description) = line
            .split_once('\t')
            .map_or((line, None), |(value, description)| {
                (value, Some(description))
            });
        let Some(value) = decode_fish_field(raw_value, MAX_COMPLETION_VALUE_BYTES) else {
            return CompletionResult::Malformed;
        };
        if value.is_empty() {
            return CompletionResult::Malformed;
        }
        let description = match raw_description {
            Some(description) => {
                let Some(description) =
                    decode_fish_field(description, MAX_COMPLETION_DESCRIPTION_BYTES)
                else {
                    return CompletionResult::Malformed;
                };
                (!description.is_empty()).then_some(description)
            }
            None => None,
        };
        if seen.insert(value.clone()) {
            candidates.push(CompletionCandidate { value, description });
        }
    }
    CompletionResult::Candidates(candidates)
}

fn decode_fish_field(value: &str, maximum: usize) -> Option<String> {
    if value.len() > maximum || value.chars().any(char::is_control) {
        return None;
    }
    let mut output = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        let escaped = characters.next()?;
        match escaped {
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            'x' => output.push(decode_hex(&mut characters, 2)?),
            'u' => output.push(decode_hex(&mut characters, 4)?),
            'U' => output.push(decode_hex(&mut characters, 8)?),
            other => output.push(other),
        }
    }
    if output.len() > maximum || output.chars().any(char::is_control) {
        None
    } else {
        Some(output)
    }
}

fn decode_hex(characters: &mut impl Iterator<Item = char>, digits: usize) -> Option<char> {
    let mut value = 0_u32;
    for _ in 0..digits {
        value = value
            .checked_mul(16)?
            .checked_add(characters.next()?.to_digit(16)?)?;
    }
    char::from_u32(value)
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .take(128)
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable_file(candidate))
        .and_then(|candidate| std::fs::canonicalize(candidate).ok())
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{BoundedOutput, ProbeResult};
    use std::cell::RefCell;
    use std::ffi::OsStr;

    struct FakeRunner {
        result: ProbeResult,
        requests: RefCell<Vec<ProbeRequest>>,
    }

    impl ProbeRunner for FakeRunner {
        fn run(&self, request: &ProbeRequest) -> ProbeResult {
            self.requests.borrow_mut().push(request.clone());
            self.result.clone()
        }
    }

    fn request(enabled: bool) -> CompletionRequest {
        CompletionRequest {
            shell: ShellKind::Fish,
            command_line: "fixture bui".to_owned(),
            cwd: std::env::current_dir().unwrap(),
            enabled,
        }
    }

    #[test]
    fn fish_source_is_fixed_and_failed_command_is_only_an_argv_value() {
        let malicious = "fixture '\"; echo injected; #";
        let runner = FakeRunner {
            result: ProbeResult::Success(BoundedOutput {
                stdout: b"build\tBuild project\n".to_vec(),
                stderr: Vec::new(),
                exit_code: Some(0),
            }),
            requests: RefCell::new(Vec::new()),
        };
        let provider = FishCompletionProvider::new(&runner, Some(PathBuf::from("/usr/bin/fish")));
        let mut request = request(true);
        request.command_line = malicious.to_owned();
        assert!(matches!(
            provider.complete(&request),
            CompletionResult::Candidates(_)
        ));
        let requests = runner.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].args[1], OsStr::new(FISH_COMPLETION_SOURCE));
        assert_eq!(requests[0].args[3], OsStr::new(malicious));
        assert!(!requests[0].args[1].to_string_lossy().contains("injected"));
    }

    #[test]
    fn parses_values_descriptions_spaces_quotes_and_leading_dashes_stably() {
        let result = parse_completion_output(
            b"build\tBuild project\nspace value\tWith spaces\n'quoted'\n--force\tForce\nbuild\tDuplicate\n",
        );
        assert_eq!(
            result,
            CompletionResult::Candidates(vec![
                CompletionCandidate {
                    value: "build".to_owned(),
                    description: Some("Build project".to_owned()),
                },
                CompletionCandidate {
                    value: "space value".to_owned(),
                    description: Some("With spaces".to_owned()),
                },
                CompletionCandidate {
                    value: "'quoted'".to_owned(),
                    description: None,
                },
                CompletionCandidate {
                    value: "--force".to_owned(),
                    description: Some("Force".to_owned()),
                },
            ])
        );
    }

    #[test]
    fn disabled_missing_wrong_shell_and_provider_failures_are_explicit() {
        let runner = FakeRunner {
            result: ProbeResult::TimedOut,
            requests: RefCell::new(Vec::new()),
        };
        let provider = FishCompletionProvider::new(&runner, Some(PathBuf::from("/usr/bin/fish")));
        assert_eq!(
            provider.complete(&request(false)),
            CompletionResult::Disabled
        );
        let mut wrong_shell = request(true);
        wrong_shell.shell = ShellKind::Bash;
        assert_eq!(
            provider.complete(&wrong_shell),
            CompletionResult::Unavailable
        );
        assert_eq!(
            provider.complete(&request(true)),
            CompletionResult::TimedOut
        );

        let missing = FishCompletionProvider::new(&runner, None);
        assert_eq!(
            missing.complete(&request(true)),
            CompletionResult::Unavailable
        );

        let nonzero = FakeRunner {
            result: ProbeResult::Unsupported(BoundedOutput {
                stdout: Vec::new(),
                stderr: b"completion failed".to_vec(),
                exit_code: Some(2),
            }),
            requests: RefCell::new(Vec::new()),
        };
        assert_eq!(
            FishCompletionProvider::new(&nonzero, Some(PathBuf::from("/usr/bin/fish")))
                .complete(&request(true)),
            CompletionResult::Failed
        );

        let oversized = FakeRunner {
            result: ProbeResult::OutputLimitExceeded,
            requests: RefCell::new(Vec::new()),
        };
        assert_eq!(
            FishCompletionProvider::new(&oversized, Some(PathBuf::from("/usr/bin/fish")))
                .complete(&request(true)),
            CompletionResult::Oversized
        );
    }

    #[test]
    fn malformed_non_utf8_controls_and_excess_candidates_fail_closed() {
        assert_eq!(
            parse_completion_output(&[0xff]),
            CompletionResult::Malformed
        );
        assert_eq!(
            parse_completion_output(b"value\\nspoofed\n"),
            CompletionResult::Malformed
        );
        let oversized = (0..=MAX_COMPLETION_CANDIDATES)
            .map(|index| format!("candidate-{index}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            parse_completion_output(oversized.as_bytes()),
            CompletionResult::Oversized
        );
    }
}
