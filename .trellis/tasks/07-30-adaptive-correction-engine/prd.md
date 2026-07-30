# Adaptive command correction architecture

## Goal

Replace most command-specific correction modules with a local, adaptive
capability index and reusable correction operators so that `fxxkai` can correct
commands for the tools and versions actually installed on each user's machine.
The design must preserve the existing local-first behavior, Bash/Zsh/Fish
support, Chinese/English interaction, strict action protocol, and centralized
risk/confirmation policy.

## Background

- The current implementation discovers executable names from `PATH`, but it
  does not discover command trees, options, aliases, argument candidates, or
  completion providers (`src/context.rs:152`).
- The current local engine contains nine compiled rule kinds
  (`src/rules.rs:18-102`), then falls back to AI when no unique local candidate
  clears the confidence and winner-margin gates.
- `CommandCandidate`, ranking/deduplication, local qualification, risk
  classification, confirmation policy, and the one-line authorized action
  boundary already exist and remain the downstream contracts.
- The TheFuck source audit classified its 169 bundled modules by dominant
  mechanism: 18 CLI grammar/capability, 41 emitted recommendations, 21 dynamic
  local/project state, 23 mechanical transforms, and 66 semantic remediation
  workflows. A capability index can remove much of the duplicated syntax
  handling, but it cannot infer user intent for stateful remediation from a
  command inventory alone.
- The Rust crate currently has no third-party dependencies. The design should
  preserve that property unless implementation evidence shows that a
  dependency materially reduces correctness or security risk.
- Machine-readable Usage specifications can describe command trees and
  optional invocation effects. Fish, Cobra, and clap completion mechanisms can
  expose version-specific and sometimes context-sensitive candidates, but
  completion evaluation may execute shell code or subprocesses.

## Requirements

### Product behavior

- Keep `fuck` with no arguments in failed-command correction mode and
  `fuck <intent...>` in natural-language generation mode.
- Preserve the current policy contract:
  - qualified normal-risk local corrections may execute without confirmation;
  - qualified high-risk local corrections require one risk confirmation;
  - normal-risk AI candidates require one confirmation;
  - high-risk AI candidates require two confirmations;
  - confirmations are confirm/cancel interactions and never phrase matching.
- Prefer deterministic local candidates. Use AI only when local evidence is
  absent, ambiguous, or below the qualification threshold.
- Support Bash, Zsh, and Fish without requiring users to adopt mise.
- Render all new user-facing diagnostics and explanations in both English and
  Simplified Chinese through the existing translation layer.

### Adaptive capability discovery

- Enable the deterministic adaptive layer by default, with configuration and
  environment kill switches for the whole layer and for dynamic completion
  evaluation separately.
- Introduce a normalized, typed `ToolManifest` representing:
  - executable identity and fingerprint;
  - nested commands and aliases;
  - options, option aliases, and whether they take values;
  - positional argument shapes where available;
  - candidate descriptions and provenance;
  - optional read/write/destructive effect metadata;
  - confidence and freshness metadata.
- Discover only the executable involved in the failed command. Do not invoke
  every executable found on `PATH`.
- Use a bounded least-invasive pipeline: current error evidence, valid cache,
  machine-readable specification, bounded help output, then contextual shell
  completion only when stronger static evidence has no qualified winner.
- Every executable probe must have a deadline, captured-output limit, no
  interactive stdin, a controlled environment, and an explicit failure mode.
- Treat absent effect metadata as unknown rather than safe. The existing local
  command classifier remains authoritative and source-agnostic.
- Cache manifests outside the configuration file, keyed by canonical
  executable identity plus version or file metadata and relevant locale/shell
  inputs. Stale, malformed, symlink-swapped, or incompatible entries must fail
  closed and be rebuilt.
- Cache removal must integrate with the existing clean-uninstall ownership
  model. Default uninstall removes the cache; `--keep-config` does not imply
  keeping disposable cache data.

### Reusable correction engine

- Replace command-specific vocabulary tables with generic operators over the
  manifest and current evidence:
  executable typo, subcommand typo, option typo, option placement, missing
  delimiter/space, duplicated token, literal emitted recommendation, and
  dynamic argument completion.
