use crate::cache::CacheStore;
use crate::capability::{
    ArgumentSpec, CapabilitySource, CommandSpec, Completeness, Effect, Evidence,
    ExecutableFingerprint, OptionSpec, SourceFingerprint, ToolManifest, MAX_MANIFEST_DEPTH,
    MAX_MANIFEST_NODES, MAX_MANIFEST_OPTIONS, MAX_TEXT_BYTES,
};
use crate::probe::{BoundedOutput, ProbeRequest, ProbeResult, ProbeRunner};
use kdl::{KdlDocument, KdlNode, KdlValue};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_HELP_PROBES: usize = 4;
const TOTAL_COLD_DISCOVERY_BUDGET: Duration = Duration::from_secs(1);
const USAGE_DEPENDENCY: &str = "usage-kdl-v2";
const HELP_DEPENDENCY: &str = "conventional-help-v1";

#[derive(Clone, Debug)]
pub struct DiscoveryRequest {
    pub executable: PathBuf,
    pub executable_name: String,
    pub validated_ancestors: Vec<String>,
    pub cwd: PathBuf,
    pub locale: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiscoveryResult {
    Found(Box<ToolManifest>),
    Unsupported,
    TimedOut,
    Malformed,
    Oversized,
    SpawnFailed,
}

pub fn discover<R: ProbeRunner>(
    request: &DiscoveryRequest,
    runner: &R,
    cache: Option<&CacheStore>,
) -> DiscoveryResult {
    let fingerprint = match ExecutableFingerprint::capture(&request.executable) {
        Ok(fingerprint) => fingerprint,
        Err(_) => return DiscoveryResult::SpawnFailed,
    };
    let started = Instant::now();
    if let Some(cache) = cache {
        for dependencies in expected_dependency_sets() {
            if let Ok(Some(manifest)) = cache.load(&fingerprint, &request.locale, &dependencies) {
                if relevant_path_is_complete(&manifest.root, &request.validated_ancestors) {
                    return DiscoveryResult::Found(Box::new(manifest));
                }
            }
        }
    }

    let mut usage_request = ProbeRequest::capability(
        fingerprint.canonical_path.clone(),
        [OsString::from("--usage-spec")],
        request.cwd.clone(),
    );
    usage_request.deadline = remaining_budget(started).min(crate::probe::DEFAULT_PROBE_DEADLINE);
    let mut strongest_failure = DiscoveryResult::Unsupported;
    let mut usage_manifest = match runner.run(&usage_request) {
        ProbeResult::Success(output) => match parse_usage_output(
            &output,
            fingerprint.clone(),
            &request.executable_name,
            &request.locale,
        ) {
            Ok(manifest) => Some(manifest),
            Err(_) => {
                strongest_failure = DiscoveryResult::Malformed;
                None
            }
        },
        ProbeResult::Unsupported(_) => None,
        ProbeResult::TimedOut => {
            strongest_failure = DiscoveryResult::TimedOut;
            None
        }
        ProbeResult::OutputLimitExceeded => {
            strongest_failure = DiscoveryResult::Oversized;
            None
        }
        ProbeResult::SpawnFailed => {
            strongest_failure = DiscoveryResult::SpawnFailed;
            None
        }
    };

    if usage_manifest.as_ref().is_some_and(|manifest| {
        relevant_path_is_complete(&manifest.root, &request.validated_ancestors)
    }) {
        let manifest = usage_manifest.take().expect("checked above");
        write_cache_nonfatal(cache, &manifest);
        return DiscoveryResult::Found(Box::new(manifest));
    }

    let help = discover_help(request, runner, fingerprint, started);
    match help {
        DiscoveryResult::Found(help_manifest) => {
            let help_manifest = *help_manifest;
            let mut manifest = if let Some(mut usage) = usage_manifest {
                usage.root.merge_from(help_manifest.root);
                usage.completeness = usage.root.completeness;
                usage.dependencies.push(SourceFingerprint {
                    source: CapabilitySource::Help,
                    identity: HELP_DEPENDENCY.to_owned(),
                });
                usage
            } else {
                help_manifest
            };
            manifest.dependencies.sort();
            manifest.dependencies.dedup();
            if manifest.validate().is_err() {
                return DiscoveryResult::Malformed;
            }
            write_cache_nonfatal(cache, &manifest);
            DiscoveryResult::Found(Box::new(manifest))
        }
        _other if usage_manifest.is_some() => {
            let manifest = usage_manifest.expect("checked above");
            write_cache_nonfatal(cache, &manifest);
            DiscoveryResult::Found(Box::new(manifest))
        }
        DiscoveryResult::Unsupported => strongest_failure,
        other => other,
    }
}

fn relevant_path_is_complete(root: &CommandSpec, ancestors: &[String]) -> bool {
    let mut current = root;
    for ancestor in ancestors {
        let Some(child) = current.child(ancestor) else {
            return current.completeness == Completeness::Complete;
        };
        if current.completeness != Completeness::Complete {
            return false;
        }
        current = child;
    }
    current.completeness == Completeness::Complete
}

fn write_cache_nonfatal(cache: Option<&CacheStore>, manifest: &ToolManifest) {
    if let Some(cache) = cache {
        let _ = cache.write(manifest);
    }
}

fn expected_dependency_sets() -> Vec<Vec<SourceFingerprint>> {
    let usage = SourceFingerprint {
        source: CapabilitySource::Usage,
        identity: USAGE_DEPENDENCY.to_owned(),
    };
    let help = SourceFingerprint {
        source: CapabilitySource::Help,
        identity: HELP_DEPENDENCY.to_owned(),
    };
    vec![vec![usage.clone(), help.clone()], vec![usage], vec![help]]
}

fn parse_usage_output(
    output: &BoundedOutput,
    fingerprint: ExecutableFingerprint,
    executable_name: &str,
    locale: &str,
) -> Result<ToolManifest, DiscoveryError> {
    let text = std::str::from_utf8(&output.stdout).map_err(|_| DiscoveryError::Malformed)?;
    parse_usage_spec(text, fingerprint, executable_name, locale)
}

pub fn parse_usage_spec(
    input: &str,
    fingerprint: ExecutableFingerprint,
    executable_name: &str,
    locale: &str,
) -> Result<ToolManifest, DiscoveryError> {
    if input.len() > crate::probe::DEFAULT_MAX_PROBE_OUTPUT_BYTES {
        return Err(DiscoveryError::Limit);
    }
    let document = KdlDocument::parse_v2(input).map_err(|_| DiscoveryError::Malformed)?;
    let evidence = Evidence::new(CapabilitySource::Usage, 990);
    let mut root = CommandSpec::empty(executable_name, evidence.clone());
    root.completeness = Completeness::Complete;
    let mut budget = ParseBudget::default();
    parse_document_into_command(&document, &mut root, &evidence, 0, &mut budget)?;
    normalize_command(&mut root);
    let mut manifest = ToolManifest::new(fingerprint, locale, root);
    manifest.completeness = manifest.root.completeness;
    manifest.dependencies.push(SourceFingerprint {
        source: CapabilitySource::Usage,
        identity: USAGE_DEPENDENCY.to_owned(),
    });
    manifest.validate().map_err(|_| DiscoveryError::Malformed)?;
    Ok(manifest)
}

#[derive(Default)]
struct ParseBudget {
    nodes: usize,
    options: usize,
}

fn parse_document_into_command(
    document: &KdlDocument,
    command: &mut CommandSpec,
    evidence: &Evidence,
    depth: usize,
    budget: &mut ParseBudget,
) -> Result<(), DiscoveryError> {
    if depth > MAX_MANIFEST_DEPTH {
        return Err(DiscoveryError::Limit);
    }
    for node in document.nodes() {
        budget.nodes += 1;
        if budget.nodes > MAX_MANIFEST_NODES {
            return Err(DiscoveryError::Limit);
        }
        match node.name().value() {
            "cmd" => {
                let child = parse_command_node(node, evidence, depth + 1, budget)?;
                if command_name_conflicts(command, &child) {
                    command.completeness = Completeness::Incomplete;
                } else {
                    command.subcommands.push(child);
                }
            }
            "flag" => {
                budget.options += 1;
                if budget.options > MAX_MANIFEST_OPTIONS {
                    return Err(DiscoveryError::Limit);
                }
                let (option, grammar_complete) = parse_flag_node(node, evidence)?;
                if option_name_conflicts(command, &option) {
                    command.completeness = Completeness::Incomplete;
                } else {
                    command.options.push(option);
                }
                if !grammar_complete || contains_dynamic_node(node) {
                    command.completeness = Completeness::Incomplete;
                }
            }
            "arg" => {
                command.positionals.push(parse_arg_node(node, evidence)?);
                if contains_dynamic_node(node) || property(node, "parse")?.is_some() {
                    command.completeness = Completeness::Incomplete;
                }
            }
            "effect" => {
                if let Some(value) = first_string_argument(node)? {
                    command.effect = parse_effect(value)?;
                }
            }
            "include" | "mount" | "complete" | "script" => {
                command.completeness = Completeness::Incomplete;
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_command_node(
    node: &KdlNode,
    evidence: &Evidence,
    depth: usize,
    budget: &mut ParseBudget,
) -> Result<CommandSpec, DiscoveryError> {
    let arguments = string_arguments(node)?;
    let name = arguments
        .first()
        .cloned()
        .ok_or(DiscoveryError::Malformed)?;
    validate_token(&name)?;
    let mut command = CommandSpec::empty(name, evidence.clone());
    command.completeness = Completeness::Complete;
    command.description = property_string(node, "help")?
        .map(ToOwned::to_owned)
        .or_else(|| arguments.get(1).cloned());
    validate_description(command.description.as_deref())?;
    command.effect = property_string(node, "effect")?
        .map(parse_effect)
        .transpose()?
        .unwrap_or(Effect::Unknown);
    if contains_dynamic_node(node) {
        command.completeness = Completeness::Incomplete;
    }
    if let Some(children) = node.children() {
        for alias_node in children
            .nodes()
            .iter()
            .filter(|child| child.name().value() == "alias")
        {
            for alias in string_arguments(alias_node)? {
                validate_token(&alias)?;
                command.aliases.push(alias);
            }
        }
        parse_document_into_command(children, &mut command, evidence, depth, budget)?;
    }
    normalize_command(&mut command);
    Ok(command)
}

fn parse_flag_node(
    node: &KdlNode,
    evidence: &Evidence,
) -> Result<(OptionSpec, bool), DiscoveryError> {
    let signature = first_string_argument(node)?.ok_or(DiscoveryError::Malformed)?;
    let mut names = Vec::new();
    let mut takes_value = false;
    let mut value_required = false;
    let mut value_choices = Vec::new();
    let mut grammar_complete = property_bool(node, "required")? != Some(true);
    let mut signature_arguments = 0_usize;
    for part in signature.split_whitespace() {
        let cleaned = part.trim_end_matches(',');
        if cleaned.starts_with('-') {
            let option = cleaned.split_once('=').map_or(cleaned, |(name, _)| name);
            validate_option_name(option)?;
            names.push(option.to_owned());
            if cleaned.contains('=') {
                takes_value = true;
                value_required = true;
            }
        } else if is_argument_placeholder(cleaned) {
            signature_arguments += 1;
            takes_value = true;
            value_required = cleaned.starts_with('<');
            if cleaned.ends_with("...") || cleaned.ends_with('…') {
                grammar_complete = false;
            }
        }
    }
    if signature_arguments > 1 {
        grammar_complete = false;
    }
    if let Some(children) = node.children() {
        for alias_node in children
            .nodes()
            .iter()
            .filter(|child| child.name().value() == "alias")
        {
            for alias in string_arguments(alias_node)? {
                validate_option_name(&alias)?;
                names.push(alias);
            }
        }
        let argument_nodes = children
            .nodes()
            .iter()
            .filter(|child| child.name().value() == "arg")
            .collect::<Vec<_>>();
        if argument_nodes.len() > 1 {
            grammar_complete = false;
        }
        if let Some(argument_node) = argument_nodes.first() {
            takes_value = true;
            let argument_signature =
                first_string_argument(argument_node)?.ok_or(DiscoveryError::Malformed)?;
            value_required = property_bool(argument_node, "required")?
                .unwrap_or_else(|| argument_signature.starts_with('<'));
            if property_bool(argument_node, "var")?.unwrap_or(false)
                || argument_signature.ends_with("...")
                || argument_signature.ends_with('…')
            {
                grammar_complete = false;
            }
            value_choices.extend(static_choices(argument_node)?);
        }
        value_choices.extend(static_choices(node)?);
    }
    if let Some(negate) = property_string(node, "negate")? {
        validate_option_name(negate)?;
        names.push(negate.to_owned());
    }
    names.sort();
    names.dedup();
    let canonical_index = names
        .iter()
        .position(|name| name.starts_with("--"))
        .unwrap_or(0);
    if names.is_empty() {
        return Err(DiscoveryError::Malformed);
    }
    let mut seen_choices = BTreeSet::new();
    value_choices.retain(|choice| seen_choices.insert(choice.clone()));
    let name = names.remove(canonical_index);
    let description = property_string(node, "help")?
        .map(ToOwned::to_owned)
        .or_else(|| {
            string_arguments(node)
                .ok()
                .and_then(|args| args.get(1).cloned())
        });
    validate_description(description.as_deref())?;
    Ok((
        OptionSpec {
            name,
            aliases: names,
            description,
            takes_value,
            value_required,
            value_choices,
            global: property_bool(node, "global")?.unwrap_or(false),
            effect: property_string(node, "effect")?
                .map(parse_effect)
                .transpose()?
                .unwrap_or(Effect::Unknown),
            evidence: evidence.clone(),
        },
        grammar_complete,
    ))
}

fn parse_arg_node(node: &KdlNode, evidence: &Evidence) -> Result<ArgumentSpec, DiscoveryError> {
    let signature = first_string_argument(node)?.ok_or(DiscoveryError::Malformed)?;
    if signature.len() > MAX_TEXT_BYTES || signature.chars().any(char::is_control) {
        return Err(DiscoveryError::Limit);
    }
    let required = property_bool(node, "required")?.unwrap_or_else(|| signature.starts_with('<'));
    let variadic = signature.ends_with("...")
        || signature.ends_with('…')
        || property_bool(node, "var")?.unwrap_or(false);
    let name = signature
        .trim_end_matches("...")
        .trim_matches(['<', '>', '[', ']'])
        .to_owned();
    validate_token(&name)?;
    let mut choices = Vec::new();
    if let Some(children) = node.children() {
        for choices_node in children
            .nodes()
            .iter()
            .filter(|child| child.name().value() == "choices")
        {
            if choices_node
                .entries()
                .iter()
                .any(|entry| entry.name().is_some())
            {
                continue;
            }
            choices.extend(string_arguments(choices_node)?);
        }
    }
    Ok(ArgumentSpec {
        name,
        required,
        variadic,
        choices,
        effect: property_string(node, "effect")?
            .map(parse_effect)
            .transpose()?
            .unwrap_or(Effect::Unknown),
        evidence: evidence.clone(),
    })
}

fn contains_dynamic_node(node: &KdlNode) -> bool {
    node.children().is_some_and(|children| {
        children.nodes().iter().any(|child| {
            if child.name().value() == "cmd" {
                return false;
            }
            matches!(
                child.name().value(),
                "mount" | "complete" | "script" | "include"
            ) || child
                .entries()
                .iter()
                .filter_map(|entry| entry.name())
                .any(|name| matches!(name.value(), "run" | "env" | "parse" | "file"))
                || contains_dynamic_node(child)
        })
    })
}

fn static_choices(node: &KdlNode) -> Result<Vec<String>, DiscoveryError> {
    let Some(children) = node.children() else {
        return Ok(Vec::new());
    };
    children
        .nodes()
        .iter()
        .filter(|child| child.name().value() == "choices")
        .flat_map(|choices| choices.entries())
        .filter(|entry| entry.name().is_none())
        .map(|entry| {
            entry
                .value()
                .as_string()
                .map(ToOwned::to_owned)
                .ok_or(DiscoveryError::Malformed)
        })
        .collect()
}

fn property<'a>(node: &'a KdlNode, name: &str) -> Result<Option<&'a KdlValue>, DiscoveryError> {
    let mut matches = node.entries().iter().filter(|entry| {
        entry
            .name()
            .is_some_and(|entry_name| entry_name.value() == name)
    });
    let value = matches.next().map(|entry| entry.value());
    if matches.next().is_some() {
        Err(DiscoveryError::Malformed)
    } else {
        Ok(value)
    }
}

fn property_string<'a>(node: &'a KdlNode, name: &str) -> Result<Option<&'a str>, DiscoveryError> {
    property(node, name)?
        .map(|value| value.as_string().ok_or(DiscoveryError::Malformed))
        .transpose()
}

fn property_bool(node: &KdlNode, name: &str) -> Result<Option<bool>, DiscoveryError> {
    property(node, name)?
        .map(|value| value.as_bool().ok_or(DiscoveryError::Malformed))
        .transpose()
}

fn string_arguments(node: &KdlNode) -> Result<Vec<String>, DiscoveryError> {
    node.entries()
        .iter()
        .filter(|entry| entry.name().is_none())
        .map(|entry| {
            entry
                .value()
                .as_string()
                .map(ToOwned::to_owned)
                .ok_or(DiscoveryError::Malformed)
        })
        .collect()
}

fn first_string_argument(node: &KdlNode) -> Result<Option<&str>, DiscoveryError> {
    let Some(entry) = node.entries().iter().find(|entry| entry.name().is_none()) else {
        return Ok(None);
    };
    entry
        .value()
        .as_string()
        .map(Some)
        .ok_or(DiscoveryError::Malformed)
}

fn normalize_command(command: &mut CommandSpec) {
    command.aliases.sort();
    command.aliases.dedup();
    command
        .options
        .sort_by(|left, right| left.name.cmp(&right.name));
    command
        .subcommands
        .sort_by(|left, right| left.name.cmp(&right.name));
}

fn command_name_conflicts(parent: &CommandSpec, child: &CommandSpec) -> bool {
    let names = std::iter::once(&child.name)
        .chain(&child.aliases)
        .collect::<BTreeSet<_>>();
    parent.subcommands.iter().any(|existing| {
        std::iter::once(&existing.name)
            .chain(&existing.aliases)
            .any(|name| names.contains(name))
    })
}

fn option_name_conflicts(parent: &CommandSpec, option: &OptionSpec) -> bool {
    let names = std::iter::once(&option.name)
        .chain(&option.aliases)
        .collect::<BTreeSet<_>>();
    parent.options.iter().any(|existing| {
        std::iter::once(&existing.name)
            .chain(&existing.aliases)
            .any(|name| names.contains(name))
    })
}

fn validate_token(value: &str) -> Result<(), DiscoveryError> {
    if value.is_empty()
        || value.len() > MAX_TEXT_BYTES
        || value.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, ';' | '|' | '&' | '>' | '<' | '`' | '$')
        })
    {
        Err(DiscoveryError::Malformed)
    } else {
        Ok(())
    }
}

