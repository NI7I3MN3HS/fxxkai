use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_PROBE_DEADLINE: Duration = Duration::from_millis(500);
pub const DEFAULT_MAX_PROBE_OUTPUT_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProbeEnvironment {
    values: BTreeMap<OsString, OsString>,
}

impl ProbeEnvironment {
    pub fn capability() -> Self {
        let mut values = BTreeMap::new();
        for key in ["PATH", "HOME"] {
            if let Some(value) = std::env::var_os(key) {
                values.insert(OsString::from(key), value);
            }
        }
        for (key, value) in [
            ("LC_ALL", "C"),
            ("LANG", "C"),
            ("TERM", "dumb"),
            ("NO_COLOR", "1"),
            ("PAGER", "cat"),
            ("GIT_PAGER", "cat"),
            ("MANPAGER", "cat"),
        ] {
            values.insert(OsString::from(key), OsString::from(value));
        }
        Self { values }
    }

    pub fn from_values(values: BTreeMap<OsString, OsString>) -> Self {
        let values = values
            .into_iter()
            .filter(|(key, _)| !is_forbidden_environment_key(key))
            .collect();
        Self { values }
    }

    fn apply(&self, command: &mut Command) {
        command.env_clear();
        command.envs(&self.values);
    }
}

fn is_forbidden_environment_key(key: &OsString) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    key.starts_with("FXXKAI_")
        || key.contains("API_KEY")
        || key.contains("TOKEN")
        || key.contains("SECRET")
        || key.contains("PASSWORD")
        || key == "AUTHORIZATION"
}

#[derive(Clone, Debug)]
pub struct ProbeRequest {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub environment: ProbeEnvironment,
    pub deadline: Duration,
    pub max_output_bytes: usize,
}

