# Adaptive Command Correction Design

## 1. Problem and design intent

`fxxkai` currently knows executable names and a small set of compiled rules.
That gives reliable behavior for known cases, but each new CLI vocabulary would
otherwise require another command-specific table or parser.

The adaptive engine should answer a narrower question:

> Given a failed simple command, what small mechanical edit is uniquely
> supported by the capabilities of the installed executable and the current
> local context?

It deliberately does not answer intent-dependent questions such as whether to
force-push, delete a directory, install a dependency, kill a process, or
construct a multi-step recovery plan.

## 2. Key decisions

1. **Deterministic first release.** No AI-generated manifest or semantic rule is
   persisted. Existing semantic rules and confirmed AI fallback remain.
2. **Lazy discovery.** Probe only the executable and valid command ancestors in
   the failed invocation. Never execute all programs found on `PATH`.
3. **Evidence is not authorization.** Manifest, help, completion, and error
   output are untrusted inputs. They produce typed evidence which must pass
   candidate validation, qualification, risk classification, policy, and the
   one-line action protocol.
4. **Mechanical edits only.** Auto-eligible adaptive candidates are restricted
   to a validated single-command shape and a small edit budget.
5. **Static and contextual data stay separate.** Persist version-specific
   command grammar; do not persist cwd-specific completion candidates.
6. **One focused parser dependency is justified.** Add the `kdl` 6.x crate with
   default features disabled for current Usage KDL v2 parsing. Hand-writing a
   partial KDL parser would create greater correctness and security risk. Keep
   the existing strict JSON parser for the internal cache and AI boundary.
7. **Incremental rollout.** Run adaptive candidates alongside existing rules
   first. Remove a redundant hard-coded vocabulary only after parity tests.

## 3. Architecture

```text
shell integration
  -> CommandContext
  -> workflow::run_fix
  -> local::evaluate
       -> rules::evaluate                 existing reviewed semantic rules
       -> adaptive::evaluate
            -> command::parse_simple
            -> emitted evidence
            -> cache::load
            -> discovery::discover        only on cache miss/incomplete path
            -> completion::complete       contextual, not persisted
            -> correction operators
       -> candidate::deduplicate_and_rank
  -> qualified local winner or one AI fallback
  -> risk::classify
  -> policy confirmations
  -> AuthorizedAction
  -> parent-shell eval
```

### Proposed modules

| Module | Responsibility |
| --- | --- |
| `command.rs` | Conservative simple-command lexer, raw token spans, wrapper resolution, mechanical edits |
| `capability.rs` | `ToolManifest` and command/option/argument/effect contracts |
| `probe.rs` | Deadline- and output-bounded fixed-argv subprocess execution |
| `cache.rs` | XDG cache path, strict JSON codec, fingerprints, atomic I/O, ownership checks |
| `discovery.rs` | Usage and conventional-help adapters plus manifest merge |
| `completion.rs` | Ephemeral contextual providers, initially Fish |
| `adaptive.rs` | Generic operators, evidence scoring, auto-eligibility checks |
| `local.rs` | Aggregates existing rules and adaptive candidates |

The existing `rules.rs` remains the owner of reviewed semantic recipes during
this phase.

## 4. Contracts

### 4.1 Parsed invocation

```rust
struct ParsedInvocation<'a> {
    raw: &'a str,
    executable: ResolvedExecutable,
    wrappers: Vec<Wrapper>,
    tokens: Vec<TokenSpan<'a>>,
}

struct TokenSpan<'a> {
    value: String,
    raw: &'a str,
    start: usize,
    end: usize,
}
```

The parser accepts one simple Bash/Zsh/Fish-compatible command and preserves
the original byte spans. It rejects or marks unsupported:

- control characters and newlines;
- pipelines, redirections, command lists, substitutions, and backgrounding;
- unterminated or ambiguous quoting;
- unknown wrapper syntax.