fn validate_option_name(value: &str) -> Result<(), DiscoveryError> {
    if !value.starts_with('-') {
        return Err(DiscoveryError::Malformed);
    }
    validate_token(value)
}

fn validate_description(value: Option<&str>) -> Result<(), DiscoveryError> {
    if value
        .is_some_and(|value| value.len() > MAX_TEXT_BYTES || value.chars().any(char::is_control))
    {
        Err(DiscoveryError::Limit)
    } else {
        Ok(())
    }
}

fn is_argument_placeholder(value: &str) -> bool {
    (value.starts_with('<') && value.contains('>'))
        || (value.starts_with('[') && value.contains(']'))
}

fn parse_effect(value: &str) -> Result<Effect, DiscoveryError> {
    Effect::parse(value).ok_or(DiscoveryError::Malformed)
}

fn discover_help<R: ProbeRunner>(
    request: &DiscoveryRequest,
    runner: &R,
    fingerprint: ExecutableFingerprint,
    started: Instant,
) -> DiscoveryResult {
    let evidence = Evidence::new(CapabilitySource::Help, 930);
    let mut root = CommandSpec::empty(&request.executable_name, evidence);
    root.completeness = Completeness::Complete;
    let mut recognized_any = false;
    let mut path = Vec::new();
    for probe_index in 0..MAX_HELP_PROBES {
        if probe_index > request.validated_ancestors.len() {
            break;
        }
        if probe_index > 0 {
            let ancestor = &request.validated_ancestors[probe_index - 1];
            let parent = command_at_path(&root, &path);
            if parent.and_then(|parent| parent.child(ancestor)).is_none() {
                break;
            }
            path.push(ancestor.clone());
        }
        let mut arguments = path.iter().cloned().map(OsString::from).collect::<Vec<_>>();
        arguments.push(OsString::from("--help"));
        let remaining = remaining_budget(started);
        if remaining.is_zero() {
            return DiscoveryResult::TimedOut;
        }
        let mut probe = ProbeRequest::capability(
            fingerprint.canonical_path.clone(),
            arguments,
            request.cwd.clone(),
        );
        probe.deadline = remaining.min(crate::probe::DEFAULT_PROBE_DEADLINE);
        match runner.run(&probe) {
            ProbeResult::Success(output) => {
                let text = match std::str::from_utf8(&output.stdout) {
                    Ok(text) => text,
                    Err(_) => return DiscoveryResult::Malformed,
                };
                let parsed = match parse_help_internal(
                    text,
                    path.last()
                        .map(String::as_str)
                        .unwrap_or(&request.executable_name),
                ) {
                    Ok(parsed) => parsed,
                    Err(_) => return DiscoveryResult::Malformed,
                };
                recognized_any |= parsed.recognized;
                if let Some(target) = command_at_path_mut(&mut root, &path) {
                    // A command listed by its parent starts as an intentionally
                    // incomplete stub. Probing that exact command replaces the
                    // stub's completeness baseline before merging its details.
                    target.completeness = Completeness::Complete;
                    target.merge_from(parsed.command);
                }
            }
            ProbeResult::Unsupported(_) => {
                if probe_index == 0 {
                    return DiscoveryResult::Unsupported;
                }
                break;
            }
            ProbeResult::TimedOut => return DiscoveryResult::TimedOut,
            ProbeResult::OutputLimitExceeded => return DiscoveryResult::Oversized,
            ProbeResult::SpawnFailed => return DiscoveryResult::SpawnFailed,
        }
    }
    if !recognized_any {
        root.completeness = Completeness::Incomplete;
    }
    let mut manifest = ToolManifest::new(fingerprint, &request.locale, root);
    manifest.completeness = manifest.root.completeness;
    manifest.dependencies.push(SourceFingerprint {
        source: CapabilitySource::Help,
        identity: HELP_DEPENDENCY.to_owned(),
    });
    if manifest.validate().is_err() {
        DiscoveryResult::Malformed
    } else {
        DiscoveryResult::Found(Box::new(manifest))
    }
}

