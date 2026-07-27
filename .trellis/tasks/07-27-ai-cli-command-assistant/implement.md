# Implementation Plan: AI CLI Command Assistant

## Phase 0: Project Bootstrap

- [x] Create a Rust binary package named `fxxkai` without replacing Trellis files.
- [x] Pin Rust `1.97.1` in a project-level `mise.toml`; do not require a Homebrew Rust installation.
- [x] Establish module boundaries from `design.md`.
- [x] Add baseline developer commands and CI for formatting, linting, and tests.
- [x] Add a README that clearly distinguishes the binary `fxxkai` from the shell-facing function `fuck`.
- [x] Document that the repository does not yet grant an open-source license until the owner chooses one.
- [x] Confirm all initial dependencies are compatible with a future permissive project license.

Verification:

- [x] `mise exec -- cargo build`
- [x] `mise exec -- cargo test --all`
- [x] `git diff --check`

Rollback point: the repository remains a buildable empty CLI scaffold.

## Phase 1: Core Contracts and Policy

- [x] Implement `InvocationMode`, `CommandContext`, `CommandCandidate`, candidate source, confidence, and risk types.
- [x] Implement candidate structural validation: non-empty, single-line, bounded length, no NUL/CR/LF, and bounded candidate count.
- [x] Implement exact deduplication and deterministic ranking.
- [x] Implement the local risk classifier with conservative fail-closed handling.
- [x] Encode the four-cell execution policy matrix as data, not scattered conditionals.
- [x] Implement confirmation abstractions so tests can use a fake UI.
- [x] Reserve stdout for the action protocol and route human output to stderr/TTY.
- [x] Add cancellation and non-interactive fail-closed behavior.

Verification:

- [x] Table-driven tests cover all source/risk/confirmation combinations.
- [x] Tests prove cancellation and errors produce empty stdout.
- [x] Risk tests cover destructive, privilege, overwrite, remote execution, permission, package, Git, system, and unknown-syntax cases.

Rollback point: core decision logic is complete without shell or network dependencies.

## Phase 2: Configuration and AI Adapter

- [x] Implement XDG config discovery and dedicated environment overrides.
- [x] Implement user-only config file creation and permission validation.
- [x] Prevent API keys from being accepted through ordinary argv.
- [x] Add `base_url`, `model`, structured-output mode, and timeout configuration.
- [x] Validate HTTPS-by-default, allow loopback HTTP, and reject cross-origin credential redirects.
- [x] Define an `AiProvider` interface and OpenAI-compatible Chat Completions adapter.
- [x] Build separate prompts for fix and natural-language generation modes.
- [x] Minimize and redact model context before serialization.
- [x] Implement JSON Schema structured output with one-time JSON-only capability fallback.
- [x] Strictly decode success, refusal, truncation, malformed data, and candidate limits.
- [x] Add actionable errors that do not expose secrets, prompts, or authorization headers.

Verification:

- [x] Mock-server tests cover successful structured output and capability fallback.
- [x] Mock-server tests cover refusal, malformed JSON, timeout, HTTP error, truncation, and redirect-origin rejection.
- [x] Snapshot/assertion tests prove secrets and unrelated environment values are absent from requests and logs.
- [x] Config precedence and file-permission tests use a temporary home/config directory.

Rollback point: the AI path is fully testable through an internal API but cannot execute shell commands.

## Phase 3: Local Rule Engine

- [x] Define the compiled built-in `Rule` contract and registry.
- [x] Implement rule preselection, `requires_output`, priority, confidence, risk hint, and deterministic ranking.
- [x] Implement the confidence threshold and top-candidate margin required for local qualification.
- [x] Build safe command-structure helpers that preserve quoting and skip unsupported syntax.
- [x] Add the first original rule set:
  - [x] Executable typo.
  - [x] Git subcommand typo.
  - [x] Missing upstream for `git push`.
  - [x] `cd` sibling typo.
  - [x] Missing directory creation suggestion.
  - [x] Duplicate token.
  - [x] Package-manager privilege suggestion.
  - [x] Missing executable permission.
  - [x] A small set of exact Git/Cargo/Docker/package-manager suggested-command outputs.
- [x] Ensure high-risk rule hints can only raise, never lower, classified risk.
- [x] Ensure output-required rules are skipped when output is unavailable.
- [x] Connect AI fallback only when no local fix candidate qualifies.

Verification:

- [x] Each rule has positive and negative tests.
- [x] Relevant rules cover quoting, chained commands, ambiguity, and risk.
- [x] Tests prove qualified local fixes do not invoke the fake AI provider.
- [x] Tests prove ambiguous/local misses invoke AI exactly once.
- [x] Tests prove the previous command is never executed during matching.

Rollback point: fix candidate generation works entirely locally with deterministic tests.

## Phase 4: Shell Integration and Context Capture