Initial wrapper resolution supports direct commands plus conservative forms of
`command`, `env`, `sudo`, and `doas`. Unknown wrappers skip the adaptive layer.
Untouched token bytes are copied exactly; only the selected token span changes.

### 4.2 Tool manifest

```rust
struct ToolManifest {
    schema_version: u32,
    producer_version: String,
    executable: ExecutableFingerprint,
    locale: String,
    root: CommandSpec,
    dependencies: Vec<SourceFingerprint>,
    completeness: Completeness,
}

struct CommandSpec {
    name: String,
    aliases: Vec<String>,
    description: Option<String>,
    subcommands: Vec<CommandSpec>,
    options: Vec<OptionSpec>,
    positionals: Vec<ArgumentSpec>,
    effect: Effect,
    evidence: Evidence,
}

enum Effect {
    Unknown,
    Read,
    Write,
    Destructive,
}

struct Evidence {
    source: CapabilitySource,
    confidence: u16,
}
```

`Effect::Write` and `Effect::Destructive` may only raise the existing risk hint.
`Read` and `Unknown` never lower the command-string classifier result and do
not independently make a candidate auto-eligible.

Every decoded string, collection, nesting depth, and total manifest size has a
hard limit. Duplicate canonical subcommands/options and conflicting value
requirements mark the affected node incomplete rather than selecting one
silently.

### 4.3 Local candidate provenance

Replace the binary local-rule label with typed local provenance while
preserving the existing local-versus-AI policy:

```rust
enum CandidateSource {
    Local(LocalSource),
    Ai(String),
}

enum LocalSource {
    BundledRule(String),
    Adaptive {
        provider: String,
        operator: String,
        executable: String,
    },
}
```

`CandidateSource::is_local()` becomes the single policy and qualification
predicate. English and Chinese source labels render the structured provenance.

## 5. Capability-source pipeline

Discovery is sequential and strongest-first so that weaker or more invasive
probes are skipped when sufficient evidence already exists.

### 5.1 Current command output

Before spawning anything, extract restricted evidence from the captured error:

- an invalid token;
- a quoted or code-formatted suggested token;
- a literal same-executable command after markers such as `Run`, `Use`, `Try`,
  or `Did you mean`;
- conventional usage sections already present in the error.

Output text alone cannot authorize an arbitrary command. It may:

- corroborate a token that also exists in the manifest;
- identify which original token should be replaced;
- raise a candidate's confidence;
- raise risk.

A full emitted command is accepted by the adaptive layer only when it parses as
one simple command, keeps the same resolved executable/wrapper chain, contains
no shell operators, validates against known grammar, and stays within the
mechanical edit budget. Other emitted plans remain semantic/AI territory.

### 5.2 Cache

Load a valid manifest for the canonical executable fingerprint, locale, and
source dependencies. A cache hit performs no subprocess work.

### 5.3 Usage specification

Probe the canonical executable with fixed argv:

```text
<executable> --usage-spec
```

Parse current KDL v2 through the reviewed `kdl` crate. Import only bounded,
local command structure:

- `cmd`, `alias`, `flag`, `arg`, `choices`, help text, and effect fields;
- global flags and required/value-bearing option metadata.

External includes, mounted commands, scripts, and dynamic choices are not
executed by the manifest parser. They mark the relevant node incomplete so an
ephemeral completion provider can handle the current invocation instead.
Legacy KDL v1 compatibility is deferred until a fixture demonstrates demand.

### 5.4 Conventional help

When Usage is unsupported or incomplete, invoke only the root and already
validated command ancestors needed for the failed token:

```text
<executable> [validated ancestors...] --help
```

Set `LC_ALL=C`, `LANG=C`, `TERM=dumb`, `NO_COLOR=1`, and pager-disabling
variables. Parse only conventional structural headings and first-column
tokens, including `Commands`, `Available Commands`, `Options`, `Flags`, and
`Usage`. Natural-language descriptions are not converted into remediation.

Limits:

- command-path depth: 8;
- spawned help processes per correction: 4;
- manifest nodes: 2,048;
- aggregate options: 4,096;
- individual text field: 1,024 bytes.

