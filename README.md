# fxxkai

`fxxkai` is a local-first command-line assistant that corrects a failed shell
command or turns a natural-language request into a reviewable command. The
compiled management binary is named `fxxkai`; installing its shell integration
creates the public `fuck` function.

The MVP supports macOS and Linux with Bash, Zsh, and Fish.

> This repository does not currently grant an open-source license. The owner
> has intentionally deferred license selection and package publication.

## How it behaves

There are two deterministic modes:

```sh
fuck
fuck list every JSON file modified today
```

- With no arguments, `fuck` reads the previous command and its captured exit
  status. It tries original, compiled local rules first and calls AI only when
  no local result is uniquely qualified.
- With arguments, every argument after `fuck` is joined as the natural-language
  intent. This mode always uses the configured AI provider.

The tool **never reruns the failed command to collect output**. Rules that need
error output are skipped when output is unavailable.

### Execution policy

Risk is classified locally. The model cannot label a command safe or lower its
risk.

| Candidate | Normal risk | High risk |
| --- | --- | --- |
| Unique, qualified local rule | Executes without a prompt | One risk confirmation |
| AI | One execution confirmation | Normal confirmation plus an explicit high-risk phrase |

Candidate selection, when several AI candidates are returned, is separate from
execution confirmation. Cancellation, invalid model output, unavailable TTY,
or any error leaves the action channel empty.

This classification reduces accidental execution; it is not a sandbox or a
proof that a command is safe.

## Prerequisites and build

