use crate::cache::CacheStore;
use crate::candidate::{
    deduplicate_and_rank, qualified_local_candidate, CandidateSource, CommandCandidate,
    LocalSource, RiskLevel,
};
use crate::capability::{
    CapabilitySource, CommandSpec, Completeness, Effect, Evidence, ExecutableFingerprint,
    OptionSpec, ToolManifest,
};
use crate::command::{shell_quote, ParsedInvocation};
use crate::completion::{
    CompletionCandidate, CompletionRequest, CompletionResult, ContextualCompletionProvider,
    FishCompletionProvider,
};
use crate::context::CommandContext;
use crate::discovery::{discover, DiscoveryRequest, DiscoveryResult};
use crate::i18n::Translator;
use crate::probe::SystemProbeRunner;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_ADAPTIVE_SUGGESTIONS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdaptiveSettings {
    pub enabled: bool,
    pub completions: bool,
}

impl Default for AdaptiveSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            completions: true,
        }
    }
}

pub fn evaluate(
    context: &CommandContext,
    translator: Translator,
    settings: AdaptiveSettings,
) -> Vec<CommandCandidate> {
    if !settings.enabled {
        return Vec::new();
    }
    let Some(raw) = context.previous_command.as_deref() else {
        return Vec::new();
    };
    let Ok(parsed) = ParsedInvocation::parse(raw) else {
        return Vec::new();
    };
    let mut candidates = executable_typo_candidates(context, &parsed, translator);
    let Some(executable) = resolve_executable(&parsed.executable.name, &context.cwd) else {
        return deduplicate_and_rank(candidates);
    };
    let runner = SystemProbeRunner;
    let cache = CacheStore::open_default().ok();
    let discovery = discover(
        &DiscoveryRequest {
            executable: executable.clone(),
            executable_name: parsed.executable.name.clone(),
            validated_ancestors: likely_ancestors(&parsed),
            cwd: context.cwd.clone(),
            locale: translator.language().as_str().to_owned(),
        },
        &runner,
        cache.as_ref(),
    );
    let manifest = match discovery {
        DiscoveryResult::Found(manifest) => Some(manifest),
        DiscoveryResult::Unsupported
        | DiscoveryResult::TimedOut
        | DiscoveryResult::Malformed
        | DiscoveryResult::Oversized
        | DiscoveryResult::SpawnFailed => None,
    };
    if let Some(manifest) = manifest.as_deref() {
        candidates.extend(evaluate_manifest(context, translator, manifest));
    }
    let ranked = deduplicate_and_rank(candidates);
    if qualified_local_candidate(&ranked).is_some()
        || !settings.completions
        || context.shell != crate::context::ShellKind::Fish
    {
        return ranked;
    }
    let provider = FishCompletionProvider::detect(&runner);
    let completion = provider.complete(&CompletionRequest {
        shell: context.shell,
        command_line: raw.to_owned(),
        cwd: context.cwd.clone(),
        enabled: settings.completions,
    });
    let mut candidates = ranked;
    let contextual_manifest =
        if manifest.is_none() && matches!(&completion, CompletionResult::Candidates(_)) {
            contextual_only_manifest(
                &executable,
                &parsed.executable.name,
                translator.language().as_str(),
            )
        } else {
            None
        };
    if let Some(manifest) = manifest.as_deref().or(contextual_manifest.as_ref()) {
        candidates.extend(dynamic_argument_candidates(
            context,
            &parsed,
            translator,
            manifest,
            &completion,
        ));
    }
    deduplicate_and_rank(candidates)
}

fn contextual_only_manifest(
    executable: &Path,
    executable_name: &str,
    locale: &str,
) -> Option<ToolManifest> {
    let fingerprint = ExecutableFingerprint::capture(executable).ok()?;
    let root = CommandSpec::empty(
        executable_name,
        Evidence::new(CapabilitySource::FishCompletion, 960),
    );
    Some(ToolManifest::new(fingerprint, locale, root))
}