Unsupported or localized formats return an incomplete manifest, not guessed
grammar.

### 5.5 Fish contextual completion

When the invocation shell is Fish and static evidence does not produce a
qualified winner, invoke Fish with fixed script text and pass the command line
as an argv value; never interpolate it into Fish source. Parse the standard
candidate-plus-tab-description output of `complete -C`.

Fish completion conditions and argument expressions can execute installed
shell/tool code. Therefore:

- the provider has its own `adaptive_completions` kill switch;
- it runs only for the currently failed command;
- it receives no `FXXKAI_API_KEY` or other fxxkai secret;
- it is deadline/output bounded;
- results are never persisted;
- candidates are still treated as untrusted evidence.

Bash and Zsh completion-function evaluation is deferred. Their users still
receive Usage/help/error-driven adaptive correction.

## 6. Probe runner

```rust
struct ProbeRequest {
    program: PathBuf,
    args: Vec<OsString>,
    cwd: PathBuf,
    environment: ProbeEnvironment,
    deadline: Duration,
    max_output_bytes: usize,
}

enum ProbeResult {
    Success(BoundedOutput),
    Unsupported(BoundedOutput),
    TimedOut,
    OutputLimitExceeded,
    SpawnFailed,
}
```

Properties:

- direct `Command` argv, never `sh -c`;
- null stdin;
- piped/drained stdout and stderr with a combined hard cap;
- `try_wait` deadline loop followed by child termination;
- total cold-discovery budget of 1 second;
- default per-output cap of 128 KiB;
- cwd fixed to the captured command cwd;
- controlled locale/pager/color variables;
- removal of fxxkai credential variables before spawn.

The runner is injected as a trait in tests. Fixture programs cover success,
timeout, oversized output, non-zero status, malformed UTF-8, and attempted
stdin reads. A provider failure never prevents existing rules or AI fallback.

## 7. Cache design

Location:

```text
$XDG_CACHE_HOME/fxxkai/capabilities-v1/
~/.cache/fxxkai/capabilities-v1/     # fallback
```

The directory contains an owner/schema marker and strictly named manifest
files. File names use a deterministic non-cryptographic digest; the complete
canonical identity inside the file is always verified to prevent collision
confusion.

Executable fingerprint inputs:

- canonical path;
- file length and modification timestamp;
- Unix device/inode when available;
- optional reported version;
- manifest locale and source dependency fingerprints.

Safety:

- cache root `0700`, files `0600` on Unix;
- no symlink traversal;
- bounded strict decoding with unknown/duplicate-field rejection;
- create-new temporary files and atomic rename;
- malformed entries are ignored and rebuilt only after path ownership checks;
- contextual completion values are not cached;
- cache is disposable and never contains API credentials.

Clean uninstall always removes the verified owned cache root, including when
`--keep-config` is selected. Unknown entries, unsafe symlinks, or a missing/
invalid owner marker fail closed and produce manual cleanup guidance.

## 8. Correction operators

Operators consume the parsed invocation, current output evidence, static
manifest, and ephemeral contextual candidates.

| Operator | Qualification rule |
| --- | --- |
| Executable typo | Unique close match in the existing `PATH` index |
| Subcommand typo | Unique close canonical name/alias under the validated parent |
| Option typo | Unique option match at the resolved command; preserve `=value` |
| Option placement | Error identifies misplaced option and grammar validates destination |
| Missing separator | Split or add hyphen only when resulting path exists in grammar |
| Duplicate token | Delete only when the remaining invocation validates; fixes current over-broad duplicate rule |
| Emitted suggestion | Output evidence plus complete grammar validation and mechanical edit budget |
| Dynamic argument | Unique contextual completion candidate for the exact cursor position |

Edit-distance limits scale with token length, include adjacent transposition,
and require a winner margin. Aliases are valid without being rewritten to the
canonical form unless the failed output identifies the alias as invalid.

### Auto-eligibility invariant