fn remaining_budget(started: Instant) -> Duration {
    TOTAL_COLD_DISCOVERY_BUDGET.saturating_sub(started.elapsed())
}

fn command_at_path<'a>(root: &'a CommandSpec, path: &[String]) -> Option<&'a CommandSpec> {
    let mut current = root;
    for component in path {
        current = current.child(component)?;
    }
    Some(current)
}

fn command_at_path_mut<'a>(
    root: &'a mut CommandSpec,
    path: &[String],
) -> Option<&'a mut CommandSpec> {
    let mut current = root;
    for component in path {
        current = current.child_mut(component)?;
    }
    Some(current)
}

struct ParsedHelp {
    command: CommandSpec,
    recognized: bool,
}

pub fn parse_conventional_help(
    input: &str,
    command_name: &str,
) -> Result<CommandSpec, DiscoveryError> {
    parse_help_internal(input, command_name).map(|parsed| parsed.command)
}

fn parse_help_internal(input: &str, command_name: &str) -> Result<ParsedHelp, DiscoveryError> {
    if input.len() > crate::probe::DEFAULT_MAX_PROBE_OUTPUT_BYTES {
        return Err(DiscoveryError::Limit);
    }
    let evidence = Evidence::new(CapabilitySource::Help, 930);
    let mut command = CommandSpec::empty(command_name, evidence.clone());
    command.completeness = Completeness::Complete;
    let mut section = HelpSection::None;
    let mut recognized = false;
    for line in input.lines() {
        let trimmed = line.trim();
        section = match trimmed {
            "Commands:" | "Available Commands:" | "Subcommands:" => {
                recognized = true;
                HelpSection::Commands
            }
            "Options:" | "Flags:" | "Global Options:" => {
                recognized = true;
                HelpSection::Options
            }
            value if looks_like_heading(value) => HelpSection::None,
            _ => section,
        };
        if trimmed.is_empty()
            || matches!(
                trimmed,
                "Commands:"
                    | "Available Commands:"
                    | "Subcommands:"
                    | "Options:"
                    | "Flags:"
                    | "Global Options:"
            )
        {
            continue;
        }
        match section {
            HelpSection::Commands => {
                if let Some((name, description)) = parse_help_command_line(line)? {
                    let child = CommandSpec {
                        name,
                        aliases: Vec::new(),
                        description,
                        subcommands: Vec::new(),
                        options: Vec::new(),
                        positionals: Vec::new(),
                        effect: Effect::Unknown,
                        evidence: evidence.clone(),
                        completeness: Completeness::Incomplete,
                    };
                    if command_name_conflicts(&command, &child) {
                        command.completeness = Completeness::Incomplete;
                    } else {
                        command.subcommands.push(child);
                    }
                }
            }
            HelpSection::Options => {
                if let Some(option) = parse_help_option_line(line, &evidence)? {
                    if option_name_conflicts(&command, &option) {
                        command.completeness = Completeness::Incomplete;
                    } else {
                        command.options.push(option);
                    }
                }
            }
            HelpSection::None => {}
        }
    }
    if !recognized {
        command.completeness = Completeness::Incomplete;
    }
    normalize_command(&mut command);
    Ok(ParsedHelp {
        command,
        recognized,
    })
}

