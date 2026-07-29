use crate::candidate::{
    deduplicate_and_rank, CandidateSource, CommandCandidate, RiskLevel, MAX_AI_CANDIDATES,
    MAX_EXPLANATION_BYTES,
};
use crate::config::{redact_sensitive, Config, ConfigError, StructuredOutputMode};
use crate::context::{CommandContext, InvocationMode, ShellKind};
use crate::i18n::Language;
use crate::json::{self, JsonValue};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HTTP_RESPONSE_BYTES: usize = 1024 * 1024;
const STATUS_MARKER: &str = "\n__FXXKAI_HTTP_STATUS__:";
const REQUEST_FILE_ATTEMPTS: usize = 64;
static REQUEST_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub trait AiProvider {
    fn name(&self) -> &str;
    fn candidates(&self, context: &CommandContext) -> Result<Vec<CommandCandidate>, AiError>;
}

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    config: Config,
    language: Language,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: Config) -> Self {
        let language = config.language_context.language;
        Self { config, language }
    }

    pub fn with_language(config: Config, language: Language) -> Self {
        Self { config, language }
    }

    fn request(&self, context: &CommandContext, structured: bool) -> Result<HttpResponse, AiError> {
        let key = self.config.require_api_key().map_err(AiError::Config)?;
        let request = build_request(&self.config, context, structured, self.language);
        let endpoint = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        curl_post(
            &endpoint,
            key.expose(),
            request.as_bytes(),
            self.config.timeout_seconds,
        )
    }
}

impl AiProvider for OpenAiCompatibleProvider {
    fn name(&self) -> &str {
        "openai-compatible"
    }

    fn candidates(&self, context: &CommandContext) -> Result<Vec<CommandCandidate>, AiError> {
        if !self.config.ai_enabled {
            return Err(AiError::Disabled);
        }
        let first_uses_schema = self.config.structured_output != StructuredOutputMode::Disabled;
        let mut response = self.request(context, first_uses_schema)?;
        if first_uses_schema
            && response.is_structured_output_rejection()
            && self.config.structured_output == StructuredOutputMode::Auto
        {
            response = self.request(context, false)?;
        }
        if response.status >= 300 {
            if first_uses_schema
                && response.is_structured_output_rejection()
                && self.config.structured_output == StructuredOutputMode::Required
            {
                return Err(AiError::StructuredOutputUnsupported);
            }
            return Err(AiError::Http(response.status));
        }
        decode_chat_response(&response.body, context.shell, self.name())
    }
}

#[derive(Debug)]
pub enum AiError {
    Config(ConfigError),
    Disabled,
    Transport(String),
    Http(u16),
    StructuredOutputUnsupported,
    InvalidResponse(String),
    Refusal,
    Truncated,
    NoCandidates,
}

impl fmt::Display for AiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(formatter, "{error}"),
            Self::Disabled => formatter.write_str(
                "AI is disabled in configuration and no qualified local correction was found; enable it with `fxxkai config set ai_enabled true`",
            ),
            Self::Transport(message) => write!(
                formatter,
                "model request failed: {message}; check connectivity, endpoint, and timeout"
            ),
            Self::Http(status) => write!(
                formatter,
                "model endpoint returned HTTP {status}; check base_url, model, and credentials"
            ),
            Self::StructuredOutputUnsupported => formatter.write_str(
                "the provider rejected required structured output; choose a compatible model/provider or set structured_output = \"auto\"",
            ),
            Self::InvalidResponse(message) => write!(
                formatter,
                "model returned a non-executable response ({message}); no command was authorized"
            ),
            Self::Refusal => formatter.write_str(
                "the model declined to produce a safe command; refine the request or handle it manually",
            ),
            Self::Truncated => formatter.write_str(
                "the model response was truncated; no command was authorized",
            ),
            Self::NoCandidates => formatter.write_str(
                "the model produced no valid command candidates; refine the request",
            ),
        }
    }
}

impl std::error::Error for AiError {}

struct HttpResponse {
    status: u16,
    body: String,
}

