# Technical Design: Chinese CLI Localization

## 1. Design Goals

This change adds a complete Simplified Chinese experience without turning
language selection into execution policy. The design must:

- preserve the public `fuck` and `fxxkai` command surface;
- preserve the local/AI and normal/high-risk `0/1/1/2` confirmation matrix;
- replace phrase-based high-risk confirmation with an ordinary explicit
  confirm/cancel interaction;
- keep the `fix`/`generate` stdout action protocol byte-for-byte compatible;
- keep English available and deterministic;
- localize rule explanations and ask the model for explanations in the active
  language without translating shell commands;
- keep the crate dependency-free;
- keep generated Bash, Zsh, and Fish integrations safe and stable when the
  configured language changes.

## 2. Language Model and Resolution

### 2.1 Types

Add a dedicated `i18n` module with separate configured and resolved types:

```text
LanguagePreference = Auto | ZhCn | En

Language = ZhCn | En

LanguageSource =
  FxxkaiLang
  Config
  LcAll
  LcMessages
  Lang
  EnglishFallback

LanguageContext {
  preference
  language
  source
}
```

`LanguagePreference` serializes only as `auto`, `zh-CN`, or `en`.
`Language` is the resolved presentation and model-explanation language.
`LanguageSource` exists for `config show`, `doctor`, and tests; it is not
persisted.

### 2.2 Precedence

Resolve the active language in this order:

1. `FXXKAI_LANG`;
2. config key `language`;
3. `LC_ALL`;
4. `LC_MESSAGES`;
5. `LANG`;
6. English fallback.

An explicit `en` or `zh-CN` stops resolution. An explicit `auto` continues to
system locale detection; it does not fall through to a lower-precedence
configured preference.

System locale normalization removes an encoding suffix such as `.UTF-8` and a
modifier such as `@calendar`, and treats `_` and `-` as equivalent separators.
Locales whose normalized language component is `zh` resolve to `zh-CN`.
`C`, `POSIX`, empty, unsupported, and unrecognized locales resolve to English.

An invalid explicit `FXXKAI_LANG` or config `language` value is a typed
configuration error. The error itself is rendered with a best-effort language
derived from the system locale so a typo does not silently select the wrong
catalog.

### 2.3 Configuration integration

Add `language: LanguagePreference` to `Config`, defaulting to `Auto`, and add
`FXXKAI_LANG` to the dedicated environment allowlist. Config parsing,
serialization, `config set language`, redacted summaries, and validation use
the three canonical values.

Language bootstrap reuses the existing config path and scalar parser rather
than introducing a second TOML-like parser. The explicit environment override
can be resolved before reading the config file. A missing config file is a
normal condition. Syntax, read, or invalid-language errors are reported
without leaking other config values.

`config show` reports:

```text
language: auto
effective_language: zh-CN
language_source: LANG
```

`doctor` reports the same effective result. A language changed through
`config set language ...` is guaranteed to apply on the next invocation.

## 3. Message Architecture

### 3.1 Central catalog

`src/i18n.rs` owns the English and Simplified Chinese catalogs. It exposes a
small `Translator` value containing the resolved `LanguageContext` and
semantically named render methods or an exhaustive typed `Message` enum.

User-visible modules must request a semantic message:

```text
translator.candidate_heading(index)
translator.confirm_high_risk(command)
translator.config_invalid_key(key)
translator.shell_action_rejected()
```

They must not contain `if language == ...` branches or parallel English and
Chinese literals. Commands, option names, config keys, environment variables,
paths, provider names, and other machine identifiers are interpolation values,
not translated text.

No global mutable locale is used. The resolved translator is passed through
the CLI, workflow, UI, rules, and provider boundaries, which keeps unit tests
deterministic and avoids process-environment races.

### 3.2 Localized errors

Locale is presentation state and must not be stored in domain errors. Add a
localized rendering boundary for `CliError`, `ConfigError`, `AiError`,
`CandidateError`, `ShellInstallError`, `UiError`, and `WorkflowError`.