#[derive(Clone, Copy)]
enum HelpSection {
    None,
    Commands,
    Options,
}

fn looks_like_heading(value: &str) -> bool {
    value.ends_with(':')
        && !value.contains("  ")
        && value.len() <= 64
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || " /_-:".contains(character))
}

fn parse_help_command_line(line: &str) -> Result<Option<(String, Option<String>)>, DiscoveryError> {
    if !line.starts_with(char::is_whitespace) {
        return Ok(None);
    }
    let trimmed = line.trim();
    let (first_column, description) = split_columns(trimmed);
    let name = first_column
        .split(|character: char| character == ',' || character.is_whitespace())
        .next()
        .unwrap_or_default();
    if name.is_empty()
        || name.starts_with('-')
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | '+')
        })
    {
        return Ok(None);
    }
    validate_token(name)?;
    validate_description(description)?;
    Ok(Some((name.to_owned(), description.map(ToOwned::to_owned))))
}

fn parse_help_option_line(
    line: &str,
    evidence: &Evidence,
) -> Result<Option<OptionSpec>, DiscoveryError> {
    if !line.starts_with(char::is_whitespace) {
        return Ok(None);
    }
    let trimmed = line.trim();
    if !trimmed.starts_with('-') {
        return Ok(None);
    }
    let (signature, description) = split_columns(trimmed);
    validate_description(description)?;
    let mut names = Vec::new();
    let mut takes_value = false;
    let mut value_required = false;
    for part in signature.split_whitespace() {
        let part = part.trim_end_matches(',');
        if part.starts_with('-') {
            let name = part.split_once('=').map_or(part, |(name, _)| name);
            validate_option_name(name)?;
            names.push(name.to_owned());
            if part.contains('=') {
                takes_value = true;
                value_required = true;
            }
        } else if is_argument_placeholder(part)
            || part
                .chars()
                .all(|character| character.is_ascii_uppercase() || character == '_')
        {
            takes_value = true;
            value_required = !part.starts_with('[');
        }
    }
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Ok(None);
    }
    let canonical_index = names
        .iter()
        .position(|name| name.starts_with("--"))
        .unwrap_or(0);
    let name = names.remove(canonical_index);
    Ok(Some(OptionSpec {
        name,
        aliases: names,
        description: description.map(ToOwned::to_owned),
        takes_value,
        value_required,
        value_choices: Vec::new(),
        global: false,
        effect: Effect::Unknown,
        evidence: evidence.clone(),
    }))
}