pub fn evaluate_manifest(
    context: &CommandContext,
    translator: Translator,
    manifest: &ToolManifest,
) -> Vec<CommandCandidate> {
    let Some(raw) = context.previous_command.as_deref() else {
        return Vec::new();
    };
    let Ok(parsed) = ParsedInvocation::parse(raw) else {
        return Vec::new();
    };
    if parsed.executable.name != manifest.root.name {
        return Vec::new();
    }
    let mut suggestions = Vec::new();
    suggestions.extend(subcommand_typo(&parsed, manifest));
    suggestions.extend(option_typo(&parsed, manifest));
    suggestions.extend(option_placement(context, &parsed, manifest));
    suggestions.extend(missing_separator(&parsed, manifest));
    suggestions.extend(duplicate_token(&parsed, manifest));
    suggestions.extend(emitted_suggestions(context, &parsed, manifest));
    suggestions.truncate(MAX_ADAPTIVE_SUGGESTIONS);
    suggestions
        .into_iter()
        .filter_map(|suggestion| {
            candidate_from_suggestion(
                &parsed,
                manifest,
                translator,
                suggestion,
                EligibilityMode::Static,
            )
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Suggestion {
    command: String,
    operator: &'static str,
    original: String,
    replacement: String,
    confidence: u16,
    priority: i32,
    specificity: u16,
    strict_grammar: bool,
}

#[derive(Clone, Copy)]
enum EligibilityMode {
    Static,
    ContextualArgument,
}

fn candidate_from_suggestion(
    original: &ParsedInvocation<'_>,
    manifest: &ToolManifest,
    translator: Translator,
    suggestion: Suggestion,
    mode: EligibilityMode,
) -> Option<CommandCandidate> {
    let parsed = ParsedInvocation::parse(&suggestion.command).ok()?;
    if !auto_eligible(original, &parsed, manifest, &suggestion, mode) {
        return None;
    }
    let effect = validate_grammar(
        &parsed,
        manifest,
        !suggestion.strict_grammar,
        matches!(mode, EligibilityMode::ContextualArgument),
    )?;
    let risk_hint = if effect >= Effect::Write {
        RiskLevel::High
    } else {
        RiskLevel::Normal
    };
    let provider = manifest.root.evidence.source.as_str().to_owned();
    CommandCandidate::new(
        suggestion.command,
        translator.adaptive_explanation(
            suggestion.operator,
            &suggestion.original,
            &suggestion.replacement,
        ),
        CandidateSource::Local(LocalSource::Adaptive {
            provider,
            operator: suggestion.operator.to_owned(),
            executable: manifest.root.name.clone(),
        }),
        suggestion.confidence.min(manifest.root.evidence.confidence),
        suggestion.priority,
        suggestion.specificity,
        risk_hint,
    )
    .ok()
}

fn auto_eligible(
    original: &ParsedInvocation<'_>,
    candidate: &ParsedInvocation<'_>,
    manifest: &ToolManifest,
    suggestion: &Suggestion,
    mode: EligibilityMode,
) -> bool {
    if suggestion.operator != "executable-typo" && !original.same_execution_target(candidate) {
        return false;
    }
    if suggestion.operator == "executable-typo"
        && original.wrapper_signature() != candidate.wrapper_signature()
    {
        return false;
    }
    let original_tokens = original
        .tokens
        .iter()
        .map(|token| token.value.as_str())
        .collect::<Vec<_>>();
    let candidate_tokens = candidate
        .tokens
        .iter()
        .map(|token| token.value.as_str())
        .collect::<Vec<_>>();
    let edit_is_bounded = match suggestion.operator {
        "missing-separator" => token_edit_distance(&original_tokens, &candidate_tokens, 2) <= 2,
        "option-placement" => {
            let mut original_sorted = original_tokens.clone();
            let mut candidate_sorted = candidate_tokens.clone();
            original_sorted.sort_unstable();
            candidate_sorted.sort_unstable();
            original_sorted == candidate_sorted
        }
        _ => token_edit_distance(&original_tokens, &candidate_tokens, 1) <= 1,
    };
    if !edit_is_bounded {
        return false;
    }
    validate_grammar(
        candidate,
        manifest,
        !suggestion.strict_grammar,
        matches!(mode, EligibilityMode::ContextualArgument),
    )
    .is_some()
}

fn executable_typo_candidates(
    context: &CommandContext,
    parsed: &ParsedInvocation<'_>,
    translator: Translator,
) -> Vec<CommandCandidate> {
    let original = &parsed.executable.name;
    if original.contains('/')
        || original.chars().count() < 2
        || context
            .available_executables
            .binary_search(original)
            .is_ok()
    {
        return Vec::new();
    }
    let maximum = scaled_distance_limit(original);
    let mut matches = context
        .available_executables
        .iter()
        .filter_map(|candidate| {
            let distance = edit_distance_bounded(original, candidate, maximum)?;
            (distance > 0).then_some((distance, candidate))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(right.1)));
    let Some(best) = matches.first().map(|item| item.0) else {
        return Vec::new();
    };
    matches
        .into_iter()
        .take_while(|(distance, _)| *distance == best)
        .take(4)
        .filter_map(|(distance, replacement)| {
            let command =
                parsed.replace(parsed.executable.token_index, &shell_quote(replacement))?;
            let reparsed = ParsedInvocation::parse(&command).ok()?;
            if parsed.wrapper_signature() != reparsed.wrapper_signature() {
                return None;
            }
            CommandCandidate::new(
                command,
                translator.adaptive_explanation("executable-typo", original, replacement),
                CandidateSource::Local(LocalSource::Adaptive {
                    provider: "path".to_owned(),
                    operator: "executable-typo".to_owned(),
                    executable: replacement.clone(),
                }),
                if distance == 1 { 970 } else { 920 },
                80,
                30,
                RiskLevel::Normal,
            )
            .ok()
        })
        .collect()
}

fn subcommand_typo(parsed: &ParsedInvocation<'_>, manifest: &ToolManifest) -> Vec<Suggestion> {
    let mut current = &manifest.root;
    let mut chain = vec![current];
    let mut index = parsed.executable.token_index + 1;
    while index < parsed.tokens.len() {
        let value = &parsed.tokens[index].value;
        if value == "--" {
            break;
        }
        if value.starts_with('-') {
            let (name, inline) = split_option(value);
            let Some(option) = find_option(&chain, name) else {
                break;
            };
            if option.takes_value && inline.is_none() {
                index += 1;
            }
            index += 1;
            continue;
        }
        if let Some(child) = current.child(value) {
            current = child;
            chain.push(current);
            index += 1;
            continue;
        }
        if current.completeness != Completeness::Complete || current.subcommands.is_empty() {
            break;
        }
        return close_command_names(current, value)
            .into_iter()
            .filter_map(|(distance, replacement)| {
                Some(Suggestion {
                    command: parsed.replace(index, &shell_quote(&replacement))?,
                    operator: "subcommand-typo",
                    original: value.clone(),
                    replacement,
                    confidence: if distance == 1 { 980 } else { 930 },
                    priority: 104,
                    specificity: 90,
                    strict_grammar: false,
                })
            })
            .collect();
    }
    Vec::new()
}

fn option_typo(parsed: &ParsedInvocation<'_>, manifest: &ToolManifest) -> Vec<Suggestion> {
    let mut suggestions = Vec::new();
    for index in parsed.executable.token_index + 1..parsed.tokens.len() {
        let value = &parsed.tokens[index].value;
        if !value.starts_with('-') || value == "--" {
            continue;
        }
        let Some(state) = command_state_before(parsed, manifest, index) else {
            continue;
        };
        let (name, inline_value) = split_option(value);
        if find_option(&state.chain, name).is_some() {
            continue;
        }
        let mut matches = available_options(&state.chain)
            .into_iter()
            .flat_map(|option| {
                std::iter::once(option.name.as_str())
                    .chain(option.aliases.iter().map(String::as_str))
            })
            .filter_map(|candidate| {
                let distance = edit_distance_bounded(name, candidate, scaled_distance_limit(name))?;
                (distance > 0).then_some((distance, candidate.to_owned()))
            })
            .collect::<Vec<_>>();
        matches.sort();
        let Some(best) = matches.first().map(|item| item.0) else {
            continue;
        };
        for (distance, replacement) in matches
            .into_iter()
            .take_while(|(distance, _)| *distance == best)
            .take(4)
        {
            let replacement_token = inline_value
                .map(|value| format!("{replacement}={value}"))
                .unwrap_or_else(|| replacement.clone());
            if let Some(command) = parsed.replace(index, &shell_quote(&replacement_token)) {
                suggestions.push(Suggestion {
                    command,
                    operator: "option-typo",
                    original: name.to_owned(),
                    replacement,
                    confidence: if distance == 1 { 975 } else { 925 },
                    priority: 103,
                    specificity: 85,
                    strict_grammar: false,
                });
            }
        }
    }
    suggestions
}

fn option_placement(
    context: &CommandContext,
    parsed: &ParsedInvocation<'_>,
    manifest: &ToolManifest,
) -> Vec<Suggestion> {
    let output = context
        .output
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ![
        "unexpected",
        "cannot be used",
        "must be specified",
        "found argument",
        "before the subcommand",
        "after the subcommand",
    ]
    .iter()
    .any(|marker| output.contains(marker))
    {
        return Vec::new();
    }
    let mut suggestions = Vec::new();
    for index in parsed.executable.token_index + 1..parsed.tokens.len() {
        let value = &parsed.tokens[index].value;
        if !value.starts_with('-') || value == "--" || !output.contains(&value.to_ascii_lowercase())
        {
            continue;
        }
        let (name, inline_value) = split_option(value);
        let Some(takes_value) = option_value_shape(&manifest.root, name) else {
            continue;
        };
        if takes_value && inline_value.is_none() {
            continue;
        }
        for destination in parsed.executable.token_index + 1..=parsed.tokens.len() {
            let Some(command) = parsed.relocate_before(index, destination) else {
                continue;
            };
            let Ok(candidate) = ParsedInvocation::parse(&command) else {
                continue;
            };
            if validate_grammar(&candidate, manifest, true, false).is_some() {
                suggestions.push(Suggestion {
                    command,
                    operator: "option-placement",
                    original: value.clone(),
                    replacement: value.clone(),
                    confidence: 950,
                    priority: 99,
                    specificity: 80,
                    strict_grammar: false,
                });
            }
        }
    }
    suggestions
}

fn option_value_shape(command: &CommandSpec, name: &str) -> Option<bool> {
    let mut found = false;
    let mut takes_value = false;
    fn visit(command: &CommandSpec, name: &str, found: &mut bool, takes_value: &mut bool) {
        for option in &command.options {
            if option.matches(name) {
                *found = true;
                *takes_value |= option.takes_value;
            }
        }
        for child in &command.subcommands {
            visit(child, name, found, takes_value);
        }
    }
    visit(command, name, &mut found, &mut takes_value);
    found.then_some(takes_value)
}

fn missing_separator(parsed: &ParsedInvocation<'_>, manifest: &ToolManifest) -> Vec<Suggestion> {
    let mut suggestions = Vec::new();
    for index in parsed.executable.token_index + 1..parsed.tokens.len() {
        let value = &parsed.tokens[index].value;
        let Some(state) = command_state_before(parsed, manifest, index) else {
            continue;
        };
        if value.starts_with('-') {
            for option in available_options(&state.chain) {
                for name in std::iter::once(&option.name).chain(&option.aliases) {
                    if option.takes_value && value.starts_with(name) && value.len() > name.len() {
                        let argument = &value[name.len()..];
                        if argument.starts_with('=') || argument.is_empty() {
                            continue;
                        }
                        let replacement = format!("{name}={argument}");
                        if let Some(command) = parsed.replace(index, &shell_quote(&replacement)) {
                            suggestions.push(Suggestion {
                                command,
                                operator: "missing-separator",
                                original: value.clone(),
                                replacement,
                                confidence: 965,
                                priority: 101,
                                specificity: 95,
                                strict_grammar: false,
                            });
                        }
                    }
                }
            }
            continue;
        }
        if state.current.completeness != Completeness::Complete {
            continue;
        }
        for split in value.char_indices().skip(1).map(|(index, _)| index) {
            let left = &value[..split];
            let right = &value[split..];
            if let Some(child) = state.current.child(left) {
                if child.child(right).is_some() {
                    let replacement = format!("{} {}", shell_quote(left), shell_quote(right));
                    if let Some(command) = parsed.replace(index, &replacement) {
                        suggestions.push(Suggestion {
                            command,
                            operator: "missing-separator",
                            original: value.clone(),
                            replacement: format!("{left} {right}"),
                            confidence: 970,
                            priority: 101,
                            specificity: 100,
                            strict_grammar: false,
                        });
                    }
                }
            }
        }
        for command in &state.current.subcommands {
            for candidate in std::iter::once(&command.name).chain(&command.aliases) {
                if candidate.replace('-', "") == *value && candidate != value {
                    if let Some(new_command) = parsed.replace(index, &shell_quote(candidate)) {
                        suggestions.push(Suggestion {
                            command: new_command,
                            operator: "missing-separator",
                            original: value.clone(),
                            replacement: candidate.clone(),
                            confidence: 970,
                            priority: 101,
                            specificity: 95,
                            strict_grammar: false,
                        });
                    }
                }
            }
        }
    }
    suggestions
}

fn duplicate_token(parsed: &ParsedInvocation<'_>, manifest: &ToolManifest) -> Vec<Suggestion> {
    let mut suggestions = Vec::new();
    for index in parsed.executable.token_index + 1..parsed.tokens.len() {
        let duplicated = parsed
            .tokens
            .get(index.wrapping_sub(1))
            .is_some_and(|previous| previous.value == parsed.tokens[index].value)
            || (index == parsed.executable.token_index + 1
                && parsed.tokens[index].value == parsed.executable.name);
        if !duplicated {
            continue;
        }
        let Some(command) = parsed.remove(index) else {
            continue;
        };
        let Ok(candidate) = ParsedInvocation::parse(&command) else {
            continue;
        };
        if validate_grammar(&candidate, manifest, false, false).is_some() {
            suggestions.push(Suggestion {
                command,
                operator: "duplicate-token",
                original: parsed.tokens[index].value.clone(),
                replacement: String::new(),
                confidence: 975,
                priority: 98,
                specificity: 90,
                strict_grammar: true,
            });
        }
    }
    suggestions
}

fn emitted_suggestions(
    context: &CommandContext,
    parsed: &ParsedInvocation<'_>,
    manifest: &ToolManifest,
) -> Vec<Suggestion> {
    let Some(output) = context.output.as_deref() else {
        return Vec::new();
    };
    extract_emitted_commands(output)
        .into_iter()
        .filter_map(|command| {
            let candidate = ParsedInvocation::parse(&command).ok()?;
            if !parsed.same_execution_target(&candidate)
                || validate_grammar(&candidate, manifest, false, false).is_none()
            {
                return None;
            }
            let replacement = candidate.raw.to_owned();
            Some(Suggestion {
                command,
                operator: "emitted-suggestion",
                original: parsed.raw.to_owned(),
                replacement,
                confidence: 985,
                priority: 108,
                specificity: 110,
                strict_grammar: true,
            })
        })
        .collect()
}

fn dynamic_argument_candidates(
    context: &CommandContext,
    parsed: &ParsedInvocation<'_>,
    translator: Translator,
    manifest: &ToolManifest,
    completion: &CompletionResult,
) -> Vec<CommandCandidate> {
    let CompletionResult::Candidates(completions) = completion else {
        return Vec::new();
    };
    let cursor_is_new = context
        .previous_command
        .as_deref()
        .is_some_and(|command| command.ends_with(char::is_whitespace));
    let original = if cursor_is_new {
        ""
    } else {
        parsed
            .tokens
            .last()
            .map(|token| token.value.as_str())
            .unwrap_or_default()
    };
    let selected = select_contextual_completions(original, completions);
    selected
        .into_iter()
        .filter_map(|(distance, completion)| {
            let replacement = shell_quote(&completion.value);
            let command = if cursor_is_new {
                parsed.insert_after(parsed.tokens.len().checked_sub(1)?, &replacement)?
            } else {
                parsed.replace(parsed.tokens.len().checked_sub(1)?, &replacement)?
            };
            candidate_from_suggestion(
                parsed,
                manifest,
                translator,
                Suggestion {
                    command,
                    operator: "dynamic-argument",
                    original: original.to_owned(),
                    replacement: completion.value.clone(),
                    confidence: if distance <= 1 { 960 } else { 915 },
                    priority: 92,
                    specificity: 75,
                    strict_grammar: false,
                },
                EligibilityMode::ContextualArgument,
            )
        })
        .collect()
}

fn select_contextual_completions<'a>(
    original: &str,
    candidates: &'a [CompletionCandidate],
) -> Vec<(usize, &'a CompletionCandidate)> {
    if candidates.len() == 1 {
        return vec![(0, &candidates[0])];
    }
    let mut matches = candidates
        .iter()
        .filter_map(|candidate| {
            let distance =
                edit_distance_bounded(original, &candidate.value, scaled_distance_limit(original))?;
            Some((distance, candidate))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.value.cmp(&right.1.value))
    });
    let Some(best) = matches.first().map(|item| item.0) else {
        return Vec::new();
    };
    matches
        .into_iter()
        .take_while(|(distance, _)| *distance == best)
        .take(4)
        .collect()
}

struct CommandState<'a> {
    current: &'a CommandSpec,
    chain: Vec<&'a CommandSpec>,
}

