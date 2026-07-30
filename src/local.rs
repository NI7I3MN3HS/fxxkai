use crate::adaptive::{self, AdaptiveSettings};
use crate::candidate::{deduplicate_and_rank, CommandCandidate};
use crate::context::CommandContext;
use crate::i18n::Translator;
use crate::rules;

pub fn evaluate(
    context: &CommandContext,
    translator: Translator,
    adaptive_settings: AdaptiveSettings,
) -> Vec<CommandCandidate> {
    let mut candidates = rules::evaluate_with_translator(context, translator);
    candidates.extend(adaptive::evaluate(context, translator, adaptive_settings));
    deduplicate_and_rank(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{InvocationMode, OsFamily, OutputSource, ShellKind};
    use std::path::PathBuf;

    #[test]
    fn disabled_adaptive_engine_preserves_reviewed_local_rules() {
        let context = CommandContext {
            mode: InvocationMode::FixPrevious,
            previous_command: Some("gti status".to_owned()),
            previous_exit_code: Some(1),
            output: None,
            output_source: OutputSource::Unavailable,
            cwd: PathBuf::from("/tmp"),
            shell: ShellKind::Bash,
            os: OsFamily::Linux,
            package_manager: None,
            available_executables: vec!["git".to_owned()],
        };
        let candidates = evaluate(
            &context,
            Translator::english(),
            AdaptiveSettings {
                enabled: false,
                completions: false,
            },
        );
        assert_eq!(candidates[0].command, "git status");
    }
}
