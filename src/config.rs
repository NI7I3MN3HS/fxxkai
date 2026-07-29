use crate::i18n::{
    resolve_language, LanguageContext, LanguageError, LanguagePreference, Translator,
};
use crate::json;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CONFIG_VERSION: u32 = 1;
pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_MODEL: &str = "gpt-4.1-mini";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 30;
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 16 * 1024;
pub const DEFAULT_MAX_OUTPUT_LINES: usize = 200;

#[derive(Clone, Eq, PartialEq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: String) -> Result<Self, ConfigError> {
        if value.trim().is_empty() {
            return Err(ConfigError::Invalid("API key must not be empty".to_owned()));
        }
        if value.chars().any(char::is_control) {
            return Err(ConfigError::Invalid(
                "API key contains a forbidden control character".to_owned(),
            ));
        }
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretString([REDACTED])")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructuredOutputMode {
    Auto,
    Required,
    Disabled,
}

impl StructuredOutputMode {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value {
            "auto" => Ok(Self::Auto),
            "required" => Ok(Self::Required),
            "disabled" => Ok(Self::Disabled),
            _ => Err(ConfigError::Invalid(
                "structured_output must be auto, required, or disabled".to_owned(),
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Required => "required",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub version: u32,
    pub api_key: Option<SecretString>,
    pub base_url: String,
    pub model: String,
    pub structured_output: StructuredOutputMode,
    pub timeout_seconds: u64,
    pub ai_enabled: bool,
    pub tmux_capture: bool,
    pub max_output_bytes: usize,
    pub max_output_lines: usize,
    pub language: LanguagePreference,
    pub language_context: LanguageContext,
    pub path: PathBuf,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field("version", &self.version)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("structured_output", &self.structured_output)
            .field("timeout_seconds", &self.timeout_seconds)
            .field("ai_enabled", &self.ai_enabled)
            .field("tmux_capture", &self.tmux_capture)
            .field("max_output_bytes", &self.max_output_bytes)
            .field("max_output_lines", &self.max_output_lines)
            .field("language", &self.language)
            .field("language_context", &self.language_context)
            .field("path", &self.path)
            .finish()
    }
}

impl Config {
    pub fn defaults(path: PathBuf) -> Self {
        Self {
            version: CONFIG_VERSION,
            api_key: None,
            base_url: DEFAULT_BASE_URL.to_owned(),
            model: DEFAULT_MODEL.to_owned(),
            structured_output: StructuredOutputMode::Auto,
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            ai_enabled: true,
            tmux_capture: false,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_output_lines: DEFAULT_MAX_OUTPUT_LINES,
            language: LanguagePreference::Auto,
            language_context: LanguageContext::default(),
            path,
        }
    }

    pub fn load() -> Result<Self, ConfigError> {
        let path = config_path()?;
        let environment = dedicated_environment();
        Self::load_from(&path, &environment)
    }

    pub fn load_file() -> Result<Self, ConfigError> {
        let path = config_path()?;
        Self::load_from(&path, &BTreeMap::new())
    }

