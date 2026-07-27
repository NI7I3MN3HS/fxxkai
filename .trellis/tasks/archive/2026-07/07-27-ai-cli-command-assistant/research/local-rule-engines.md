# Local Rule Engine Research

Research date: 2026-07-27

## Sources

- The Fuck repository and rule engine:
  - https://github.com/nvbn/thefuck
  - https://github.com/nvbn/thefuck/blob/master/thefuck/types.py
  - https://github.com/nvbn/thefuck/blob/master/thefuck/corrector.py
  - https://github.com/nvbn/thefuck/tree/master/thefuck/output_readers
  - https://github.com/nvbn/thefuck/blob/master/thefuck/shells/fish.py
- Pay Respects:
  - https://github.com/iffse/pay-respects
  - https://github.com/iffse/pay-respects/blob/main/rules.md
  - https://github.com/iffse/pay-respects/blob/main/flowchart.mmd
  - https://github.com/iffse/pay-respects/blob/main/module-runtime-rules/src/rules.rs
  - https://github.com/iffse/pay-respects/blob/main/module-request-ai/src/main.rs
- fixit:
  - https://github.com/eugene-babichenko/fixit
- ShellGPT:
  - https://github.com/TheR1D/shell_gpt

## Findings

### The Fuck

The Fuck models the failed invocation as a `Command` containing the command
string and combined output. Each Python rule exports two required functions:

- `match(command) -> bool`
- `get_new_command(command) -> string | list[string]`

Optional rule metadata includes:

- `enabled_by_default`
- `priority`
- `requires_output`
- `side_effect`

Rules are loaded from bundled files, a user rules directory, and third-party
packages. Enabled rules are ordered by priority. Generated candidates are
deduplicated and sorted before presentation. Command-specific rules commonly
combine exact output markers with parsed command arguments. Typo rules use
fuzzy matching over suggestions or executables.

Useful pattern:

1. keep rule matching and command transformation separate;
2. let rules declare whether error output is required;
3. attach priority and source metadata to candidates;
4. deduplicate after all matching rules run;
5. isolate Shell-specific history, quoting, alias expansion, and evaluation.

Important caveat: when no logger/instant-mode output is available, The Fuck
reruns the failed command to collect combined output. Re-executing an arbitrary
failed command can duplicate writes, network requests, deployments, or other
side effects and is not an acceptable silent fallback for this product.

### Pay Respects

Pay Respects is a modern Rust implementation with compiled rules, optional
runtime TOML rules, separate modules, Bash/Zsh/Fish initialization, and an AI
fallback module.

Its declarative rules are selected primarily by executable name. They support:

- cheap error substring matching as a first pass;
- command, error, Shell, executable, and argument-count conditions;
- command/error regex captures;
- argument slices and command templates;
- typo and selection expansion;
- compiled Rust functions for complex cases;
- XDG locations for user/runtime rules.

Its high-level flow is:

1. acquire error output;
2. run built-in and module suggestion sources;
3. prompt/execute a suggestion when found;
4. invoke fallback modules only when normal sources return no suggestion.

Error-output sources are tried in this order: supplied environment value,
terminal multiplexer/emulator capture, then rerunning the previous command.
The project supports a no-confirmation mode, but its AI module explicitly exits
without generating a suggestion in that mode. This is strong evidence that
deterministic rule output and probabilistic AI output should not share the same
automatic-execution policy.

Licensing note: Pay Respects binaries/modules are AGPL-3.0 and its libraries
are MPL-2.0. We may learn from its architecture, but must not copy its code or
rule corpus into a differently licensed project without a deliberate license
decision.

### fixit

fixit is another Rust alternative inspired by The Fuck. It reads the previous
command from Shell history and obtains output either by rerunning the command
or querying terminal/multiplexer APIs. Its documented quick-output adapters
include tmux, Zellij, iTerm, kitty, WezTerm, and Terminal.app. It supports
Bash, Zsh, and Fish initialization.

The useful lesson is that terminal scrollback integration can avoid rerunning a
failed command, but terminal-specific adapters broaden the compatibility and
test matrix substantially.

### ShellGPT

ShellGPT focuses on natural-language command generation. It includes OS/Shell
context and presents generated commands through an explicit
execute/describe/abort interaction. Its Shell integration can place a
suggestion into the editable command buffer instead of directly executing it.

The useful lesson is to keep generated command text structurally separate from
prose and to make model-generated execution an explicit user action.

## Recommended Rule Model for fxxkai

Use a layered rule engine with one normalized input contract:

```text
CommandContext
  raw_command
  parsed_arguments
  combined_output?       # optional
  exit_code
  cwd
  shell
  os
  aliases
  available_executables
```

Each rule should provide:

```text
id
command selectors
requires_output
match conditions
candidate transformation
priority
confidence
risk hint
```

Each result should become a common `CommandCandidate` containing:

```text
command
explanation
source = local_rule | ai
source_id
confidence
risk
```

Recommended evaluation order:

1. command-specific exact/output-marker rules;
2. general deterministic transforms;
3. fuzzy executable/subcommand corrections;
4. candidate validation, risk classification, sorting, and deduplication;
5. AI fallback only when no local candidate clears the confidence threshold.

Use declarative bundled rule data for simple matching/templates and compiled
code for complex transformations. Design the schema for future XDG user rules,
but keep loading arbitrary user rules out of the first implementation slice.

## Recommended Initial Rule Set

Start with a small, test-heavy set rather than porting the full The Fuck corpus:

1. executable typo against PATH, aliases, and Shell built-ins;
2. Git subcommand typo using Git's own “did you mean” output;
3. `git push` missing upstream using Git's emitted recommendation;
4. mistyped `cd` target against sibling paths;
5. `cd` into a missing directory with an explicit `mkdir -p && cd` candidate;
6. duplicated command token such as `git git status`;
7. common package-manager privilege failures, classified as high risk;
8. local executable missing its executable bit, classified as high risk;
9. command-specific option/subcommand suggestions emitted by Cargo, Docker,
   Git, and common package managers where the output contains an exact fix.

Every bundled rule needs positive, negative, quoting, chained-command, and
risk-classification tests.

## Output Capture Recommendation

- Never silently rerun an arbitrary failed command to obtain its output.
- Prefer output supplied by Shell/terminal integration.
- Add terminal-emulator or multiplexer adapters only as optional capabilities.
- When output is unavailable, run only rules that declare
  `requires_output = false`; otherwise continue to the AI fallback with the
  limited context and report that the original error output was unavailable.

## Safety Decision Reopened by Evidence

The current product decision says normal-risk no-argument corrections execute
without confirmation, including the AI fallback. Research shows Pay Respects
intentionally disables AI in its no-confirmation mode, while ShellGPT confirms
model-generated commands. Recommended revision:

- high-confidence, normal-risk local rule: execute without confirmation;
- normal-risk AI fallback: require one confirmation;
- high-risk result from either source: apply the already agreed additional
  risk confirmation.

This keeps the fast local-rule path while preventing probabilistic AI output
from being silently executed.