- [mise](https://mise.jdx.dev/) for the pinned Rust toolchain
- `curl` at runtime for OpenAI-compatible HTTPS requests
- Bash, Zsh, or Fish
- `tmux` only if its optional output provider is enabled

```sh
mise trust
mise install
mise exec -- cargo build --release
install -m 755 target/release/fxxkai ~/.local/bin/fxxkai
```

Ensure `~/.local/bin` is on `PATH`, then verify:

```sh
fxxkai doctor
```

The Rust package deliberately has no third-party crate dependencies.

## Shell setup

Inspect the generated integration without changing any files:

```sh
fxxkai init bash
fxxkai init zsh
fxxkai init fish
```

Enable it automatically:

```sh
fxxkai shell install zsh
exec zsh
```

Replace `zsh` with `bash` or `fish`. Managed installation uses:

- Bash: `~/.bash_profile` on macOS, `~/.bashrc` on Linux
- Zsh: `~/.zshrc`
- Fish: `$XDG_CONFIG_HOME/fish/conf.d/fxxkai.fish`, or the equivalent under
  `~/.config`

Bash and Zsh changes use an exact managed block and create a timestamped backup
before modifying an existing file. Fish uses one exact, tool-owned `conf.d`
file. Installation is idempotent and refuses an existing `fuck` function,
alias, edited block, or conflicting Fish file.

Remove only fxxkai-managed content:

```sh
fxxkai shell uninstall zsh
```

Uninstall also creates a backup before changing an existing startup file. If
managed content was edited, automated removal fails closed and asks for manual
review.

## Configuration

The configuration path is:

```text
$XDG_CONFIG_HOME/fxxkai/config.toml
~/.config/fxxkai/config.toml
```

Create and inspect it:

```sh
fxxkai config init
fxxkai config path
fxxkai config show
```

`show` never prints the key. Store a key through a no-echo TTY prompt:

```sh
fxxkai config set-key
```

API keys are intentionally rejected from normal command-line arguments because
argv can be retained in shell history and process listings. An environment
variable is also supported:

```sh
export FXXKAI_API_KEY='...'
```

Example configuration:

```toml
version = 1
base_url = "https://api.openai.com/v1"
model = "your-provider-model"
structured_output = "auto"
timeout_seconds = 30
ai_enabled = true
tmux_capture = false
max_output_bytes = 16384
max_output_lines = 200
```

Set non-secret values with:

```sh
fxxkai config set model your-model
fxxkai config set base_url https://provider.example/v1
fxxkai config set structured_output auto
fxxkai config set ai_enabled false
```

Dedicated environment overrides are:

- `FXXKAI_API_KEY`
- `FXXKAI_BASE_URL`
- `FXXKAI_MODEL`
- `FXXKAI_STRUCTURED_OUTPUT`
- `FXXKAI_TIMEOUT_SECONDS`
- `FXXKAI_AI_ENABLED`
- `FXXKAI_TMUX_CAPTURE`

Secret-bearing configuration must be owner-only (`0600`) on Unix. Plain HTTP
endpoints are rejected except for loopback development servers. Redirects are
not followed, preventing a credential from being forwarded to another origin.

`structured_output = "auto"` tries JSON Schema once, then retries once without
the schema only if the provider explicitly rejects that capability.
`"required"` fails instead; `"disabled"` starts with strict JSON-only mode.
Every mode still uses the same strict local decoder and risk classifier.

Set `ai_enabled = false` to retain deterministic local corrections without AI.
Natural-language generation and local-rule misses then return a clear no-action
error.

## Previous command and error output

The shell function captures the previous status before running another command
and obtains the previous command from shell history. Human-readable UI goes to
the terminal/stderr. After all required confirmations, binary stdout contains
exactly one validated, single-line action; the wrapper evaluates that action in
the current shell so `cd`, `export`, functions, and aliases can affect the
parent session.

The wrapper rejects empty, multiline, or carriage-return-polluted stdout even
if a faulty binary reports success.

Error output is optional and bounded. Sources are tried in this order:

1. An explicit output file or stdin passed to the internal `fxxkai fix`
   interface.
2. Opt-in, bounded `tmux capture-pane`.
3. No output.

For shell integrations, an advanced caller can set `FXXKAI_OUTPUT_FILE` to a
file containing output for the immediately preceding command. The caller owns
its lifecycle and must not reuse stale output.

Enable tmux capture only after considering its privacy impact:

```sh
fxxkai config set tmux_capture true
```

A pane can include unrelated sensitive text, so this provider is disabled by
default. Provider failures become “output unavailable”; they never trigger a
replay.

## Local rules

The initial, original rule set covers:

- executable and Git subcommand typos;
- Git’s missing-upstream recommendation;
- nearby `cd` target typos and an explicit create-then-enter alternative;
- duplicated command tokens;
- selected package-manager permission failures;
- a local program missing its executable bit;
- bounded exact suggestions emitted by Git, Cargo, Docker, apt, and npm.

Rules skip command substitutions, unsupported quoting, and complex command
chains rather than rewriting uncertain input. Output-dependent rules declare
that requirement centrally.

## AI and privacy boundaries

The adapter targets OpenAI-compatible Chat Completions. It sends only a
minimized projection: the active mode, requested intent or failed command,
exit status, shell/OS, home-redacted working directory, relevant executable
matches, package manager, and bounded redacted error output.

It does not send the full environment, complete shell history, arbitrary file
content, or a directory listing. API keys, authorization-like lines, common
secret labels, and key-shaped tokens are redacted from diagnostics and model
context. Logging is off by default.

Responses must be strict JSON with this application-owned shape:

```json
{
  "status": "ok",
  "candidates": [
    {
      "command": "ls -la",
      "explanation": "Lists all entries."
    }
  ]
}
```

Prose, fenced code, refusals, truncation, unknown fields, too many candidates,
oversized fields, control characters, multiline commands, and shell-incompatible
syntax are non-executable failures.

## Diagnostics

```sh
fxxkai doctor
```

Doctor checks:

- whether `fxxkai` is on `PATH`;
- whether the active shell is supported;
- installed, absent, conflicting, or edited integration state;
- configuration validity and redacted credential presence;
- availability of an enabled optional tmux provider.

## Development

The project toolchain is pinned in [`mise.toml`](mise.toml).

```sh
mise install
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

The test suite includes table-driven policy/risk tests, every local rule,
credential/config permissions, strict response decoding, loopback mock HTTP
servers, managed startup-file round trips, and real-shell smoke tests for every
installed Bash/Zsh/Fish binary. Environment-unavailable shells are reported as
skipped.

## Architecture

- `context`, `output`: bounded local input acquisition
- `rules`: deterministic matching, qualification, and ranking
- `ai`, `json`: provider transport and strict response boundary
- `candidate`, `risk`, `policy`: centralized execution contracts
- `ui`, `protocol`, `workflow`: rendering, confirmation, and action
  authorization
- `shell`, `cli`: parent-shell adapters and management commands

The core workflow depends on AI and UI traits, so tests can prove call counts,
cancellation, and action-channel invariants without executing a candidate.