    pub fn load_from(
        path: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<Self, ConfigError> {
        if let Some(value) = environment.get("FXXKAI_LANG") {
            LanguagePreference::parse_for("FXXKAI_LANG", value).map_err(ConfigError::Language)?;
        }
        let mut config = Self::defaults(path.to_path_buf());
        if path.exists() {
            let content = fs::read_to_string(path)
                .map_err(|error| ConfigError::Io(path.to_path_buf(), error))?;
            let entries = parse_config_text(&content)?;
            if entries.contains_key("api_key") {
                require_private_permissions(path)?;
            }
            apply_entries(&mut config, &entries)?;
        }
        apply_environment(&mut config, environment)?;
        config.language_context =
            resolve_language(config.language, environment).map_err(ConfigError::Language)?;
        validate_config(&config)?;
        Ok(config)
    }

    pub fn require_api_key(&self) -> Result<&SecretString, ConfigError> {
        self.api_key.as_ref().ok_or_else(|| {
            ConfigError::MissingCredential(
                "AI is required but no API key is configured; set FXXKAI_API_KEY or run `fxxkai config set-key`"
                    .to_owned(),
            )
        })
    }

    pub fn redacted_summary(&self) -> String {
        Translator::for_language(crate::i18n::Language::En).config_summary(self)
    }
}

#[derive(Debug)]
pub enum ConfigError {
    MissingHome,
    Io(PathBuf, io::Error),
    Parse { line: usize, message: String },
    Invalid(String),
    InsecurePermissions(PathBuf, u32),
    MissingCredential(String),
    Language(LanguageError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHome => {
                formatter.write_str("cannot locate configuration: set XDG_CONFIG_HOME or HOME")
            }
            Self::Io(path, error) => {
                write!(
                    formatter,
                    "cannot access config {}: {error}",
                    path.display()
                )
            }
            Self::Parse { line, message } => {
                write!(formatter, "invalid config at line {line}: {message}")
            }
            Self::Invalid(message) | Self::MissingCredential(message) => {
                formatter.write_str(message)
            }
            Self::Language(error) => write!(formatter, "{error}"),
            Self::InsecurePermissions(path, mode) => write!(
                formatter,
                "config {} contains an API key but has permissions {:o}; run `chmod 600 {}`",
                path.display(),
                mode & 0o777,
                path.display()
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

pub fn config_path() -> Result<PathBuf, ConfigError> {
    if let Some(root) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(root).join("fxxkai").join("config.toml"));
    }
    let home = env::var_os("HOME").ok_or(ConfigError::MissingHome)?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("fxxkai")
        .join("config.toml"))
}

pub fn dedicated_environment() -> BTreeMap<String, String> {
    [
        "FXXKAI_API_KEY",
        "FXXKAI_BASE_URL",
        "FXXKAI_MODEL",
        "FXXKAI_STRUCTURED_OUTPUT",
        "FXXKAI_TIMEOUT_SECONDS",
        "FXXKAI_AI_ENABLED",
        "FXXKAI_TMUX_CAPTURE",
        "FXXKAI_LANG",
        "LC_ALL",
        "LC_MESSAGES",
        "LANG",
    ]
    .into_iter()
    .filter_map(|key| {
        let value = if matches!(key, "FXXKAI_LANG" | "LC_ALL" | "LC_MESSAGES" | "LANG") {
            env::var_os(key).map(|value| value.to_string_lossy().into_owned())
        } else {
            env::var(key).ok()
        }?;
        Some((key.to_owned(), value))
    })
    .collect()
}

pub fn load_language_context() -> Result<LanguageContext, ConfigError> {
    let path = config_path()?;
    let environment = dedicated_environment();
    load_language_context_from(&path, &environment)
}

pub fn load_language_context_from(
    path: &Path,
    environment: &BTreeMap<String, String>,
) -> Result<LanguageContext, ConfigError> {
    if let Some(value) = environment.get("FXXKAI_LANG") {
        let preference =
            LanguagePreference::parse_for("FXXKAI_LANG", value).map_err(ConfigError::Language)?;
        return resolve_language(preference, environment).map_err(ConfigError::Language);
    }
    let configured = if path.exists() {
        let content =
            fs::read_to_string(path).map_err(|error| ConfigError::Io(path.to_path_buf(), error))?;
        let entries = parse_config_text(&content)?;
        match entries.get("language") {
            Some(value) => LanguagePreference::parse(value).map_err(ConfigError::Language)?,
            None => LanguagePreference::Auto,
        }
    } else {
        LanguagePreference::Auto
    };
    resolve_language(configured, environment).map_err(ConfigError::Language)
}

fn parse_config_text(content: &str) -> Result<BTreeMap<String, String>, ConfigError> {
    let mut entries = BTreeMap::new();
    for (index, raw_line) in content.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return Err(ConfigError::Parse {
                line: line_number,
                message: "expected `key = value`".to_owned(),
            });
        };
        let key = raw_key.trim();
        if !key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(ConfigError::Parse {
                line: line_number,
                message: "invalid key".to_owned(),
            });
        }
        let value = parse_toml_scalar(raw_value.trim()).map_err(|message| ConfigError::Parse {
            line: line_number,
            message,
        })?;
        if entries.insert(key.to_owned(), value).is_some() {
            return Err(ConfigError::Parse {
                line: line_number,
                message: format!("duplicate key '{key}'"),
            });
        }
    }
    Ok(entries)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut quoted = false;
    let mut escaped = false;
    for (index, character) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..index],
            _ => {}
        }
    }
    line
}