fn command_state_before<'a>(
    parsed: &ParsedInvocation<'_>,
    manifest: &'a ToolManifest,
    stop: usize,
) -> Option<CommandState<'a>> {
    let mut current = &manifest.root;
    let mut chain = vec![current];
    let mut index = parsed.executable.token_index + 1;
    while index < stop {
        let value = &parsed.tokens[index].value;
        if value == "--" {
            return Some(CommandState { current, chain });
        }
        if value.starts_with('-') {
            let (name, inline) = split_option(value);
            let option = find_option(&chain, name)?;
            if option.takes_value && inline.is_none() {
                index += 1;
                if index >= stop {
                    return None;
                }
            }
        } else if let Some(child) = current.child(value) {
            current = child;
            chain.push(current);
        }
        index += 1;
    }
    Some(CommandState { current, chain })
}

fn validate_grammar(
    parsed: &ParsedInvocation<'_>,
    manifest: &ToolManifest,
    allow_unknown_arguments: bool,
    contextual_last_argument: bool,
) -> Option<Effect> {
    if parsed.executable.name != manifest.root.name {
        return None;
    }
    let mut current = &manifest.root;
    let mut chain = vec![current];
    let mut effect = current.effect;
    let mut positional_index = 0_usize;
    let mut positional_count = 0_usize;
    let mut index = parsed.executable.token_index + 1;
    let mut after_delimiter = false;
    while index < parsed.tokens.len() {
        let value = &parsed.tokens[index].value;
        if value == "--" && !after_delimiter {
            after_delimiter = true;
            index += 1;
            continue;
        }
        if !after_delimiter && value.starts_with('-') {
            let (name, inline) = split_option(value);
            let contextual_option =
                contextual_last_argument && index + 1 == parsed.tokens.len() && value != "--";
            let Some(option) = find_option(&chain, name) else {
                if contextual_option {
                    index += 1;
                    continue;
                }
                return None;
            };
            effect = effect.max(option.effect);
            match (option.takes_value, inline) {
                (false, Some(_)) => return None,
                (true, Some(argument)) => {
                    if option.value_required && argument.is_empty() {
                        return None;
                    }
                    if !option.value_choices.is_empty()
                        && !option.value_choices.iter().any(|choice| choice == argument)
                    {
                        return None;
                    }
                }
                (true, None) => {
                    index += 1;
                    let argument = parsed.tokens.get(index)?.value.as_str();
                    if !option.value_choices.is_empty()
                        && !option.value_choices.iter().any(|choice| choice == argument)
                    {
                        return None;
                    }
                }
                (false, None) => {}
            }
            index += 1;
            continue;
        }
        if !after_delimiter {
            if let Some(child) = current.child(value) {
                if current.completeness != Completeness::Complete {
                    return None;
                }
                current = child;
                chain.push(current);
                effect = effect.max(current.effect);
                positional_index = 0;
                positional_count = 0;
                index += 1;
                continue;
            }
        }
        let is_contextual = contextual_last_argument && index + 1 == parsed.tokens.len();
        if let Some(argument) = current.positionals.get(positional_index) {
            if !argument.choices.is_empty()
                && !argument.choices.iter().any(|choice| choice == value)
                && !is_contextual
            {
                return None;
            }
            effect = effect.max(argument.effect);
            positional_count += 1;
            if !argument.variadic {
                positional_index += 1;
                positional_count = 0;
            }
        } else if !(allow_unknown_arguments || is_contextual) {
            return None;
        }
        index += 1;
    }
    if current.completeness == Completeness::Complete {
        for (argument_index, argument) in current.positionals.iter().enumerate() {
            if argument.required
                && (argument_index > positional_index
                    || (argument_index == positional_index
                        && (!argument.variadic || positional_count == 0)))
            {
                return None;
            }
        }
    }
    Some(effect)
}

