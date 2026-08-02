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
fxxkai uninstall [--keep-config]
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
Fix mode retains the sorted, bounded full executable inventory used by local
rules and adaptive correction. Generate mode leaves `available_executables`
empty and checks only the ordered supported package-manager names in the first
128 `PATH` directories; the AI projection therefore remains unchanged.

### Candidate and policy

`CommandCandidate` is the single typed candidate contract. Risk is the maximum
of the source hint and the local classifier; model output cannot lower it.

| Source | Normal risk | High risk |
| --- | ---: | ---: |
| Qualified local rule | 0 confirmations | 1 risk confirmation |
| AI | 1 confirmation | 2 confirmations |

A local candidate qualifies only when the unique top result clears the
confidence threshold and winner margin in `src/candidate.rs`.

Risk classification resolves leading assignments and the shared conservative
`command`/`env`/`sudo`/`doas` wrapper grammar before normalizing basenames only
at wrapper and executable positions. Redirection targets and ordinary arguments
never become executable positions. Ambiguous wrapper resolution fails closed,
and remote-download pipelines use the same resolved segment metadata.

Every required confirmation is an explicit confirm/cancel interaction whose
default is cancel. High-risk AI candidates receive two separate interactions,
with the second rendered as the final high-risk warning. Confirmation never
depends on entering or matching a fixed phrase.

### Adaptive local engine

`src/local.rs` performs one deterministic dedup/rank pass over reviewed rules
and adaptive candidates. Fix mode invokes AI at most once, and only when that
combined result is absent, ambiguous, or below the local qualification
threshold.

The adaptive path accepts one conservatively parsed simple command. It rejects
shell operators, substitutions, malformed quoting, control characters, and
unknown wrapper syntax. Discovery is lazy and local: probe only the failed
executable, trying a fingerprint-valid cache, fixed-argv `--usage-spec`, then
bounded conventional `--help`. Bash and Zsh stop at static evidence. Fish may
evaluate fixed-source `complete -C` only when static evidence has no qualified
winner; pass the failed line as argv, strip fxxkai credentials, enforce
deadline/output limits, and never cache contextual results. A unique bounded
Fish result may form an ephemeral manifest when the CLI exposes no usable
Usage/help tree; it is valid only for that invocation and cwd.

Every discovery/completion probe runs in its own process group with null stdin
and bounded stdout/stderr. Timeout, overflow, non-zero failure, and normal
completion terminate the whole group before returning so a descendant cannot
retain a pipe and defeat the deadline. An incomplete cached command path is a
hint, not a terminal result: discovery may upgrade it with validated detailed
help. Nested dynamic Usage choices/includes/scripts mark the owning path
incomplete and are never executed.

Adaptive auto-eligible edits are limited to executable typo, subcommand typo,
option typo, option placement, missing separator, grammar-validated duplicate
token, validated emitted same-executable recommendation, and contextual
argument. Every candidate must preserve the wrapper/executable target (except
the bounded executable replacement), stay inside the mechanical edit budget,
and validate introduced commands/options against complete grammar or unique
contextual evidence. Moving a separated value-taking option always moves the
option and its value as one span; never detach or reinterpret the value.
Emitted recommendations must start at an accepted recommendation marker and
must not come from negative or remote-example prose, even when the quoted
command is otherwise grammar-valid. Usage `write`/`destructive` effects may
raise a risk hint; `read`/`unknown` can never lower the source-agnostic risk
classifier.