fn parse_toml_scalar(value: &str) -> Result<String, String> {
    if value.starts_with('"') {
        return json::parse(value)
            .map_err(|_| "invalid quoted string".to_owned())?
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| "expected a quoted string".to_owned());
    }
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return Err("invalid scalar value".to_owned());
    }
    Ok(value.to_owned())
}

fn apply_entries(
    config: &mut Config,
    entries: &BTreeMap<String, String>,
) -> Result<(), ConfigError> {
    let known: BTreeSet<&str> = [
        "version",
        "api_key",
        "base_url",
        "model",
        "structured_output",
        "timeout_seconds",
        "ai_enabled",
        "tmux_capture",
        "max_output_bytes",
        "max_output_lines",
        "language",
    ]
    .into_iter()
    .collect();
    if let Some(unknown) = entries.keys().find(|key| !known.contains(key.as_str())) {
        return Err(ConfigError::Invalid(format!(
            "unknown config key '{unknown}'"
        )));
    }
    if let Some(value) = entries.get("version") {
        config.version = value
            .parse()
            .map_err(|_| ConfigError::Invalid("version must be an integer".to_owned()))?;
    }
    if let Some(value) = entries.get("api_key") {
        config.api_key = Some(SecretString::new(value.clone())?);
    }
    if let Some(value) = entries.get("base_url") {
        config.base_url.clone_from(value);
    }
    if let Some(value) = entries.get("model") {
        config.model.clone_from(value);
    }
    if let Some(value) = entries.get("structured_output") {
        config.structured_output = StructuredOutputMode::parse(value)?;
    }
    if let Some(value) = entries.get("timeout_seconds") {
        config.timeout_seconds = parse_u64("timeout_seconds", value)?;
    }
    if let Some(value) = entries.get("ai_enabled") {
        config.ai_enabled = parse_bool("ai_enabled", value)?;
    }
    if let Some(value) = entries.get("tmux_capture") {
        config.tmux_capture = parse_bool("tmux_capture", value)?;
    }
    if let Some(value) = entries.get("max_output_bytes") {
        config.max_output_bytes = parse_usize("max_output_bytes", value)?;
    }
    if let Some(value) = entries.get("max_output_lines") {
        config.max_output_lines = parse_usize("max_output_lines", value)?;
    }
    if let Some(value) = entries.get("language") {
        config.language = LanguagePreference::parse(value).map_err(ConfigError::Language)?;
    }
    Ok(())
}

fn apply_environment(
    config: &mut Config,
    environment: &BTreeMap<String, String>,
) -> Result<(), ConfigError> {
    if let Some(value) = environment.get("FXXKAI_API_KEY") {
        config.api_key = Some(SecretString::new(value.clone())?);
    }
    if let Some(value) = environment.get("FXXKAI_BASE_URL") {
        config.base_url.clone_from(value);
    }
    if let Some(value) = environment.get("FXXKAI_MODEL") {
        config.model.clone_from(value);
    }
    if let Some(value) = environment.get("FXXKAI_STRUCTURED_OUTPUT") {
        config.structured_output = StructuredOutputMode::parse(value)?;
    }
    if let Some(value) = environment.get("FXXKAI_TIMEOUT_SECONDS") {
        config.timeout_seconds = parse_u64("FXXKAI_TIMEOUT_SECONDS", value)?;
    }
    if let Some(value) = environment.get("FXXKAI_AI_ENABLED") {
        config.ai_enabled = parse_bool("FXXKAI_AI_ENABLED", value)?;
    }
    if let Some(value) = environment.get("FXXKAI_TMUX_CAPTURE") {
        config.tmux_capture = parse_bool("FXXKAI_TMUX_CAPTURE", value)?;
    }
    Ok(())
}