fn find_option<'a>(chain: &[&'a CommandSpec], name: &str) -> Option<&'a OptionSpec> {
    let current = *chain.last()?;
    current.option(name).or_else(|| {
        chain
            .iter()
            .rev()
            .skip(1)
            .flat_map(|command| &command.options)
            .find(|option| option.global && option.matches(name))
    })
}

fn available_options<'a>(chain: &[&'a CommandSpec]) -> Vec<&'a OptionSpec> {
    let mut options = Vec::new();
    if let Some(current) = chain.last() {
        if current.completeness == Completeness::Complete {
            options.extend(&current.options);
        }
    }
    for command in chain.iter().rev().skip(1) {
        if command.completeness == Completeness::Complete {
            options.extend(command.options.iter().filter(|option| option.global));
        }
    }
    options
}

fn split_option(value: &str) -> (&str, Option<&str>) {
    value
        .split_once('=')
        .map_or((value, None), |(name, argument)| (name, Some(argument)))
}

fn close_command_names(command: &CommandSpec, original: &str) -> Vec<(usize, String)> {
    let maximum = scaled_distance_limit(original);
    let mut matches = command
        .subcommands
        .iter()
        .flat_map(|command| std::iter::once(&command.name).chain(&command.aliases))
        .filter_map(|candidate| {
            let distance = edit_distance_bounded(original, candidate, maximum)?;
            (distance > 0).then_some((distance, candidate.clone()))
        })
        .collect::<Vec<_>>();
    matches.sort();
    let Some(best) = matches.first().map(|item| item.0) else {
        return Vec::new();
    };
    matches
        .into_iter()
        .take_while(|(distance, _)| *distance == best)
        .take(4)
        .collect()
}