- Keep command parsing, candidate generation, validation, ranking, risk
  assessment, policy, and shell authorization as separate layers.
- Preserve exact original quoting and untouched tokens whenever a correction
  changes only one token.
- A manifest or completion candidate is evidence, not authorization. Every
  result must become a validated `CommandCandidate` and pass the existing risk
  and policy layers.
- Expose a typed interface for context-sensitive providers rather than adding
  more command-specific rules. The first implementation supplies bounded Fish
  contextual completion and reuses existing filesystem behavior; dedicated
  Git, task, history, interface, and process providers are follow-up work.
- Existing high-value semantic rules remain supported until a separately
  approved semantic-remediation design replaces them.

### Operability and privacy

- Capability discovery is local by default. The `fxxkai` process must not
  initiate network requests for discovery. A dynamic completion provider may
  execute code supplied by an installed tool in the same way that pressing Tab
  in the user's shell can; this must be documented, bounded, separately
  disableable, and never used as proof of safety.
- Help text, completion output, environment details, paths, and cached
  manifests must not be sent to AI merely to populate the capability cache.
- `doctor` must report adaptive-engine availability, cache location, cache
  status, and unavailable source adapters without exposing secrets or raw
  private paths.
- Discovery failures must degrade to existing local rules and AI fallback
  rather than prevent `fuck` from working.

### Deterministic first-release boundary

- The first implementation includes deterministic manifest discovery,
  validated emitted suggestions, reusable mechanical correction operators,
  bounded contextual completion, caching, diagnostics, and lifecycle support.
- It does not generate, execute as local rules, or persist AI-created semantic
  remediation recipes.
- Stateful or multi-command remediation continues through the existing
  hand-reviewed semantic rules or the existing confirmed AI fallback.
- Capability data is not added to AI requests in this phase.

## Acceptance Criteria

- [x] A previously unknown test CLI with a machine-readable or completion-based
      command tree receives a correct subcommand/option typo suggestion without
      adding a command-specific Rust rule.
- [x] Two versions of the same fixture CLI can expose different manifests and
      receive version-appropriate corrections.
- [x] Fish dynamic completions can provide bounded candidates for the current
      command line; timeout, malformed output, or non-zero status degrades
      safely.
- [x] Exact command suggestions embedded in representative Cargo, Git, package
      manager, and generic error output become validated local candidates
      without one parser module per tool.
- [x] Ambiguous or low-confidence local results do not auto-execute and reach
      the existing AI fallback exactly once.
- [x] High-risk commands inferred from any source retain the configured
      confirmation count and cannot be downgraded by manifest metadata.
- [x] `fxxkai` initiates no discovery network request, does not replay the
      failed command, does not scan/probe every `PATH` executable, and respects
      time/output bounds. Dynamic completion tests use local fixtures and
      document that installed completion code executes with the user's trust.
- [x] Cache entries invalidate when the executable identity changes; malformed
      or ownership-unsafe cache paths fail closed.
- [x] Default clean uninstall removes owned adaptive cache data while preserving
      unrelated files; `--keep-config` preserves configuration only.
- [x] English and Chinese messages cover discovery, fallback, timeout, cache,
      and doctor states.
- [x] Bash, Zsh, and Fish smoke tests pass, along with formatting, clippy, unit,
      integration, and action-protocol tests.

## Out of Scope for the Initial Adaptive Layer

- Windows/PowerShell support.
- Network crawling of documentation or package registries during correction.
- Running arbitrary user-supplied rule code inside the `fxxkai` process.
- Treating completion candidates as proof that an operation is safe.
- Porting TheFuck's full rule corpus verbatim.
- Persisting AI-generated per-user rules or semantic remediation workflows.
- Sending discovered manifests, completion output, or help text to AI.
- Evaluating Bash or Zsh completion functions in the first implementation;
  Bash and Zsh still receive cross-shell Usage/help-based adaptive correction.
- Dedicated Git, package-task, history, network-interface, and process context
  providers beyond the existing reviewed rules and Fish completion adapter.