fn validate_config(config: &Config) -> Result<(), ConfigError> {
    if config.version != CONFIG_VERSION {
        return Err(ConfigError::Invalid(format!(
            "unsupported config version {}; expected {CONFIG_VERSION}",
            config.version
        )));
    }
    validate_base_url(&config.base_url)?;
    if config.model.trim().is_empty()
        || config.model.len() > 128
        || config.model.chars().any(char::is_control)
    {
        return Err(ConfigError::Invalid(
            "model must be a non-empty single-line value of at most 128 bytes".to_owned(),
        ));
    }
    if !(1..=300).contains(&config.timeout_seconds) {
        return Err(ConfigError::Invalid(
            "timeout_seconds must be between 1 and 300".to_owned(),
        ));
    }
    if !(1024..=1024 * 1024).contains(&config.max_output_bytes) {
        return Err(ConfigError::Invalid(
            "max_output_bytes must be between 1024 and 1048576".to_owned(),
        ));
    }
    if !(10..=5000).contains(&config.max_output_lines) {
        return Err(ConfigError::Invalid(
            "max_output_lines must be between 10 and 5000".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_base_url(value: &str) -> Result<(), ConfigError> {
    if value.contains(['?', '#'])
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(ConfigError::Invalid(
            "base_url must not contain whitespace, control characters, a query, or a fragment"
                .to_owned(),
        ));
    }
    let (scheme, remainder) = value.split_once("://").ok_or_else(|| {
        ConfigError::Invalid("base_url must be an absolute HTTP(S) URL".to_owned())
    })?;
    if !matches!(scheme, "https" | "http") || remainder.is_empty() {
        return Err(ConfigError::Invalid(
            "base_url must use https (or http for a loopback development endpoint)".to_owned(),
        ));
    }
    let authority = remainder.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(ConfigError::Invalid(
            "base_url must contain a host and must not contain credentials".to_owned(),
        ));
    }
    validate_authority(authority)?;
    if scheme == "http" && !is_loopback_authority(authority) {
        return Err(ConfigError::Invalid(
            "unencrypted base_url is allowed only for localhost, 127.0.0.1, or [::1]".to_owned(),
        ));
    }
    Ok(())
}

fn validate_authority(authority: &str) -> Result<(), ConfigError> {
    let (host, port) = if let Some(remainder) = authority.strip_prefix('[') {
        let closing = remainder.find(']').ok_or_else(|| {
            ConfigError::Invalid("base_url contains an invalid bracketed host".to_owned())
        })?;
        let host = &remainder[..closing];
        let suffix = &remainder[closing + 1..];
        let port = if suffix.is_empty() {
            None
        } else {
            Some(suffix.strip_prefix(':').ok_or_else(|| {
                ConfigError::Invalid("base_url contains an invalid authority".to_owned())
            })?)
        };
        if host.is_empty()
            || !host
                .chars()
                .all(|character| character.is_ascii_hexdigit() || matches!(character, ':' | '.'))
        {
            return Err(ConfigError::Invalid(
                "base_url contains an invalid bracketed host".to_owned(),
            ));
        }
        (format!("[{host}]"), port)
    } else {
        if authority.matches(':').count() > 1 {
            return Err(ConfigError::Invalid(
                "IPv6 hosts in base_url must use brackets".to_owned(),
            ));
        }
        let (host, port) = authority
            .split_once(':')
            .map_or((authority, None), |(host, port)| (host, Some(port)));
        if host.is_empty()
            || !host.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '.')
            })
        {
            return Err(ConfigError::Invalid(
                "base_url contains an invalid host".to_owned(),
            ));
        }
        (host.to_owned(), port)
    };
    if host.is_empty() {
        return Err(ConfigError::Invalid(
            "base_url must contain a host".to_owned(),
        ));
    }
    if let Some(port) = port {
        if port.is_empty()
            || !port.chars().all(|character| character.is_ascii_digit())
            || port
                .parse::<u16>()
                .ok()
                .filter(|value| *value != 0)
                .is_none()
        {
            return Err(ConfigError::Invalid(
                "base_url contains an invalid port".to_owned(),
            ));
        }
    }
    Ok(())
}

fn is_loopback_authority(authority: &str) -> bool {
    let host = if authority.starts_with('[') {
        authority
            .split_once(']')
            .map(|(host, _)| format!("{host}]"))
            .unwrap_or_else(|| authority.to_owned())
    } else {
        authority
            .split_once(':')
            .map(|(host, _)| host.to_owned())
            .unwrap_or_else(|| authority.to_owned())
    };
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

fn parse_u64(name: &str, value: &str) -> Result<u64, ConfigError> {
    value
        .parse()
        .map_err(|_| ConfigError::Invalid(format!("{name} must be an integer")))
}

fn parse_usize(name: &str, value: &str) -> Result<usize, ConfigError> {
    value
        .parse()
        .map_err(|_| ConfigError::Invalid(format!("{name} must be an integer")))
}

fn parse_bool(name: &str, value: &str) -> Result<bool, ConfigError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ConfigError::Invalid(format!(
            "{name} must be true or false"
        ))),
    }
}