Where an error currently stores a preformatted English `String`, replace it
with a structured reason variant when that text is user-visible. Existing
`Display` implementations may remain as English developer fallbacks, while
the CLI always uses localized rendering for terminal output. Nested operating
system or external-tool error text may remain opaque, but its context and
recovery instruction are localized.

This prevents translation logic from changing exit codes, error propagation,
or fail-closed behavior.

### 3.3 Stable machine values

The following stay language-neutral:

- CLI commands, options, and usage grammar;
- config keys and accepted values;
- environment-variable names;
- model request and response JSON field names;
- `CandidateSource`, `RiskLevel`, and other internal enum values;
- action commands and shell integration markers;
- exit codes.

Labels for those values are localized only when rendered for a person.

## 4. CLI and Workflow Wiring

### 4.1 Startup

Resolve `LanguageContext` once per invocation. `main` uses the translator for
UTF-8 argument errors, action-write failures, and top-level CLI errors, and
passes it into `cli::run`.

Management commands retain their established output channels:

- help, version, generated integration, config output, and doctor output may
  use stdout;
- warnings and operational errors use stderr;
- secret and execution prompts use `/dev/tty`.

For the private `fix` and `generate` entry points, all candidate text,
warnings, prompts, cancellation, and errors remain on `/dev/tty` or stderr.
Only an authorized command may reach stdout.

### 4.2 Rules and risk explanations

Keep commands and matching logic language-independent.

- Represent local rule explanations as semantic variants and render them
  through the translator when constructing a candidate.
- Replace free-form risk-reason strings with an ordered `RiskReason` enum.
  The classifier still computes only semantic reasons and risk level; the UI
  renders each reason in the active language.
- Continue sorting/deduplicating reasons deterministically before rendering.
- Keep `CommandCandidate.explanation` as validated text because AI
  explanations are provider data.

This ensures localization cannot affect rule qualification, ranking, or risk
classification.

### 4.3 AI explanations

Pass the resolved `Language` into request construction. The system instruction
must explicitly require:

- `explanation` and refusal `reason` in Simplified Chinese for `zh-CN`;
- those fields in English for `en`;
- shell command content to remain executable source text and never be
  translated;
- the same strict JSON-only or JSON Schema response shape.

Do not add or rename response fields. Decoding, candidate validation,
structured-output fallback, redaction, request limits, and local risk
classification remain unchanged.

### 4.4 Confirmation behavior

Keep policy as data:

| Candidate source | Normal risk | High risk |
| --- | ---: | ---: |
| Qualified local rule | 0 | 1 |
| AI | 1 | 2 |

Candidate selection remains separate from execution confirmation.

Remove `HIGH_RISK_PHRASE` and the phrase-equality gate. Each confirmation is a
localized, explicit yes/no interaction with cancel as the default:

- empty input or a negative answer cancels;
- an unavailable controlling TTY fails closed;
- a high-risk AI candidate still receives two separate interactions;
- the second interaction is visibly marked as the final high-risk warning;
- no interaction asks the user to reproduce a fixed string.

The policy enum may rename `ExplicitHighRiskAi` to `FinalHighRiskAi` so the
type describes the safety step rather than the removed input mechanism.

## 5. Shell Integration

Generated shell source must remain canonical across languages. Otherwise,
changing `language` would make installed managed content appear modified and
break safe uninstall.

Keep one Bash, Zsh, and Fish integration body. For the wrapper-owned invalid
action guard, add an undocumented internal CLI path that writes the localized
“invalid shell action rejected” message directly to stderr. The wrapper calls
that path only after it has rejected empty, multiline, carriage-return, or
control-character output, then returns status `125`.

This arrangement provides config-aware localization without:

- embedding a language-specific managed block;
- evaluating localized text;
- weakening the stdout validation guard;
- requiring shell code to parse the TOML config.

Syntax, history/status capture, argument preservation, parent-shell `eval`,
and cancellation behavior remain unchanged.

