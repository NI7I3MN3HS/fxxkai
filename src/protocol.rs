use crate::candidate::{validate_command, CandidateError};
use std::io::{self, Write};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthorizedAction(String);

impl AuthorizedAction {
    pub fn new(command: String) -> Result<Self, CandidateError> {
        validate_command(&command)?;
        Ok(Self(command))
    }

    pub fn command(&self) -> &str {
        &self.0
    }

    pub fn write_stdout(&self) -> io::Result<()> {
        let mut stdout = io::stdout().lock();
        stdout.write_all(self.0.as_bytes())?;
        stdout.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_rejects_a_second_line() {
        assert!(AuthorizedAction::new("echo safe\nprintf unsafe".to_owned()).is_err());
    }
}
