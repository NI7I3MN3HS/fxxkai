# CLI Command Assistant Contract

## 1. Scope / Trigger

This specification applies to every change involving:

- the `fxxkai` CLI or public `fuck` shell function;
- failed-command context, local rules, or output capture;
- OpenAI-compatible requests and responses;
- command validation, risk classification, confirmations, or shell execution;
- Bash, Zsh, or Fish installation and generated integration code.

The feature crosses untrusted model data, local shell state, a terminal UI, and
parent-shell execution. A change is incomplete unless every affected boundary
and its tests are updated together.

## 2. Signatures

Public management commands:

```text
fxxkai init <bash|zsh|fish>
fxxkai shell <install|uninstall> <bash|zsh|fish>
fxxkai config <path|show|init|set|set-key|unset-key>
fxxkai doctor
```

Private interface used by generated shell functions:

```text
fxxkai fix --shell <shell> --exit-code <code> --command <command>
            [--cwd <dir>] [--output-file <file> | --output-stdin]
fxxkai generate --shell <shell> [--cwd <dir>] -- <intent...>
fxxkai __shell-action-rejected
```

Execution boundary:

```rust
pub struct AuthorizedAction(String);

impl AuthorizedAction {
    pub fn new(command: String) -> Result<Self, CandidateError>;
    pub fn write_stdout(&self) -> std::io::Result<()>;
}
```

On success, stdout is exactly one authorized single-line command without a
trailing newline. Human UI goes to `/dev/tty` or stderr. The shell wrapper
evaluates stdout only when the binary exits successfully and the value is
non-empty and contains no control characters.

## 3. Contracts

### Invocation and context

```text
InvocationMode =
  FixPrevious
  Generate { intent }

CommandContext {
  mode
  previous_command?
  previous_exit_code?
  output?
  output_source
  cwd
  shell
  os
  package_manager?
  available_executables
}
```

No arguments to `fuck` select fix mode. One or more arguments select AI
generation mode; the complete ordered argument sequence is the intent.

### Candidate and policy

`CommandCandidate` is the single typed candidate contract. Risk is the maximum
of the source hint and the local classifier; model output cannot lower it.

| Source | Normal risk | High risk |
| --- | ---: | ---: |
| Qualified local rule | 0 confirmations | 1 risk confirmation |
| AI | 1 confirmation | 2 confirmations |

A local candidate qualifies only when the unique top result clears the
confidence threshold and winner margin in `src/candidate.rs`.

Every required confirmation is an explicit confirm/cancel interaction whose
default is cancel. High-risk AI candidates receive two separate interactions,
with the second rendered as the final high-risk warning. Confirmation never
depends on entering or matching a fixed phrase.

### AI response

```json
{
  "status": "ok",
  "candidates": [
    {
      "command": "ls -la",
      "explanation": "Lists all entries."
    }
  ],
  "reason": null
}
```

The decoder in `src/ai.rs` owns this boundary. It rejects unknown fields,
duplicate JSON fields, prose, fenced code, refusals, truncation, empty or
oversized fields, control characters, multiline commands, and incompatible
shell syntax. The request requires `explanation` and refusal `reason` text in
the resolved interaction language and explicitly forbids translating command
source text.

### Configuration and environment

Config lives under `$XDG_CONFIG_HOME/fxxkai/config.toml` or
`~/.config/fxxkai/config.toml`.

```text
version
api_key
base_url
model
structured_output = auto | required | disabled
timeout_seconds
ai_enabled
tmux_capture
max_output_bytes
max_output_lines
language = auto | zh-CN | en
```

Supported environment overrides:

```text
FXXKAI_API_KEY
FXXKAI_BASE_URL
FXXKAI_MODEL
FXXKAI_STRUCTURED_OUTPUT
FXXKAI_TIMEOUT_SECONDS
FXXKAI_AI_ENABLED
FXXKAI_TMUX_CAPTURE
FXXKAI_LANG
```

The resolved interaction language uses this exact precedence:
`FXXKAI_LANG` > config `language` > `LC_ALL` > `LC_MESSAGES` > `LANG` >
English. `auto` detects a normalized system locale; locales whose language
component is `zh` resolve to `zh-CN`, and every other, missing, or unrecognized
locale resolves to `en`. Invalid explicit environment or config values are
errors. `config show` and `doctor` report the configured preference, effective
language, and effective source.

Never accept an API key through normal argv. Secret-bearing config files are
owner-only (`0600` on Unix). The curl adapter receives authorization through
stdin configuration, disables user curl configuration, and never follows
redirects. Request bodies use owner-only, create-new temporary files whose
names remain collision-safe across concurrent requests; every completed or
failed request removes its buffer. HTTP is allowed only for loopback
development endpoints.

### Sensitive context redaction

`config::redact_sensitive` is the single redaction boundary for model context
and provider diagnostics. Callers supply exact secrets; the redactor then:

- removes recognized credential headers (`Authorization`,
  `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `X-API-Key`, and `API-Key`)
  by replacing the complete line;
- replaces complete assignment lines for API keys, access/auth tokens,
  passwords, secrets, client secrets, and private keys;
- replaces complete lines containing `user:password@host` URL authorities;
- replaces bounded OpenAI, GitHub, GitLab, Slack, AWS access-key, and JWT-like
  token shapes while preserving non-sensitive text on the line.

Matching is case-insensitive where labels are involved, deterministic, and
idempotent. It must preserve line order and the input's trailing-newline state.
Generic prose containing words such as “token” or “secret”, short examples,
and ordinary dotted versions are not sufficient signals. Do not add
environment scanning, unbounded entropy detection, or a second redaction path.

### Shell and output

- Generated Bash, Zsh, and Fish functions capture the prior status before any
  other command.
- Final commands execute with parent-shell `eval` so `cd` and `export` persist.
- Generated integration source and managed markers are language-neutral and
  canonical. After rejecting empty or unsafe captured stdout, wrappers call
  the private `fxxkai __shell-action-rejected` renderer, execute nothing, and
  return `125`.
- Output sources are explicit input, opt-in bounded tmux capture, then absent.
- Missing output skips `requires_output` rules.
- The previous command is never rerun to obtain output.
- Install/uninstall refuses startup-file symlinks and edited or malformed
  managed content. Uninstall removes only the exact managed block and preserves
  all unrelated bytes.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| Previous status is zero, absent, or command is absent | Return non-zero; stdout remains empty |
| Local result is absent, low-confidence, or ambiguous | Invoke AI once when enabled |
| AI credentials are missing | Actionable error; stdout remains empty |
| Model refuses, truncates, or violates the schema | Fail closed; never parse prose as a command |
| Command contains a control character or exceeds bounds | Reject before policy or stdout |
| Risk syntax is unknown or cannot be tokenized | Classify high risk |
| A required confirmation has no controlling TTY | Fail closed |
| User cancels, enters an empty answer, or declines any confirmation | Return no action |
| Output provider is unavailable | Continue without output; never replay |
| `base_url` is non-HTTPS and not loopback | Reject configuration |
| Endpoint contains credentials, whitespace, malformed host/port, query, or fragment | Reject configuration |
| Shell startup path is a symlink or managed content is malformed | Refuse automated mutation |
| Curl receives a redirect | Do not follow; do not forward credentials |

## 5. Good / Base / Bad Cases

- Good: `gti status` fails, then `fuck` selects the unique executable-typo rule
  and emits only `git status` without an AI request or confirmation.
- Good: an AI candidate `ls -la` is rendered on stderr, confirmed once, and
  emitted on stdout.
- Base: error output is unavailable; command-only local rules still run and AI
  receives an explicit absent-output context.
- Bad: an AI response contains `````sh``, an unknown field, or a newline in the
  command; decoding fails and stdout is empty.
- Bad: `curl ... | sh`, `sudo`, deletion, overwrite, package mutation, dynamic
  evaluation, or unclassified syntax is treated as high risk.
- Bad: install targets `~/.zshrc` through a symlink; no file is replaced.

## 6. Tests Required

Every change must run:

```sh
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

Assertion points:

- `src/policy.rs`: all four confirmation counts and auto-execution flag.
- `src/workflow.rs`: AI call count, cancellation, local qualification, and
  empty action on failure.
- `src/i18n.rs`: language precedence, locale normalization, invalid explicit
  settings, and complete English/Chinese semantic rendering.
- `src/ai.rs` and `tests/ai_http.rs`: strict decoding, one-time capability
  fallback, redirect rejection, timeout, concurrent request-buffer allocation,
  cleanup, and credential containment across intent, failed-command, output,
  and provider-diagnostic fields.
- `src/rules.rs`: positive, negative, quoting, chain, output-required, and risk
  cases for every rule.
- `src/shell.rs` and `tests/shell_smoke.rs`: syntax, status/history capture,
  argument preservation, parent-shell `cd`, action status, stdout pollution,
  conflict detection, symlink refusal, and byte-preserving uninstall.
- `tests/cli_e2e.rs`: exact stdout action, missing credentials, no replay, and
  output-driven correction.

HTTP integration tests require permission to bind a temporary loopback port.
Test Bash, Zsh, and Fish when their binaries are available.

## 7. Wrong vs Correct

### Wrong

```rust
// Model text bypasses the typed boundary and reaches the shell.
println!("{model_text}");
```

```sh
# Replaying an arbitrary command to recover its output can duplicate effects.
previous_output="$(eval "$previous_command" 2>&1)"
```

### Correct

```rust
let assessment = risk::classify(&candidate.command);
candidate.risk = candidate.risk_hint.max(assessment.level);
let policy = policy_for(&candidate.source, candidate.risk);
for confirmation in policy.confirmations {
    if !ui.confirm(*confirmation, &candidate)? {
        return Err(WorkflowError::Cancelled);
    }
}
AuthorizedAction::new(candidate.command)?.write_stdout()?;
```

```text
history/status -> optional non-destructive output -> local rules -> AI fallback
-> strict decode -> local risk -> exact confirmation policy -> action protocol
-> parent-shell eval
```