impl HttpResponse {
    fn is_structured_output_rejection(&self) -> bool {
        if !matches!(self.status, 400 | 404 | 415 | 422) {
            return false;
        }
        let body = self.body.to_ascii_lowercase();
        (body.contains("response_format")
            || body.contains("json_schema")
            || body.contains("structured output"))
            && (body.contains("unsupported")
                || body.contains("not support")
                || body.contains("unknown")
                || body.contains("invalid"))
    }
}

fn curl_post(
    endpoint: &str,
    api_key: &str,
    request_body: &[u8],
    timeout_seconds: u64,
) -> Result<HttpResponse, AiError> {
    let request_file = TemporaryRequest::create(request_body)?;
    let mut child = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--request",
            "POST",
            "--max-redirs",
            "0",
            "--proto",
            "=https,http",
            "--noproxy",
            "localhost,127.0.0.1,::1",
            "--max-filesize",
            &MAX_HTTP_RESPONSE_BYTES.to_string(),
            "--connect-timeout",
            &timeout_seconds.min(10).to_string(),
            "--max-time",
            &timeout_seconds.to_string(),
            "--config",
            "-",
            "--data-binary",
            &format!("@{}", request_file.path.display()),
            "--write-out",
            &format!("{STATUS_MARKER}%{{http_code}}"),
            endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            AiError::Transport(format!(
                "cannot start curl ({error}); install curl or put it on PATH"
            ))
        })?;

    let curl_config = format!(
        "header = \"Content-Type: application/json\"\nheader = \"Authorization: Bearer {}\"\n",
        escape_curl_config(api_key)
    );
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| AiError::Transport("cannot open curl input".to_owned()))?;
    stdin
        .write_all(curl_config.as_bytes())
        .map_err(|error| AiError::Transport(format!("cannot configure request: {error}")))?;
    drop(stdin);

    let output = child
        .wait_with_output()
        .map_err(|error| AiError::Transport(format!("cannot wait for request: {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let safe = redact_sensitive(&stderr, &[api_key]);
        let message = safe.lines().next().unwrap_or("curl failed").trim();
        return Err(AiError::Transport(if message.is_empty() {
            "curl failed".to_owned()
        } else {
            message.to_owned()
        }));
    }
    if output.stdout.len() > MAX_HTTP_RESPONSE_BYTES + 128 {
        return Err(AiError::InvalidResponse(
            "HTTP response exceeded the size limit".to_owned(),
        ));
    }
    let rendered = String::from_utf8(output.stdout)
        .map_err(|_| AiError::InvalidResponse("HTTP response was not valid UTF-8".to_owned()))?;
    let marker = rendered.rfind(STATUS_MARKER).ok_or_else(|| {
        AiError::InvalidResponse("HTTP client did not report a status".to_owned())
    })?;
    let status_text = &rendered[marker + STATUS_MARKER.len()..];
    let status = status_text.trim().parse::<u16>().map_err(|_| {
        AiError::InvalidResponse("HTTP client reported an invalid status".to_owned())
    })?;
    Ok(HttpResponse {
        status,
        body: rendered[..marker].to_owned(),
    })
}

fn escape_curl_config(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

struct TemporaryRequest {
    path: PathBuf,
}

impl TemporaryRequest {
    fn create(content: &[u8]) -> Result<Self, AiError> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        Self::create_with_nonce(content, nonce)
    }

    fn create_with_nonce(content: &[u8], nonce: u128) -> Result<Self, AiError> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut last_collision = None;
        for _ in 0..REQUEST_FILE_ATTEMPTS {
            let sequence = REQUEST_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "fxxkai-request-{}-{nonce}-{sequence}.json",
                std::process::id()
            ));
            let mut file = match options.open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    last_collision = Some(error);
                    continue;
                }
                Err(error) => {
                    return Err(AiError::Transport(format!(
                        "cannot create request buffer: {error}"
                    )))
                }
            };
            file.write_all(content)
                .and_then(|_| file.sync_all())
                .map_err(|error| {
                    let _ = fs::remove_file(&path);
                    AiError::Transport(format!("cannot write request buffer: {error}"))
                })?;
            return Ok(Self { path });
        }
        Err(AiError::Transport(format!(
            "cannot create request buffer: exhausted {REQUEST_FILE_ATTEMPTS} unique filename attempts ({})",
            last_collision
                .map(|error| error.to_string())
                .unwrap_or_else(|| "temporary filename collision".to_owned())
        )))
    }
}