Capability manifests live at
`$XDG_CACHE_HOME/fxxkai/capabilities-v1` or the
`~/.cache/fxxkai/capabilities-v1` fallback. The exact owner marker, private
permissions, known entry names, non-symlink path, schema, executable/source
fingerprints, locale, and bounds are required. Corruption is a miss, not
authorization. A pre-existing cache root and every owned parent are validated
for type, symlinks, and private permissions before creating or changing the
owner marker; validation failure must be non-mutating. Usage/help/completion/
cache data is never appended to AI requests, and discovery does not initiate
network traffic.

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
adaptive_enabled
adaptive_completions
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
FXXKAI_ADAPTIVE_ENABLED
FXXKAI_ADAPTIVE_COMPLETIONS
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
- Clean uninstall plans Bash, Zsh, Fish, configuration, the pinned dist receipt,
  the marker-proven capability cache, and the supported install channel before
  mutation. It renders the exact owned paths, then requires one ordinary
  confirm/cancel interaction whose default is cancel; this management
  confirmation is separate from candidate execution policy and never writes
  an authorized action to stdout.
- `fxxkai uninstall` removes the exact owned configuration by default;
  `--keep-config` preserves its bytes, permissions, and stored API key. A
  malformed owned config remains removable because uninstall selects a
  best-effort locale without loading config. The capability cache is removed
  regardless of `--keep-config`. An unsafe/missing marker, unknown cache or app
  entry, symlink, changed snapshot, receipt mismatch, copied/source/Cargo
  executable, or Homebrew prefix mismatch fails closed before cleanup.
- Curl self-removal requires the pinned `fxxkai-receipt.json` schema and an
  exact canonical executable match. Homebrew removal directly spawns
  `brew uninstall --formula fxxkai` with fixed argv and rolls back prior
  application/shell changes if the package command fails. Shell backups are
  always retained.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| Previous status is zero, absent, or command is absent | Return non-zero; stdout remains empty |
| Local result is absent, low-confidence, or ambiguous | Invoke AI once when enabled |
| AI credentials are missing | Actionable error; stdout remains empty |
| Model refuses, truncates, or violates the schema | Fail closed; never parse prose as a command |
| Command contains a control character or exceeds bounds | Reject before policy or stdout |
| Risk syntax is unknown or cannot be tokenized | Classify high risk |
| A path-qualified wrapper or executable is resolved | Normalize only that execution position; retain the original word for `/dev/*` evidence |
| Leading redirection syntax precedes an executable | Exclude its attached unquoted I/O number and target, then resolve the real executable; never reinterpret the target itself |
| Wrapper syntax cannot be resolved conservatively | Classify high risk without widening the adaptive parser's accepted grammar |
| A formerly high remote pipeline reaches an interpreter after `&&` or `||` | Preserve a fail-closed high result without labeling it as a direct remote pipe |
| Generate mode collects command context | Keep the full executable inventory empty and perform only bounded targeted package-manager checks |
| A required confirmation has no controlling TTY | Fail closed |
| User cancels, enters an empty answer, or declines any confirmation | Return no action |
| Output provider is unavailable | Continue without output; never replay |
| Adaptive discovery/completion is unavailable, times out, is oversized, or malformed | Continue with reviewed rules and at most one AI fallback |
| A probe descendant retains stdout/stderr after the direct child exits | Terminate the process group and return within the configured deadline |
| A cached command path is incomplete | Reprobe only the needed validated path; never treat incompleteness as authority |
| Usage contains nested dynamic choices, includes, mounts, or scripts | Mark the owning path incomplete; execute none of them |
| Static discovery is absent but Fish returns one bounded unique completion | Build an invocation-only contextual manifest; never persist it |
| Error prose negates a command or attributes it to a remote/example source | Reject it as emitted-command evidence |
| Option placement would separate a value-taking option from its argument | Reject or move the pair atomically |
| Adaptive result is ambiguous, low-confidence, outside edit budget, or grammar-invalid | Do not auto-authorize; use the normal fallback path |
| `adaptive_enabled=false` | Skip discovery and retain reviewed-rule-plus-AI behavior |
| `adaptive_completions=false` | Skip Fish evaluation while retaining static adaptive discovery |
| A pre-existing cache root is a symlink, non-directory, or not owner-private | Fail without creating/changing its owner marker or entries |
| `base_url` is non-HTTPS and not loopback | Reject configuration |
| Endpoint contains credentials, whitespace, malformed host/port, query, or fragment | Reject configuration |
| Shell startup path is a symlink or managed content is malformed | Refuse automated mutation |
| Clean-uninstall confirmation is cancelled or has no controlling TTY | Remove nothing; return cancellation |
| Any owned path is a symlink, changed after preview, or accompanied by an unknown app entry | Fail closed and roll back any prior mutation |
| Dist receipt and current executable differ, or Homebrew prefix does not own the executable | Refuse binary/package removal with manual guidance |
| Curl receives a redirect | Do not follow; do not forward credentials |

