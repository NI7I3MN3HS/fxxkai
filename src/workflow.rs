use crate::adaptive::AdaptiveSettings;
use crate::ai::{AiError, AiProvider};
use crate::candidate::{qualified_local_candidate, CandidateSource, CommandCandidate, RiskLevel};
use crate::context::{CommandContext, InvocationMode};
use crate::i18n::{Message, Translator};
use crate::local;
use crate::policy::policy_for;
use crate::protocol::AuthorizedAction;
use crate::risk::{self, RiskReason};
use crate::ui::{UiError, UserInterface};
use std::fmt;

pub struct Workflow<'a, P, U> {
    provider: &'a P,
    ui: &'a mut U,
    translator: Translator,
    adaptive_settings: AdaptiveSettings,
}

impl<'a, P, U> Workflow<'a, P, U>
where
    P: AiProvider,
    U: UserInterface,
{
    pub fn new(provider: &'a P, ui: &'a mut U) -> Self {
        Self::with_translator(provider, ui, Translator::english())
    }

    pub fn with_translator(provider: &'a P, ui: &'a mut U, translator: Translator) -> Self {
        Self::with_translator_and_adaptive(
            provider,
            ui,
            translator,
            AdaptiveSettings {
                enabled: false,
                completions: false,
            },
        )
    }

    pub fn with_translator_and_adaptive(
        provider: &'a P,
        ui: &'a mut U,
        translator: Translator,
        adaptive_settings: AdaptiveSettings,
    ) -> Self {
        Self {
            provider,
            ui,
            translator,
            adaptive_settings,
        }
    }

    pub fn run(&mut self, context: &CommandContext) -> Result<AuthorizedAction, WorkflowError> {
        match &context.mode {
            InvocationMode::FixPrevious => self.run_fix(context),
            InvocationMode::Generate { intent } => {
                if intent.trim().is_empty() {
                    return Err(WorkflowError::InvalidInvocation(
                        self.translator.message(Message::IntentEmpty),
                    ));
                }
                let candidates = self.provider.candidates(context)?;
                self.authorize(candidates)
            }
        }
    }

    fn run_fix(&mut self, context: &CommandContext) -> Result<AuthorizedAction, WorkflowError> {
        let previous = context.previous_command.as_deref().ok_or_else(|| {
            WorkflowError::InvalidInvocation(
                self.translator.message(Message::PreviousCommandMissing),
            )
        })?;
        if previous.trim().is_empty() {
            return Err(WorkflowError::InvalidInvocation(
                self.translator.message(Message::PreviousCommandEmpty),
            ));
        }
        if context.previous_exit_code == Some(0) {
            return Err(WorkflowError::InvalidInvocation(
                self.translator.message(Message::PreviousCommandSucceeded),
            ));
        }
        if context.previous_exit_code.is_none() {
            return Err(WorkflowError::InvalidInvocation(
                self.translator.message(Message::PreviousStatusMissing),
            ));
        }
        let first = previous
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(['\'', '"']);
        if matches!(first, "fuck" | "fxxkai") {
            return Err(WorkflowError::InvalidInvocation(
                self.translator.message(Message::RefuseSelfCorrection),
            ));
        }

        let local = local::evaluate(context, self.translator, self.adaptive_settings);
        if let Some(candidate) = qualified_local_candidate(&local).cloned() {
            return self.authorize(vec![candidate]);
        }
        let candidates = self.provider.candidates(context)?;
        self.authorize(candidates)
    }

    fn authorize(
        &mut self,
        mut candidates: Vec<CommandCandidate>,
    ) -> Result<AuthorizedAction, WorkflowError> {
        if candidates.is_empty() {
            return Err(WorkflowError::NoCandidate);
        }
        for candidate in &mut candidates {
            let assessment = risk::classify(&candidate.command);
            candidate.risk = candidate.risk_hint.max(assessment.level);
            candidate.risk_reasons = assessment.reasons;
            if candidate.risk_hint == RiskLevel::High && candidate.risk_reasons.is_empty() {
                candidate.risk_reasons.push(RiskReason::SourceHighRiskHint);
            }
        }
        self.ui.render_candidates(&candidates);
        let selected = if candidates.len() == 1 {
            0
        } else {
            self.ui
                .select_candidate(candidates.len())?
                .ok_or(WorkflowError::Cancelled)?
        };
        let candidate = candidates.get(selected).ok_or_else(|| {
            WorkflowError::InvalidInvocation(
                self.translator.message(Message::CandidateSelectionRange),
            )
        })?;
        let policy = policy_for(&candidate.source, candidate.risk);
        if policy.may_auto_execute {
            if let CandidateSource::Local(source) = &candidate.source {
                eprintln!(
                    "{}",
                    self.translator
                        .message(Message::ApplyingLocalRule(source.identifier()))
                );
            }
        }
        for confirmation in policy.confirmations {
            if !self.ui.confirm(*confirmation, candidate)? {
                return Err(WorkflowError::Cancelled);
            }
        }
        AuthorizedAction::new(candidate.command.clone()).map_err(|error| {
            WorkflowError::InvalidCandidate(self.translator.candidate_error(&error))
        })
    }
}