impl Drop for TemporaryRequest {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn build_request(
    config: &Config,
    context: &CommandContext,
    structured: bool,
    language: Language,
) -> String {
    let key = config
        .api_key
        .as_ref()
        .map(|value| value.expose())
        .unwrap_or_default();
    let user_context = minimized_context_json(context, &[key]);
    let presentation_instruction = match language {
        Language::ZhCn => {
            "Write every explanation and refusal reason in natural Simplified Chinese (zh-CN)."
        }
        Language::En => "Write every explanation and refusal reason in English.",
    };
    let system = if structured {
        format!(
            "You translate a minimized local context into safe shell command candidates. {presentation_instruction} Shell command content is executable source text: never translate or localize any command. Return only data matching the supplied JSON Schema. Never include Markdown, commentary, risk labels, or confirmation advice. If you cannot answer safely, return cannot_safely_answer."
        )
    } else {
        format!(
            "You translate a minimized local context into safe shell command candidates. {presentation_instruction} Shell command content is executable source text: never translate or localize any command. Return exactly one JSON object and no Markdown or prose. The object must be {{\"status\":\"ok\",\"candidates\":[{{\"command\":\"one single-line command\",\"explanation\":\"short explanation\"}}]}} or {{\"status\":\"cannot_safely_answer\",\"candidates\":[],\"reason\":\"short reason\"}}. Never provide risk labels or confirmation advice."
        )
    };
    let response_format = if structured {
        format!(",\"response_format\":{}", response_schema())
    } else {
        String::new()
    };
    format!(
        "{{\"model\":{},\"messages\":[{{\"role\":\"system\",\"content\":{}}},{{\"role\":\"user\",\"content\":{}}}]{} }}",
        json::quote(&config.model),
        json::quote(&system),
        json::quote(&user_context),
        response_format,
    )
}

fn response_schema() -> &'static str {
    r#"{"type":"json_schema","json_schema":{"name":"fxxkai_candidates","strict":true,"schema":{"type":"object","additionalProperties":false,"required":["status","candidates"],"properties":{"status":{"type":"string","enum":["ok","cannot_safely_answer"]},"candidates":{"type":"array","maxItems":5,"items":{"type":"object","additionalProperties":false,"required":["command","explanation"],"properties":{"command":{"type":"string","minLength":1,"maxLength":4096},"explanation":{"type":"string","minLength":1,"maxLength":1024}}}},"reason":{"type":["string","null"],"maxLength":1024}}}}}"#
}

fn minimized_context_json(context: &CommandContext, secrets: &[&str]) -> String {
    let (mode, intent, previous_command) = match &context.mode {
        InvocationMode::FixPrevious => ("fix", None, context.previous_command.as_deref()),
        InvocationMode::Generate { intent } => ("generate", Some(intent.as_str()), None),
    };
    let sanitize = |value: Option<&str>| {
        value
            .map(|text| redact_sensitive(text, secrets))
            .map(|text| json::quote(&text))
            .unwrap_or_else(|| "null".to_owned())
    };
    let output = sanitize(context.output.as_deref());
    let intent = sanitize(intent);
    let previous_command = sanitize(previous_command);
    let exit_code = context
        .previous_exit_code
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_owned());
    let package_manager = context
        .package_manager
        .as_deref()
        .map(json::quote)
        .unwrap_or_else(|| "null".to_owned());
    let relevant = relevant_executables(context)
        .into_iter()
        .map(|value| json::quote(&value))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"mode\":{},\"intent\":{},\"previous_command\":{},\"previous_exit_code\":{},\"shell\":{},\"os\":{},\"cwd\":{},\"package_manager\":{},\"relevant_executables\":[{}],\"error_output\":{},\"output_source\":{}}}",
        json::quote(mode),
        intent,
        previous_command,
        exit_code,
        json::quote(context.shell.as_str()),
        json::quote(context.os.as_str()),
        json::quote(&context.redacted_cwd()),
        package_manager,
        relevant,
        output,
        json::quote(context.output_source.as_str()),
    )
}