## 5. Good / Base / Bad Cases

- Good: `gti status` fails, then `fuck` selects the unique executable-typo rule
  and emits only `git status` without an AI request or confirmation.
- Good: an AI candidate `ls -la` is rendered on stderr, confirmed once, and
  emitted on stdout.
- Base: error output is unavailable; command-only local rules still run and AI
  receives an explicit absent-output context.
- Good: a completion-only Fish CLI returns one unique contextual subcommand;
  the candidate is qualified for the current cwd without writing it to cache.
- Base: cached root help is incomplete; only the failed validated subcommand
  path is reprobed and upgraded.
- Bad: an AI response contains `````sh``, an unknown field, or a newline in the
  command; decoding fails and stdout is empty.
- Bad: `Do not run "tool delete"` or `remote suggests: tool delete` is present
  in stderr; neither line becomes local emitted-command evidence.
- Bad: an option-placement edit moves `--output` but leaves its following path
  behind; the operator must instead move both spans or decline the edit.
- Bad: `curl ... | sh`, `sudo`, deletion, overwrite, package mutation, dynamic
  evaluation, or unclassified syntax is treated as high risk.
- Good: `env /bin/rm -rf build` resolves `rm` through the shared wrapper grammar
  and remains high risk; `printf '%s' /bin/rm` keeps `/bin/rm` as an argument.
- Bad: `/dev/sda` loses `DirectDeviceAccess` after basename normalization, or
  `0<input /bin/rm -rf build` treats `0` as the executable and misses `rm`.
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
  cleanup, and credential containment.
- `src/rules.rs`: positive, negative, quoting, chain, output-required, and risk
  cases for every rule.
- `src/command.rs`, `src/capability.rs`, `src/discovery.rs`,
  `src/completion.rs`, `src/adaptive.rs`, and `src/local.rs`: conservative
  parsing, bounded manifests/probes, incomplete-cache upgrades, nested dynamic
  Usage rejection, completion-only ephemeral manifests, all eight operators,
  value-pair-preserving option placement, anchored emitted recommendations,
  ambiguity, risk raising, and combined ranking.
- `src/risk.rs`: bare and path-qualified executable parity, shared wrapper and
  assignment resolution, ordinary/redirection path negative cases, attached
  unquoted I/O descriptors, retained raw `/dev/*` evidence, and monotonic
  remote-pipeline classifications across control operators.
- `src/probe.rs`: null stdin, stripped credentials, output caps, direct-child
  and descendant-held-pipe deadlines, and whole-process-group termination.
- `src/cache.rs`: fingerprint invalidation, strict decoding, private ownership,
  pre-mutation root/parent validation, marker/entry/symlink refusal, atomic
  concurrency, and diagnostics.
- `src/shell.rs` and `tests/shell_smoke.rs`: syntax, status/history capture,
  argument preservation, parent-shell `cd`, action status, stdout pollution,
  conflict detection, symlink refusal, and byte-preserving uninstall.
- `src/uninstall.rs`: all-shell preflight, exact receipt/executable ownership,
  cache marker/entry/symlink refusal and rollback, default config deletion,
  `--keep-config`, fixed-argv Homebrew handling, snapshot revalidation, and
  rollback.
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
history/status -> optional non-destructive output -> reviewed + adaptive local
engine -> one AI fallback -> strict decode -> local risk -> exact confirmation
policy -> action protocol -> parent-shell eval
```
