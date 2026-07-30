use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LanguagePreference {
    #[default]
    Auto,
    ZhCn,
    En,
}

impl LanguagePreference {
    pub fn parse(value: &str) -> Result<Self, LanguageError> {
        Self::parse_for("language", value)
    }

    pub fn parse_for(setting: &str, value: &str) -> Result<Self, LanguageError> {
        match value {
            "auto" => Ok(Self::Auto),
            "zh-CN" => Ok(Self::ZhCn),
            "en" => Ok(Self::En),
            _ => Err(LanguageError {
                setting: setting.to_owned(),
                value: value.to_owned(),
            }),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    ZhCn,
    En,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LanguageSource {
    FxxkaiLang,
    Config,
    LcAll,
    LcMessages,
    Lang,
    EnglishFallback,
}

impl LanguageSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FxxkaiLang => "FXXKAI_LANG",
            Self::Config => "config",
            Self::LcAll => "LC_ALL",
            Self::LcMessages => "LC_MESSAGES",
            Self::Lang => "LANG",
            Self::EnglishFallback => "English fallback",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LanguageContext {
    pub preference: LanguagePreference,
    pub language: Language,
    pub source: LanguageSource,
}

impl Default for LanguageContext {
    fn default() -> Self {
        Self {
            preference: LanguagePreference::Auto,
            language: Language::En,
            source: LanguageSource::EnglishFallback,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LanguageError {
    pub setting: String,
    pub value: String,
}

impl fmt::Display for LanguageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} must be one of auto, zh-CN, or en (received {:?})",
            self.setting, self.value
        )
    }
}

impl std::error::Error for LanguageError {}

pub fn resolve_language(
    configured: LanguagePreference,
    environment: &BTreeMap<String, String>,
) -> Result<LanguageContext, LanguageError> {
    let (preference, explicit_source) = match environment.get("FXXKAI_LANG") {
        Some(value) => (
            LanguagePreference::parse_for("FXXKAI_LANG", value)?,
            LanguageSource::FxxkaiLang,
        ),
        None => (configured, LanguageSource::Config),
    };

    match preference {
        LanguagePreference::ZhCn => Ok(LanguageContext {
            preference,
            language: Language::ZhCn,
            source: explicit_source,
        }),
        LanguagePreference::En => Ok(LanguageContext {
            preference,
            language: Language::En,
            source: explicit_source,
        }),
        LanguagePreference::Auto => Ok(resolve_auto(preference, environment)),
    }
}

fn resolve_auto(
    preference: LanguagePreference,
    environment: &BTreeMap<String, String>,
) -> LanguageContext {
    for (name, source) in [
        ("LC_ALL", LanguageSource::LcAll),
        ("LC_MESSAGES", LanguageSource::LcMessages),
        ("LANG", LanguageSource::Lang),
    ] {
        if let Some(locale) = environment.get(name) {
            return LanguageContext {
                preference,
                language: language_from_locale(locale),
                source,
            };
        }
    }
    LanguageContext {
        preference,
        language: Language::En,
        source: LanguageSource::EnglishFallback,
    }
}

pub fn language_from_locale(locale: &str) -> Language {
    let normalized = locale
        .split('@')
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default()
        .replace('_', "-")
        .to_ascii_lowercase();
    if normalized
        .split('-')
        .next()
        .is_some_and(|language| language == "zh")
    {
        Language::ZhCn
    } else {
        Language::En
    }
}

pub fn best_effort_language(environment: &BTreeMap<String, String>) -> Language {
    if let Some(value) = environment.get("FXXKAI_LANG") {
        match LanguagePreference::parse_for("FXXKAI_LANG", value) {
            Ok(LanguagePreference::ZhCn) => return Language::ZhCn,
            Ok(LanguagePreference::En) => return Language::En,
            Ok(LanguagePreference::Auto) | Err(_) => {}
        }
    }
    resolve_auto(LanguagePreference::Auto, environment).language
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Translator {
    context: LanguageContext,
}

impl Translator {
    pub fn new(context: LanguageContext) -> Self {
        Self { context }
    }

    pub fn english() -> Self {
        Self::new(LanguageContext::default())
    }

    pub fn for_language(language: Language) -> Self {
        Self::new(LanguageContext {
            preference: match language {
                Language::ZhCn => LanguagePreference::ZhCn,
                Language::En => LanguagePreference::En,
            },
            language,
            source: LanguageSource::Config,
        })
    }

    pub fn context(self) -> LanguageContext {
        self.context
    }

    pub fn language(self) -> Language {
        self.context.language
    }

    pub fn message(self, message: Message<'_>) -> String {
        match self.context.language {
            Language::En => english(message),
            Language::ZhCn => chinese(message),
        }
    }

    pub fn help(self, version: &str) -> String {
        match self.context.language {
            Language::En => format!(
                "fxxkai {version}\n\
Local-first, AI-assisted shell command correction and generation.\n\n\
The installed shell function is `fuck`; the management binary is `fxxkai`.\n\n\
Usage:\n\
  fxxkai init <bash|zsh|fish>\n\
  fxxkai shell <install|uninstall> <bash|zsh|fish>\n\
  fxxkai uninstall [--keep-config]\n\
  fxxkai config <path|show|init|set|set-key|unset-key>\n\
  fxxkai doctor\n\n\
Internal shell interface:\n\
  fxxkai fix --shell <shell> --exit-code <code> --command <command>\n\
  fxxkai generate --shell <shell> -- <natural-language intent>\n\n\
Run `fxxkai init <shell>` to inspect the non-mutating integration."
            ),
            Language::ZhCn => format!(
                "fxxkai {version}\n\
本地规则优先、AI 辅助的 Shell 命令纠错与生成工具。\n\n\
安装后的 Shell 函数名为 `fuck`；管理程序名为 `fxxkai`。\n\n\
用法：\n\
  fxxkai init <bash|zsh|fish>\n\
  fxxkai shell <install|uninstall> <bash|zsh|fish>\n\
  fxxkai uninstall [--keep-config]\n\
  fxxkai config <path|show|init|set|set-key|unset-key>\n\
  fxxkai doctor\n\n\
Shell 内部接口：\n\
  fxxkai fix --shell <shell> --exit-code <code> --command <command>\n\
  fxxkai generate --shell <shell> -- <自然语言意图>\n\n\
运行 `fxxkai init <shell>` 可查看不会修改文件的集成脚本。"
            ),
        }
    }

    pub fn config_summary(self, config: &crate::config::Config) -> String {
        match self.context.language {
            Language::En => format!(
                "config: {}\napi_key: {}\nbase_url: {}\nmodel: {}\nstructured_output: {}\ntimeout_seconds: {}\nai_enabled: {}\nadaptive_enabled: {}\nadaptive_completions: {}\ntmux_capture: {}\nlanguage: {}\neffective_language: {}\nlanguage_source: {}",
                config.path.display(),
                if config.api_key.is_some() {
                    "[configured]"
                } else {
                    "[not configured]"
                },
                config.base_url,
                config.model,
                config.structured_output.as_str(),
                config.timeout_seconds,
                config.ai_enabled,
                config.adaptive_enabled,
                config.adaptive_completions,
                config.tmux_capture,
                config.language.as_str(),
                config.language_context.language.as_str(),
                config.language_context.source.as_str(),
            ),
            Language::ZhCn => format!(
                "config: {}\napi_key: {}\nbase_url: {}\nmodel: {}\nstructured_output: {}\ntimeout_seconds: {}\nai_enabled: {}\nadaptive_enabled: {}\nadaptive_completions: {}\ntmux_capture: {}\nlanguage: {}\neffective_language: {}\nlanguage_source: {}",
                config.path.display(),
                if config.api_key.is_some() {
                    "[已配置]"
                } else {
                    "[未配置]"
                },
                config.base_url,
                config.model,
                config.structured_output.as_str(),
                config.timeout_seconds,
                config.ai_enabled,
                config.adaptive_enabled,
                config.adaptive_completions,
                config.tmux_capture,
                config.language.as_str(),
                config.language_context.language.as_str(),
                config.language_context.source.as_str(),
            ),
        }
    }

    pub fn source_label(self, source: &crate::candidate::CandidateSource) -> String {
        use crate::candidate::{CandidateSource, LocalSource};
        match (self.context.language, source) {
            (Language::En, CandidateSource::Local(LocalSource::BundledRule(rule))) => {
                format!("local rule: {rule}")
            }
            (
                Language::En,
                CandidateSource::Local(LocalSource::Adaptive {
                    provider,
                    operator,
                    executable,
                }),
            ) => {
                format!("adaptive {operator}: {executable} via {provider}")
            }
            (Language::En, CandidateSource::Ai(provider)) => {
                format!("AI: {provider}")
            }
            (Language::ZhCn, CandidateSource::Local(LocalSource::BundledRule(rule))) => {
                format!("本地规则：{rule}")
            }
            (
                Language::ZhCn,
                CandidateSource::Local(LocalSource::Adaptive {
                    provider,
                    operator,
                    executable,
                }),
            ) => {
                format!("自适应纠正 {operator}：{executable}（来源：{provider}）")
            }
            (Language::ZhCn, CandidateSource::Ai(provider)) => {
                format!("AI：{provider}")
            }
        }
    }

    pub fn adaptive_explanation(self, operator: &str, original: &str, replacement: &str) -> String {
        match self.context.language {
            Language::En => match operator {
                "executable-typo" => {
                    format!("Replaces executable `{original}` with installed `{replacement}`.")
                }
                "subcommand-typo" => {
                    format!("Replaces subcommand `{original}` with supported `{replacement}`.")
                }
                "option-typo" => {
                    format!("Replaces option `{original}` with supported `{replacement}`.")
                }
                "option-placement" => {
                    format!("Moves `{original}` to a grammar-valid option position.")
                }
                "missing-separator" => {
                    format!("Splits `{original}` into supported command syntax `{replacement}`.")
                }
                "duplicate-token" => {
                    format!("Removes duplicated token `{original}` after grammar validation.")
                }
                "emitted-suggestion" => {
                    "Uses the mechanically equivalent command suggested by local error output."
                        .to_owned()
                }
                "dynamic-argument" => {
                    format!(
                        "Replaces `{original}` with the unique local completion `{replacement}`."
                    )
                }
                _ => format!("Applies local adaptive correction `{operator}`."),
            },
            Language::ZhCn => match operator {
                "executable-typo" => {
                    format!("将可执行程序 `{original}` 替换为已安装的 `{replacement}`。")
                }
                "subcommand-typo" => {
                    format!("将子命令 `{original}` 替换为受支持的 `{replacement}`。")
                }
                "option-typo" => {
                    format!("将选项 `{original}` 替换为受支持的 `{replacement}`。")
                }
                "option-placement" => {
                    format!("把 `{original}` 移动到命令语法允许的选项位置。")
                }
                "missing-separator" => {
                    format!("将 `{original}` 拆分为受支持的命令语法 `{replacement}`。")
                }
                "duplicate-token" => {
                    format!("在完整语法验证后移除重复参数 `{original}`。")
                }
                "emitted-suggestion" => "采用本地错误输出中给出的机械等价命令。".to_owned(),
                "dynamic-argument" => {
                    format!("将 `{original}` 替换为唯一的本地补全项 `{replacement}`。")
                }
                _ => format!("应用本地自适应纠正 `{operator}`。"),
            },
        }
    }

    pub fn risk_label(self, risk: crate::candidate::RiskLevel) -> &'static str {
        match (self.context.language, risk) {
            (Language::En, crate::candidate::RiskLevel::Normal) => "normal",
            (Language::En, crate::candidate::RiskLevel::High) => "HIGH",
            (Language::ZhCn, crate::candidate::RiskLevel::Normal) => "普通",
            (Language::ZhCn, crate::candidate::RiskLevel::High) => "高风险",
        }
    }

    pub fn risk_reason(self, reason: crate::risk::RiskReason) -> &'static str {
        use crate::risk::RiskReason;
        match (self.context.language, reason) {
            (Language::En, RiskReason::FileRedirection) => {
                "overwrites or appends to a file through redirection"
            }
            (Language::ZhCn, RiskReason::FileRedirection) => "通过重定向覆盖文件或向文件追加内容",
            (Language::En, RiskReason::UnclassifiedShellSyntax) => {
                "uses shell syntax that cannot be classified confidently"
            }
            (Language::ZhCn, RiskReason::UnclassifiedShellSyntax) => {
                "使用了无法可靠分类的 Shell 语法"
            }
            (Language::En, RiskReason::PrivilegeElevation) => "uses privilege elevation",
            (Language::ZhCn, RiskReason::PrivilegeElevation) => "使用提权操作",
            (Language::En, RiskReason::FilesystemDeletion) => "deletes filesystem content",
            (Language::ZhCn, RiskReason::FilesystemDeletion) => "删除文件系统内容",
            (Language::En, RiskReason::DiskMutation) => "can modify disks or filesystems",
            (Language::ZhCn, RiskReason::DiskMutation) => "可能修改磁盘或文件系统",
            (Language::En, RiskReason::RawDataWrite) => "can write raw data to a file or device",
            (Language::ZhCn, RiskReason::RawDataWrite) => "可能向文件或设备写入原始数据",
            (Language::En, RiskReason::PermissionMutation) => "changes permissions or ownership",
            (Language::ZhCn, RiskReason::PermissionMutation) => "更改权限或所有权",
            (Language::En, RiskReason::FilesystemMutation) => "mutates filesystem content",
            (Language::ZhCn, RiskReason::FilesystemMutation) => "修改文件系统内容",
            (Language::En, RiskReason::RemoteMutation) => {
                "executes or mutates data on a remote system"
            }
            (Language::ZhCn, RiskReason::RemoteMutation) => "在远程系统上执行操作或修改数据",
            (Language::En, RiskReason::SystemStateMutation) => "changes system or service state",
            (Language::ZhCn, RiskReason::SystemStateMutation) => "更改系统或服务状态",
            (Language::En, RiskReason::DynamicShellEvaluation) => {
                "dynamically evaluates shell content"
            }
            (Language::ZhCn, RiskReason::DynamicShellEvaluation) => "动态执行 Shell 内容",
            (Language::En, RiskReason::DynamicCommandString) => {
                "dynamically evaluates a command string"
            }
            (Language::ZhCn, RiskReason::DynamicCommandString) => "动态执行命令字符串",
            (Language::En, RiskReason::DynamicInterpreterString) => {
                "dynamically evaluates an interpreter command string"
            }
            (Language::ZhCn, RiskReason::DynamicInterpreterString) => "动态执行解释器命令字符串",
            (Language::En, RiskReason::ProcessTermination) => "terminates processes",
            (Language::ZhCn, RiskReason::ProcessTermination) => "终止进程",
            (Language::En, RiskReason::RemoteFileDownload) => "downloads remote content to a file",
            (Language::ZhCn, RiskReason::RemoteFileDownload) => "将远程内容下载到文件",
            (Language::En, RiskReason::PossibleRemoteFileDownload) => {
                "can download remote content to a file"
            }
            (Language::ZhCn, RiskReason::PossibleRemoteFileDownload) => "可能将远程内容下载到文件",
            (Language::En, RiskReason::InPlaceEdit) => "edits files in place",
            (Language::ZhCn, RiskReason::InPlaceEdit) => "原地编辑文件",
            (Language::En, RiskReason::DirectDeviceAccess) => "references a device directly",
            (Language::ZhCn, RiskReason::DirectDeviceAccess) => "直接引用设备",
            (Language::En, RiskReason::DestructiveForceOption) => "uses a destructive force option",
            (Language::ZhCn, RiskReason::DestructiveForceOption) => "使用破坏性的强制选项",
            (Language::En, RiskReason::RemotePipeToInterpreter) => {
                "pipes remote content into an interpreter"
            }
            (Language::ZhCn, RiskReason::RemotePipeToInterpreter) => "将远程内容通过管道交给解释器",
            (Language::En, RiskReason::RepositoryClean) => "removes untracked repository content",
            (Language::ZhCn, RiskReason::RepositoryClean) => "删除仓库中未跟踪的内容",
            (Language::En, RiskReason::RepositoryDiscard) => "discards repository changes",
            (Language::ZhCn, RiskReason::RepositoryDiscard) => "丢弃仓库更改",
            (Language::En, RiskReason::RemoteRepositoryForceUpdate) => {
                "force-updates a remote repository"
            }
            (Language::ZhCn, RiskReason::RemoteRepositoryForceUpdate) => "强制更新远程仓库",
            (Language::En, RiskReason::RepositoryStateDeletion) => {
                "can discard or delete repository state"
            }
            (Language::ZhCn, RiskReason::RepositoryStateDeletion) => "可能丢弃或删除仓库状态",
            (Language::En, RiskReason::PackageStateMutation) => {
                "changes installed packages or system package state"
            }
            (Language::ZhCn, RiskReason::PackageStateMutation) => {
                "更改已安装软件包或系统软件包状态"
            }
            (Language::En, RiskReason::ContainerStateMutation) => {
                "changes container, image, or remote registry state"
            }
            (Language::ZhCn, RiskReason::ContainerStateMutation) => {
                "更改容器、镜像或远程镜像仓库状态"
            }
            (Language::En, RiskReason::UnterminatedSingleQuote) => {
                "contains an unterminated single-quoted string"
            }
            (Language::ZhCn, RiskReason::UnterminatedSingleQuote) => "包含未闭合的单引号字符串",
            (Language::En, RiskReason::DanglingEscape) => "contains a dangling escape",
            (Language::ZhCn, RiskReason::DanglingEscape) => "包含悬空的转义字符",
            (Language::En, RiskReason::DynamicExpansion) => {
                "contains dynamic expansion that cannot be classified confidently"
            }
            (Language::ZhCn, RiskReason::DynamicExpansion) => "包含无法可靠分类的动态展开",
            (Language::En, RiskReason::UnterminatedDoubleQuote) => {
                "contains an unterminated double-quoted string"
            }
            (Language::ZhCn, RiskReason::UnterminatedDoubleQuote) => "包含未闭合的双引号字符串",
            (Language::En, RiskReason::ForbiddenControlCharacter) => {
                "contains a forbidden control character"
            }
            (Language::ZhCn, RiskReason::ForbiddenControlCharacter) => "包含禁止使用的控制字符",
            (Language::En, RiskReason::EmptyCommand) => "is empty",
            (Language::ZhCn, RiskReason::EmptyCommand) => "命令为空",
            (Language::En, RiskReason::SourceHighRiskHint) => {
                "the candidate source marks this operation as high risk"
            }
            (Language::ZhCn, RiskReason::SourceHighRiskHint) => "候选来源将此操作标记为高风险",
        }
    }

    pub fn invalid_language(self, error: &LanguageError) -> String {
        match self.context.language {
            Language::En => format!(
                "{} must be one of auto, zh-CN, or en; received {:?}",
                error.setting, error.value
            ),
            Language::ZhCn => format!(
                "{} 必须是 auto、zh-CN 或 en；收到的值为 {:?}",
                error.setting, error.value
            ),
        }
    }

    pub fn config_error(self, error: &crate::config::ConfigError) -> String {
        use crate::config::ConfigError;
        match (self.context.language, error) {
            (Language::En, _) => error.to_string(),
            (Language::ZhCn, ConfigError::MissingHome) => {
                "无法定位配置；请设置 XDG_CONFIG_HOME 或 HOME".to_owned()
            }
            (Language::ZhCn, ConfigError::Io(path, error)) => {
                format!("无法访问配置 {}：{error}", path.display())
            }
            (Language::ZhCn, ConfigError::Parse { line, message }) => {
                format!("配置第 {line} 行无效：{}", chinese_detail(message))
            }
            (Language::ZhCn, ConfigError::Invalid(message)) => chinese_detail(message),
            (Language::ZhCn, ConfigError::InsecurePermissions(path, mode)) => format!(
                "配置 {} 含有 API 密钥，但权限为 {:o}；请运行 `chmod 600 {}`",
                path.display(),
                mode & 0o777,
                path.display()
            ),
            (Language::ZhCn, ConfigError::MissingCredential(_)) => {
                "需要 AI，但尚未配置 API 密钥；请设置 FXXKAI_API_KEY 或运行 `fxxkai config set-key`"
                    .to_owned()
            }
            (Language::ZhCn, ConfigError::Language(error)) => self.invalid_language(error),
        }
    }

    pub fn candidate_error(self, error: &crate::candidate::CandidateError) -> String {
        use crate::candidate::CandidateError;
        match (self.context.language, error) {
            (Language::En, _) => error.to_string(),
            (Language::ZhCn, CandidateError::EmptyCommand) => "候选命令为空".to_owned(),
            (Language::ZhCn, CandidateError::CommandTooLong) => "候选命令过长".to_owned(),
            (Language::ZhCn, CandidateError::MultilineOrNul) => {
                "候选命令包含禁止使用的控制字符".to_owned()
            }
            (Language::ZhCn, CandidateError::EmptyExplanation) => "候选说明为空".to_owned(),
            (Language::ZhCn, CandidateError::ExplanationTooLong) => "候选说明过长".to_owned(),
            (Language::ZhCn, CandidateError::ExplanationControlCharacter) => {
                "候选说明包含禁止使用的控制字符".to_owned()
            }
            (Language::ZhCn, CandidateError::InvalidConfidence(value)) => {
                format!("候选置信度 {value} 不在 0..=1000 范围内")
            }
            (Language::ZhCn, CandidateError::TooManyCandidates) => "候选命令数量过多".to_owned(),
        }
    }

    pub fn ai_error(self, error: &crate::ai::AiError) -> String {
        use crate::ai::AiError;
        match (self.context.language, error) {
            (_, AiError::Config(error)) => self.config_error(error),
            (Language::En, _) => error.to_string(),
            (Language::ZhCn, AiError::Disabled) => "配置中已禁用 AI，且未找到符合条件的本地纠正；可运行 `fxxkai config set ai_enabled true` 启用 AI".to_owned(),
            (Language::ZhCn, AiError::Transport(message)) => format!(
                "模型请求失败：{}；请检查网络连接、端点和超时设置",
                chinese_detail(message)
            ),
            (Language::ZhCn, AiError::Http(status)) => format!(
                "模型端点返回 HTTP {status}；请检查 base_url、model 和凭据"
            ),
            (Language::ZhCn, AiError::StructuredOutputUnsupported) => "提供商拒绝了必需的结构化输出；请选择兼容的模型或提供商，或将 structured_output 设为 \"auto\"".to_owned(),
            (Language::ZhCn, AiError::InvalidResponse(message)) => format!(
                "模型返回了不可执行的响应（{}）；未授权任何命令",
                chinese_detail(message)
            ),
            (Language::ZhCn, AiError::Refusal) => {
                "模型拒绝生成安全命令；请完善请求或手动处理".to_owned()
            }
            (Language::ZhCn, AiError::Truncated) => {
                "模型响应被截断；未授权任何命令".to_owned()
            }
            (Language::ZhCn, AiError::NoCandidates) => {
                "模型未生成有效的候选命令；请完善请求".to_owned()
            }
        }
    }

    pub fn shell_error(self, error: &crate::shell::ShellInstallError) -> String {
        use crate::shell::ShellInstallError;
        match (self.context.language, error) {
            (Language::En, _) => error.to_string(),
            (Language::ZhCn, ShellInstallError::MissingHome) => "未设置 HOME".to_owned(),
            (Language::ZhCn, ShellInstallError::Unsupported(message)) => chinese_detail(message),
            (Language::ZhCn, ShellInstallError::Io(path, error)) => {
                format!("无法访问 {}：{error}", path.display())
            }
            (Language::ZhCn, ShellInstallError::FunctionConflict(path)) => format!(
                "{} 已定义 `fuck` 函数或别名；请先解决冲突再安装",
                path.display()
            ),
            (Language::ZhCn, ShellInstallError::ManagedConflict(path)) => format!(
                "{} 中受管理的 fxxkai 区块缺失、重复或已被编辑；拒绝自动更改，请检查文件后手动移除该区块",
                path.display()
            ),
            (Language::ZhCn, ShellInstallError::OwnedFileConflict(path)) => format!(
                "{} 已存在，但与 fxxkai 管理的 Fish 集成不完全一致；拒绝覆盖或删除",
                path.display()
            ),
            (Language::ZhCn, ShellInstallError::SymlinkUnsupported(path)) => format!(
                "{} 是符号链接；为避免替换链接，拒绝自动更改。请从链接指向的配置中使用 `fxxkai init <shell>`",
                path.display()
            ),
            (Language::ZhCn, ShellInstallError::SnapshotChanged(path)) => format!(
                "{} 在 Shell 卸载计划生成后发生变化；为避免覆盖新内容，拒绝继续",
                path.display()
            ),
        }
    }

    pub fn uninstall_error(self, error: &crate::uninstall::UninstallError) -> String {
        match self.context.language {
            Language::En => error.to_string(),
            Language::ZhCn => format!("卸载失败：{}", self.uninstall_error_detail(error)),
        }
    }

    fn uninstall_error_detail(self, error: &crate::uninstall::UninstallError) -> String {
        use crate::uninstall::UninstallError;
        match error {
            UninstallError::Environment(detail) => {
                format!("无法准备卸载：{}", chinese_detail(detail))
            }
            UninstallError::Shell(error) => {
                format!("Shell 预检失败：{}", self.shell_error(error))
            }
            UninstallError::UnsafePath(path) => format!(
                "{} 位于受支持的精确卸载布局之外",
                path.display()
            ),
            UninstallError::Symlink(path) => {
                format!("{} 是符号链接；拒绝删除", path.display())
            }
            UninstallError::NotRegularFile(path) => {
                format!("{} 不是受管理的普通文件", path.display())
            }
            UninstallError::NotDirectory(path) => {
                format!("{} 不是预期的受管理目录", path.display())
            }
            UninstallError::InvalidCacheMarker(path) => format!(
                "{} 不包含精确的 fxxkai 能力缓存所有权标记",
                path.display()
            ),
            UninstallError::UnknownEntry(path) => format!(
                "{} 不是已知的 fxxkai 自有条目；拒绝执行全部清理",
                path.display()
            ),
            UninstallError::Receipt { path, detail } => format!(
                "dist 收据 {} 无效：{}",
                path.display(),
                chinese_detail(detail)
            ),
            UninstallError::ReceiptMismatch { recorded, current } => format!(
                "dist 收据记录的是 {}，但当前运行的可执行文件是 {}；拒绝自行删除",
                recorded.display(),
                current.display()
            ),
            UninstallError::UnsupportedChannel(path) => format!(
                "无法证明 {} 属于受支持的 curl 或 Homebrew 安装；请手动移除这个复制、源码构建或 Cargo 安装的二进制",
                path.display()
            ),
            UninstallError::HomebrewPrefixMismatch { prefix, executable } => format!(
                "Homebrew 公式前缀 {} 不拥有 {}；拒绝移除软件包",
                prefix.display(),
                executable.display()
            ),
            UninstallError::HomebrewFailed => {
                "`brew uninstall --formula fxxkai` 执行失败".to_owned()
            }
            UninstallError::Process {
                program,
                arguments,
                detail,
            } => format!(
                "无法以固定参数 {:?} 运行 {}：{detail}",
                arguments,
                program.display()
            ),
            UninstallError::SnapshotChanged(path) => format!(
                "{} 在卸载预检后发生变化；拒绝继续修改",
                path.display()
            ),
            UninstallError::Io(path, error) => {
                format!("无法访问 {}：{error}", path.display())
            }
            UninstallError::Apply { primary, rollback } if rollback.is_empty() => format!(
                "卸载失败，但之前的所有更改均已回滚：{}",
                self.uninstall_error_detail(primary)
            ),
            UninstallError::Apply { primary, rollback } => format!(
                "卸载失败：{}；回滚也失败：{}",
                self.uninstall_error_detail(primary),
                rollback
                    .iter()
                    .map(|error| self.uninstall_error_detail(error))
                    .collect::<Vec<_>>()
                    .join("；")
            ),
        }
    }

    pub fn ui_error(self, error: &crate::ui::UiError) -> String {
        use crate::ui::UiError;
        match (self.context.language, error) {
            (Language::En, _) => error.to_string(),
            (Language::ZhCn, UiError::Unavailable) => {
                "确认操作需要交互式控制终端；未授权任何命令".to_owned()
            }
            (Language::ZhCn, UiError::Io(error)) => format!("终端交互失败：{error}"),
            (Language::ZhCn, UiError::InvalidInput(message)) => {
                format!("响应无效：{message}")
            }
        }
    }

    pub fn workflow_error(self, error: &crate::workflow::WorkflowError) -> String {
        use crate::workflow::WorkflowError;
        match error {
            WorkflowError::Ai(error) => self.ai_error(error),
            WorkflowError::Ui(error) => self.ui_error(error),
            WorkflowError::InvalidInvocation(message) => message.clone(),
            WorkflowError::InvalidCandidate(message) => {
                self.message(Message::InvalidCandidate(message))
            }
            WorkflowError::NoCandidate => self.message(Message::NoCandidate),
            WorkflowError::Cancelled => self.message(Message::Cancelled),
        }
    }

    pub fn detail(self, message: &str) -> String {
        match self.context.language {
            Language::En => message.to_owned(),
            Language::ZhCn => chinese_detail(message),
        }
    }
}

impl Default for Translator {
    fn default() -> Self {
        Self::english()
    }
}

pub enum Message<'a> {
    ArgumentsUtf8,
    WriteAuthorizedAction(&'a dyn fmt::Display),
    UnknownCommand(&'a str),
    Usage(&'a str),
    UnsupportedShell(&'a str),
    ShellNotSet,
    UnsupportedOs(&'a str),
    UnknownShellAction(&'a str),
    ShellChange {
        shell: &'a str,
        action: ShellChangeLabel,
        path: &'a Path,
    },
    Backup(&'a Path),
    ConfigAlreadyExists(&'a Path),
    ConfigCreated(&'a Path),
    ConfigSetKeyHint,
    ConfigUpdated {
        key: &'a str,
        path: &'a Path,
    },
    ApiKeyPrompt,
    ApiKeyStored(&'a Path),
    ApiKeyRemoved(&'a Path),
    ApiKeyArgvRejected,
    UnknownConfigKey(&'a str),
    MustBeInteger(&'a str),
    MustBeBoolean(&'a str),
    DoctorPathOk,
    DoctorPathFail,
    DoctorShellOk(&'a str),
    DoctorIntegrationInstalled(&'a str),
    DoctorIntegrationAbsent(&'a str),
    DoctorFunctionConflict,
    DoctorManagedConflict,
    DoctorInspectFailed(&'a dyn fmt::Display),
    DoctorShellConfigFailed(&'a dyn fmt::Display),
    DoctorGenericFail(&'a str),
    DoctorConfigOk(&'a Path),
    DoctorLanguage {
        configured: LanguagePreference,
        context: LanguageContext,
    },
    DoctorAiDisabled,
    DoctorApiKeyConfigured,
    DoctorApiKeyMissing,
    DoctorAdaptive {
        enabled: bool,
        source: &'a str,
        completions: bool,
        completions_source: &'a str,
    },
    DoctorUsageProvider,
    DoctorHelpProvider,
    DoctorFishProvider(bool),
    DoctorCacheAbsent(&'a str),
    DoctorCacheOk {
        path: &'a str,
        valid: usize,
        invalid: usize,
        temporary: usize,
    },
    DoctorCacheInvalid(&'a str),
    DoctorTmuxAvailable,
    DoctorTmuxUnavailable,
    DoctorTmuxDisabled,
    DoctorInvalidConfig(&'a str),
    AdaptiveDiscoveryTimedOut,
    AdaptiveDiscoveryRejected,
    AdaptiveCompletionTimedOut,
    AdaptiveCompletionUnavailable,
    AdaptiveAiFallback,
    Warning(&'a str),
    OutputFileWarning {
        path: &'a Path,
        error: &'a dyn fmt::Display,
    },
    OutputStdinWarning(&'a dyn fmt::Display),
    TmuxWarning(&'a str),
    CandidateHeading(usize),
    CandidateCommand(&'a str),
    CandidateExplanation(&'a str),
    CandidateSource(&'a str),
    CandidateRisk(&'a str),
    CandidateRiskReason(&'a str),
    SelectCandidate(usize),
    SelectionNumber,
    SelectionRange(usize),
    ConfirmNormal(&'a str),
    ConfirmHighRisk(&'a str),
    ConfirmFinalHighRisk(&'a str),
    ApplyingLocalRule(&'a str),
    Cancelled,
    ShellActionRejected,
    UninstallPreviewHeading,
    UninstallShellAbsent {
        shell: &'a str,
        path: &'a Path,
    },
    UninstallShellRemove {
        shell: &'a str,
        path: &'a Path,
        backup: &'a Path,
    },
    UninstallConfigRemove(&'a Path),
    UninstallConfigKeep(&'a Path),
    UninstallConfigAbsent(&'a Path),
    UninstallCacheRemove(&'a Path),
    UninstallCacheAbsent(&'a Path),
    UninstallReceiptRemove(&'a Path),
    UninstallAppDirectoryRemove(&'a Path),
    UninstallExecutableRemove(&'a Path),
    UninstallHomebrewRemove {
        program: &'a Path,
        executable: &'a Path,
    },
    ConfirmUninstall,
    UninstallCancelled,
    UninstallUnavailable,
    UninstallSuccess,
    UninstallKeptConfig(&'a Path),
    FlagRequiresValue(&'a str),
    FlagProvidedTwice(&'a str),
    UnknownFixOption(&'a str),
    UnknownGenerateOption(&'a str),
    OutputInputsExclusive,
    CwdNotDirectory(&'a Path),
    MissingFlag(&'a str),
    ExitCodeInteger,
    IntentEmpty,
    CannotDetermineCwd(&'a dyn fmt::Display),
    PreviousCommandMissing,
    PreviousCommandEmpty,
    PreviousCommandSucceeded,
    PreviousStatusMissing,
    RefuseSelfCorrection,
    CandidateSelectionRange,
    NoCandidate,
    InvalidCandidate(&'a str),
    RuleExecutableTypo {
        executable: &'a str,
        candidate: &'a str,
    },
    RuleGitSubcommand(&'a str),
    RuleGitUpstream,
    RuleCdSibling(&'a str),
    RuleCdCreate,
    RuleDuplicateToken,
    RulePackagePrivilege,
    RuleExecutableBit,
    RuleEmittedSubcommand {
        executable: &'a str,
        suggestion: &'a str,
    },
    RuleExactCommand(&'a str),
}

#[derive(Clone, Copy)]
pub enum ShellChangeLabel {
    Installed,
    AlreadyInstalled,
    Uninstalled,
    AlreadyAbsent,
}

fn english(message: Message<'_>) -> String {
    match message {
        Message::ArgumentsUtf8 => "arguments must be valid UTF-8".to_owned(),
        Message::WriteAuthorizedAction(error) => {
            format!("cannot write authorized action: {error}")
        }
        Message::UnknownCommand(command) => {
            format!("unknown command '{command}'; run `fxxkai --help`")
        }
        Message::Usage(syntax) => format!("usage: {syntax}"),
        Message::UnsupportedShell(shell) => format!(
            "unsupported shell '{shell}'; supported shells are bash, zsh, and fish"
        ),
        Message::ShellNotSet => "SHELL is not set; pass an explicit shell".to_owned(),
        Message::UnsupportedOs(os) => {
            format!("unsupported operating system '{os}'; fxxkai supports macOS and Linux")
        }
        Message::UnknownShellAction(action) => {
            format!("unknown shell action '{action}'; use install or uninstall")
        }
        Message::ShellChange {
            shell,
            action,
            path,
        } => {
            let action = match action {
                ShellChangeLabel::Installed => "installed",
                ShellChangeLabel::AlreadyInstalled => "already installed",
                ShellChangeLabel::Uninstalled => "uninstalled",
                ShellChangeLabel::AlreadyAbsent => "already absent",
            };
            format!("{shell} integration is {action}: {}", path.display())
        }
        Message::Backup(path) => format!("backup: {}", path.display()),
        Message::ConfigAlreadyExists(path) => {
            format!("{} already exists; refusing to overwrite it", path.display())
        }
        Message::ConfigCreated(path) => {
            format!("created owner-only configuration: {}", path.display())
        }
        Message::ConfigSetKeyHint => {
            "set a key with `fxxkai config set-key` or FXXKAI_API_KEY".to_owned()
        }
        Message::ConfigUpdated { key, path } => {
            format!("updated {key} in {}", path.display())
        }
        Message::ApiKeyPrompt => "API key: ".to_owned(),
        Message::ApiKeyStored(path) => {
            format!("stored API key in owner-only config: {}", path.display())
        }
        Message::ApiKeyRemoved(path) => {
            format!("removed the stored API key from {}", path.display())
        }
        Message::ApiKeyArgvRejected => {
            "API keys are not accepted in argv; use `fxxkai config set-key` or FXXKAI_API_KEY"
                .to_owned()
        }
        Message::UnknownConfigKey(key) => {
            format!("unknown or immutable config key '{key}'")
        }
        Message::MustBeInteger(name) => format!("{name} must be an integer"),
        Message::MustBeBoolean(name) => format!("{name} must be true or false"),
        Message::DoctorPathOk => "[OK] fxxkai is available on PATH".to_owned(),
        Message::DoctorPathFail => "[FAIL] fxxkai is not available on PATH; install or link the binary before enabling shell integration".to_owned(),
        Message::DoctorShellOk(shell) => format!("[OK] supported active shell: {shell}"),
        Message::DoctorIntegrationInstalled(shell) => {
            format!("[OK] {shell} integration is installed")
        }
        Message::DoctorIntegrationAbsent(shell) => format!(
            "[WARN] {shell} integration is not installed; run `fxxkai shell install {shell}`"
        ),
        Message::DoctorFunctionConflict => {
            "[FAIL] an existing `fuck` function or alias conflicts with fxxkai".to_owned()
        }
        Message::DoctorManagedConflict => {
            "[FAIL] managed integration content is modified or malformed".to_owned()
        }
        Message::DoctorInspectFailed(error) => {
            format!("[FAIL] cannot inspect shell integration: {error}")
        }
        Message::DoctorShellConfigFailed(error) => {
            format!("[FAIL] cannot locate shell configuration: {error}")
        }
        Message::DoctorGenericFail(error) => format!("[FAIL] {error}"),
        Message::DoctorConfigOk(path) => {
            format!("[OK] configuration is valid: {}", path.display())
        }
        Message::DoctorLanguage {
            configured,
            context,
        } => format!(
            "[OK] language preference: {}; effective language: {} (source: {})",
            configured.as_str(),
            context.language.as_str(),
            context.source.as_str()
        ),
        Message::DoctorAiDisabled => {
            "[OK] AI fallback is disabled; only qualified local fixes can run".to_owned()
        }
        Message::DoctorApiKeyConfigured => {
            "[OK] an API key is configured (value redacted)".to_owned()
        }
        Message::DoctorApiKeyMissing => {
            "[WARN] no API key is configured; deterministic local fixes still work".to_owned()
        }
        Message::DoctorAdaptive {
            enabled,
            source,
            completions,
            completions_source,
        } => format!(
            "[OK] adaptive engine: {} (source: {source}); contextual completions: {} (source: {completions_source})",
            if enabled { "enabled" } else { "disabled" },
            if completions { "enabled" } else { "disabled" },
        ),
        Message::DoctorUsageProvider => {
            "[OK] adaptive provider available: Usage KDL v2".to_owned()
        }
        Message::DoctorHelpProvider => {
            "[OK] adaptive provider available: conventional --help".to_owned()
        }
        Message::DoctorFishProvider(true) => {
            "[OK] contextual provider available: Fish complete -C".to_owned()
        }
        Message::DoctorFishProvider(false) => {
            "[WARN] contextual provider unavailable: Fish is not on PATH".to_owned()
        }
        Message::DoctorCacheAbsent(path) => {
            format!("[OK] capability cache is empty: {path}")
        }
        Message::DoctorCacheOk {
            path,
            valid,
            invalid,
            temporary,
        } => {
            let status = if invalid == 0 && temporary == 0 {
                "[OK]"
            } else {
                "[WARN]"
            };
            format!(
                "{status} capability cache: {path} ({valid} valid, {invalid} invalid, {temporary} temporary)"
            )
        }
        Message::DoctorCacheInvalid(path) => {
            format!("[FAIL] capability cache ownership/status is invalid: {path}")
        }
        Message::DoctorTmuxAvailable => {
            "[OK] optional tmux output provider is available".to_owned()
        }
        Message::DoctorTmuxUnavailable => {
            "[FAIL] tmux_capture is enabled but tmux is unavailable on PATH".to_owned()
        }
        Message::DoctorTmuxDisabled => {
            "[OK] optional tmux output capture is disabled".to_owned()
        }
        Message::DoctorInvalidConfig(error) => format!("[FAIL] invalid configuration: {error}"),
        Message::AdaptiveDiscoveryTimedOut => {
            "adaptive capability discovery timed out; continuing without that source".to_owned()
        }
        Message::AdaptiveDiscoveryRejected => {
            "adaptive capability discovery returned unavailable, oversized, or malformed evidence; continuing safely".to_owned()
        }
        Message::AdaptiveCompletionTimedOut => {
            "Fish contextual completion timed out; continuing without completion evidence".to_owned()
        }
        Message::AdaptiveCompletionUnavailable => {
            "Fish contextual completion is unavailable or invalid; continuing without it".to_owned()
        }
        Message::AdaptiveAiFallback => {
            "no unique qualified local correction was found; using the configured AI fallback"
                .to_owned()
        }
        Message::Warning(warning) => format!("warning: {warning}"),
        Message::OutputFileWarning { path, error } => format!(
            "could not read explicit output file {} ({error}); continuing without it",
            path.display()
        ),
        Message::OutputStdinWarning(error) => format!(
            "could not read explicit output from stdin ({error}); continuing without it"
        ),
        Message::TmuxWarning(error) => format!(
            "optional tmux output capture is unavailable ({error}); continuing without output"
        ),
        Message::CandidateHeading(index) => format!("Candidate {index}:"),
        Message::CandidateCommand(command) => format!("  command: {command}"),
        Message::CandidateExplanation(explanation) => {
            format!("  explanation: {explanation}")
        }
        Message::CandidateSource(source) => format!("  source: {source}"),
        Message::CandidateRisk(risk) => format!("  risk: {risk}"),
        Message::CandidateRiskReason(reason) => format!("  risk reason: {reason}"),
        Message::SelectCandidate(count) => {
            format!("Select a candidate [1-{count}] (empty cancels): ")
        }
        Message::SelectionNumber => "selection must be a number".to_owned(),
        Message::SelectionRange(count) => {
            format!("selection must be between 1 and {count}")
        }
        Message::ConfirmNormal(command) => {
            format!("Confirm / cancel execution of exactly `{command}` [y/N]: ")
        }
        Message::ConfirmHighRisk(command) => {
            format!("HIGH RISK — confirm / cancel execution of exactly `{command}` [y/N]: ")
        }
        Message::ConfirmFinalHighRisk(command) => {
            format!("FINAL HIGH-RISK CONFIRMATION — confirm / cancel execution of exactly `{command}` [y/N]: ")
        }
        Message::ApplyingLocalRule(rule) => format!("Applying local rule `{rule}`."),
        Message::Cancelled => "cancelled; no command was authorized".to_owned(),
        Message::ShellActionRejected => "rejected an invalid shell action".to_owned(),
        Message::UninstallPreviewHeading => {
            "Clean uninstall plan (no changes have been made):".to_owned()
        }
        Message::UninstallShellAbsent { shell, path } => format!(
            "  - {shell}: no managed integration at {}; leave unchanged",
            path.display()
        ),
        Message::UninstallShellRemove {
            shell,
            path,
            backup,
        } => format!(
            "  - {shell}: remove exact managed integration from {}; retain backup {}",
            path.display(),
            backup.display()
        ),
        Message::UninstallConfigRemove(path) => {
            format!("  - remove configuration and stored API key: {}", path.display())
        }
        Message::UninstallConfigKeep(path) => {
            format!("  - preserve configuration and stored API key: {}", path.display())
        }
        Message::UninstallConfigAbsent(path) => {
            format!("  - configuration is already absent: {}", path.display())
        }
        Message::UninstallCacheRemove(path) => {
            format!("  - remove verified capability cache: {}", path.display())
        }
        Message::UninstallCacheAbsent(path) => {
            format!("  - capability cache is already absent: {}", path.display())
        }
        Message::UninstallReceiptRemove(path) => {
            format!("  - remove exact dist receipt: {}", path.display())
        }
        Message::UninstallAppDirectoryRemove(path) => {
            format!("  - remove the now-empty fxxkai directory: {}", path.display())
        }
        Message::UninstallExecutableRemove(path) => {
            format!("  - remove receipt-matched executable last: {}", path.display())
        }
        Message::UninstallHomebrewRemove {
            program,
            executable,
        } => format!(
            "  - remove the Homebrew package owning {} by running {} with fixed arguments: uninstall --formula fxxkai",
            executable.display(),
            program.display(),
        ),
        Message::ConfirmUninstall => {
            "Confirm / cancel this exact clean uninstall [y/N]: ".to_owned()
        }
        Message::UninstallCancelled => "cancelled; nothing was removed".to_owned(),
        Message::UninstallUnavailable => {
            "clean uninstall requires an interactive controlling terminal; nothing was removed"
                .to_owned()
        }
        Message::UninstallSuccess => "clean uninstall completed".to_owned(),
        Message::UninstallKeptConfig(path) => {
            format!("configuration was preserved: {}", path.display())
        }
        Message::FlagRequiresValue(flag) => format!("{flag} requires a value"),
        Message::FlagProvidedTwice(flag) => format!("{flag} was provided twice"),
        Message::UnknownFixOption(option) => format!("unknown fix option '{option}'"),
        Message::UnknownGenerateOption(option) => {
            format!("unknown generate option '{option}'")
        }
        Message::OutputInputsExclusive => {
            "--output-stdin and --output-file are mutually exclusive".to_owned()
        }
        Message::CwdNotDirectory(path) => {
            format!("--cwd is not a directory: {}", path.display())
        }
        Message::MissingFlag(flag) => format!("missing {flag}"),
        Message::ExitCodeInteger => {
            "--exit-code must be an integer from 0 to 255".to_owned()
        }
        Message::IntentEmpty => "natural-language intent is empty".to_owned(),
        Message::CannotDetermineCwd(error) => {
            format!("cannot determine current directory: {error}")
        }
        Message::PreviousCommandMissing => "cannot find the previous command; run through an installed shell integration".to_owned(),
        Message::PreviousCommandEmpty => "the previous command is empty".to_owned(),
        Message::PreviousCommandSucceeded => {
            "the previous command succeeded, so there is nothing to correct".to_owned()
        }
        Message::PreviousStatusMissing => "the previous exit status is unavailable".to_owned(),
        Message::RefuseSelfCorrection => "refusing to correct the assistant invocation itself; run another command first".to_owned(),
        Message::CandidateSelectionRange => {
            "candidate selection was outside the available range".to_owned()
        }
        Message::NoCandidate => {
            "no qualified command candidate was found; no command was authorized".to_owned()
        }
        Message::InvalidCandidate(error) => {
            format!("candidate failed local validation ({error}); no command was authorized")
        }
        Message::RuleExecutableTypo {
            executable,
            candidate,
        } => format!(
            "Replaces unknown executable '{executable}' with the available command '{candidate}'."
        ),
        Message::RuleGitSubcommand(suggestion) => {
            format!("Uses Git's emitted subcommand suggestion '{suggestion}'.")
        }
        Message::RuleGitUpstream => {
            "Uses Git's exact recommendation to configure the branch upstream.".to_owned()
        }
        Message::RuleCdSibling(sibling) => {
            format!("Changes into the existing nearby directory '{sibling}'.")
        }
        Message::RuleCdCreate => {
            "Creates the missing directory, then changes into it.".to_owned()
        }
        Message::RuleDuplicateToken => {
            "Removes an accidentally duplicated command token.".to_owned()
        }
        Message::RulePackagePrivilege => {
            "Retries the package-manager command with elevated privileges.".to_owned()
        }
        Message::RuleExecutableBit => {
            "Adds the executable bit, then retries the local program.".to_owned()
        }
        Message::RuleEmittedSubcommand {
            executable,
            suggestion,
        } => format!(
            "Uses {executable}'s emitted subcommand suggestion '{suggestion}'."
        ),
        Message::RuleExactCommand(executable) => {
            format!("Uses the exact command suggested by {executable}.")
        }
    }
}

fn chinese(message: Message<'_>) -> String {
    match message {
        Message::ArgumentsUtf8 => "参数必须是有效的 UTF-8 文本".to_owned(),
        Message::WriteAuthorizedAction(error) => format!("无法写出已授权命令：{error}"),
        Message::UnknownCommand(command) => {
            format!("未知命令“{command}”；请运行 `fxxkai --help`")
        }
        Message::Usage(syntax) => format!("用法：{syntax}"),
        Message::UnsupportedShell(shell) => {
            format!("不支持 Shell“{shell}”；支持的 Shell 为 bash、zsh 和 fish")
        }
        Message::ShellNotSet => "未设置 SHELL；请显式指定 Shell".to_owned(),
        Message::UnsupportedOs(os) => {
            format!("不支持操作系统“{os}”；fxxkai 支持 macOS 和 Linux")
        }
        Message::UnknownShellAction(action) => {
            format!("未知 Shell 操作“{action}”；请使用 install 或 uninstall")
        }
        Message::ShellChange {
            shell,
            action,
            path,
        } => {
            let action = match action {
                ShellChangeLabel::Installed => "已安装",
                ShellChangeLabel::AlreadyInstalled => "已安装，无需更改",
                ShellChangeLabel::Uninstalled => "已卸载",
                ShellChangeLabel::AlreadyAbsent => "原本未安装",
            };
            format!("{shell} 集成{action}：{}", path.display())
        }
        Message::Backup(path) => format!("备份：{}", path.display()),
        Message::ConfigAlreadyExists(path) => {
            format!("{} 已存在；拒绝覆盖", path.display())
        }
        Message::ConfigCreated(path) => {
            format!("已创建仅所有者可读写的配置：{}", path.display())
        }
        Message::ConfigSetKeyHint => {
            "请使用 `fxxkai config set-key` 或 FXXKAI_API_KEY 设置密钥".to_owned()
        }
        Message::ConfigUpdated { key, path } => {
            format!("已更新 {} 中的 {key}", path.display())
        }
        Message::ApiKeyPrompt => "API 密钥：".to_owned(),
        Message::ApiKeyStored(path) => {
            format!(
                "已将 API 密钥保存到仅所有者可读写的配置：{}",
                path.display()
            )
        }
        Message::ApiKeyRemoved(path) => {
            format!("已从 {} 删除保存的 API 密钥", path.display())
        }
        Message::ApiKeyArgvRejected => {
            "不接受通过 argv 传入 API 密钥；请使用 `fxxkai config set-key` 或 FXXKAI_API_KEY"
                .to_owned()
        }
        Message::UnknownConfigKey(key) => {
            format!("未知或不可修改的配置键“{key}”")
        }
        Message::MustBeInteger(name) => format!("{name} 必须是整数"),
        Message::MustBeBoolean(name) => format!("{name} 必须是 true 或 false"),
        Message::DoctorPathOk => "[正常] PATH 中可找到 fxxkai".to_owned(),
        Message::DoctorPathFail => {
            "[失败] PATH 中找不到 fxxkai；启用 Shell 集成前请安装或链接该程序".to_owned()
        }
        Message::DoctorShellOk(shell) => format!("[正常] 当前 Shell 受支持：{shell}"),
        Message::DoctorIntegrationInstalled(shell) => {
            format!("[正常] 已安装 {shell} 集成")
        }
        Message::DoctorIntegrationAbsent(shell) => {
            format!("[警告] 尚未安装 {shell} 集成；请运行 `fxxkai shell install {shell}`")
        }
        Message::DoctorFunctionConflict => "[失败] 现有 `fuck` 函数或别名与 fxxkai 冲突".to_owned(),
        Message::DoctorManagedConflict => "[失败] 受管理的集成内容已被修改或格式异常".to_owned(),
        Message::DoctorInspectFailed(error) => {
            format!("[失败] 无法检查 Shell 集成：{error}")
        }
        Message::DoctorShellConfigFailed(error) => {
            format!("[失败] 无法定位 Shell 配置：{error}")
        }
        Message::DoctorGenericFail(error) => format!("[失败] {error}"),
        Message::DoctorConfigOk(path) => {
            format!("[正常] 配置有效：{}", path.display())
        }
        Message::DoctorLanguage {
            configured,
            context,
        } => format!(
            "[正常] 语言设置：{}；当前语言：{}（来源：{}）",
            configured.as_str(),
            context.language.as_str(),
            context.source.as_str()
        ),
        Message::DoctorAiDisabled => "[正常] AI 回退已禁用；仅会运行符合条件的本地修复".to_owned(),
        Message::DoctorApiKeyConfigured => "[正常] 已配置 API 密钥（值已隐藏）".to_owned(),
        Message::DoctorApiKeyMissing => {
            "[警告] 未配置 API 密钥；确定性的本地修复仍可使用".to_owned()
        }
        Message::DoctorAdaptive {
            enabled,
            source,
            completions,
            completions_source,
        } => {
            format!(
            "[正常] 自适应引擎：{}（来源：{source}）；上下文补全：{}（来源：{completions_source}）",
            if enabled { "已启用" } else { "已禁用" },
            if completions { "已启用" } else { "已禁用" },
        )
        }
        Message::DoctorUsageProvider => "[正常] 自适应来源可用：Usage KDL v2".to_owned(),
        Message::DoctorHelpProvider => "[正常] 自适应来源可用：常规 --help".to_owned(),
        Message::DoctorFishProvider(true) => "[正常] 上下文来源可用：Fish complete -C".to_owned(),
        Message::DoctorFishProvider(false) => {
            "[警告] 上下文来源不可用：PATH 中找不到 Fish".to_owned()
        }
        Message::DoctorCacheAbsent(path) => {
            format!("[正常] 能力缓存为空：{path}")
        }
        Message::DoctorCacheOk {
            path,
            valid,
            invalid,
            temporary,
        } => {
            let status = if invalid == 0 && temporary == 0 {
                "[正常]"
            } else {
                "[警告]"
            };
            format!(
                "{status} 能力缓存：{path}（{valid} 个有效、{invalid} 个无效、{temporary} 个临时项）"
            )
        }
        Message::DoctorCacheInvalid(path) => {
            format!("[失败] 能力缓存的所有权或状态无效：{path}")
        }
        Message::DoctorTmuxAvailable => "[正常] 可使用可选的 tmux 输出提供器".to_owned(),
        Message::DoctorTmuxUnavailable => {
            "[失败] tmux_capture 已启用，但 PATH 中找不到 tmux".to_owned()
        }
        Message::DoctorTmuxDisabled => "[正常] 可选的 tmux 输出捕获已禁用".to_owned(),
        Message::DoctorInvalidConfig(error) => format!("[失败] 配置无效：{error}"),
        Message::AdaptiveDiscoveryTimedOut => "自适应能力发现超时；将不使用该来源并继续".to_owned(),
        Message::AdaptiveDiscoveryRejected => {
            "自适应能力发现返回不可用、过大或格式异常的证据；将安全继续".to_owned()
        }
        Message::AdaptiveCompletionTimedOut => {
            "Fish 上下文补全超时；将不使用补全证据并继续".to_owned()
        }
        Message::AdaptiveCompletionUnavailable => {
            "Fish 上下文补全不可用或无效；将不使用该来源并继续".to_owned()
        }
        Message::AdaptiveAiFallback => {
            "未找到唯一且符合条件的本地纠正；将使用已配置的 AI 回退".to_owned()
        }
        Message::Warning(warning) => format!("警告：{warning}"),
        Message::OutputFileWarning { path, error } => format!(
            "无法读取显式输出文件 {}（{error}）；将不使用该输出并继续",
            path.display()
        ),
        Message::OutputStdinWarning(error) => {
            format!("无法从 stdin 读取显式输出（{error}）；将不使用该输出并继续")
        }
        Message::TmuxWarning(error) => {
            format!("可选的 tmux 输出捕获不可用（{error}）；将不使用输出并继续")
        }
        Message::CandidateHeading(index) => format!("候选命令 {index}："),
        Message::CandidateCommand(command) => format!("  命令：{command}"),
        Message::CandidateExplanation(explanation) => format!("  说明：{explanation}"),
        Message::CandidateSource(source) => format!("  来源：{source}"),
        Message::CandidateRisk(risk) => format!("  风险：{risk}"),
        Message::CandidateRiskReason(reason) => format!("  风险原因：{reason}"),
        Message::SelectCandidate(count) => {
            format!("请选择候选命令 [1-{count}]（直接回车取消）：")
        }
        Message::SelectionNumber => "候选编号必须是数字".to_owned(),
        Message::SelectionRange(count) => format!("候选编号必须在 1 到 {count} 之间"),
        Message::ConfirmNormal(command) => {
            format!("确认 / 取消执行 `{command}`（输入 y 确认，默认取消）[y/N]：")
        }
        Message::ConfirmHighRisk(command) => {
            format!("高风险——确认 / 取消执行 `{command}`（输入 y 确认，默认取消）[y/N]：")
        }
        Message::ConfirmFinalHighRisk(command) => {
            format!("最终高风险确认——确认 / 取消执行 `{command}`（输入 y 确认，默认取消）[y/N]：")
        }
        Message::ApplyingLocalRule(rule) => format!("正在应用本地规则 `{rule}`。"),
        Message::Cancelled => "已取消；未授权任何命令".to_owned(),
        Message::ShellActionRejected => "已拒绝无效的 Shell 操作".to_owned(),
        Message::UninstallPreviewHeading => "完整卸载计划（尚未进行任何更改）：".to_owned(),
        Message::UninstallShellAbsent { shell, path } => format!(
            "  - {shell}：{} 中没有受管理的集成；保持不变",
            path.display()
        ),
        Message::UninstallShellRemove {
            shell,
            path,
            backup,
        } => format!(
            "  - {shell}：从 {} 精确移除受管理集成；保留备份 {}",
            path.display(),
            backup.display()
        ),
        Message::UninstallConfigRemove(path) => {
            format!("  - 删除配置及其中存储的 API 密钥：{}", path.display())
        }
        Message::UninstallConfigKeep(path) => {
            format!("  - 保留配置及其中存储的 API 密钥：{}", path.display())
        }
        Message::UninstallConfigAbsent(path) => {
            format!("  - 配置已不存在：{}", path.display())
        }
        Message::UninstallCacheRemove(path) => {
            format!("  - 删除已验证所有权的能力缓存：{}", path.display())
        }
        Message::UninstallCacheAbsent(path) => {
            format!("  - 能力缓存已不存在：{}", path.display())
        }
        Message::UninstallReceiptRemove(path) => {
            format!("  - 删除精确匹配的 dist 收据：{}", path.display())
        }
        Message::UninstallAppDirectoryRemove(path) => {
            format!("  - 删除已经为空的 fxxkai 目录：{}", path.display())
        }
        Message::UninstallExecutableRemove(path) => {
            format!("  - 最后删除与收据匹配的可执行文件：{}", path.display())
        }
        Message::UninstallHomebrewRemove {
            program,
            executable,
        } => format!(
            "  - 移除拥有 {} 的 Homebrew 软件包；以固定参数运行 {}：uninstall --formula fxxkai",
            executable.display(),
            program.display(),
        ),
        Message::ConfirmUninstall => "确认或取消这一完整卸载计划 [y/N]：".to_owned(),
        Message::UninstallCancelled => "已取消；未删除任何内容".to_owned(),
        Message::UninstallUnavailable => "完整卸载需要交互式控制终端；未删除任何内容".to_owned(),
        Message::UninstallSuccess => "完整卸载已完成".to_owned(),
        Message::UninstallKeptConfig(path) => {
            format!("已保留配置：{}", path.display())
        }
        Message::FlagRequiresValue(flag) => format!("{flag} 需要一个值"),
        Message::FlagProvidedTwice(flag) => format!("{flag} 被重复提供"),
        Message::UnknownFixOption(option) => format!("未知 fix 选项“{option}”"),
        Message::UnknownGenerateOption(option) => {
            format!("未知 generate 选项“{option}”")
        }
        Message::OutputInputsExclusive => "--output-stdin 与 --output-file 不能同时使用".to_owned(),
        Message::CwdNotDirectory(path) => {
            format!("--cwd 不是目录：{}", path.display())
        }
        Message::MissingFlag(flag) => format!("缺少 {flag}"),
        Message::ExitCodeInteger => "--exit-code 必须是 0 到 255 之间的整数".to_owned(),
        Message::IntentEmpty => "自然语言意图为空".to_owned(),
        Message::CannotDetermineCwd(error) => format!("无法确定当前目录：{error}"),
        Message::PreviousCommandMissing => {
            "找不到上一条命令；请通过已安装的 Shell 集成运行".to_owned()
        }
        Message::PreviousCommandEmpty => "上一条命令为空".to_owned(),
        Message::PreviousCommandSucceeded => "上一条命令执行成功，无需纠正".to_owned(),
        Message::PreviousStatusMissing => "无法获取上一条命令的退出状态".to_owned(),
        Message::RefuseSelfCorrection => "拒绝纠正助手自身的调用；请先运行另一条命令".to_owned(),
        Message::CandidateSelectionRange => "候选选择超出可用范围".to_owned(),
        Message::NoCandidate => "未找到符合条件的候选命令；未授权任何命令".to_owned(),
        Message::InvalidCandidate(error) => {
            format!("候选命令未通过本地验证（{error}）；未授权任何命令")
        }
        Message::RuleExecutableTypo {
            executable,
            candidate,
        } => format!("将未知程序“{executable}”替换为可用命令“{candidate}”。"),
        Message::RuleGitSubcommand(suggestion) => {
            format!("采用 Git 输出的子命令建议“{suggestion}”。")
        }
        Message::RuleGitUpstream => "采用 Git 输出的精确建议来设置当前分支的上游分支。".to_owned(),
        Message::RuleCdSibling(sibling) => {
            format!("进入现有的相邻目录“{sibling}”。")
        }
        Message::RuleCdCreate => "创建缺失的目录，然后进入该目录。".to_owned(),
        Message::RuleDuplicateToken => "移除意外重复的命令词。".to_owned(),
        Message::RulePackagePrivilege => "使用提升后的权限重试软件包管理命令。".to_owned(),
        Message::RuleExecutableBit => "添加可执行权限，然后重试本地程序。".to_owned(),
        Message::RuleEmittedSubcommand {
            executable,
            suggestion,
        } => format!("采用 {executable} 输出的子命令建议“{suggestion}”。"),
        Message::RuleExactCommand(executable) => {
            format!("采用 {executable} 输出的精确命令建议。")
        }
    }
}

fn chinese_detail(message: &str) -> String {
    match message {
        "expected `key = value`" => "应为 `key = value`".to_owned(),
        "invalid key" => "配置键无效".to_owned(),
        "invalid quoted string" => "引号字符串无效".to_owned(),
        "expected a quoted string" => "应为引号字符串".to_owned(),
        "invalid scalar value" => "标量值无效".to_owned(),
        "API key must not be empty" => "API 密钥不能为空".to_owned(),
        "API key contains a forbidden control character" => {
            "API 密钥包含禁止使用的控制字符".to_owned()
        }
        "structured_output must be auto, required, or disabled" => {
            "structured_output 必须是 auto、required 或 disabled".to_owned()
        }
        "version must be an integer" => "version 必须是整数".to_owned(),
        "configuration path has no parent directory" => "配置路径没有父目录".to_owned(),
        "path has no parent" => "路径没有父目录".to_owned(),
        "model must be a non-empty single-line value of at most 128 bytes" => {
            "model 必须是非空单行值，且最多 128 字节".to_owned()
        }
        "timeout_seconds must be between 1 and 300" => {
            "timeout_seconds 必须在 1 到 300 之间".to_owned()
        }
        "max_output_bytes must be between 1024 and 1048576" => {
            "max_output_bytes 必须在 1024 到 1048576 之间".to_owned()
        }
        "max_output_lines must be between 10 and 5000" => {
            "max_output_lines 必须在 10 到 5000 之间".to_owned()
        }
        "base_url must not contain whitespace, control characters, a query, or a fragment" => {
            "base_url 不能包含空白、控制字符、查询参数或片段".to_owned()
        }
        "base_url must be an absolute HTTP(S) URL" => "base_url 必须是绝对 HTTP(S) URL".to_owned(),
        "base_url must use https (or http for a loopback development endpoint)" => {
            "base_url 必须使用 https（回环开发端点可使用 http）".to_owned()
        }
        "base_url must contain a host and must not contain credentials" => {
            "base_url 必须包含主机，且不能包含凭据".to_owned()
        }
        "unencrypted base_url is allowed only for localhost, 127.0.0.1, or [::1]" => {
            "未加密的 base_url 仅允许使用 localhost、127.0.0.1 或 [::1]".to_owned()
        }
        "base_url contains an invalid bracketed host" => "base_url 包含无效的方括号主机".to_owned(),
        "base_url contains an invalid authority" => "base_url 包含无效的 authority".to_owned(),
        "IPv6 hosts in base_url must use brackets" => {
            "base_url 中的 IPv6 主机必须使用方括号".to_owned()
        }
        "base_url contains an invalid host" => "base_url 包含无效主机".to_owned(),
        "base_url must contain a host" => "base_url 必须包含主机".to_owned(),
        "base_url contains an invalid port" => "base_url 包含无效端口".to_owned(),
        "outer response is not valid JSON" => "外层响应不是有效 JSON".to_owned(),
        "candidate payload is not strict JSON" => "候选载荷不是严格 JSON".to_owned(),
        "response contains no choices" => "响应不含 choices".to_owned(),
        "candidate payload exceeds the candidate limit" => "候选载荷超过数量限制".to_owned(),
        "candidate payload has an unknown status" => "候选载荷包含未知 status".to_owned(),
        "'reason' is too long or contains a forbidden control character" => {
            "`reason` 过长或包含禁止使用的控制字符".to_owned()
        }
        "'reason' must be a string or null" => "`reason` 必须是字符串或 null".to_owned(),
        "candidate command is empty" => "候选命令为空".to_owned(),
        "candidate command is too long" => "候选命令过长".to_owned(),
        "candidate command contains a forbidden control character" => {
            "候选命令包含禁止使用的控制字符".to_owned()
        }
        "candidate explanation is empty" => "候选说明为空".to_owned(),
        "candidate explanation is too long" => "候选说明过长".to_owned(),
        "candidate explanation contains a forbidden control character" => {
            "候选说明包含禁止使用的控制字符".to_owned()
        }
        "too many candidates" => "候选命令数量过多".to_owned(),
        "HTTP response exceeded the size limit" => "HTTP 响应超过大小限制".to_owned(),
        "HTTP response was not valid UTF-8" => "HTTP 响应不是有效 UTF-8".to_owned(),
        "HTTP client did not report a status" => "HTTP 客户端未报告状态码".to_owned(),
        "HTTP client reported an invalid status" => "HTTP 客户端报告了无效状态码".to_owned(),
        "SHELL is not set; pass an explicit shell" => "未设置 SHELL；请显式指定 Shell".to_owned(),
        "set-key requires an interactive controlling terminal; use FXXKAI_API_KEY instead" => {
            "set-key 需要交互式控制终端；也可改用 FXXKAI_API_KEY".to_owned()
        }
        "cannot disable terminal echo; API key was not read" => {
            "无法关闭终端回显；未读取 API 密钥".to_owned()
        }
        "no API key was read" => "未读取到 API 密钥".to_owned(),
        "cannot open curl input" => "无法打开 curl 输入".to_owned(),
        "curl failed" => "curl 执行失败".to_owned(),
        "tmux capture-pane returned a non-zero status" => {
            "tmux capture-pane 返回了非零状态".to_owned()
        }
        "cannot locate configuration: set XDG_CONFIG_HOME or HOME" => {
            "无法定位配置；请设置 XDG_CONFIG_HOME 或 HOME".to_owned()
        }
        "receipt is not valid UTF-8" => "收据不是有效的 UTF-8".to_owned(),
        "modify_path must be false for the supported bootstrap channel" => {
            "受支持的引导安装渠道要求 modify_path 为 false".to_owned()
        }
        "version is not a stable SemVer value" => "version 不是稳定的 SemVer 值".to_owned(),
        "install_layout is not a supported pinned layout" => {
            "install_layout 不是受支持的固定布局".to_owned()
        }
        other if other.starts_with("unknown config key '") => {
            other.replacen("unknown config key", "未知配置键", 1)
        }
        other if other.starts_with("duplicate key '") => {
            other.replacen("duplicate key", "配置键重复", 1)
        }
        other if other.starts_with("unsupported config version ") => other
            .replacen("unsupported config version", "不支持配置版本", 1)
            .replace("expected", "预期为"),
        other if other.starts_with("candidate confidence ") => other
            .replacen("candidate confidence", "候选置信度", 1)
            .replace("is outside", "不在"),
        other if other.starts_with("candidate ") && other.contains(" is incompatible with ") => {
            other
                .replacen("candidate", "候选命令", 1)
                .replace(" is incompatible with ", " 与以下 Shell 不兼容：")
        }
        other if other.ends_with(" must be an object") => {
            other.replace(" must be an object", " 必须是对象")
        }
        other if other.contains(" is missing '") => other.replace(" is missing '", " 缺少字段 '"),
        other if other.ends_with(" must be an array") => {
            other.replace(" must be an array", " 必须是数组")
        }
        other if other.ends_with(" must be a string") => {
            other.replace(" must be a string", " 必须是字符串")
        }
        other if other.contains(" contains unknown field '") => {
            other.replace(" contains unknown field '", " 包含未知字段 '")
        }
        other if other.starts_with("unsupported shell '") => other
            .replacen("unsupported shell", "不支持 Shell", 1)
            .replace(
                "supported shells are bash, zsh, and fish",
                "支持的 Shell 为 bash、zsh 和 fish",
            ),
        other if other.starts_with("unsupported operating system '") => other
            .replacen("unsupported operating system", "不支持操作系统", 1)
            .replace(
                "fxxkai supports macOS and Linux",
                "fxxkai 支持 macOS 和 Linux",
            ),
        other if other.starts_with("invalid JSON at byte ") => other
            .replacen("invalid JSON at byte ", "JSON 在以下字节位置无效：", 1)
            .replace(
                "unexpected data after the top-level value",
                "顶层值后存在意外数据",
            )
            .replace("duplicate object key", "对象键重复")
            .replace("unexpected end of input", "输入意外结束"),
        other if other.ends_with(" fields do not match the pinned schema") => other.replace(
            " fields do not match the pinned schema",
            " 的字段与固定架构不匹配",
        ),
        other if other.ends_with(" does not match the pinned receipt") => {
            other.replace(" does not match the pinned receipt", " 与固定收据不匹配")
        }
        other if other.ends_with(" must be empty") => other.replace(" must be empty", " 必须为空"),
        other if other.ends_with(" does not match the supported release channel") => other.replace(
            " does not match the supported release channel",
            " 与受支持的发布渠道不匹配",
        ),
        other if other.starts_with("missing ") => other.replacen("missing ", "缺少字段 ", 1),
        other if other.starts_with("cannot determine current directory:") => other.replacen(
            "cannot determine current directory:",
            "无法确定当前目录：",
            1,
        ),
        other if other.starts_with("cannot access terminal:") => {
            other.replacen("cannot access terminal:", "无法访问终端：", 1)
        }
        other if other.starts_with("cannot start curl (") => other
            .replacen("cannot start curl", "无法启动 curl", 1)
            .replace(
                "install curl or put it on PATH",
                "请安装 curl 或将其加入 PATH",
            ),
        other if other.starts_with("cannot configure request:") => {
            other.replacen("cannot configure request:", "无法配置请求：", 1)
        }
        other if other.starts_with("cannot wait for request:") => {
            other.replacen("cannot wait for request:", "无法等待请求：", 1)
        }
        other if other.starts_with("cannot create request buffer:") => other
            .replacen("cannot create request buffer:", "无法创建请求缓冲区：", 1)
            .replace("exhausted ", "已耗尽 ")
            .replace(" unique filename attempts", " 次唯一文件名尝试")
            .replace("temporary filename collision", "临时文件名冲突"),
        other if other.starts_with("cannot write request buffer:") => {
            other.replacen("cannot write request buffer:", "无法写入请求缓冲区：", 1)
        }
        other if other.starts_with("cannot disable terminal echo:") => {
            other.replacen("cannot disable terminal echo:", "无法关闭终端回显：", 1)
        }
        other if other.starts_with("cannot prompt for API key:") => {
            other.replacen("cannot prompt for API key:", "无法提示输入 API 密钥：", 1)
        }
        other if other.starts_with("cannot read terminal:") => {
            other.replacen("cannot read terminal:", "无法读取终端：", 1)
        }
        other if other.starts_with("cannot read API key:") => {
            other.replacen("cannot read API key:", "无法读取 API 密钥：", 1)
        }
        other if other.starts_with("cannot start tmux:") => {
            other.replacen("cannot start tmux:", "无法启动 tmux：", 1)
        }
        other if other.starts_with("could not read explicit output file ") => other
            .replacen(
                "could not read explicit output file ",
                "无法读取显式输出文件 ",
                1,
            )
            .replace("continuing without it", "将不使用该输出并继续"),
        other if other.starts_with("could not read explicit output from stdin") => other
            .replacen(
                "could not read explicit output from stdin",
                "无法从 stdin 读取显式输出",
                1,
            )
            .replace("continuing without it", "将不使用该输出并继续"),
        other if other.starts_with("optional tmux output capture is unavailable") => other
            .replacen(
                "optional tmux output capture is unavailable",
                "可选的 tmux 输出捕获不可用",
                1,
            )
            .replace("continuing without output", "将不使用输出并继续"),
        other if other.contains(" must be an integer") => {
            other.replace(" must be an integer", " 必须是整数")
        }
        other if other.contains(" must be true or false") => {
            other.replace(" must be true or false", " 必须是 true 或 false")
        }
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn explicit_language_precedence_is_deterministic() {
        let context = resolve_language(
            LanguagePreference::ZhCn,
            &environment(&[
                ("FXXKAI_LANG", "en"),
                ("LC_ALL", "zh_CN.UTF-8"),
                ("LANG", "zh_CN.UTF-8"),
            ]),
        )
        .unwrap();
        assert_eq!(context.language, Language::En);
        assert_eq!(context.source, LanguageSource::FxxkaiLang);

        let context = resolve_language(
            LanguagePreference::ZhCn,
            &environment(&[("LANG", "en_US.UTF-8")]),
        )
        .unwrap();
        assert_eq!(context.language, Language::ZhCn);
        assert_eq!(context.source, LanguageSource::Config);
    }

    #[test]
    fn auto_uses_locale_precedence_and_normalization() {
        for locale in ["zh_CN.UTF-8", "zh-CN", "zh_Hans.UTF-8@calendar"] {
            let context =
                resolve_language(LanguagePreference::Auto, &environment(&[("LANG", locale)]))
                    .unwrap();
            assert_eq!(context.language, Language::ZhCn, "{locale}");
            assert_eq!(context.source, LanguageSource::Lang);
        }

        let context = resolve_language(
            LanguagePreference::Auto,
            &environment(&[
                ("LC_ALL", "C"),
                ("LC_MESSAGES", "zh_CN.UTF-8"),
                ("LANG", "zh_CN.UTF-8"),
            ]),
        )
        .unwrap();
        assert_eq!(context.language, Language::En);
        assert_eq!(context.source, LanguageSource::LcAll);

        let context = resolve_language(
            LanguagePreference::Auto,
            &environment(&[("LC_MESSAGES", "zh_CN.UTF-8"), ("LANG", "en_US.UTF-8")]),
        )
        .unwrap();
        assert_eq!(context.language, Language::ZhCn);
        assert_eq!(context.source, LanguageSource::LcMessages);

        let context = resolve_language(
            LanguagePreference::ZhCn,
            &environment(&[("FXXKAI_LANG", "auto"), ("LANG", "en_US.UTF-8")]),
        )
        .unwrap();
        assert_eq!(context.preference, LanguagePreference::Auto);
        assert_eq!(context.language, Language::En);
        assert_eq!(context.source, LanguageSource::Lang);
    }

    #[test]
    fn unsupported_empty_and_missing_locales_fall_back_to_english() {
        for locale in ["", "C", "POSIX", "fr_FR.UTF-8", "not-a-locale"] {
            assert_eq!(language_from_locale(locale), Language::En, "{locale}");
        }
        let context = resolve_language(LanguagePreference::Auto, &BTreeMap::new()).unwrap();
        assert_eq!(context.language, Language::En);
        assert_eq!(context.source, LanguageSource::EnglishFallback);
    }

    #[test]
    fn invalid_explicit_value_is_an_error() {
        let error = resolve_language(
            LanguagePreference::Auto,
            &environment(&[("FXXKAI_LANG", "zh")]),
        )
        .unwrap_err();
        assert_eq!(error.setting, "FXXKAI_LANG");
        assert_eq!(error.value, "zh");
    }

    #[test]
    fn both_catalogs_cover_core_interaction_messages() {
        for language in [Language::En, Language::ZhCn] {
            let translator = Translator::for_language(language);
            assert!(!translator.help("1.0").is_empty());
            assert!(!translator
                .message(Message::ConfirmFinalHighRisk("rm -rf ./build"))
                .is_empty());
            assert!(!translator.message(Message::ShellActionRejected).is_empty());
            assert!(!translator
                .message(Message::DoctorLanguage {
                    configured: LanguagePreference::Auto,
                    context: translator.context(),
                })
                .is_empty());
            assert!(!translator
                .message(Message::AdaptiveDiscoveryTimedOut)
                .is_empty());
            assert!(!translator.message(Message::AdaptiveAiFallback).is_empty());
            assert!(!translator
                .message(Message::DoctorCacheInvalid("~/cache"))
                .is_empty());
        }
    }

    #[test]
    fn invocation_translator_owns_effective_language_rendering() {
        let mut config =
            crate::config::Config::defaults(std::path::PathBuf::from("/tmp/config.toml"));
        let translator = Translator::for_language(Language::ZhCn);
        config.language_context = translator.context();

        let summary = translator.config_summary(&config);
        assert!(summary.contains("language: auto"));
        assert!(summary.contains("effective_language: zh-CN"));
        assert!(summary.contains("language_source: config"));
        assert!(!summary.contains("effective_language: en"));

        let doctor = translator.message(Message::DoctorLanguage {
            configured: config.language,
            context: translator.context(),
        });
        assert!(doctor.contains("语言设置：auto"));
        assert!(doctor.contains("当前语言：zh-CN"));
    }

    #[test]
    fn chinese_tmux_warning_localizes_application_owned_context() {
        let translator = Translator::for_language(Language::ZhCn);
        let detail = translator.detail("cannot start tmux: executable missing");
        let warning = translator.message(Message::TmuxWarning(&detail));

        assert!(warning.contains("无法启动 tmux"));
        assert!(!warning.contains("cannot start tmux"));
    }

    #[test]
    fn chinese_uninstall_errors_are_structured_and_do_not_leak_english_contract_text() {
        use crate::shell::ShellInstallError;
        use crate::uninstall::UninstallError;
        use std::path::PathBuf;

        let translator = Translator::for_language(Language::ZhCn);
        let unknown = translator.uninstall_error(&UninstallError::UnknownEntry(PathBuf::from(
            "/tmp/fxxkai/unknown",
        )));
        assert!(unknown.contains("不是已知的 fxxkai 自有条目"));
        assert!(!unknown.contains("not a known"));

        let marker = translator.uninstall_error(&UninstallError::InvalidCacheMarker(
            PathBuf::from("/tmp/fxxkai/cache-owner"),
        ));
        assert!(marker.contains("能力缓存所有权标记"));
        assert!(!marker.contains("does not contain"));

        let receipt = translator.uninstall_error(&UninstallError::Receipt {
            path: PathBuf::from("/tmp/fxxkai-receipt.json"),
            detail: "modify_path must be false for the supported bootstrap channel".to_owned(),
        });
        assert!(receipt.contains("受支持的引导安装渠道要求"));
        assert!(!receipt.contains("must be false"));

        let apply = translator.uninstall_error(&UninstallError::Apply {
            primary: Box::new(UninstallError::HomebrewFailed),
            rollback: vec![UninstallError::Shell(ShellInstallError::SnapshotChanged(
                PathBuf::from("/tmp/.zshrc"),
            ))],
        });
        assert!(apply.contains("回滚也失败"));
        assert!(apply.contains("执行失败"));
        assert!(apply.contains("Shell 预检失败"));
        assert!(!apply.contains("uninstall failed"));
        assert!(!apply.contains("shell preflight failed"));
    }
}