fn relevant_executables(context: &CommandContext) -> Vec<String> {
    let Some(previous) = context.previous_command.as_deref() else {
        return context.package_manager.iter().cloned().collect();
    };
    let executable = previous
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(['\'', '"']);
    if executable.is_empty() || executable.contains('/') {
        return Vec::new();
    }
    context
        .available_executables
        .iter()
        .filter(|candidate| edit_distance_bounded(executable, candidate, 2).is_some())
        .take(12)
        .cloned()
        .collect()
}

fn edit_distance_bounded(left: &str, right: &str, maximum: usize) -> Option<usize> {
    if maximum >= 1 && is_single_adjacent_transposition(left, right) {
        return Some(1);
    }
    if left.len().abs_diff(right.len()) > maximum {
        return None;
    }
    let right_chars: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right_chars.len()).collect();
    for (left_index, left_character) in left.chars().enumerate() {
        let mut current = vec![left_index + 1; right_chars.len() + 1];
        let mut row_minimum = current[0];
        for (right_index, right_character) in right_chars.iter().enumerate() {
            let substitution =
                previous[right_index] + usize::from(left_character != *right_character);
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(substitution);
            row_minimum = row_minimum.min(current[right_index + 1]);
        }
        if row_minimum > maximum {
            return None;
        }
        previous = current;
    }
    let distance = previous[right_chars.len()];
    (distance <= maximum).then_some(distance)
}

fn is_single_adjacent_transposition(left: &str, right: &str) -> bool {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    if left.len() != right.len() || left.len() < 2 {
        return false;
    }
    let differences: Vec<usize> = left
        .iter()
        .zip(&right)
        .enumerate()
        .filter_map(|(index, (left, right))| (left != right).then_some(index))
        .collect();
    differences.len() == 2
        && differences[1] == differences[0] + 1
        && left[differences[0]] == right[differences[1]]
        && left[differences[1]] == right[differences[0]]
}

pub fn decode_chat_response(
    body: &str,
    shell: ShellKind,
    provider_name: &str,
) -> Result<Vec<CommandCandidate>, AiError> {
    let root = json::parse(body)
        .map_err(|_| AiError::InvalidResponse("outer response is not valid JSON".to_owned()))?;
    let root_object = expect_object(&root, "outer response")?;
    let choices = array_field(root_object, "choices", "outer response")?;
    if choices.is_empty() {
        return Err(AiError::InvalidResponse(
            "response contains no choices".to_owned(),
        ));
    }
    let choice = expect_object(&choices[0], "choice")?;
    let finish_reason = string_field(choice, "finish_reason", "choice")?;
    if finish_reason != "stop" {
        return Err(AiError::Truncated);
    }
    let message = object_field(choice, "message", "choice")?;
    if let Some(refusal) = message.get("refusal") {
        if !matches!(refusal, JsonValue::Null) {
            return Err(AiError::Refusal);
        }
    }
    let content = string_field(message, "content", "message")?;
    decode_candidate_payload(content, shell, provider_name)
}