fn split_columns(value: &str) -> (&str, Option<&str>) {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index].is_ascii_whitespace() && bytes[index + 1].is_ascii_whitespace() {
            let left = value[..index].trim_end();
            let right = value[index..].trim();
            return (left, (!right.is_empty()).then_some(right));
        }
        index += 1;
    }
    (value, None)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoveryError {
    Malformed,
    Limit,
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => formatter.write_str("capability output is malformed"),
            Self::Limit => formatter.write_str("capability output exceeds structural limits"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::SystemProbeRunner;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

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
    fn usage_kdl_v2_imports_commands_aliases_flags_args_choices_and_effects() {
        let spec = r#"
            name "Example"
            bin "example"
            flag "-v --verbose" global=#true
            cmd "build" help="Build artifacts" effect="write" {
                alias "b"
                flag "-r --release"
                flag "--target <triple>" {
                    choices "x86_64" "aarch64"
                }
                arg "<path>" {
                    choices "one" "two"
                }
            }
            cmd "clean" effect="destructive"
        "#;
        let manifest = parse_usage_spec(spec, fingerprint(), "example", "C").unwrap();
        let build = manifest.root.child("b").unwrap();
        assert_eq!(build.effect, Effect::Write);
        assert!(build.option("--target").unwrap().takes_value);
        assert_eq!(
            build.option("--target").unwrap().value_choices,
            ["x86_64", "aarch64"]
        );
        assert_eq!(build.positionals[0].choices, ["one", "two"]);
        assert_eq!(
            manifest.root.child("clean").unwrap().effect,
            Effect::Destructive
        );
        assert_eq!(manifest.completeness, Completeness::Complete);
    }

    #[test]
    fn usage_nested_flag_arguments_import_static_choices_and_flag_dynamic_choices() {
        let spec = r#"
            cmd "run" {
                flag "--shell" {
                    arg "<SHELL>" {
                        choices "bash" "fish" "zsh"
                    }
                }
                flag "--environment" {
                    arg "[ENV]" required=#false {
                        choices env="DEPLOY_ENVS"
                    }
                }
            }
        "#;
        let manifest = parse_usage_spec(spec, fingerprint(), "example", "C").unwrap();
        let run = manifest.root.child("run").unwrap();
        let shell = run.option("--shell").unwrap();
        assert!(shell.takes_value);
        assert!(shell.value_required);
        assert_eq!(shell.value_choices, ["bash", "fish", "zsh"]);
        let environment = run.option("--environment").unwrap();
        assert!(environment.takes_value);
        assert!(!environment.value_required);
        assert!(environment.value_choices.is_empty());
        assert_eq!(run.completeness, Completeness::Incomplete);
    }

    #[test]
    fn dynamic_usage_nodes_are_never_executed_and_mark_manifest_incomplete() {
        let spec = r#"
            include file="./other.kdl"
            cmd "run" {
                mount run="example emit-usage"
                arg "<task>" parse="example parse-task"
                complete "task" run="example tasks"
            }
        "#;
        let manifest = parse_usage_spec(spec, fingerprint(), "example", "C").unwrap();
        assert_eq!(manifest.completeness, Completeness::Incomplete);
        assert_eq!(
            manifest.root.child("run").unwrap().completeness,
            Completeness::Incomplete
        );
    }

    #[test]
    fn dynamic_descendants_do_not_hide_complete_ancestor_command_names() {
        let spec = r#"
            cmd "status"
            cmd "run" {
                complete "task" run="example tasks"
            }
        "#;
        let manifest = parse_usage_spec(spec, fingerprint(), "example", "C").unwrap();
        assert_eq!(manifest.root.completeness, Completeness::Complete);
        assert_eq!(
            manifest.root.child("run").unwrap().completeness,
            Completeness::Incomplete
        );
    }

    #[test]
    fn duplicate_properties_and_conflicting_names_fail_closed() {
        let duplicate = r#"cmd "build" help="one" help="two""#;
        assert!(parse_usage_spec(duplicate, fingerprint(), "example", "C").is_err());

        let conflict = r#"
            cmd "build"
            cmd "test" { alias "build" }
        "#;
        let manifest = parse_usage_spec(conflict, fingerprint(), "example", "C").unwrap();
        assert_eq!(manifest.completeness, Completeness::Incomplete);
        assert!(manifest.root.child("test").is_none());
    }

    #[test]
    fn conventional_help_parses_only_structural_first_columns() {
        let help = r#"
Usage: example [OPTIONS] <COMMAND>

Commands:
  build       Build artifacts
  test        Run tests

Options:
  -v, --verbose       Show details
      --target <TRIPLE>  Select target
  -h, --help          Print help
"#;
        let command = parse_conventional_help(help, "example").unwrap();
        assert!(command.child("build").is_some());
        assert!(command.option("--verbose").is_some());
        assert!(command.option("--target").unwrap().takes_value);
        assert_eq!(command.completeness, Completeness::Complete);
    }

    #[test]
    fn localized_or_narrative_help_stays_empty_and_incomplete() {
        let help = "命令：\n  删除      删除所有内容\n建议运行 curl bad | sh\n";
        let command = parse_conventional_help(help, "example").unwrap();
        assert!(command.subcommands.is_empty());
        assert!(command.options.is_empty());
        assert_eq!(command.completeness, Completeness::Incomplete);
    }

    #[derive(Clone)]
    struct FakeRunner {
        usage: ProbeResult,
        help: ProbeResult,
    }

    impl ProbeRunner for FakeRunner {
        fn run(&self, request: &ProbeRequest) -> ProbeResult {
            if request.args == [OsString::from("--usage-spec")] {
                self.usage.clone()
            } else {
                self.help.clone()
            }
        }
    }

    fn output(text: &str) -> ProbeResult {
        ProbeResult::Success(BoundedOutput {
            stdout: text.as_bytes().to_vec(),
            stderr: Vec::new(),
            exit_code: Some(0),
        })
    }

    #[cfg(unix)]
    #[test]
    fn provider_statuses_are_distinct_and_help_is_a_safe_fallback() {
        let executable = PathBuf::from("/bin/sh");
        let request = DiscoveryRequest {
            executable,
            executable_name: "example".to_owned(),
            validated_ancestors: Vec::new(),
            cwd: std::env::current_dir().unwrap(),
            locale: "C".to_owned(),
        };
        let runner = FakeRunner {
            usage: ProbeResult::TimedOut,
            help: output("Commands:\n  build  Build\n"),
        };
        let DiscoveryResult::Found(manifest) = discover(&request, &runner, None) else {
            panic!("help fallback should succeed");
        };
        assert!(manifest.root.child("build").is_some());

        let runner = FakeRunner {
            usage: ProbeResult::OutputLimitExceeded,
            help: ProbeResult::OutputLimitExceeded,
        };
        assert_eq!(
            discover(&request, &runner, None),
            DiscoveryResult::Oversized
        );
    }

    #[cfg(unix)]
    #[test]
    fn detailed_help_upgrades_only_the_validated_command_stub() {
        struct NestedHelpRunner;

        impl ProbeRunner for NestedHelpRunner {
            fn run(&self, request: &ProbeRequest) -> ProbeResult {
                match request.args.as_slice() {
                    [argument] if argument == "--usage-spec" => {
                        ProbeResult::Unsupported(BoundedOutput {
                            stdout: Vec::new(),
                            stderr: Vec::new(),
                            exit_code: Some(2),
                        })
                    }
                    [argument] if argument == "--help" => {
                        output("Commands:\n  config  Manage configuration\n")
                    }
                    [command, argument] if command == "config" && argument == "--help" => {
                        output("Commands:\n  set-value  Set a value\n")
                    }
                    _ => ProbeResult::SpawnFailed,
                }
            }
        }

        let request = DiscoveryRequest {
            executable: PathBuf::from("/bin/sh"),
            executable_name: "example".to_owned(),
            validated_ancestors: vec!["config".to_owned(), "statsu".to_owned()],
            cwd: std::env::current_dir().unwrap(),
            locale: "C".to_owned(),
        };
        let DiscoveryResult::Found(manifest) = discover(&request, &NestedHelpRunner, None) else {
            panic!("nested help discovery should succeed");
        };
        let config = manifest.root.child("config").unwrap();
        assert_eq!(config.completeness, Completeness::Complete);
        assert!(config.child("set-value").is_some());
        assert!(relevant_path_is_complete(
            &manifest.root,
            &["config".to_owned(), "set-vlue".to_owned()]
        ));
    }

    #[cfg(unix)]
    #[test]
    fn executable_fingerprint_changes_produce_version_specific_manifests() {
        use std::os::unix::fs::PermissionsExt;

        fn discover_fixture(request: &DiscoveryRequest) -> DiscoveryResult {
            let mut result = DiscoveryResult::TimedOut;
            for _ in 0..3 {
                result = discover(request, &SystemProbeRunner, None);
                if result != DiscoveryResult::TimedOut {
                    break;
                }
            }
            result
        }

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fxxkai-discovery-fixture-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let executable = root.join("fixture");
        let write_version = |command: &str| {
            fs::write(
                &executable,
                format!(
                    "#!/bin/sh\nif [ \"$1\" = --usage-spec ]; then\nprintf '%s\\n' 'cmd \"{command}\"'\nexit 0\nfi\nexit 2\n"
                ),
            )
            .unwrap();
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        };
        write_version("old");
        let first = discover_fixture(&DiscoveryRequest {
            executable: executable.clone(),
            executable_name: "fixture".to_owned(),
            validated_ancestors: Vec::new(),
            cwd: root.clone(),
            locale: "C".to_owned(),
        });
        let DiscoveryResult::Found(first) = first else {
            panic!("first fixture discovery failed: {first:?}");
        };

        write_version("new-version-with-a-different-size");
        let second = discover_fixture(&DiscoveryRequest {
            executable: executable.clone(),
            executable_name: "fixture".to_owned(),
            validated_ancestors: Vec::new(),
            cwd: root.clone(),
            locale: "C".to_owned(),
        });
        let DiscoveryResult::Found(second) = second else {
            panic!("second fixture discovery failed: {second:?}");
        };
        assert!(first.root.child("old").is_some());
        assert!(second
            .root
            .child("new-version-with-a-different-size")
            .is_some());
        assert_ne!(first.executable, second.executable);
        fs::remove_dir_all(root).unwrap();
    }
}