- [x] Implement `fxxkai init bash`, `fxxkai init zsh`, and `fxxkai init fish`.
- [x] Implement wrapper logic that captures previous exit status before any other command.
- [x] Capture the previous history entry without selecting the current `fuck` call.
- [x] Preserve all natural-language arguments after `fuck`, including leading dashes and Unicode.
- [x] Invoke the binary without function recursion.
- [x] Evaluate stdout only after a successful authorized action.
- [x] Return the executed candidate's status to the interactive shell.
- [x] Verify parent-shell state mutation with `cd`.
- [x] Implement explicit output-file/stdin provider support for integration tests and advanced integrations.
- [x] Implement an opt-in, bounded `tmux capture-pane` output provider that is disabled by default.
- [x] Treat all output-provider failures as “output unavailable”; never replay the failed command.
- [x] Add `fxxkai shell install/uninstall` with exact managed blocks, backup, idempotence, and conflict detection.
- [x] Use an owned Fish `conf.d` file.
- [x] Add `fxxkai doctor` checks for missing binary, unsupported shell, conflicting `fuck`, invalid config, and unavailable optional output provider.

Verification:

- [x] Golden tests cover generated Bash, Zsh, and Fish integration.
- [x] Real-shell smoke tests cover status/history, argument preservation, cancellation, parent-shell `cd`, and return status.
- [x] Temporary-home tests prove install/uninstall changes only managed content and preserves unrelated startup configuration byte-for-byte.
- [x] A replay sentinel test proves unavailable output never executes the previous command.

Rollback point: `fxxkai init` remains usable even if automated startup-file management is disabled.

## Phase 5: End-to-End UX

- [x] Implement candidate display, explanation, source, and risk rendering.
- [x] Implement optional candidate selection without counting it as execution confirmation.
- [x] Implement one normal AI confirmation.
- [x] Implement one high-risk local confirmation.
- [x] Implement normal plus explicit high-risk confirmation for AI candidates.
- [x] Require an explicit phrase for the second high-risk AI confirmation.
- [x] Implement direct execution for unique, qualified, normal-risk local fixes.
- [x] Ensure every reject/cancel/error path returns no shell action.
- [x] Add clear recovery messages for missing credentials, no candidate, model failure, unavailable TTY, and unsupported shell.
- [x] Document configuration, safety semantics, privacy, shell installation, and removal.

Verification:

- [x] End-to-end tests cover all four policy cells.
- [x] End-to-end tests cover both public modes and AI fallback.
- [x] End-to-end tests cover missing output, missing credentials, invalid model output, and every cancellation point.
- [x] Tests prove a UI/log line can never become part of the evaluated command.

Rollback point: users can disable AI and retain deterministic local fixes, or remove shell integration entirely.

## Phase 6: Quality Gate and Release Readiness

- [x] Run the full formatting, lint, unit, integration, and shell test suite.
- [ ] Test on macOS and Linux CI with Bash and available Zsh/Fish packages after the initial push.
- [x] Audit every process spawn and shell evaluation boundary.
- [x] Audit every path that handles API keys, captured output, and model responses.
- [x] Audit third-party notices and confirm no reference-project code/rule corpus was copied.
- [x] Verify README commands from a clean temporary home.
- [x] Verify local Git remote still targets `https://github.com/NI7I3MN3HS/fxxkai.git`.
- [x] Leave license selection and package publication for explicit owner approval.

## Acceptance Traceability

| PRD criterion | Planned evidence |
| --- | --- |
| AC1 | Phase 2 successful structured-response test plus Phase 4 Unicode/leading-dash argument smoke tests and Phase 5 generate-mode end-to-end test. |
| AC2 | Phase 3 output-based rule tests plus Phase 4 injected-output shell integration test. |
| AC3 | Phase 3 fake-provider call-count tests for a qualified local hit, ambiguous result, and miss. |
| AC4 | Phase 1 policy table test plus Phase 5 normal-risk local end-to-end execution test. |
| AC5 | Phase 1 policy/cancellation tests plus Phase 5 normal-risk AI end-to-end test. |
| AC6 | Phase 1 policy table test plus Phase 5 high-risk local confirm/cancel tests. |
| AC7 | Phase 1 policy table test plus Phase 5 high-risk AI tests that cancel at each of two confirmations. |
| AC8 | Phase 3 `requires_output` tests plus Phase 4 replay-sentinel integration test. |
| AC9 | Phase 2 config precedence, request redaction, log redaction, and file-permission tests. |
| AC10 | Phase 2 malformed/refusal/network/credential tests plus Phase 5 recovery-message assertions. |
| AC11 | Phase 4 real-shell and temporary-home install/uninstall tests, followed by macOS/Linux CI in Phase 6. |
| AC12 | Existing local Git branch, `origin`, and public GitHub repository verification; rechecked in Phase 6. |

Required commands:

```sh
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

Additional checks when shells are installed:

```sh
bash -n <generated-bash-integration>
zsh -n <generated-zsh-integration>
fish -n <generated-fish-integration>
```

Completion evidence:

- [x] Every PRD acceptance criterion maps to at least one automated test or a recorded manual platform check.
- [x] The final test report identifies any environment-based skips.
- [x] No required product decision remains hidden as an implementation placeholder.

## Verification Record

Verified on macOS on 2026-07-28 with the project-pinned mise Rust `1.97.1`:

- Formatting and Clippy with warnings denied passed.
- 59 unit tests and 12 integration/shell tests passed.
- Bash, Zsh, and Fish generated syntax and runtime smoke tests passed.
- OpenAI-compatible loopback HTTP tests passed outside the filesystem sandbox,
  which otherwise blocks temporary local port binding.
- Interactive Fish history seeding is isolated by the smoke harness; the Fish
  adapter's status path, history lookup code, argument preservation, parent
  `cd`, cancellation, and action guards are covered.
- Linux CI remains pending until the initial commit is pushed to GitHub.