#[derive(Debug)]
pub enum WorkflowError {
    Ai(AiError),
    Ui(UiError),
    InvalidInvocation(String),
    InvalidCandidate(String),
    NoCandidate,
    Cancelled,
}

impl fmt::Display for WorkflowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ai(error) => write!(formatter, "{error}"),
            Self::Ui(error) => write!(formatter, "{error}"),
            Self::InvalidInvocation(message) => formatter.write_str(message),
            Self::InvalidCandidate(message) => write!(
                formatter,
                "candidate failed local validation ({message}); no command was authorized"
            ),
            Self::NoCandidate => formatter
                .write_str("no qualified command candidate was found; no command was authorized"),
            Self::Cancelled => formatter.write_str("cancelled; no command was authorized"),
        }
    }
}

impl std::error::Error for WorkflowError {}

impl From<AiError> for WorkflowError {
    fn from(error: AiError) -> Self {
        Self::Ai(error)
    }
}

impl From<UiError> for WorkflowError {
    fn from(error: UiError) -> Self {
        Self::Ui(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candidate::CandidateSource;
    use crate::context::{OsFamily, OutputSource, ShellKind};
    use crate::policy::Confirmation;
    use std::cell::Cell;
    use std::path::PathBuf;

    struct FakeProvider {
        calls: Cell<usize>,
        candidates: Vec<CommandCandidate>,
    }

    impl AiProvider for FakeProvider {
        fn name(&self) -> &str {
            "fake"
        }

        fn candidates(&self, _context: &CommandContext) -> Result<Vec<CommandCandidate>, AiError> {
            self.calls.set(self.calls.get() + 1);
            Ok(self.candidates.clone())
        }
    }

    #[derive(Default)]
    struct FakeUi {
        confirmations: Vec<Confirmation>,
        answers: Vec<bool>,
        selections: Vec<Option<usize>>,
        rendered: usize,
    }

    impl UserInterface for FakeUi {
        fn render_candidates(&mut self, candidates: &[CommandCandidate]) {
            self.rendered += candidates.len();
        }

        fn select_candidate(&mut self, _count: usize) -> Result<Option<usize>, UiError> {
            Ok(if self.selections.is_empty() {
                None
            } else {
                self.selections.remove(0)
            })
        }

        fn confirm(
            &mut self,
            confirmation: Confirmation,
            _candidate: &CommandCandidate,
        ) -> Result<bool, UiError> {
            self.confirmations.push(confirmation);
            Ok(if self.answers.is_empty() {
                false
            } else {
                self.answers.remove(0)
            })
        }
    }

    fn candidate(command: &str) -> CommandCandidate {
        CommandCandidate::new(
            command.to_owned(),
            "Generated for the test.".to_owned(),
            CandidateSource::Ai("fake".to_owned()),
            700,
            0,
            0,
            RiskLevel::Normal,
        )
        .unwrap()
    }

    fn fix_context(command: &str, output: Option<&str>) -> CommandContext {
        CommandContext {
            mode: InvocationMode::FixPrevious,
            previous_command: Some(command.to_owned()),
            previous_exit_code: Some(1),
            output: output.map(ToOwned::to_owned),
            output_source: if output.is_some() {
                OutputSource::ExplicitStdin
            } else {
                OutputSource::Unavailable
            },
            cwd: PathBuf::from("/tmp"),
            shell: ShellKind::Bash,
            os: OsFamily::Linux,
            package_manager: None,
            available_executables: vec!["git".to_owned()],
        }
    }

    fn generate_context() -> CommandContext {
        let mut context = fix_context("unused", None);
        context.mode = InvocationMode::Generate {
            intent: "-- list 文件".to_owned(),
        };
        context.previous_command = None;
        context.previous_exit_code = None;
        context
    }

    #[test]
    fn qualified_normal_local_fix_skips_ai_and_confirmation() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("echo should-not-run")],
        };
        let mut ui = FakeUi::default();
        let action = Workflow::new(&provider, &mut ui)
            .run(&fix_context("gti status", None))
            .unwrap();
        assert_eq!(action.command(), "git status");
        assert_eq!(provider.calls.get(), 0);
        assert!(ui.confirmations.is_empty());
    }

    #[test]
    fn local_miss_invokes_ai_once_and_needs_normal_confirmation() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("ls -la")],
        };
        let mut ui = FakeUi {
            answers: vec![true],
            ..FakeUi::default()
        };
        let action = Workflow::new(&provider, &mut ui)
            .run(&fix_context("unknown-command", None))
            .unwrap();
        assert_eq!(action.command(), "ls -la");
        assert_eq!(provider.calls.get(), 1);
        assert_eq!(ui.confirmations, vec![Confirmation::NormalAi]);
    }

    #[test]
    fn ambiguous_local_candidates_fall_back_once() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("printf fallback")],
        };
        let mut ui = FakeUi {
            answers: vec![true],
            ..FakeUi::default()
        };
        let mut context = fix_context("gtt status", None);
        context.available_executables = vec!["git".to_owned(), "gti".to_owned()];
        let action = Workflow::new(&provider, &mut ui).run(&context).unwrap();
        assert_eq!(action.command(), "printf fallback");
        assert_eq!(provider.calls.get(), 1);
    }

    #[test]
    fn normal_ai_cancel_never_authorizes() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("echo should-not-run")],
        };
        let mut ui = FakeUi {
            answers: vec![false],
            ..FakeUi::default()
        };
        let result = Workflow::new(&provider, &mut ui).run(&generate_context());
        assert!(matches!(result, Err(WorkflowError::Cancelled)));
    }

    #[test]
    fn high_risk_ai_requires_both_confirmations_and_can_cancel_at_either() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("rm -rf ./generated")],
        };
        let mut cancel_first = FakeUi {
            answers: vec![false],
            ..FakeUi::default()
        };
        assert!(matches!(
            Workflow::new(&provider, &mut cancel_first).run(&generate_context()),
            Err(WorkflowError::Cancelled)
        ));
        assert_eq!(cancel_first.confirmations, vec![Confirmation::NormalAi]);

        let mut cancel_second = FakeUi {
            answers: vec![true, false],
            ..FakeUi::default()
        };
        assert!(matches!(
            Workflow::new(&provider, &mut cancel_second).run(&generate_context()),
            Err(WorkflowError::Cancelled)
        ));
        assert_eq!(
            cancel_second.confirmations,
            vec![Confirmation::NormalAi, Confirmation::FinalHighRiskAi]
        );

        let mut approve = FakeUi {
            answers: vec![true, true],
            ..FakeUi::default()
        };
        let action = Workflow::new(&provider, &mut approve)
            .run(&generate_context())
            .unwrap();
        assert_eq!(action.command(), "rm -rf ./generated");
    }

    #[test]
    fn high_risk_local_requires_one_risk_confirmation() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("unused")],
        };
        let mut ui = FakeUi {
            answers: vec![true],
            ..FakeUi::default()
        };
        let action = Workflow::new(&provider, &mut ui)
            .run(&fix_context(
                "apt install example",
                Some("Could not open lock file: Permission denied; are you root?"),
            ))
            .unwrap();
        assert_eq!(action.command(), "sudo apt install example");
        assert_eq!(ui.confirmations, vec![Confirmation::HighRisk]);
        assert_eq!(provider.calls.get(), 0);
    }

    #[test]
    fn cancelling_high_risk_local_never_authorizes() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("unused")],
        };
        let mut ui = FakeUi {
            answers: vec![false],
            ..FakeUi::default()
        };
        let result = Workflow::new(&provider, &mut ui).run(&fix_context(
            "apt install example",
            Some("Could not open lock file: Permission denied; are you root?"),
        ));
        assert!(matches!(result, Err(WorkflowError::Cancelled)));
        assert_eq!(ui.confirmations, vec![Confirmation::HighRisk]);
        assert_eq!(provider.calls.get(), 0);
    }

    #[test]
    fn candidate_selection_is_not_execution_confirmation() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("ls"), candidate("pwd")],
        };
        let mut ui = FakeUi {
            answers: vec![true],
            selections: vec![Some(1)],
            ..FakeUi::default()
        };
        let action = Workflow::new(&provider, &mut ui)
            .run(&generate_context())
            .unwrap();
        assert_eq!(action.command(), "pwd");
        assert_eq!(ui.confirmations.len(), 1);
    }

    #[test]
    fn presentation_language_never_changes_authorized_command_bytes() {
        let provider = FakeProvider {
            calls: Cell::new(0),
            candidates: vec![candidate("printf '%s' 文件")],
        };
        let mut english_ui = FakeUi {
            answers: vec![true],
            ..FakeUi::default()
        };
        let english = Workflow::with_translator(
            &provider,
            &mut english_ui,
            Translator::for_language(crate::i18n::Language::En),
        )
        .run(&generate_context())
        .unwrap();

        let mut chinese_ui = FakeUi {
            answers: vec![true],
            ..FakeUi::default()
        };
        let chinese = Workflow::with_translator(
            &provider,
            &mut chinese_ui,
            Translator::for_language(crate::i18n::Language::ZhCn),
        )
        .run(&generate_context())
        .unwrap();
        assert_eq!(english.command().as_bytes(), chinese.command().as_bytes());
    }
}
