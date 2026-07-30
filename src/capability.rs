use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANIFEST_SCHEMA_VERSION: u32 = 1;
pub const MAX_MANIFEST_NODES: usize = 2_048;
pub const MAX_MANIFEST_OPTIONS: usize = 4_096;
pub const MAX_MANIFEST_DEPTH: usize = 8;
pub const MAX_TEXT_BYTES: usize = 1_024;
pub const MAX_ALIASES: usize = 64;
pub const MAX_CHOICES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Effect {
    Unknown,
    Read,
    Write,
    Destructive,
}

impl Effect {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "unknown" => Some(Self::Unknown),
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "destructive" => Some(Self::Destructive),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Read => "read",
            Self::Write => "write",
            Self::Destructive => "destructive",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Completeness {
    Complete,
    Incomplete,
}

impl Completeness {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "complete" => Some(Self::Complete),
            "incomplete" => Some(Self::Incomplete),
            _ => None,
        }
    }

    pub fn merge(self, other: Self) -> Self {
        if self == Self::Complete && other == Self::Complete {
            Self::Complete
        } else {
            Self::Incomplete
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CapabilitySource {
    Usage,
    Help,
    ErrorOutput,
    FishCompletion,
}

impl CapabilitySource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Help => "help",
            Self::ErrorOutput => "error-output",
            Self::FishCompletion => "fish-completion",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "usage" => Some(Self::Usage),
            "help" => Some(Self::Help),
            "error-output" => Some(Self::ErrorOutput),
            "fish-completion" => Some(Self::FishCompletion),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evidence {
    pub source: CapabilitySource,
    pub confidence: u16,
    pub observed_unix_seconds: u64,
}

impl Evidence {
    pub fn new(source: CapabilitySource, confidence: u16) -> Self {
        let observed_unix_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        Self {
            source,
            confidence: confidence.min(1_000),
            observed_unix_seconds,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutableFingerprint {
    pub canonical_path: PathBuf,
    pub length: u64,
    pub modified_nanos: u128,
    #[cfg(unix)]
    pub device: u64,
    #[cfg(unix)]
    pub inode: u64,
}

impl ExecutableFingerprint {
    pub fn capture(path: &Path) -> Result<Self, CapabilityError> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;

        let canonical_path = fs::canonicalize(path)
            .map_err(|error| CapabilityError::Io(path.to_path_buf(), error))?;
        let metadata = fs::metadata(&canonical_path)
            .map_err(|error| CapabilityError::Io(canonical_path.clone(), error))?;
        if !metadata.is_file() {
            return Err(CapabilityError::Invalid(
                "executable fingerprint target is not a regular file".to_owned(),
            ));
        }
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        Ok(Self {
            canonical_path,
            length: metadata.len(),
            modified_nanos,
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        })
    }

    pub fn stable_identity(&self) -> String {
        #[cfg(unix)]
        {
            format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                self.canonical_path.to_string_lossy(),
                self.length,
                self.modified_nanos,
                self.device,
                self.inode
            )
        }
        #[cfg(not(unix))]
        {
            format!(
                "{}\u{1f}{}\u{1f}{}",
                self.canonical_path.to_string_lossy(),
                self.length,
                self.modified_nanos
            )
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourceFingerprint {
    pub source: CapabilitySource,
    pub identity: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OptionSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: Option<String>,
    pub takes_value: bool,
    pub value_required: bool,
    pub value_choices: Vec<String>,
    pub global: bool,
    pub effect: Effect,
    pub evidence: Evidence,
}

impl OptionSpec {
    pub fn matches(&self, value: &str) -> bool {
        self.name == value || self.aliases.iter().any(|alias| alias == value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArgumentSpec {
    pub name: String,
    pub required: bool,
    pub variadic: bool,
    pub choices: Vec<String>,
    pub effect: Effect,
    pub evidence: Evidence,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: Option<String>,
    pub subcommands: Vec<CommandSpec>,
    pub options: Vec<OptionSpec>,
    pub positionals: Vec<ArgumentSpec>,
    pub effect: Effect,
    pub evidence: Evidence,
    pub completeness: Completeness,
}

impl CommandSpec {
    pub fn empty(name: impl Into<String>, evidence: Evidence) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            description: None,
            subcommands: Vec::new(),
            options: Vec::new(),
            positionals: Vec::new(),
            effect: Effect::Unknown,
            evidence,
            completeness: Completeness::Incomplete,
        }
    }

    pub fn child(&self, name_or_alias: &str) -> Option<&Self> {
        self.subcommands.iter().find(|command| {
            command.name == name_or_alias
                || command.aliases.iter().any(|alias| alias == name_or_alias)
        })
    }

    pub fn child_mut(&mut self, name_or_alias: &str) -> Option<&mut Self> {
        self.subcommands.iter_mut().find(|command| {
            command.name == name_or_alias
                || command.aliases.iter().any(|alias| alias == name_or_alias)
        })
    }

    pub fn option(&self, name_or_alias: &str) -> Option<&OptionSpec> {
        self.options
            .iter()
            .find(|option| option.matches(name_or_alias))
    }

    pub fn merge_from(&mut self, other: CommandSpec) {
        self.completeness = self.completeness.merge(other.completeness);
        self.effect = self.effect.max(other.effect);
        if self.description.is_none() {
            self.description = other.description;
        }
        for alias in other.aliases {
            if !self.aliases.contains(&alias) {
                self.aliases.push(alias);
            }
        }
        for option in other.options {
            if let Some(existing) = self.options.iter_mut().find(|candidate| {
                candidate.name == option.name
                    || candidate.aliases.iter().any(|alias| alias == &option.name)
            }) {
                if existing.takes_value != option.takes_value
                    || existing.value_required != option.value_required
                {
                    self.completeness = Completeness::Incomplete;
                }
                existing.effect = existing.effect.max(option.effect);
                if existing.description.is_none() {
                    existing.description = option.description;
                }
            } else {
                self.options.push(option);
            }
        }
        for command in other.subcommands {
            if let Some(existing) = self.child_mut(&command.name) {
                existing.merge_from(command);
            } else {
                self.subcommands.push(command);
            }
        }
        for positional in other.positionals {
            if !self
                .positionals
                .iter()
                .any(|existing| existing.name == positional.name)
            {
                self.positionals.push(positional);
            }
        }
        self.aliases.sort();
        self.options
            .sort_by(|left, right| left.name.cmp(&right.name));
        self.subcommands
            .sort_by(|left, right| left.name.cmp(&right.name));
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolManifest {
    pub schema_version: u32,
    pub producer_version: String,
    pub executable: ExecutableFingerprint,
    pub locale: String,
    pub root: CommandSpec,
    pub dependencies: Vec<SourceFingerprint>,
    pub completeness: Completeness,
}

impl ToolManifest {
    pub fn new(
        executable: ExecutableFingerprint,
        locale: impl Into<String>,
        root: CommandSpec,
    ) -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            producer_version: env!("CARGO_PKG_VERSION").to_owned(),
            executable,
            locale: locale.into(),
            completeness: root.completeness,
            root,
            dependencies: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), CapabilityError> {
        if self.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err(CapabilityError::Invalid(
                "unsupported manifest schema version".to_owned(),
            ));
        }
        validate_text("producer_version", &self.producer_version, false)?;
        validate_text("locale", &self.locale, false)?;
        if !self.executable.canonical_path.is_absolute() {
            return Err(CapabilityError::Invalid(
                "manifest executable path is not absolute".to_owned(),
            ));
        }
        let mut counts = Counts::default();
        validate_command(&self.root, 0, &mut counts)?;
        for dependency in &self.dependencies {
            validate_text("source fingerprint identity", &dependency.identity, false)?;
        }
        if self.dependencies.len() > 64 {
            return Err(CapabilityError::Limit(
                "too many source fingerprints".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Counts {
    nodes: usize,
    options: usize,
}

fn validate_command(
    command: &CommandSpec,
    depth: usize,
    counts: &mut Counts,
) -> Result<(), CapabilityError> {
    if depth > MAX_MANIFEST_DEPTH {
        return Err(CapabilityError::Limit(
            "manifest command depth exceeded".to_owned(),
        ));
    }
    counts.nodes += 1;
    counts.options += command.options.len();
    if counts.nodes > MAX_MANIFEST_NODES || counts.options > MAX_MANIFEST_OPTIONS {
        return Err(CapabilityError::Limit(
            "manifest node or option limit exceeded".to_owned(),
        ));
    }
    validate_word("command name", &command.name)?;
    validate_optional_text("command description", command.description.as_deref())?;
    validate_aliases(&command.aliases, false)?;
    let mut names = BTreeSet::new();
    for command in &command.subcommands {
        for name in std::iter::once(&command.name).chain(&command.aliases) {
            if !names.insert(name) {
                return Err(CapabilityError::Invalid(
                    "duplicate command name or alias".to_owned(),
                ));
            }
        }
        validate_command(command, depth + 1, counts)?;
    }
    names.clear();
    for option in &command.options {
        validate_option(option)?;
        for name in std::iter::once(&option.name).chain(&option.aliases) {
            if !names.insert(name) {
                return Err(CapabilityError::Invalid(
                    "duplicate option name or alias".to_owned(),
                ));
            }
        }
    }
    if command.positionals.len() > 128 {
        return Err(CapabilityError::Limit(
            "too many positional arguments".to_owned(),
        ));
    }
    for positional in &command.positionals {
        validate_text("argument name", &positional.name, false)?;
        if positional.choices.len() > MAX_CHOICES {
            return Err(CapabilityError::Limit(
                "too many argument choices".to_owned(),
            ));
        }
        for choice in &positional.choices {
            validate_text("argument choice", choice, true)?;
        }
    }
    Ok(())
}

fn validate_option(option: &OptionSpec) -> Result<(), CapabilityError> {
    if !option.name.starts_with('-') {
        return Err(CapabilityError::Invalid(
            "option name must start with '-'".to_owned(),
        ));
    }
    validate_text("option name", &option.name, false)?;
    validate_aliases(&option.aliases, true)?;
    if option.value_choices.len() > MAX_CHOICES {
        return Err(CapabilityError::Limit(
            "too many option value choices".to_owned(),
        ));
    }
    for choice in &option.value_choices {
        validate_text("option value choice", choice, true)?;
    }
    validate_optional_text("option description", option.description.as_deref())
}

fn validate_aliases(aliases: &[String], options: bool) -> Result<(), CapabilityError> {
    if aliases.len() > MAX_ALIASES {
        return Err(CapabilityError::Limit("too many aliases".to_owned()));
    }
    let mut unique = BTreeSet::new();
    for alias in aliases {
        if options && !alias.starts_with('-') {
            return Err(CapabilityError::Invalid(
                "option alias must start with '-'".to_owned(),
            ));
        }
        if options {
            validate_text("option alias", alias, false)?;
        } else {
            validate_word("command alias", alias)?;
        }
        if !unique.insert(alias) {
            return Err(CapabilityError::Invalid("duplicate alias".to_owned()));
        }
    }
    Ok(())
}

fn validate_word(field: &str, value: &str) -> Result<(), CapabilityError> {
    validate_text(field, value, false)?;
    if value.chars().any(char::is_whitespace) {
        return Err(CapabilityError::Invalid(format!(
            "{field} must be one token"
        )));
    }
    Ok(())
}

fn validate_optional_text(field: &str, value: Option<&str>) -> Result<(), CapabilityError> {
    if let Some(value) = value {
        validate_text(field, value, true)?;
    }
    Ok(())
}

fn validate_text(field: &str, value: &str, allow_empty: bool) -> Result<(), CapabilityError> {
    if (!allow_empty && value.is_empty())
        || value.len() > MAX_TEXT_BYTES
        || value.chars().any(char::is_control)
    {
        return Err(CapabilityError::Invalid(format!(
            "{field} is empty, oversized, or contains a control character"
        )));
    }
    Ok(())
}

#[derive(Debug)]
pub enum CapabilityError {
    Invalid(String),
    Limit(String),
    Io(PathBuf, std::io::Error),
}

impl fmt::Display for CapabilityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) | Self::Limit(message) => formatter.write_str(message),
            Self::Io(path, error) => write!(formatter, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for CapabilityError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence() -> Evidence {
        Evidence {
            source: CapabilitySource::Usage,
            confidence: 990,
            observed_unix_seconds: 1,
        }
    }

    fn fingerprint() -> ExecutableFingerprint {
        ExecutableFingerprint {
            canonical_path: PathBuf::from("/bin/example"),
            length: 1,
            modified_nanos: 2,
            #[cfg(unix)]
            device: 3,
            #[cfg(unix)]
            inode: 4,
        }
    }

    #[test]
    fn bounded_manifest_accepts_nested_grammar() {
        let mut root = CommandSpec::empty("example", evidence());
        root.completeness = Completeness::Complete;
        root.subcommands.push(CommandSpec {
            name: "build".to_owned(),
            aliases: vec!["b".to_owned()],
            description: Some("Build the project".to_owned()),
            subcommands: Vec::new(),
            options: vec![OptionSpec {
                name: "--release".to_owned(),
                aliases: vec!["-r".to_owned()],
                description: None,
                takes_value: false,
                value_required: false,
                value_choices: Vec::new(),
                global: false,
                effect: Effect::Write,
                evidence: evidence(),
            }],
            positionals: Vec::new(),
            effect: Effect::Write,
            evidence: evidence(),
            completeness: Completeness::Complete,
        });
        let manifest = ToolManifest::new(fingerprint(), "C", root);
        manifest.validate().unwrap();
        assert_eq!(manifest.root.child("b").unwrap().name, "build");
    }

    #[test]
    fn duplicate_aliases_and_conflicting_option_names_fail_closed() {
        let mut root = CommandSpec::empty("example", evidence());
        root.subcommands = vec![
            CommandSpec::empty("build", evidence()),
            CommandSpec {
                name: "test".to_owned(),
                aliases: vec!["build".to_owned()],
                ..CommandSpec::empty("test", evidence())
            },
        ];
        let manifest = ToolManifest::new(fingerprint(), "C", root);
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn effect_order_only_raises() {
        assert_eq!(Effect::Read.max(Effect::Unknown), Effect::Read);
        assert_eq!(Effect::Read.max(Effect::Write), Effect::Write);
        assert_eq!(Effect::Write.max(Effect::Destructive), Effect::Destructive);
    }
}