impl ProbeRequest {
    pub fn capability(
        program: PathBuf,
        args: impl IntoIterator<Item = impl Into<OsString>>,
        cwd: PathBuf,
    ) -> Self {
        Self {
            program,
            args: args.into_iter().map(Into::into).collect(),
            cwd,
            environment: ProbeEnvironment::capability(),
            deadline: DEFAULT_PROBE_DEADLINE,
            max_output_bytes: DEFAULT_MAX_PROBE_OUTPUT_BYTES,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
}

impl BoundedOutput {
    pub fn combined_len(&self) -> usize {
        self.stdout.len() + self.stderr.len()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProbeResult {
    Success(BoundedOutput),
    Unsupported(BoundedOutput),
    TimedOut,
    OutputLimitExceeded,
    SpawnFailed,
}

pub trait ProbeRunner {
    fn run(&self, request: &ProbeRequest) -> ProbeResult;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemProbeRunner;

impl ProbeRunner for SystemProbeRunner {
    fn run(&self, request: &ProbeRequest) -> ProbeResult {
        if request.deadline.is_zero() || request.max_output_bytes == 0 || !request.cwd.is_absolute()
        {
            return ProbeResult::SpawnFailed;
        }
        let mut command = Command::new(&request.program);
        command
            .args(&request.args)
            .current_dir(&request.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_process_group(&mut command);
        request.environment.apply(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => return ProbeResult::SpawnFailed,
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = terminate_child(&mut child);
                return ProbeResult::SpawnFailed;
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                let _ = terminate_child(&mut child);
                return ProbeResult::SpawnFailed;
            }
        };
        let used = Arc::new(AtomicUsize::new(0));
        let overflowed = Arc::new(AtomicBool::new(false));
        let stdout_thread = spawn_drain(
            stdout,
            Arc::clone(&used),
            Arc::clone(&overflowed),
            request.max_output_bytes,
        );
        let stderr_thread = spawn_drain(
            stderr,
            Arc::clone(&used),
            Arc::clone(&overflowed),
            request.max_output_bytes,
        );
        let started = Instant::now();
        let (status, forced_result) = loop {
            if overflowed.load(Ordering::Acquire) {
                break (
                    terminate_child(&mut child),
                    Some(ProbeResult::OutputLimitExceeded),
                );
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    terminate_descendants(&child);
                    break (Some(status), None);
                }
                Ok(None) if started.elapsed() < request.deadline => {
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(None) => {
                    break (terminate_child(&mut child), Some(ProbeResult::TimedOut));
                }
                Err(_) => {
                    break (terminate_child(&mut child), Some(ProbeResult::SpawnFailed));
                }
            }
        };
        let stdout = stdout_thread.join().unwrap_or_default();
        let stderr = stderr_thread.join().unwrap_or_default();
        if let Some(result) = forced_result {
            return result;
        }
        if overflowed.load(Ordering::Acquire) {
            return ProbeResult::OutputLimitExceeded;
        }
        let Some(status) = status else {
            return ProbeResult::SpawnFailed;
        };
        let output = BoundedOutput {
            stdout,
            stderr,
            exit_code: status.code(),
        };
        if status.success() {
            ProbeResult::Success(output)
        } else {
            ProbeResult::Unsupported(output)
        }
    }
}

#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    command.process_group(0);
}

#[cfg(not(unix))]
fn configure_process_group(_command: &mut Command) {}

fn terminate_child(child: &mut Child) -> Option<std::process::ExitStatus> {
    terminate_descendants(child);
    let _ = child.kill();
    child.wait().ok()
}

#[cfg(unix)]
fn terminate_descendants(child: &Child) {
    const SIGKILL: i32 = 9;

    unsafe extern "C" {
        #[link_name = "kill"]
        fn kill_process(process: i32, signal: i32) -> i32;
    }

    let Ok(process_group) = i32::try_from(child.id()) else {
        return;
    };
    // SAFETY: every probe child is placed in a fresh process group whose ID is
    // the child's positive PID. A negative ID targets only that probe group.
    let _ = unsafe { kill_process(-process_group, SIGKILL) };
}

#[cfg(not(unix))]
fn terminate_descendants(_child: &Child) {}

fn spawn_drain<R>(
    mut reader: R,
    used: Arc<AtomicUsize>,
    overflowed: Arc<AtomicBool>,
    maximum: usize,
) -> thread::JoinHandle<Vec<u8>>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut output = Vec::new();
        let mut buffer = [0_u8; 8 * 1024];
        loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(_) => break,
            };
            let previous = used.fetch_add(count, Ordering::AcqRel);
            if previous >= maximum {
                overflowed.store(true, Ordering::Release);
                continue;
            }
            let retained = count.min(maximum - previous);
            output.extend_from_slice(&buffer[..retained]);
            if retained != count {
                overflowed.store(true, Ordering::Release);
            }
        }
        output
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn shell_request(script: &str) -> ProbeRequest {
        let mut request = ProbeRequest::capability(
            PathBuf::from("/bin/sh"),
            [OsString::from("-c"), OsString::from(script)],
            std::env::current_dir().unwrap(),
        );
        request.deadline = Duration::from_millis(150);
        request
    }

    #[cfg(unix)]
    #[test]
    fn captures_success_nonzero_and_invalid_utf8_without_decoding() {
        let runner = SystemProbeRunner;
        let success = runner.run(&shell_request("printf ok; printf err >&2"));
        let ProbeResult::Success(output) = success else {
            panic!("expected successful probe");
        };
        assert_eq!(output.stdout, b"ok");
        assert_eq!(output.stderr, b"err");

        assert!(matches!(
            runner.run(&shell_request("exit 23")),
            ProbeResult::Unsupported(BoundedOutput {
                exit_code: Some(23),
                ..
            })
        ));
        let ProbeResult::Success(output) = runner.run(&shell_request("printf '\\377'")) else {
            panic!("expected raw invalid UTF-8");
        };
        assert!(std::str::from_utf8(&output.stdout).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn enforces_deadline_and_combined_output_limit() {
        let runner = SystemProbeRunner;
        let mut timeout = shell_request("sleep 2");
        timeout.deadline = Duration::from_millis(20);
        assert_eq!(runner.run(&timeout), ProbeResult::TimedOut);

        let mut oversized =
            shell_request("while :; do printf 1234567890; printf abcdefghij >&2; done");
        oversized.max_output_bytes = 512;
        assert_eq!(runner.run(&oversized), ProbeResult::OutputLimitExceeded);
    }

    #[cfg(unix)]
    #[test]
    fn descendant_processes_cannot_hold_probe_pipes_past_the_deadline() {
        let runner = SystemProbeRunner;
        let started = Instant::now();
        assert!(matches!(
            runner.run(&shell_request("sleep 2 & exit 0")),
            ProbeResult::Success(_)
        ));
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "probe pipes remained open for {:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn null_stdin_and_secret_environment_filter_are_enforced() {
        let runner = SystemProbeRunner;
        assert!(matches!(
            runner.run(&shell_request(
                "if read value; then exit 1; else exit 0; fi"
            )),
            ProbeResult::Success(_)
        ));

        let environment = ProbeEnvironment::from_values(BTreeMap::from([
            (OsString::from("SAFE"), OsString::from("visible")),
            (
                OsString::from("FXXKAI_API_KEY"),
                OsString::from("must-not-leak"),
            ),
        ]));
        let mut request = shell_request("test \"$SAFE\" = visible && test -z \"$FXXKAI_API_KEY\"");
        request.environment = environment;
        assert!(matches!(runner.run(&request), ProbeResult::Success(_)));
    }

    #[test]
    fn spawn_failure_is_an_explicit_non_panicking_result() {
        let request = ProbeRequest::capability(
            PathBuf::from("/definitely/not/a/fxxkai-fixture"),
            std::iter::empty::<OsString>(),
            std::env::current_dir().unwrap(),
        );
        assert_eq!(SystemProbeRunner.run(&request), ProbeResult::SpawnFailed);
    }
}