An adaptive candidate can qualify as local only when all are true:

1. the original and candidate are single simple commands;
2. executable identity and wrapper chain are unchanged, except the dedicated
   executable-typo operator;
3. the change is a bounded token replacement, insertion, deletion, or
   relocation implemented by a named operator;
4. every introduced command/option token exists in capability evidence;
5. no new shell operator, expansion, substitution, redirection, or control
   character appears;
6. confidence clears the existing threshold and the top result clears the
   winner margin;
7. risk is recomputed from the complete resulting command.

Multi-command plans, arbitrary added programs, or unvalidated free-form text
cannot enter the auto-executing local path.

## 9. Configuration and diagnostics

Add backward-compatible optional settings:

```text
adaptive_enabled = true
adaptive_completions = true
```

Environment overrides:

```text
FXXKAI_ADAPTIVE_ENABLED
FXXKAI_ADAPTIVE_COMPLETIONS
```

No timeout/size tuning is public in the first release; internal bounded
constants avoid creating unsupported compatibility surface.

`fxxkai doctor` reports:

- adaptive engine enabled/disabled state and source;
- dynamic completion enabled/disabled state;
- cache root and valid/invalid entry counts using redacted paths;
- Usage parser availability;
- Fish provider availability when relevant;
- non-fatal adapter diagnostics.

Normal correction remains quiet. A discovery failure is shown only when it is
the actionable reason no local or AI result can be produced; otherwise it is
available through `doctor`.

## 10. Integration and migration

1. Extract the current private `SimpleCommand` behavior into the conservative
   shared parser and keep existing rule tests passing.
2. Introduce structured local provenance and update policy/i18n tests without
   changing confirmation counts.
3. Aggregate existing and adaptive candidates. Existing reviewed rules retain
   their priorities during rollout.
4. Add parity fixtures for the current executable typo, Git/Cargo/Docker
   subcommand, exact-output, and duplicate-token paths.
5. Only then remove duplicated hard-coded vocabulary branches whose adaptive
   replacement has positive, negative, quoting, chained-command, and risk
   coverage.

There is no user data migration. Older configs receive default adaptive values.
The cache is new, versioned, and disposable.

## 11. Failure and fallback matrix

| Failure | Behavior |
| --- | --- |
| Command is not a conservative simple command | Skip adaptive; existing rules/AI continue |
| Executable cannot be resolved canonically | Use existing executable typo path or AI |
| Cache is absent/stale/malformed | Bounded discovery, then safe fallback |
| Usage flag unsupported | Try bounded help |
| Usage/help output malformed or oversized | Mark source unavailable; never guess |
| Fish missing/disabled/times out | Skip contextual completion |
| Multiple close candidates | No local auto-execution; AI called once |
| Effect missing | No risk downgrade |
| Candidate adds shell syntax or fails grammar | Reject before ranking |
| Any adapter panics/fails | Convert to provider error; stdout action remains empty unless another path succeeds |

## 12. Rollout and rollback

- Ship adaptive evaluation enabled but alongside existing rules.
- `adaptive_enabled=false` restores the prior local-rule-plus-AI behavior
  without deleting cache data.
- `adaptive_completions=false` retains static Usage/help correction while
  disabling installed completion execution.
- A cache schema bump writes a new versioned directory; it never mutates old
  entries in place.
- `adaptive_enabled=false` is the supported same-version operational rollback.
  Because the current config parser intentionally rejects unknown keys, a
  binary downgrade to a version predating these settings requires first
  unsetting the two adaptive keys; this is documented and tested rather than
  silently weakening strict config parsing.

## 13. Deferred work

- AI-generated or persisted semantic remediation.
- Bash/Zsh completion-function evaluation.
- Usage KDL v1 compatibility and dynamic `mount` execution.
- Native framework-specific completion protocols such as unstable clap dynamic
  completion or Cobra internal completion commands.
- User-authored executable rule plugins.
- Network documentation/package-registry discovery.
- Telemetry or uploading capability/cache data.
