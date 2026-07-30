use crate::candidate::CommandCandidate;
use crate::i18n::{Message, Translator};
use crate::policy::Confirmation;
use std::fmt;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};

pub trait UserInterface {
    fn render_candidates(&mut self, candidates: &[CommandCandidate]);
    fn select_candidate(&mut self, count: usize) -> Result<Option<usize>, UiError>;
    fn confirm(
        &mut self,
        confirmation: Confirmation,
        candidate: &CommandCandidate,
    ) -> Result<bool, UiError>;
}

pub struct TerminalUi {
    translator: Translator,
}

impl TerminalUi {
    pub fn new(translator: Translator) -> Self {
        Self { translator }
    }

    pub fn confirm_management(&mut self, message: &str) -> Result<bool, UiError> {
        let answer = prompt(message)?;
        Ok(is_affirmative(&answer))
    }
}

impl Default for TerminalUi {
    fn default() -> Self {
        Self::new(Translator::english())
    }
}

impl UserInterface for TerminalUi {
    fn render_candidates(&mut self, candidates: &[CommandCandidate]) {
        for (index, candidate) in candidates.iter().enumerate() {
            let source = self.translator.source_label(&candidate.source);
            let risk = self.translator.risk_label(candidate.risk);
            eprintln!(
                "\n{}\n{}\n{}\n{}\n{}",
                self.translator
                    .message(Message::CandidateHeading(index + 1)),
                self.translator
                    .message(Message::CandidateCommand(&candidate.command)),
                self.translator
                    .message(Message::CandidateExplanation(&candidate.explanation)),
                self.translator.message(Message::CandidateSource(&source)),
                self.translator.message(Message::CandidateRisk(risk)),
            );
            for reason in &candidate.risk_reasons {
                let reason = self.translator.risk_reason(*reason);
                eprintln!(
                    "{}",
                    self.translator
                        .message(Message::CandidateRiskReason(reason))
                );
            }
        }
    }

    fn select_candidate(&mut self, count: usize) -> Result<Option<usize>, UiError> {
        if count <= 1 {
            return Ok(Some(0));
        }
        let input = prompt(&self.translator.message(Message::SelectCandidate(count)))?;
        if input.trim().is_empty() {
            return Ok(None);
        }
        let selection = input.trim().parse::<usize>().map_err(|_| {
            UiError::InvalidInput(self.translator.message(Message::SelectionNumber))
        })?;
        if !(1..=count).contains(&selection) {
            return Err(UiError::InvalidInput(
                self.translator.message(Message::SelectionRange(count)),
            ));
        }
        Ok(Some(selection - 1))
    }

    fn confirm(
        &mut self,
        confirmation: Confirmation,
        candidate: &CommandCandidate,
    ) -> Result<bool, UiError> {
        let message = match confirmation {
            Confirmation::NormalAi => Message::ConfirmNormal(&candidate.command),
            Confirmation::HighRisk => Message::ConfirmHighRisk(&candidate.command),
            Confirmation::FinalHighRiskAi => Message::ConfirmFinalHighRisk(&candidate.command),
        };
        let answer = prompt(&self.translator.message(message))?;
        Ok(is_affirmative(&answer))
    }
}

fn is_affirmative(answer: &str) -> bool {
    let answer = answer.trim().to_ascii_lowercase();
    matches!(answer.as_str(), "y" | "yes" | "是" | "确认")
}

#[derive(Debug)]
pub enum UiError {
    Unavailable,
    Io(std::io::Error),
    InvalidInput(String),
}

impl fmt::Display for UiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str(
                "confirmation requires an interactive controlling terminal; no command was authorized",
            ),
            Self::Io(error) => write!(formatter, "terminal interaction failed: {error}"),
            Self::InvalidInput(message) => write!(formatter, "invalid response: {message}"),
        }
    }
}

impl std::error::Error for UiError {}

fn prompt(message: &str) -> Result<String, UiError> {
    let mut terminal = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|_| UiError::Unavailable)?;
    terminal
        .write_all(message.as_bytes())
        .and_then(|_| terminal.flush())
        .map_err(UiError::Io)?;
    let reader_file = terminal.try_clone().map_err(UiError::Io)?;
    let mut reader = BufReader::new(reader_file);
    let mut input = String::new();
    let bytes = reader.read_line(&mut input).map_err(UiError::Io)?;
    if bytes == 0 {
        return Err(UiError::Unavailable);
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_is_default_cancel_and_has_no_fixed_phrase_gate() {
        for answer in ["", "n", "no", "cancel", "取消", "RUN HIGH RISK COMMAND"] {
            assert!(!is_affirmative(answer), "{answer:?} must cancel");
        }
        for answer in ["y", "yes", "Y", "是", "确认"] {
            assert!(is_affirmative(answer), "{answer:?} must confirm");
        }
    }
}
