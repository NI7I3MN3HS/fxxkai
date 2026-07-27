# Implementation Plan: Chinese CLI Localization

## Dependency Order

This is one cross-cutting task rather than separate child tasks because every
deliverable depends on the same locale types, catalog, and stdout safety
contract. Implementation order is:

```text
language/config foundation
  -> catalog and typed presentation data
  -> CLI/workflow/rules/AI wiring
  -> shell guard localization
  -> bilingual documentation
  -> full verification
```

Do not begin a later phase by duplicating temporary language branches in
business modules. All phases use the central localization API established in
Phase 1.

## Phase 0: Contract and Baseline

- [x] Re-read the active CLI contract and cross-layer guide from
  `implement.jsonl`.
- [x] Record the pre-change `git status` and preserve unrelated user changes.
- [x] Run the existing mise quality gate to establish a clean behavioral
  baseline.
- [x] Update `.trellis/spec/backend/cli-command-assistant.md` with:
  - [x] config key `language = auto | zh-CN | en`;
  - [x] environment override `FXXKAI_LANG`;
  - [x] exact precedence and English fallback;
  - [x] localized explanation contract;
  - [x] selection-style high-risk confirmation with the unchanged `0/1/1/2`
    matrix;
  - [x] private shell-error rendering boundary and unchanged action protocol.

Verification:

- [x] The spec contains no obsolete fixed high-risk phrase requirement.
- [x] The baseline test result and any environment skips are recorded.

Rollback point: documentation-only contract changes.

## Phase 1: Language and Configuration Foundation

- [x] Add `src/i18n.rs` and export it from `src/lib.rs`.
- [x] Implement `LanguagePreference`, `Language`, `LanguageSource`, and
  `LanguageContext`.
- [x] Parse only canonical explicit values: `auto`, `zh-CN`, and `en`.
- [x] Normalize system locales including encoding suffixes, modifiers, and
  `_`/`-` separators.
- [x] Implement injectable, deterministic precedence:
  `FXXKAI_LANG` > config `language` > `LC_ALL` > `LC_MESSAGES` > `LANG` >
  English.
- [x] Return a typed error for invalid explicit values and a best-effort
  system-locale renderer for that error.
- [x] Add `language` to `Config`, defaults, known keys, parser, serializer,
  validator, `config set`, and redacted summary.
- [x] Add `FXXKAI_LANG` to the dedicated environment allowlist without reading
  unrelated environment variables.
- [x] Show configured language, effective language, and source in
  `config show` and `doctor`.
- [x] Keep config files owner-only and preserve all API-key redaction behavior.

Verification:

- [x] Unit tests cover every precedence level and explicit override.
- [x] Locale tests cover `zh_CN.UTF-8`, `zh-CN`, modifiers, `C`, `POSIX`,
  empty, unsupported, and invalid settings.
- [x] Config round-trip tests include `language`.
- [x] Existing config files without `language` continue to load as `auto`.
- [x] Invalid `FXXKAI_LANG` and invalid config values produce deterministic
  errors.

Rollback point: locale resolution and config storage work, but existing
English presentation remains.

## Phase 2: Catalog and Typed Presentation Data

- [x] Build complete English and Simplified Chinese catalogs in `src/i18n.rs`.
- [x] Cover help, CLI parsing, config, doctor, shell management, warnings,
  errors, candidate rendering, selection, confirmation, cancellation, and
  recovery instructions.
- [x] Keep command names, options, config keys, environment names, paths, model
  names, and code identifiers as uninterpreted interpolation values.
- [x] Add a localized rendering boundary for `CliError`, `ConfigError`,
  `AiError`, `CandidateError`, `ShellInstallError`, `UiError`, and
  `WorkflowError`.
- [x] Replace user-visible preformatted English error strings with structured
  variants where required for complete localization.
- [x] Replace `RiskAssessment.reasons: Vec<String>` with deterministic typed
  `RiskReason` values and catalog rendering.
