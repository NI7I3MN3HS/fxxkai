use crate::candidate::CommandCandidate;
use crate::policy::{Confirmation, HIGH_RISK_PHRASE};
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

#[derive(Default)]
pub struct TerminalUi;

impl UserInterface for TerminalUi {
    fn render_candidates(&mut self, candidates: &[CommandCandidate]) {
        for (index, candidate) in candidates.iter().enumerate() {
            eprintln!(
                "\nCandidate {}:\n  command: {}\n  explanation: {}\n  source: {}\n  risk: {}",
                index + 1,
                candidate.command,
                candidate.explanation,
                candidate.source.label(),
                candidate.risk.as_str(),
            );
            for reason in &candidate.risk_reasons {
                eprintln!("  risk reason: {reason}");
            }
        }
    }

    fn select_candidate(&mut self, count: usize) -> Result<Option<usize>, UiError> {
        if count <= 1 {
            return Ok(Some(0));
        }
        let input = prompt(&format!("Select a candidate [1-{count}] (empty cancels): "))?;
        if input.trim().is_empty() {
            return Ok(None);
        }
        let selection = input
            .trim()
            .parse::<usize>()
            .map_err(|_| UiError::InvalidInput("selection must be a number".to_owned()))?;
        if !(1..=count).contains(&selection) {
            return Err(UiError::InvalidInput(format!(
                "selection must be between 1 and {count}"
            )));
        }
        Ok(Some(selection - 1))
    }

    fn confirm(
        &mut self,
        confirmation: Confirmation,
        candidate: &CommandCandidate,
    ) -> Result<bool, UiError> {
        match confirmation {
            Confirmation::NormalAi => {
                let answer = prompt(&format!("Execute exactly `{}`? [y/N]: ", candidate.command))?;
                Ok(matches!(
                    answer.trim().to_ascii_lowercase().as_str(),
                    "y" | "yes"
                ))
            }
            Confirmation::HighRisk => {
                let answer = prompt(&format!(
                    "HIGH RISK: execute exactly `{}`? Type `yes` to continue: ",
                    candidate.command
                ))?;
                Ok(answer.trim() == "yes")
            }
            Confirmation::ExplicitHighRiskAi => {
                let answer = prompt(&format!(
                    "FINAL HIGH-RISK CONFIRMATION: type `{HIGH_RISK_PHRASE}`: "
                ))?;
                Ok(answer.trim() == HIGH_RISK_PHRASE)
            }
        }
    }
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
