use crate::risk::RiskReason;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

pub const MAX_COMMAND_BYTES: usize = 4096;
pub const MAX_EXPLANATION_BYTES: usize = 1024;
pub const MAX_AI_CANDIDATES: usize = 5;
pub const LOCAL_CONFIDENCE_THRESHOLD: u16 = 900;
pub const LOCAL_WINNER_MARGIN: i64 = 50;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CandidateSource {
    Local(LocalSource),
    Ai(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalSource {
    BundledRule(String),
    Adaptive {
        provider: String,
        operator: String,
        executable: String,
    },
}

impl LocalSource {
    pub fn identifier(&self) -> &str {
        match self {
            Self::BundledRule(rule) => rule,
            Self::Adaptive { operator, .. } => operator,
        }
    }
}

impl CandidateSource {
    pub fn label(&self) -> String {
        match self {
            Self::Local(LocalSource::BundledRule(rule)) => format!("local rule: {rule}"),
            Self::Local(LocalSource::Adaptive {
                provider,
                operator,
                executable,
            }) => format!("adaptive: {operator} ({provider}, {executable})"),
            Self::Ai(provider) => format!("AI: {provider}"),
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }

    pub fn is_ai(&self) -> bool {
        matches!(self, Self::Ai(_))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RiskLevel {
    Normal,
    High,
}

impl RiskLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::High => "HIGH",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandCandidate {
    pub command: String,
    pub explanation: String,
    pub source: CandidateSource,
    pub confidence: u16,
    pub priority: i32,
    pub specificity: u16,
    pub risk_hint: RiskLevel,
    pub risk: RiskLevel,
    pub risk_reasons: Vec<RiskReason>,
}

impl CommandCandidate {
    pub fn new(
        command: String,
        explanation: String,
        source: CandidateSource,
        confidence: u16,
        priority: i32,
        specificity: u16,
        risk_hint: RiskLevel,
    ) -> Result<Self, CandidateError> {
        validate_command(&command)?;
        validate_explanation(&explanation)?;
        if confidence > 1000 {
            return Err(CandidateError::InvalidConfidence(confidence));
        }
        Ok(Self {
            command,
            explanation,
            source,
            confidence,
            priority,
            specificity,
            risk_hint,
            risk: risk_hint,
            risk_reasons: Vec::new(),
        })
    }

    pub fn ranking_score(&self) -> i64 {
        i64::from(self.priority) * 1_000 + i64::from(self.confidence) + i64::from(self.specificity)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CandidateError {
    EmptyCommand,
    CommandTooLong,
    MultilineOrNul,
    EmptyExplanation,
    ExplanationTooLong,
    ExplanationControlCharacter,
    InvalidConfidence(u16),
    TooManyCandidates,
}

impl fmt::Display for CandidateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCommand => formatter.write_str("candidate command is empty"),
            Self::CommandTooLong => formatter.write_str("candidate command is too long"),
            Self::MultilineOrNul => {
                formatter.write_str("candidate command contains a forbidden control character")
            }
            Self::EmptyExplanation => formatter.write_str("candidate explanation is empty"),
            Self::ExplanationTooLong => formatter.write_str("candidate explanation is too long"),
            Self::ExplanationControlCharacter => {
                formatter.write_str("candidate explanation contains a forbidden control character")
            }
            Self::InvalidConfidence(value) => {
                write!(
                    formatter,
                    "candidate confidence {value} is outside 0..=1000"
                )
            }
            Self::TooManyCandidates => formatter.write_str("too many candidates"),
        }
    }
}

impl std::error::Error for CandidateError {}

pub fn validate_command(command: &str) -> Result<(), CandidateError> {
    if command.trim().is_empty() {
        return Err(CandidateError::EmptyCommand);
    }
    if command.len() > MAX_COMMAND_BYTES {
        return Err(CandidateError::CommandTooLong);
    }
    if command.chars().any(char::is_control) {
        return Err(CandidateError::MultilineOrNul);
    }
    Ok(())
}

pub fn validate_explanation(explanation: &str) -> Result<(), CandidateError> {
    if explanation.trim().is_empty() {
        return Err(CandidateError::EmptyExplanation);
    }
    if explanation.len() > MAX_EXPLANATION_BYTES {
        return Err(CandidateError::ExplanationTooLong);
    }
    if explanation.chars().any(char::is_control) {
        return Err(CandidateError::ExplanationControlCharacter);
    }
    Ok(())
}

pub fn deduplicate_and_rank(mut candidates: Vec<CommandCandidate>) -> Vec<CommandCandidate> {
    candidates.sort_by(compare_candidates);
    let mut seen = HashSet::new();
    candidates.retain(|candidate| seen.insert(candidate.command.clone()));
    candidates
}

fn compare_candidates(left: &CommandCandidate, right: &CommandCandidate) -> Ordering {
    right
        .ranking_score()
        .cmp(&left.ranking_score())
        .then_with(|| left.command.cmp(&right.command))
}

pub fn qualified_local_candidate(candidates: &[CommandCandidate]) -> Option<&CommandCandidate> {
    let top = candidates.first()?;
    if !top.source.is_local() || top.confidence < LOCAL_CONFIDENCE_THRESHOLD {
        return None;
    }
    if let Some(second) = candidates.get(1) {
        if top.ranking_score() - second.ranking_score() < LOCAL_WINNER_MARGIN {
            return None;
        }
    }
    Some(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(command: &str, confidence: u16, priority: i32) -> CommandCandidate {
        CommandCandidate::new(
            command.to_owned(),
            "test explanation".to_owned(),
            CandidateSource::Local(LocalSource::BundledRule("test".to_owned())),
            confidence,
            priority,
            0,
            RiskLevel::Normal,
        )
        .unwrap()
    }

    #[test]
    fn command_validation_rejects_protocol_breakers() {
        assert_eq!(validate_command(""), Err(CandidateError::EmptyCommand));
        assert_eq!(
            validate_command("echo ok\nmalicious"),
            Err(CandidateError::MultilineOrNul)
        );
        assert_eq!(
            validate_command("echo \0"),
            Err(CandidateError::MultilineOrNul)
        );
        assert_eq!(
            validate_command("echo \u{1b}[31mspoofed"),
            Err(CandidateError::MultilineOrNul)
        );
        assert_eq!(
            validate_explanation("safe-looking\u{1b}[2J"),
            Err(CandidateError::ExplanationControlCharacter)
        );
    }

    #[test]
    fn ranking_is_deterministic_and_deduplicates() {
        let ranked = deduplicate_and_rank(vec![
            local("echo b", 950, 10),
            local("echo a", 950, 10),
            local("echo a", 900, 1),
        ]);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].command, "echo a");
        assert_eq!(ranked[1].command, "echo b");
    }

    #[test]
    fn qualification_requires_threshold_and_margin() {
        let low = vec![local("echo low", 899, 10)];
        assert!(qualified_local_candidate(&low).is_none());

        let ambiguous =
            deduplicate_and_rank(vec![local("echo one", 950, 10), local("echo two", 925, 10)]);
        assert!(qualified_local_candidate(&ambiguous).is_none());

        let clear =
            deduplicate_and_rank(vec![local("echo one", 990, 10), local("echo two", 900, 10)]);
        assert_eq!(
            qualified_local_candidate(&clear).map(|candidate| candidate.command.as_str()),
            Some("echo one")
        );

        let adaptive = CommandCandidate::new(
            "echo adaptive".to_owned(),
            "adaptive explanation".to_owned(),
            CandidateSource::Local(LocalSource::Adaptive {
                provider: "usage".to_owned(),
                operator: "subcommand-typo".to_owned(),
                executable: "example".to_owned(),
            }),
            950,
            10,
            0,
            RiskLevel::Normal,
        )
        .unwrap();
        assert_eq!(
            qualified_local_candidate(&[adaptive]).map(|candidate| candidate.command.as_str()),
            Some("echo adaptive")
        );
    }
}