- [x] Represent built-in local rule explanations semantically and render them
  through the active catalog.
- [x] Retain English `Display` implementations only as developer fallbacks;
  human CLI output must use localized rendering.

Verification:

- [x] Catalog tests exercise every semantic message in both languages.
- [x] Risk classification returns identical levels and reason identities in
  both languages.
- [x] Local rule qualification, ranking, and generated commands are identical
  in both languages.
- [x] Low-level OS/tool details remain bounded and are prefixed by localized
  context without exposing secrets.

Rollback point: all presentation data is localizable, but runtime entry points
are not yet fully wired.

## Phase 3: CLI, Workflow, Rules, AI, and Confirmation

- [x] Resolve one `LanguageContext` at process startup and pass an immutable
  translator through `main`, `cli`, `workflow`, `ui`, rules, and AI request
  construction.
- [x] Localize UTF-8 argument failures, action-write failures, top-level
  errors, help, config output, doctor output, and shell management output.
- [x] Preserve management-command stdout and operational-error stderr.
- [x] Keep all `fix`/`generate` human text on stderr or `/dev/tty`.
- [x] Render candidate headings, fields, source labels, risk labels, risk
  reasons, selection, cancellation, and local-rule auto-apply notices in the
  active language.
- [x] Render local rule explanations in the active language without changing
  the command candidate.
- [x] Add the active explanation language to both structured and JSON-only AI
  system prompts.
- [x] Explicitly tell the model never to translate shell command content.
- [x] Keep the response schema, strict decoder, fallback count, redaction, and
  candidate validation unchanged.
- [x] Remove `HIGH_RISK_PHRASE`.
- [x] Rename phrase-specific policy/UI identifiers to describe the final
  high-risk confirmation semantically.
- [x] Implement default-cancel yes/no interactions for every required
  confirmation.
- [x] Keep high-risk AI authorization as two distinct prompts and remove all
  fixed-phrase equality checks.
- [x] Keep unavailable-TTY and every cancellation path fail-closed.

Verification:

- [x] Policy tests still assert `0/1/1/2`.
- [x] Tests cancel independently at both high-risk AI confirmation steps.
- [x] Tests prove no fixed phrase is accepted or required as a special gate.
- [x] English and Chinese workflows authorize the exact same command bytes.
- [x] Mock AI requests require the selected explanation language.
- [x] Chinese AI explanations pass strict decoding while command text remains
  unchanged.
- [x] E2E tests prove candidate UI, warnings, and errors never enter action
  stdout.

Rollback point: the binary is bilingual and safe before wrapper-owned error
localization is changed.

## Phase 4: Bash, Zsh, and Fish Integration

- [x] Keep generated integration markers and shell logic canonical across
  languages.
- [x] Add an undocumented internal CLI path that renders the invalid-action
  guard message directly to stderr using normal language resolution.
- [x] Make Bash, Zsh, and Fish wrappers call that path only after rejecting an
  empty or unsafe captured action.
- [x] Preserve guard status `125`, no-eval behavior, history/status capture,
  ordered argument forwarding, and parent-shell execution.
- [x] Keep install/inspect/uninstall comparisons independent of the current
  language.
- [x] Localize shell install/uninstall conflicts and recovery messages at the
  binary boundary.

Verification:

- [x] Generated Bash, Zsh, and Fish integrations pass syntax checks.
- [x] Runtime smoke tests cover both `en` and `zh-CN` invalid-action messages.
- [x] Pollution and control-character cases execute nothing and return `125`.
- [x] Changing configured language does not make installed integration appear
  modified.
- [x] Install/uninstall still preserve unrelated startup-file bytes.

Rollback point: bilingual runtime and canonical wrapper behavior are complete.

## Phase 5: English and Chinese Usage Documentation