fn decode_candidate_payload(
    content: &str,
    shell: ShellKind,
    provider_name: &str,
) -> Result<Vec<CommandCandidate>, AiError> {
    let root = json::parse(content)
        .map_err(|_| AiError::InvalidResponse("candidate payload is not strict JSON".to_owned()))?;
    let payload_object = expect_object(&root, "candidate payload")?;
    reject_unknown_fields(
        payload_object,
        &["status", "candidates", "reason"],
        "candidate payload",
    )?;
    let status = string_field(payload_object, "status", "candidate payload")?;
    let candidate_values = array_field(payload_object, "candidates", "candidate payload")?;
    validate_optional_reason(payload_object.get("reason"))?;
    match status {
        "cannot_safely_answer" => return Err(AiError::Refusal),
        "ok" => {}
        _ => {
            return Err(AiError::InvalidResponse(
                "candidate payload has an unknown status".to_owned(),
            ))
        }
    }
    if candidate_values.is_empty() {
        return Err(AiError::NoCandidates);
    }
    if candidate_values.len() > MAX_AI_CANDIDATES {
        return Err(AiError::InvalidResponse(
            "candidate payload exceeds the candidate limit".to_owned(),
        ));
    }
    let mut candidates = Vec::with_capacity(candidate_values.len());
    for (index, value) in candidate_values.iter().enumerate() {
        let candidate = expect_object(value, "candidate")?;
        reject_unknown_fields(candidate, &["command", "explanation"], "candidate")?;
        let command = string_field(candidate, "command", "candidate")?;
        let explanation = string_field(candidate, "explanation", "candidate")?;
        if !shell_compatible(command, shell) {
            return Err(AiError::InvalidResponse(format!(
                "candidate {} is incompatible with {}",
                index + 1,
                shell.as_str()
            )));
        }
        candidates.push(
            CommandCandidate::new(
                command.to_owned(),
                explanation.to_owned(),
                CandidateSource::Ai(provider_name.to_owned()),
                700,
                -(index as i32),
                0,
                RiskLevel::Normal,
            )
            .map_err(|error| AiError::InvalidResponse(error.to_string()))?,
        );
    }
    Ok(deduplicate_and_rank(candidates))
}

fn validate_optional_reason(reason: Option<&JsonValue>) -> Result<(), AiError> {
    match reason {
        None | Some(JsonValue::Null) => Ok(()),
        Some(JsonValue::String(value))
            if value.len() <= MAX_EXPLANATION_BYTES && !value.chars().any(char::is_control) =>
        {
            Ok(())
        }
        Some(JsonValue::String(_)) => Err(AiError::InvalidResponse(
            "'reason' is too long or contains a forbidden control character".to_owned(),
        )),
        Some(_) => Err(AiError::InvalidResponse(
            "'reason' must be a string or null".to_owned(),
        )),
    }
}

fn shell_compatible(command: &str, shell: ShellKind) -> bool {
    match shell {
        ShellKind::Fish => {
            !command.trim_start().starts_with("export ")
                && !command.contains("function ")
                && !looks_like_posix_assignment(command)
        }
        ShellKind::Bash | ShellKind::Zsh => {
            !command.trim_start().starts_with("set -x ")
                && !(command.contains("function ") && command.trim_end().ends_with(" end"))
        }
    }
}

fn looks_like_posix_assignment(command: &str) -> bool {
    let first = command.split_whitespace().next().unwrap_or_default();
    first
        .split_once('=')
        .map(|(name, _)| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|character| character == '_' || character.is_ascii_alphanumeric())
                && name
                    .chars()
                    .next()
                    .map(|character| character == '_' || character.is_ascii_alphabetic())
                    .unwrap_or(false)
        })
        .unwrap_or(false)
}

fn expect_object<'a>(
    value: &'a JsonValue,
    location: &str,
) -> Result<&'a BTreeMap<String, JsonValue>, AiError> {
    value
        .as_object()
        .ok_or_else(|| AiError::InvalidResponse(format!("{location} must be an object")))
}

fn object_field<'a>(
    values: &'a BTreeMap<String, JsonValue>,
    field: &str,
    location: &str,
) -> Result<&'a BTreeMap<String, JsonValue>, AiError> {
    values
        .get(field)
        .ok_or_else(|| AiError::InvalidResponse(format!("{location} is missing '{field}'")))
        .and_then(|value| expect_object(value, field))
}