#[cfg(unix)]
fn require_private_permissions(path: &Path) -> Result<(), ConfigError> {
    use std::os::unix::fs::PermissionsExt;

    let mode = fs::metadata(path)
        .map_err(|error| ConfigError::Io(path.to_path_buf(), error))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        return Err(ConfigError::InsecurePermissions(path.to_path_buf(), mode));
    }
    Ok(())
}

#[cfg(not(unix))]
fn require_private_permissions(_path: &Path) -> Result<(), ConfigError> {
    Ok(())
}

pub fn save(config: &Config) -> Result<(), ConfigError> {
    validate_config(config)?;
    let parent = config.path.parent().ok_or_else(|| {
        ConfigError::Invalid("configuration path has no parent directory".to_owned())
    })?;
    fs::create_dir_all(parent).map_err(|error| ConfigError::Io(parent.to_path_buf(), error))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temporary = config.path.with_file_name(format!(
        "config.toml.fxxkai.tmp.{}-{nonce}",
        std::process::id()
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options
            .open(&temporary)
            .map_err(|error| ConfigError::Io(temporary.clone(), error))?;
        file.write_all(serialize(config).as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|error| ConfigError::Io(temporary.clone(), error))?;
        fs::rename(&temporary, &config.path)
            .map_err(|error| ConfigError::Io(config.path.clone(), error))?;
        set_private_permissions(&config.path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn serialize(config: &Config) -> String {
    let mut output = format!(
        "version = {}\nbase_url = {}\nmodel = {}\nstructured_output = {}\ntimeout_seconds = {}\nai_enabled = {}\ntmux_capture = {}\nmax_output_bytes = {}\nmax_output_lines = {}\nlanguage = {}\n",
        config.version,
        json::quote(&config.base_url),
        json::quote(&config.model),
        json::quote(config.structured_output.as_str()),
        config.timeout_seconds,
        config.ai_enabled,
        config.tmux_capture,
        config.max_output_bytes,
        config.max_output_lines,
        json::quote(config.language.as_str()),
    );
    if let Some(key) = &config.api_key {
        output.push_str("api_key = ");
        output.push_str(&json::quote(key.expose()));
        output.push('\n');
    }
    output
}

#[cfg(unix)]
fn set_private_permissions(path: &Path) -> Result<(), ConfigError> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| ConfigError::Io(path.to_path_buf(), error))
}

#[cfg(not(unix))]
fn set_private_permissions(_path: &Path) -> Result<(), ConfigError> {
    Ok(())
}

pub fn redact_sensitive(input: &str, exact_secrets: &[&str]) -> String {
    let mut output = input.to_owned();
    for secret in exact_secrets {
        if !secret.is_empty() {
            output = output.replace(secret, "[REDACTED]");
        }
    }
    let mut redacted_lines = Vec::new();
    for line in output.lines() {
        if contains_sensitive_line_signal(line) {
            redacted_lines.push("[REDACTED SENSITIVE LINE]".to_owned());
        } else {
            redacted_lines.push(redact_key_like_tokens(line));
        }
    }
    let mut result = redacted_lines.join("\n");
    if output.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn contains_sensitive_line_signal(line: &str) -> bool {
    const CREDENTIAL_HEADERS: &[&str] = &[
        "authorization",
        "proxy-authorization",
        "cookie",
        "set-cookie",
        "x-api-key",
        "api-key",
    ];
    const SECRET_ASSIGNMENTS: &[&str] = &[
        "api_key",
        "apikey",
        "access_token",
        "auth_token",
        "password",
        "passwd",
        "secret",
        "client_secret",
        "private_key",
    ];

    let lower = line.to_ascii_lowercase();
    contains_labeled_separator(&lower, CREDENTIAL_HEADERS, b":")
        || contains_labeled_separator(&lower, SECRET_ASSIGNMENTS, b"=:")
        || contains_credential_url(line)
}

fn contains_labeled_separator(line: &str, labels: &[&str], separators: &[u8]) -> bool {
    labels.iter().any(|label| {
        line.match_indices(label).any(|(start, matched)| {
            let has_left_boundary = start == 0 || {
                let byte = line.as_bytes()[start - 1];
                !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b'-')
            };
            if !has_left_boundary {
                return false;
            }

            line[start + matched.len()..]
                .trim_start_matches(char::is_whitespace)
                .as_bytes()
                .first()
                .is_some_and(|byte| separators.contains(byte))
        })
    })
}

fn contains_credential_url(line: &str) -> bool {
    let mut remainder = line;
    while let Some(scheme_end) = remainder.find("://") {
        let after_scheme = &remainder[scheme_end + 3..];
        let authority_end = after_scheme
            .find(|character: char| {
                character.is_whitespace()
                    || matches!(character, '/' | '?' | '#' | '"' | '\'' | ')' | ']')
            })
            .unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        if let Some(at) = authority.rfind('@') {
            let user_info = &authority[..at];
            if user_info
                .split_once(':')
                .is_some_and(|(user, password)| !user.is_empty() && !password.is_empty())
            {
                return true;
            }
        }
        remainder = &after_scheme[authority_end..];
    }
    false
}

fn redact_key_like_tokens(line: &str) -> String {
    let mut output = String::new();
    let mut token_start = None;
    let mut copied_through = 0;

    for (index, character) in line
        .char_indices()
        .chain(std::iter::once((line.len(), '\0')))
    {
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
            token_start.get_or_insert(index);
            continue;
        }
        if let Some(start) = token_start.take() {
            let candidate = &line[start..index];
            if is_provider_token(candidate) {
                output.push_str(&line[copied_through..start]);
                output.push_str("[REDACTED]");
                copied_through = index;
            }
        }
    }
    output.push_str(&line[copied_through..]);
    output
}

fn is_provider_token(candidate: &str) -> bool {
    let has_prefix = |prefix: &str, minimum_length: usize| {
        candidate.starts_with(prefix)
            && candidate.len() >= minimum_length
            && candidate[prefix.len()..]
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    };

    has_prefix("sk-", 8)
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
            .iter()
            .any(|prefix| has_prefix(prefix, 12))
        || has_prefix("glpat-", 12)
        || ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"]
            .iter()
            .any(|prefix| has_prefix(prefix, 12))
        || ((candidate.starts_with("AKIA") || candidate.starts_with("ASIA"))
            && candidate.len() == 20
            && candidate
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
        || is_jwt_like_token(candidate)
}

fn is_jwt_like_token(candidate: &str) -> bool {
    if !candidate.starts_with("eyJ") || candidate.len() < 24 {
        return false;
    }
    let mut segments = candidate.split('.');
    let valid_segment = |segment: &str| {
        segment.len() >= 4
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    };
    matches!(
        (segments.next(), segments.next(), segments.next(), segments.next()),
        (Some(first), Some(second), Some(third), None)
            if valid_segment(first) && valid_segment(second) && valid_segment(third)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_path(name: &str) -> PathBuf {
        env::temp_dir().join(format!(
            "fxxkai-config-test-{}-{}-{name}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn environment_overrides_file_without_reading_unrelated_variables() {
        let root = temporary_path("precedence");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("config.toml");
        fs::write(
            &path,
            "version = 1\nmodel = \"file-model\"\nbase_url = \"https://example.test/v1\"\n",
        )
        .unwrap();
        let environment = BTreeMap::from([
            ("FXXKAI_MODEL".to_owned(), "environment-model".to_owned()),
            ("UNRELATED_SECRET".to_owned(), "do-not-read".to_owned()),
        ]);
        let config = Config::load_from(&path, &environment).unwrap();
        assert_eq!(config.model, "environment-model");
        assert!(!config.redacted_summary().contains("do-not-read"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn endpoint_policy_allows_only_https_or_loopback_http() {
        assert!(validate_base_url("https://api.example.test/v1").is_ok());
        assert!(validate_base_url("http://127.0.0.1:8080/v1").is_ok());
        assert!(validate_base_url("http://localhost:8080/v1").is_ok());
        assert!(validate_base_url("http://api.example.test/v1").is_err());
        assert!(validate_base_url("https://key@example.test/v1").is_err());
        assert!(validate_base_url("https://:443/v1").is_err());
        assert!(validate_base_url("https://example.test:99999/v1").is_err());
        assert!(validate_base_url("https://example.test /\u{1b}").is_err());
    }

    #[test]
    fn redaction_removes_exact_and_pattern_secrets() {
        let value = redact_sensitive(
            "Authorization: Bearer secret-value\nfailure sk-test-example\nsafe line",
            &["secret-value"],
        );
        assert!(!value.contains("secret-value"));
        assert!(!value.contains("sk-test-example"));
        assert!(value.contains("safe line"));
    }

    #[test]
    fn redaction_replaces_recognized_credential_lines_without_hiding_normal_prose() {
        let input = concat!(
            "token budget and secret sauce are ordinary prose\n",
            "Authorization: Bearer visible-credential\n",
            "pRoXy-AuThOrIzAtIoN: Basic visible-credential\n",
            "Cookie: session=visible-credential\n",
            "export API_KEY = visible-credential\n",
            "client_secret: visible-credential\n",
            "curl https://user:visible-password@example.test/private\n",
            "safe final line\n",
        );

        assert_eq!(
            redact_sensitive(input, &[]),
            concat!(
                "token budget and secret sauce are ordinary prose\n",
                "[REDACTED SENSITIVE LINE]\n",
                "[REDACTED SENSITIVE LINE]\n",
                "[REDACTED SENSITIVE LINE]\n",
                "[REDACTED SENSITIVE LINE]\n",
                "[REDACTED SENSITIVE LINE]\n",
                "[REDACTED SENSITIVE LINE]\n",
                "safe final line\n",
            )
        );
    }

    #[test]
    fn redaction_covers_every_documented_header_and_assignment_label() {
        for header in [
            "Authorization",
            "Proxy-Authorization",
            "Cookie",
            "Set-Cookie",
            "X-API-Key",
            "API-Key",
        ] {
            assert_eq!(
                redact_sensitive(&format!("{header}: visible-credential"), &[]),
                "[REDACTED SENSITIVE LINE]"
            );
        }
        for label in [
            "api_key",
            "apikey",
            "access_token",
            "auth_token",
            "password",
            "passwd",
            "secret",
            "client_secret",
            "private_key",
        ] {
            assert_eq!(
                redact_sensitive(&format!("export {label} = visible-credential"), &[]),
                "[REDACTED SENSITIVE LINE]"
            );
            assert_eq!(
                redact_sensitive(&format!("{label}: visible-credential"), &[]),
                "[REDACTED SENSITIVE LINE]"
            );
        }
    }

    #[test]
    fn redaction_replaces_bounded_provider_tokens_and_preserves_short_examples() {
        let input = concat!(
            "openai=sk-test-example, ",
            "github=ghp_1234567890abcdef; ",
            "gitlab=glpat-1234567890; ",
            "slack=xoxb-1234567890; ",
            "aws=AKIA1234567890ABCDEF; ",
            "jwt=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.signature1234\n",
            "examples sk-test and ghp_demo stay visible\n",
        );

        assert_eq!(
            redact_sensitive(input, &[]),
            concat!(
                "openai=[REDACTED], ",
                "github=[REDACTED]; ",
                "gitlab=[REDACTED]; ",
                "slack=[REDACTED]; ",
                "aws=[REDACTED]; ",
                "jwt=[REDACTED]\n",
                "examples sk-test and ghp_demo stay visible\n",
            )
        );
    }

    #[test]
    fn redaction_covers_documented_provider_prefix_variants() {
        for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
            let token = format!("{prefix}1234567890abcdef");
            assert_eq!(redact_sensitive(&token, &[]), "[REDACTED]");
        }
        for prefix in ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"] {
            let token = format!("{prefix}1234567890");
            assert_eq!(redact_sensitive(&token, &[]), "[REDACTED]");
        }
        for prefix in ["AKIA", "ASIA"] {
            let token = format!("{prefix}1234567890ABCDEF");
            assert_eq!(redact_sensitive(&token, &[]), "[REDACTED]");
        }
    }

    #[test]
    fn redaction_respects_token_delimiters_and_label_boundaries() {
        let delimited = concat!(
            "single='ghp_1234567890abcdef'\n",
            "double=\"xoxb-1234567890\"\n",
            "parenthesized=(glpat-1234567890)\n",
            "piped=sk-test-example|cat\n",
        );
        assert_eq!(
            redact_sensitive(delimited, &[]),
            concat!(
                "single='[REDACTED]'\n",
                "double=\"[REDACTED]\"\n",
                "parenthesized=([REDACTED])\n",
                "piped=[REDACTED]|cat\n",
            )
        );

        let near_misses = concat!(
            "my_api_key_hint=public\n",
            "passwordless: enabled\n",
            "authorization-info: safe\n",
            "x-api-keynote: safe\n",
            "https://user@example.test/path\n",
        );
        assert_eq!(redact_sensitive(near_misses, &[]), near_misses);
    }

    #[test]
    fn redaction_is_idempotent_and_preserves_trailing_newline_state() {
        let with_newline = "safe token documentation\nAuthorization: Bearer visible-credential\n";
        let once = redact_sensitive(with_newline, &[]);
        assert_eq!(redact_sensitive(&once, &[]), once);
        assert!(once.ends_with('\n'));

        let safe_without_newline = concat!(
            "safe secret documentation\n",
            "passwordless mode with my_password_hint=true\n",
            "https://user@example.test/path uses no embedded password\n",
            "release 1.2.3"
        );
        assert_eq!(
            redact_sensitive(safe_without_newline, &[]),
            safe_without_newline
        );
        assert!(!redact_sensitive(safe_without_newline, &[]).ends_with('\n'));
    }

    #[test]
    fn language_round_trips_and_old_files_default_to_auto() {
        let root = temporary_path("language-roundtrip");
        let path = root.join("config.toml");
        let mut config = Config::defaults(path.clone());
        config.language = LanguagePreference::ZhCn;
        save(&config).unwrap();

        let loaded = Config::load_from(&path, &BTreeMap::new()).unwrap();
        assert_eq!(loaded.language, LanguagePreference::ZhCn);
        assert_eq!(
            loaded.language_context.language,
            crate::i18n::Language::ZhCn
        );
        assert_eq!(
            loaded.language_context.source,
            crate::i18n::LanguageSource::Config
        );
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("language = \"zh-CN\""));

        fs::write(&path, "version = 1\n").unwrap();
        let old = Config::load_from(&path, &BTreeMap::new()).unwrap();
        assert_eq!(old.language, LanguagePreference::Auto);
        assert_eq!(
            old.language_context.source,
            crate::i18n::LanguageSource::EnglishFallback
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn language_environment_override_and_invalid_values_are_explicit() {
        let root = temporary_path("language-precedence");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("config.toml");
        fs::write(&path, "version = 1\nlanguage = \"zh-CN\"\n").unwrap();

        let environment = BTreeMap::from([
            ("FXXKAI_LANG".to_owned(), "en".to_owned()),
            ("LANG".to_owned(), "zh_CN.UTF-8".to_owned()),
        ]);
        let config = Config::load_from(&path, &environment).unwrap();
        assert_eq!(config.language, LanguagePreference::ZhCn);
        assert_eq!(config.language_context.language, crate::i18n::Language::En);
        assert_eq!(
            config.language_context.source,
            crate::i18n::LanguageSource::FxxkaiLang
        );

        let invalid_environment = BTreeMap::from([("FXXKAI_LANG".to_owned(), "zh".to_owned())]);
        assert!(matches!(
            Config::load_from(&path, &invalid_environment),
            Err(ConfigError::Language(_))
        ));
        fs::write(&path, "version = 1\nlanguage = \"zh\"\n").unwrap();
        assert!(matches!(
            Config::load_from(&path, &BTreeMap::new()),
            Err(ConfigError::Language(_))
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn secret_config_requires_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let root = temporary_path("permissions");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("config.toml");
        fs::write(&path, "version = 1\napi_key = \"secret\"\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let result = Config::load_from(&path, &BTreeMap::new());
        assert!(matches!(
            result,
            Err(ConfigError::InsecurePermissions(_, _))
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn save_creates_private_secret_file() {
        use std::os::unix::fs::PermissionsExt;

        let root = temporary_path("save");
        let path = root.join("config.toml");
        let mut config = Config::defaults(path.clone());
        config.api_key = Some(SecretString::new("private-value".to_owned()).unwrap());
        save(&config).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
        fs::remove_dir_all(root).unwrap();
    }
}