- [x] Add a visible `English | 简体中文` switch to `README.md`.
- [x] Add a complete `README.zh-CN.md` with the matching reverse switch.
- [x] Update the English execution-policy table to remove explicit-phrase
  wording.
- [x] Document `language`, `FXXKAI_LANG`, precedence, `auto`, and fallback in
  both guides.
- [x] Cover mise setup, build/install, Bash/Zsh/Fish, both `fuck` modes,
  safety, BYOK, output capture, local rules, AI/privacy, doctor, uninstall,
  development, and tests in Chinese.
- [x] Keep every command, config key, environment name, path, and JSON field
  language-neutral and executable.
- [x] State clearly that confirmation reduces accidental execution but is not
  a sandbox.

Verification:

- [x] Language links resolve to the correct repository files.
- [x] Code blocks and config examples agree across both guides.
- [x] Documentation matches the implemented `0/1/1/2` policy and no-phrase
  confirmation.
- [x] README verification uses the project-pinned mise Rust workflow.

Rollback point: either guide can be reverted independently without affecting
runtime behavior.

## Phase 6: End-to-End Quality Gate

- [x] Stabilize existing English tests by setting `FXXKAI_LANG=en` where
  process locale would otherwise make them environment-dependent.
- [x] Add Chinese end-to-end cases for help, config, doctor, missing
  credentials, local-rule success, and cancellation.
- [x] Add exact stdout assertions for both languages.
- [x] Run all locale, config, catalog, rule, risk, AI, workflow, CLI, and shell
  tests.
- [x] Inspect the diff for untranslated user-visible English literals outside
  the catalog, excluding protocol values, test fixtures, external error text,
  and English documentation.
- [x] Review all action stdout, TTY, stderr, API-key, model-context, and
  startup-file mutation boundaries.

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

- [x] Every PRD acceptance criterion maps to automated evidence below.
- [x] The final report identifies environment-based shell or loopback-network
  skips.
- [x] No unresolved product decision or localization placeholder remains.

## Acceptance Traceability

| PRD criterion | Planned evidence |
| --- | --- |
| AC1 | Chinese CLI E2E tests for help, config, doctor, shell management, parsing, and operational errors. |
| AC2 | Policy table tests and workflow tests for all four cells, both AI-high confirmation cancellations, and absence of fixed-phrase matching. |
| AC3 | Bilingual rule tests plus AI request-language and strict-decoding tests that compare command bytes. |
| AC4 | Exact stdout/stderr E2E assertions for `fix`/`generate` in both languages, with management output compatibility tests. |
| AC5 | Bash/Zsh/Fish syntax and runtime smoke tests for status, history, arguments, parent `cd`, cancellation, and localized invalid-action guards. |
| AC6 | Cross-linked `README.md` and `README.zh-CN.md` content review and command/config example consistency checks. |
| AC7 | Existing English suite, table-driven locale precedence/fallback tests, and full mise quality gate. |

## Implementation Evidence

- Baseline (2026-07-28): formatting, clippy, and 59 library tests passed.
  The first sandboxed `cargo test --all` run could not bind loopback ports, so
  the four pre-existing HTTP tests reported `PermissionDenied`.
- Final (2026-07-28): `mise exec -- cargo fmt --all -- --check` and
  `mise exec -- cargo clippy --all-targets --all-features -- -D warnings`
  passed.
- Final (2026-07-28): an approved loopback-capable
  `mise exec -- cargo test --all` passed 71 library tests, 5 HTTP tests,
  10 CLI end-to-end tests, and 4 real-shell smoke tests.
- Bash, Zsh, and Fish were all available; their generated integrations passed
  syntax and runtime coverage. No shell or loopback test was skipped in the
  final run.
- `git diff --check` passed. The user-visible literal audit found no active
  fixed-phrase confirmation gate; English developer fallbacks, protocol
  values, external error details, fixtures, and English documentation remain
  intentionally language-neutral or English.