## 6. Documentation

Keep `README.md` as the English guide and add `README.zh-CN.md` as a complete
Simplified Chinese guide. Both start with a visible language switch.

The Chinese guide covers:

- the two `fuck` modes and local-first behavior;
- mise-managed Rust setup and release build;
- Bash, Zsh, and Fish integration;
- the `0/1/1/2` safety matrix and selection-style confirmation;
- config, `language`, and `FXXKAI_LANG` precedence;
- BYOK and OpenAI-compatible providers;
- stdout action protocol and parent-shell execution;
- optional bounded output acquisition and no-replay behavior;
- local rules and AI fallback;
- privacy/redaction boundaries;
- doctor, development, tests, and uninstall.

Examples retain executable commands, config keys, environment names, JSON
fields, and file paths exactly. Update the English README to remove the
obsolete high-risk phrase wording and document language selection.

## 7. Affected Files

Expected production changes:

- `src/i18n.rs`: language types, resolver, source metadata, and catalogs.
- `src/lib.rs`: export the localization module.
- `src/main.rs`: bootstrap and localized top-level errors.
- `src/config.rs`: `language`, `FXXKAI_LANG`, resolution, summary, and
  serialization.
- `src/cli.rs`: localized help, management output, doctor, parsing errors, and
  internal shell-guard message.
- `src/ui.rs`: localized candidate rendering, selection, and yes/no prompts.
- `src/workflow.rs`: translator wiring and localized workflow messages.
- `src/rules.rs`: semantic local explanation rendering.
- `src/risk.rs`: typed risk reasons.
- `src/ai.rs`: explanation-language instruction and localized provider errors.
- `src/candidate.rs`, `src/context.rs`, `src/output.rs`, `src/shell.rs`, and
  `src/json.rs`: localized public error boundaries where applicable.
- `src/policy.rs`: remove phrase matching while preserving the matrix.
- `README.md` and new `README.zh-CN.md`: bilingual usage documentation.
- `.trellis/spec/backend/cli-command-assistant.md`: record the new config and
  confirmation contract.

Expected test changes:

- unit tests beside affected modules;
- `tests/cli_e2e.rs`;
- `tests/ai_http.rs`;
- `tests/shell_smoke.rs`.

## 8. Verification Strategy

### Locale and catalog

- Table-test every precedence level and both explicit languages.
- Cover `zh_CN.UTF-8`, `zh-CN`, modifiers, `C`, `POSIX`, empty, unsupported,
  and invalid explicit settings.
- Prove config serialization round-trips `language`.
- Prove English and Chinese catalogs render every user-facing semantic key.

### Safety and protocol

- Re-run all four policy cells and assert `0/1/1/2`.
- Assert high-risk confirmation never checks a fixed phrase.
- Assert cancellation at every confirmation produces no action.
- Assert Chinese candidate text and warnings stay off action stdout.
- Assert the authorized command bytes are identical under `en` and `zh-CN`.

### Rules and AI

- Assert representative local rule explanations and all risk reasons are
  Chinese in `zh-CN` and English in `en`.
- Inspect mock-provider requests for the requested explanation language.
- Return Chinese explanations from the mock server and prove commands are
  decoded and validated unchanged.

### CLI, docs, and shells

- Run Chinese and English help/config/doctor/error end-to-end cases.
- Syntax-check and runtime-test Bash, Zsh, and Fish wrappers.
- Trigger the invalid-action guard and assert a localized stderr message,
  status `125`, and no `eval`.
- Check every command example in both README files for consistency.

Required quality gate:

```sh
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

## 9. Rollback and Compatibility

The localization layer is additive. Reverting it restores English rendering
without migrating user data; config files that include `language` would need
that key removed before use with the old binary.

No command name, shell function name, public option, response field, action
protocol, risk category, or confirmation count changes. The only intentional
safety-input change is replacing exact phrase entry with a default-cancel
confirm/cancel interaction, as explicitly requested.