fn array_field<'a>(
    object: &'a BTreeMap<String, JsonValue>,
    field: &str,
    location: &str,
) -> Result<&'a [JsonValue], AiError> {
    object
        .get(field)
        .ok_or_else(|| AiError::InvalidResponse(format!("{location} is missing '{field}'")))?
        .as_array()
        .ok_or_else(|| AiError::InvalidResponse(format!("'{field}' must be an array")))
}

fn string_field<'a>(
    object: &'a BTreeMap<String, JsonValue>,
    field: &str,
    location: &str,
) -> Result<&'a str, AiError> {
    object
        .get(field)
        .ok_or_else(|| AiError::InvalidResponse(format!("{location} is missing '{field}'")))?
        .as_str()
        .ok_or_else(|| AiError::InvalidResponse(format!("'{field}' must be a string")))
}

fn reject_unknown_fields(
    object: &BTreeMap<String, JsonValue>,
    allowed: &[&str],
    location: &str,
) -> Result<(), AiError> {
    if let Some(field) = object
        .keys()
        .find(|field| !allowed.contains(&field.as_str()))
    {
        return Err(AiError::InvalidResponse(format!(
            "{location} contains unknown field '{field}'"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, SecretString};
    use crate::context::{CommandContext, OsFamily, OutputSource};
    use std::path::PathBuf;

    fn context(shell: ShellKind) -> CommandContext {
        CommandContext {
            mode: InvocationMode::Generate {
                intent: "list files".to_owned(),
            },
            previous_command: None,
            previous_exit_code: None,
            output: None,
            output_source: OutputSource::Unavailable,
            cwd: PathBuf::from("/tmp/example"),
            shell,
            os: OsFamily::Linux,
            package_manager: Some("apt".to_owned()),
            available_executables: vec!["ls".to_owned()],
        }
    }

    fn outer(payload: &str, finish: &str) -> String {
        format!(
            "{{\"choices\":[{{\"finish_reason\":{},\"message\":{{\"content\":{},\"refusal\":null}}}}]}}",
            json::quote(finish),
            json::quote(payload)
        )
    }

    #[test]
    fn strict_success_decodes_complete_candidate() {
        let payload = r#"{"status":"ok","candidates":[{"command":"ls -la","explanation":"Lists all entries."}]}"#;
        let candidates =
            decode_chat_response(&outer(payload, "stop"), ShellKind::Bash, "fake").unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].command, "ls -la");
        assert!(matches!(candidates[0].source, CandidateSource::Ai(_)));
    }

    #[test]
    fn strict_decoder_accepts_chinese_explanation_without_changing_command() {
        let payload = r#"{"status":"ok","candidates":[{"command":"printf '%s' 文件","explanation":"输出文件二字。"}]}"#;
        let candidates =
            decode_chat_response(&outer(payload, "stop"), ShellKind::Bash, "fake").unwrap();
        assert_eq!(candidates[0].command, "printf '%s' 文件");
        assert_eq!(candidates[0].explanation, "输出文件二字。");
    }

    #[test]
    fn prose_fences_unknown_fields_and_multiline_are_rejected() {
        for payload in [
            "```json\n{}\n```",
            r#"{"status":"ok","candidates":[{"command":"ls","explanation":"x","risk":"low"}]}"#,
            "{\"status\":\"ok\",\"candidates\":[{\"command\":\"echo a\\necho b\",\"explanation\":\"x\"}]}",
            "{\"status\":\"ok\",\"candidates\":[{\"command\":\"echo \\u001b[31mspoof\",\"explanation\":\"x\"}]}",
            "{\"status\":\"ok\",\"candidates\":[{\"command\":\"ls\",\"explanation\":\"\\u001b[2Jspoof\"}]}",
            r#"{"status":"ok","candidates":[{"command":"ls","explanation":"x"}],"reason":42}"#,
        ] {
            assert!(
                decode_chat_response(&outer(payload, "stop"), ShellKind::Bash, "fake").is_err()
            );
        }
    }

    #[test]
    fn refusal_and_truncation_are_non_executable() {
        let refusal = r#"{"status":"cannot_safely_answer","candidates":[],"reason":"unsafe"}"#;
        assert!(matches!(
            decode_chat_response(&outer(refusal, "stop"), ShellKind::Bash, "fake"),
            Err(AiError::Refusal)
        ));
        let success =
            r#"{"status":"ok","candidates":[{"command":"ls","explanation":"Lists files."}]}"#;
        assert!(matches!(
            decode_chat_response(&outer(success, "length"), ShellKind::Bash, "fake"),
            Err(AiError::Truncated)
        ));
    }

    #[test]
    fn fish_rejects_posix_only_assignment() {
        let payload = r#"{"status":"ok","candidates":[{"command":"NAME=value command","explanation":"Sets a variable."}]}"#;
        assert!(decode_chat_response(&outer(payload, "stop"), ShellKind::Fish, "fake").is_err());
    }

    #[test]
    fn request_contains_minimized_context_but_no_key_or_unrelated_environment() {
        let mut config = Config::defaults(PathBuf::from("/tmp/config"));
        config.api_key = Some(SecretString::new("sk-super-secret-value".to_owned()).unwrap());
        let request = build_request(&config, &context(ShellKind::Bash), true, Language::En);
        assert!(!request.contains("sk-super-secret-value"));
        assert!(!request.contains("UNRELATED"));
        assert!(request.contains("list files"));
        assert!(request.contains("json_schema"));
        assert!(request.contains("in English"));
        assert!(request.contains("never translate or localize any command"));
    }

    #[test]
    fn serialized_requests_redact_secrets_from_every_user_context_field() {
        let config = Config::defaults(PathBuf::from("/tmp/config"));
        let mut generate = context(ShellKind::Bash);
        generate.mode = InvocationMode::Generate {
            intent: "deploy with glpat-1234567890".to_owned(),
        };
        generate.output = Some("request used ghp_1234567890abcdef".to_owned());
        let generate_request = build_request(&config, &generate, true, Language::En);

        assert!(!generate_request.contains("glpat-1234567890"));
        assert!(!generate_request.contains("ghp_1234567890abcdef"));

        let mut fix = context(ShellKind::Bash);
        fix.mode = InvocationMode::FixPrevious;
        fix.previous_command =
            Some("curl -H 'X-API-Key: visible-command-secret' example.test".to_owned());
        fix.output = Some("Cookie: session=visible-output-secret".to_owned());
        let fix_request = build_request(&config, &fix, true, Language::En);

        assert!(!fix_request.contains("visible-command-secret"));
        assert!(!fix_request.contains("visible-output-secret"));
        assert!(fix_request.contains("[REDACTED"));
    }

    #[test]
    fn request_uses_selected_explanation_language_without_changing_schema() {
        let config = Config::defaults(PathBuf::from("/tmp/config"));
        let request = build_request(&config, &context(ShellKind::Bash), false, Language::ZhCn);
        assert!(request.contains("Simplified Chinese (zh-CN)"));
        assert!(request.contains("\\\"command\\\""));
        assert!(request.contains("\\\"explanation\\\""));
        assert!(request.contains("never translate or localize any command"));
    }

    #[test]
    fn request_buffers_with_identical_clock_nonces_do_not_collide() {
        let first = TemporaryRequest::create_with_nonce(b"first", 0).unwrap();
        let second = TemporaryRequest::create_with_nonce(b"second", 0).unwrap();

        assert_ne!(first.path, second.path);
        assert_eq!(fs::read(&first.path).unwrap(), b"first");
        assert_eq!(fs::read(&second.path).unwrap(), b"second");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&first.path).unwrap().permissions().mode() & 0o077,
                0
            );
        }

        let first_path = first.path.clone();
        drop(first);
        assert!(!first_path.exists());
    }

    #[test]
    fn structured_rejection_detection_is_narrow() {
        assert!(HttpResponse {
            status: 400,
            body: "response_format json_schema is unsupported".to_owned()
        }
        .is_structured_output_rejection());
        assert!(!HttpResponse {
            status: 500,
            body: "response_format failed".to_owned()
        }
        .is_structured_output_rejection());
    }
}