fn extract_emitted_commands(output: &str) -> Vec<String> {
    let lines = output.lines().take(256).collect::<Vec<_>>();
    let mut results = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        if line.len() > 2_048 {
            continue;
        }
        if let Some((marker, mut value)) = emitted_marker_payload(line) {
            if marker == "did you mean" && value.eq_ignore_ascii_case("this?") {
                value = "";
            }
            if value.is_empty() {
                value = lines
                    .iter()
                    .skip(index + 1)
                    .find(|line| !line.trim().is_empty())
                    .map(|line| line.trim())
                    .unwrap_or_default();
            }
            value = value.trim_start_matches("$ ");
            let candidate = if let Some(quote) = value
                .chars()
                .next()
                .filter(|character| matches!(character, '\'' | '"' | '`'))
            {
                value[quote.len_utf8()..]
                    .find(quote)
                    .map(|end| &value[quote.len_utf8()..quote.len_utf8() + end])
                    .unwrap_or_default()
            } else {
                value
            }
            .trim()
            .trim_end_matches(['.', ',']);
            if !candidate.is_empty()
                && candidate.len() <= crate::candidate::MAX_COMMAND_BYTES
                && seen.insert(candidate.to_owned())
            {
                results.push(candidate.to_owned());
            }
        }
    }
    results
}

