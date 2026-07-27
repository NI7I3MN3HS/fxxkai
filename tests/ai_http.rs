use fxxkai::ai::{AiError, AiProvider, OpenAiCompatibleProvider};
use fxxkai::config::{Config, SecretString, StructuredOutputMode};
use fxxkai::context::{CommandContext, InvocationMode, OsFamily, OutputSource, ShellKind};
use fxxkai::i18n::Language;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

fn context() -> CommandContext {
    CommandContext {
        mode: InvocationMode::Generate {
            intent: "list all files".to_owned(),
        },
        previous_command: None,
        previous_exit_code: None,
        output: None,
        output_source: OutputSource::Unavailable,
        cwd: PathBuf::from("/tmp"),
        shell: ShellKind::Bash,
        os: OsFamily::Linux,
        package_manager: None,
        available_executables: vec!["ls".to_owned()],
    }
}

fn config(base_url: String) -> Config {
    let mut config = Config::defaults(PathBuf::from("/tmp/not-read"));
    config.base_url = base_url;
    config.api_key = Some(SecretString::new("test-only-api-key".to_owned()).unwrap());
    config.timeout_seconds = 2;
    config
}

fn model_success() -> String {
    let content =
        r#"{"status":"ok","candidates":[{"command":"ls -la","explanation":"Lists all entries."}]}"#;
    format!(
        "{{\"choices\":[{{\"finish_reason\":\"stop\",\"message\":{{\"content\":{},\"refusal\":null}}}}]}}",
        fxxkai::json::quote(content)
    )
}

fn model_success_chinese() -> String {
    let content =
        r#"{"status":"ok","candidates":[{"command":"ls -la","explanation":"列出所有条目。"}]}"#;
    format!(
        "{{\"choices\":[{{\"finish_reason\":\"stop\",\"message\":{{\"content\":{},\"refusal\":null}}}}]}}",
        fxxkai::json::quote(content)
    )
}

fn response(status: u16, reason: &str, body: &str, extra_headers: &str) -> String {
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
        body.len()
    )
}

fn spawn_server(
    responses: Vec<String>,
    delay: Option<Duration>,
) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            requests.push(read_request(&mut stream));
            if let Some(delay) = delay {
                thread::sleep(delay);
            }
            let _ = stream.write_all(response.as_bytes());
        }
        requests
    });
    (format!("http://{address}/v1"), handle)
}

fn read_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    let mut expected = None;
    loop {
        let read = stream.read(&mut buffer).unwrap_or(0);
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if expected.is_none() {
            if let Some(header_end) = find_bytes(&bytes, b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                expected = Some(header_end + 4 + content_length);
            }
        }
        if expected.map(|size| bytes.len() >= size).unwrap_or(false) {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[test]
fn structured_request_succeeds_against_a_mock_compatible_server() {
    let body = model_success();
    let (base_url, server) = spawn_server(vec![response(200, "OK", &body, "")], None);
    let provider = OpenAiCompatibleProvider::new(config(base_url));
    let candidates = provider.candidates(&context()).unwrap();
    assert_eq!(candidates[0].command, "ls -la");
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("\"json_schema\""));
    assert!(requests[0].contains("Authorization: Bearer test-only-api-key"));
}

#[test]
fn auto_mode_retries_once_without_schema_only_for_capability_rejection() {
    let rejection = r#"{"error":{"message":"response_format json_schema is unsupported"}}"#;
    let success = model_success();
    let (base_url, server) = spawn_server(
        vec![
            response(400, "Bad Request", rejection, ""),
            response(200, "OK", &success, ""),
        ],
        None,
    );
    let mut config = config(base_url);
    config.structured_output = StructuredOutputMode::Auto;
    let candidates = OpenAiCompatibleProvider::new(config)
        .candidates(&context())
        .unwrap();
    assert_eq!(candidates[0].command, "ls -la");
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("\"json_schema\""));
    assert!(!requests[1].contains("\"response_format\""));
}

#[test]
fn redirect_is_not_followed_and_credentials_are_not_forwarded() {
    let (base_url, server) = spawn_server(
        vec![response(
            302,
            "Found",
            "",
            "Location: http://127.0.0.1:9/credential-target\r\n",
        )],
        None,
    );
    let result = OpenAiCompatibleProvider::new(config(base_url)).candidates(&context());
    assert!(matches!(result, Err(AiError::Http(302))));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn timeout_is_reported_without_replaying_the_request() {
    let body = model_success();
    let (base_url, server) = spawn_server(
        vec![response(200, "OK", &body, "")],
        Some(Duration::from_millis(1_250)),
    );
    let mut config = config(base_url);
    config.timeout_seconds = 1;
    let result = OpenAiCompatibleProvider::new(config).candidates(&context());
    assert!(matches!(result, Err(AiError::Transport(_))));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn chinese_request_and_response_keep_command_source_unchanged() {
    let body = model_success_chinese();
    let (base_url, server) = spawn_server(vec![response(200, "OK", &body, "")], None);
    let provider = OpenAiCompatibleProvider::with_language(config(base_url), Language::ZhCn);
    let candidates = provider.candidates(&context()).unwrap();
    assert_eq!(candidates[0].command, "ls -la");
    assert_eq!(candidates[0].explanation, "列出所有条目。");
    let requests = server.join().unwrap();
    assert!(requests[0].contains("Simplified Chinese (zh-CN)"));
    assert!(requests[0].contains("never translate or localize any command"));
}