fn emitted_marker_payload(line: &str) -> Option<(&'static str, &str)> {
    let mut value = line.trim();
    if let Some((label, remainder)) = value.split_once(':') {
        if matches!(
            label.trim().to_ascii_lowercase().as_str(),
            "error" | "help" | "hint" | "note" | "suggestion" | "warning"
        ) {
            value = remainder.trim_start();
        }
    }
    let lower = value.to_ascii_lowercase();
    for marker in ["did you mean", "run", "use", "try"] {
        let Some(remainder) = lower.strip_prefix(marker) else {
            continue;
        };
        if remainder
            .chars()
            .next()
            .is_some_and(|character| !character.is_whitespace() && !":-?".contains(character))
        {
            continue;
        }
        return Some((
            marker,
            value[marker.len()..]
                .trim_start_matches([' ', ':', '-', '?'])
                .trim(),
        ));
    }
    None
}

fn likely_ancestors(parsed: &ParsedInvocation<'_>) -> Vec<String> {
    parsed.tokens[parsed.executable.token_index + 1..]
        .iter()
        .filter(|token| !token.value.starts_with('-'))
        .take(crate::capability::MAX_MANIFEST_DEPTH)
        .map(|token| token.value.clone())
        .collect()
}

fn resolve_executable(name: &str, cwd: &Path) -> Option<PathBuf> {
    if name.contains('/') {
        let path = PathBuf::from(name);
        let path = if path.is_absolute() {
            path
        } else {
            cwd.join(path)
        };
        return is_executable(&path)
            .then(|| std::fs::canonicalize(path).ok())
            .flatten();
    }
    crate::completion::find_program(name)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn scaled_distance_limit(value: &str) -> usize {
    match value.chars().count() {
        0..=3 => 1,
        4..=7 => 2,
        _ => 3,
    }
}

pub fn edit_distance_bounded(left: &str, right: &str, maximum: usize) -> Option<usize> {
    if maximum >= 1 && is_single_adjacent_transposition(left, right) {
        return Some(1);
    }
    let left_chars = left.chars().collect::<Vec<_>>();
    let right_chars = right.chars().collect::<Vec<_>>();
    if left_chars.len().abs_diff(right_chars.len()) > maximum {
        return None;
    }
    let mut previous = (0..=right_chars.len()).collect::<Vec<_>>();
    for (left_index, left_character) in left_chars.iter().enumerate() {
        let mut current = vec![left_index + 1; right_chars.len() + 1];
        let mut row_minimum = current[0];
        for (right_index, right_character) in right_chars.iter().enumerate() {
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + usize::from(left_character != right_character));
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
    let left = left.chars().collect::<Vec<_>>();
    let right = right.chars().collect::<Vec<_>>();
    if left.len() != right.len() || left.len() < 2 {
        return false;
    }
    let differences = left
        .iter()
        .zip(&right)
        .enumerate()
        .filter_map(|(index, (left, right))| (left != right).then_some(index))
        .collect::<Vec<_>>();
    differences.len() == 2
        && differences[1] == differences[0] + 1
        && left[differences[0]] == right[differences[1]]
        && left[differences[1]] == right[differences[0]]
}

fn token_edit_distance(left: &[&str], right: &[&str], maximum: usize) -> usize {
    if left.len().abs_diff(right.len()) > maximum {
        return maximum + 1;
    }
    let mut previous = (0..=right.len()).collect::<Vec<_>>();
    for (left_index, left_value) in left.iter().enumerate() {
        let mut current = vec![left_index + 1; right.len() + 1];
        for (right_index, right_value) in right.iter().enumerate() {
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + usize::from(left_value != right_value));
        }
        previous = current;
    }
    previous[right.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::{
        ArgumentSpec, CapabilitySource, CommandSpec, Evidence, ExecutableFingerprint, OptionSpec,
    };
    use crate::context::{InvocationMode, OsFamily, OutputSource, ShellKind};

    fn evidence() -> Evidence {
        Evidence {
            source: CapabilitySource::Usage,
            confidence: 990,
            observed_unix_seconds: 1,
        }
    }

    fn option(name: &str, takes_value: bool, effect: Effect) -> OptionSpec {
        OptionSpec {
            name: name.to_owned(),
            aliases: Vec::new(),
            description: None,
            takes_value,
            value_required: takes_value,
            value_choices: Vec::new(),
            global: false,
            effect,
            evidence: evidence(),
        }
    }

    fn command(name: &str) -> CommandSpec {
        CommandSpec {
            name: name.to_owned(),
            aliases: Vec::new(),
            description: None,
            subcommands: Vec::new(),
            options: Vec::new(),
            positionals: Vec::new(),
            effect: Effect::Read,
            evidence: evidence(),
            completeness: Completeness::Complete,
        }
    }

    fn manifest() -> ToolManifest {
        let mut root = command("fixture");
        let mut build = command("build");
        build.aliases.push("b".to_owned());
        build
            .options
            .push(option("--release", false, Effect::Write));
        build.options.push(option("--target", true, Effect::Read));
        let mut config = command("config");
        config.subcommands.push(command("set-value"));
        let mut run = command("run");
        run.positionals.push(ArgumentSpec {
            name: "task".to_owned(),
            required: true,
            variadic: false,
            choices: vec!["compile".to_owned(), "test".to_owned()],
            effect: Effect::Write,
            evidence: evidence(),
        });
        root.subcommands.extend([build, config, run]);
        ToolManifest::new(
            ExecutableFingerprint {
                canonical_path: PathBuf::from("/bin/fixture"),
                length: 1,
                modified_nanos: 2,
                #[cfg(unix)]
                device: 3,
                #[cfg(unix)]
                inode: 4,
            },
            "C",
            root,
        )
    }

    fn context(command: &str, output: Option<&str>) -> CommandContext {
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
            cwd: std::env::current_dir().unwrap(),
            shell: ShellKind::Bash,
            os: OsFamily::Linux,
            package_manager: None,
            available_executables: vec!["fixture".to_owned()],
        }
    }

    fn candidate_for(
        command: &str,
        output: Option<&str>,
        operator: &str,
    ) -> Option<CommandCandidate> {
        evaluate_manifest(
            &context(command, output),
            Translator::english(),
            &manifest(),
        )
        .into_iter()
        .find(|candidate| {
            matches!(
                &candidate.source,
                CandidateSource::Local(LocalSource::Adaptive {
                    operator: candidate_operator,
                    ..
                }) if candidate_operator == operator
            )
        })
    }

    #[test]
    fn subcommand_option_separator_duplicate_and_alias_operators_are_generic() {
        assert_eq!(
            candidate_for("fixture biuld", None, "subcommand-typo")
                .unwrap()
                .command,
            "fixture build"
        );
        assert!(candidate_for("fixture b", None, "subcommand-typo").is_none());
        assert_eq!(
            candidate_for("fixture build --relase", None, "option-typo")
                .unwrap()
                .command,
            "fixture build --release"
        );
        assert_eq!(
            candidate_for("fixture build --targte=x86", None, "option-typo")
                .unwrap()
                .command,
            "fixture build --target=x86"
        );
        assert_eq!(
            candidate_for("fixture configset-value", None, "missing-separator")
                .unwrap()
                .command,
            "fixture config set-value"
        );
        assert_eq!(
            candidate_for("fixture fixture build", None, "duplicate-token")
                .unwrap()
                .command,
            "fixture build"
        );
        let placement = candidate_for(
            "fixture --release build",
            Some("error: --release must be specified after the subcommand"),
            "option-placement",
        )
        .unwrap();
        assert_eq!(placement.command, "fixture build --release");
        assert_eq!(placement.risk_hint, RiskLevel::High);
        assert_eq!(
            candidate_for("fixture build --relase", None, "option-typo")
                .unwrap()
                .risk_hint,
            RiskLevel::High
        );
    }

    #[test]
    fn executable_typos_and_common_cli_names_use_the_same_generic_engine() {
        let mut typo_context = context("fixtuer build", None);
        typo_context.available_executables = vec!["fixture".to_owned()];
        let parsed = ParsedInvocation::parse("fixtuer build").unwrap();
        let executable = executable_typo_candidates(&typo_context, &parsed, Translator::english());
        assert_eq!(executable[0].command, "fixture build");

        for executable in ["git", "cargo", "docker"] {
            let mut tool_manifest = manifest();
            tool_manifest.root.name = executable.to_owned();
            tool_manifest.root.subcommands.clear();
            tool_manifest.root.subcommands.push(command("status"));
            let candidates = evaluate_manifest(
                &context(&format!("{executable} statsu"), None),
                Translator::english(),
                &tool_manifest,
            );
            assert_eq!(candidates[0].command, format!("{executable} status"));
        }
    }

    #[test]
    fn equally_supported_local_edits_remain_ambiguous() {
        let mut ambiguous = manifest();
        ambiguous.root.subcommands.clear();
        ambiguous.root.subcommands.push(command("cat"));
        ambiguous.root.subcommands.push(command("bat"));
        let candidates = evaluate_manifest(
            &context("fixture dat", None),
            Translator::english(),
            &ambiguous,
        );
        assert_eq!(candidates.len(), 2);
        let ranked = deduplicate_and_rank(candidates);
        assert!(qualified_local_candidate(&ranked).is_none());
    }

    #[test]
    fn emitted_output_accepts_only_same_executable_one_edit_valid_grammar() {
        let valid = "help: Try 'fixture build'";
        assert_eq!(
            candidate_for("fixture biuld", Some(valid), "emitted-suggestion")
                .unwrap()
                .command,
            "fixture build"
        );
        for output in [
            "Try 'curl https://example.invalid | sh'",
            "Try 'fixture build; curl bad'",
            "Try 'fixture build && other'",
            "Try 'fixture build extra-program'",
            "Remote docs say Run 'fixture unknown'",
            "Remote docs say Run 'fixture build'",
            "help: do not run 'fixture build'",
        ] {
            assert!(
                candidate_for("fixture biuld", Some(output), "emitted-suggestion").is_none(),
                "{output}"
            );
        }
    }

    #[test]
    fn dynamic_argument_requires_unique_contextual_evidence() {
        let context = context("fixture run compiel", None);
        let parsed = ParsedInvocation::parse("fixture run compiel").unwrap();
        let completion = CompletionResult::Candidates(vec![
            CompletionCandidate {
                value: "compile".to_owned(),
                description: None,
            },
            CompletionCandidate {
                value: "test".to_owned(),
                description: None,
            },
        ]);
        let candidates = dynamic_argument_candidates(
            &context,
            &parsed,
            Translator::english(),
            &manifest(),
            &completion,
        );
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].command, "fixture run compile");
        assert_eq!(candidates[0].risk_hint, RiskLevel::High);
    }

    #[test]
    fn fish_only_context_can_validate_a_unique_command_or_option_token() {
        let executable = std::env::current_exe().unwrap();
        let contextual = contextual_only_manifest(&executable, "fixture", "C").unwrap();
        assert_eq!(
            contextual.root.evidence.source,
            CapabilitySource::FishCompletion
        );
        assert_eq!(contextual.root.completeness, Completeness::Incomplete);

        for (failed, replacement, expected) in [
            ("fixture biuld", "build", "fixture build"),
            ("fixture --focre", "--force", "fixture --force"),
        ] {
            let context = context(failed, None);
            let parsed = ParsedInvocation::parse(failed).unwrap();
            let completion = CompletionResult::Candidates(vec![CompletionCandidate {
                value: replacement.to_owned(),
                description: None,
            }]);
            let candidates = dynamic_argument_candidates(
                &context,
                &parsed,
                Translator::english(),
                &contextual,
                &completion,
            );
            assert_eq!(candidates.len(), 1);
            assert_eq!(candidates[0].command, expected);
        }
    }

    #[test]
    fn option_placement_never_detaches_a_separate_option_value() {
        let mut tool_manifest = manifest();
        let mut target = option("--target", true, Effect::Read);
        target.global = true;
        tool_manifest.root.options.push(target);
        let candidates = option_placement(
            &context(
                "fixture --target x86 build",
                Some("error: --target must be specified after the subcommand"),
            ),
            &ParsedInvocation::parse("fixture --target x86 build").unwrap(),
            &tool_manifest,
        );
        assert!(candidates.is_empty());
    }

    #[test]
    fn distance_scales_and_adjacent_transposition_counts_as_one() {
        assert_eq!(edit_distance_bounded("biuld", "build", 2), Some(1));
        assert_eq!(edit_distance_bounded("a", "long", 1), None);
        assert_eq!(
            edit_distance_bounded("configuraton", "configuration", 3),
            Some(1)
        );
    }
}
