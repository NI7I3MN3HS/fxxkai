# fxxkai

[English](README.md) | [简体中文](README.zh-CN.md)

`fxxkai` is a local-first command-line assistant that corrects a failed shell
command or turns a natural-language request into a reviewable command. The
compiled management binary is named `fxxkai`; installing its shell integration
creates the public `fuck` function.

The MVP supports macOS and Linux on x86_64 and arm64, with Bash, Zsh, and Fish.

> **Publication status:** the distribution machinery is being verified locally.
> There is no public GitHub Release or Homebrew Tap yet. The no-Rust curl and
> Homebrew commands below are the planned public interface and will work only
> after an explicitly authorized release. Until then, use
> [Build from source](#build-from-source-contributors).

The project is licensed under either MIT or Apache-2.0 at your option. See
[`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).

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
| AI | One execution confirmation | Two separate confirmations; the second is the final high-risk warning |

This is the fixed `0/1/1/2` confirmation matrix (local normal, AI normal, local
high, AI high).

Candidate selection, when several AI candidates are returned, is separate from
execution confirmation. Every confirmation is a confirm/cancel choice with
cancel as the default; high-risk confirmation does not ask for a fixed phrase.
Cancellation, invalid model output, unavailable TTY, or any error leaves the
action channel empty.

This classification reduces accidental execution; it is not a sandbox or a
proof that a command is safe.

## Install without Rust (publication pending)

These planned binary installation paths require neither Rust, Cargo, nor mise.
They require a supported macOS/Linux host, `curl`, and either `sha256sum` or
`shasum`. They are shown now so the locally tested release interface can be
reviewed; the URLs and Tap do not become available until the first public
release.

### Verified curl installer

After publication, install the latest stable release with:

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  sh
```

Pin an exact stable version by setting an exact `vX.Y.Z` value on the `sh`
process:

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  FXXKAI_VERSION=v0.1.0 sh
```

The default destination is the user-writable `~/.local/bin`. Override it
without `sudo` when necessary:

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-bootstrap.sh |
  FXXKAI_INSTALL_DIR="$HOME/bin" sh
```

Update a curl installation by rerunning the same verified latest-release
command. The bootstrap downloads the generated installer to a private
temporary directory, requires SHA-256 verification, installs atomically, and
cleans temporary files on success or failure. It does not edit `PATH` or any
shell startup file.

### Homebrew

After the public Tap exists, install the stable formula on macOS or Linux:

```sh
brew install NI7I3MN3HS/tap/fxxkai
```

Update it through Homebrew:

```sh
brew upgrade fxxkai
```

Stable releases update the formula; prereleases do not.

### PATH and verification

If the installer reports that its destination is not on `PATH`, add that exact
directory for the current session. For the default curl destination:

```sh
export PATH="$HOME/.local/bin:$PATH"
fxxkai --version
fxxkai doctor
```

Persist the `PATH` change in the startup file you own only after reviewing it.
The installer deliberately leaves that choice to you.

### Shell integration

Inspect all generated integrations without changing any files:

```sh
fxxkai init bash
fxxkai init zsh
fxxkai init fish
```

Install the integration for the shell you use:

```sh
fxxkai shell install bash
fxxkai shell install zsh
fxxkai shell install fish
```

Start a new shell after installation. Managed locations are:

- Bash: `~/.bash_profile` on macOS and `~/.bashrc` on Linux;
- Zsh: `~/.zshrc`;
- Fish: `$XDG_CONFIG_HOME/fish/conf.d/fxxkai.fish`, or the equivalent under
  `~/.config`.

Bash and Zsh use an exact managed block and create a timestamped backup before
changing an existing file. Fish uses one exact, tool-owned `conf.d` file.
Installation is idempotent and refuses an existing `fuck` function, alias,
edited block, or conflicting Fish file.

To remove only one managed shell integration while keeping fxxkai installed:

```sh
fxxkai shell uninstall zsh
```

Replace `zsh` with `bash` or `fish`. Removal also backs up an existing startup
file and fails closed if managed content was edited.

### Clean uninstall

For a supported curl or Homebrew installation, run the clean uninstall while
the `fxxkai` executable is still present:

```sh
fxxkai uninstall
```

The command first preflights all managed Bash, Zsh, and Fish integration,
installation receipts, configuration, the marker-proven capability cache, and
the recognized package or executable. It previews exact actions and asks once
for confirmation, with cancel as the default. The default removes:

- exact fxxkai-managed shell integration;
- the recognized channel-owned executable or Homebrew package;
- the exact cargo-dist installation receipt;
- `$XDG_CACHE_HOME/fxxkai/capabilities-v1` (or the `~/.cache` fallback) only
  when its owner marker and entries validate;
- the configuration file, including any API key stored in it.

Keep the configuration and stored key for a later reinstall with:

```sh
fxxkai uninstall --keep-config
```

`--keep-config` still removes the disposable capability cache. Cache symlinks,
unknown entries, an invalid marker, or a snapshot changed after preview make
the whole uninstall fail closed.

Shell backups and unrelated files are always retained. For Homebrew,
`fxxkai uninstall` is the clean path because it removes fxxkai-owned state
before invoking Homebrew. This command removes only the package and leaves
configuration and shell integration behind:

```sh
brew uninstall fxxkai
```

### Installation and uninstall troubleshooting

- **The release URL returns 404 or Homebrew cannot find the Tap:** publication
  is still pending. Build from source; do not substitute an unreviewed URL.
- **`fxxkai: command not found`:** add the exact reported installation
  directory to `PATH`, open a new shell, then run `fxxkai doctor`.
- **No checksum verifier is available:** install a package that provides
  `sha256sum`, or use the `shasum` included with supported macOS systems. The
  bootstrap refuses to install when neither verifier is present and refuses a
  checksum mismatch.
- **The platform is rejected:** public archives cover macOS and Linux on
  x86_64 and arm64 only.
- **Clean uninstall reports an unsupported channel or receipt mismatch:** a
  copied binary, source build, missing or mismatched receipt, or ambiguous
  executable is never self-deleted. Use `fxxkai shell uninstall` for each
  installed shell, inspect the reported paths, and remove the binary manually
  only after confirming ownership.
- **Clean uninstall reports edited content, a symlink, or an unknown file:**
  preflight fails before mutation. Review or restore the exact managed state
  and retry; never remove a broad fxxkai directory without inspecting it.
- **A later uninstall step fails:** fxxkai attempts to restore changes made in
  that run and reports exact recovery paths if rollback is incomplete.
  Timestamped shell backups are not deleted.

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

Remove a stored key with `fxxkai config unset-key`.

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
adaptive_enabled = true
adaptive_completions = true
tmux_capture = false
max_output_bytes = 16384
max_output_lines = 200
language = "auto"
```

Set non-secret values with:

```sh
fxxkai config set model your-model
fxxkai config set base_url https://provider.example/v1
fxxkai config set structured_output auto
fxxkai config set ai_enabled false
fxxkai config set adaptive_enabled false
fxxkai config set adaptive_completions false
fxxkai config set language zh-CN
```

Dedicated environment overrides are:

- `FXXKAI_API_KEY`
- `FXXKAI_BASE_URL`
- `FXXKAI_MODEL`
- `FXXKAI_STRUCTURED_OUTPUT`
- `FXXKAI_TIMEOUT_SECONDS`
- `FXXKAI_AI_ENABLED`
- `FXXKAI_ADAPTIVE_ENABLED`
- `FXXKAI_ADAPTIVE_COMPLETIONS`
- `FXXKAI_TMUX_CAPTURE`
- `FXXKAI_LANG`

### Interaction language

`language` accepts exactly `auto`, `zh-CN`, or `en` and defaults to `auto`.
`FXXKAI_LANG` is the per-invocation override. The effective language is
resolved in this order:

1. `FXXKAI_LANG`
2. Config file `language`
3. `LC_ALL`
4. `LC_MESSAGES`
5. `LANG`
6. English fallback

With `auto`, normalized Chinese locales such as `zh_CN.UTF-8` select
Simplified Chinese; all other, missing, or unrecognized locales select English.
Invalid explicit environment or config values are errors. `fxxkai config show`
and `fxxkai doctor` report the configured preference, effective language, and
source.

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
the terminal or stderr. After all required confirmations, binary stdout
contains exactly one validated, single-line action. The wrapper evaluates it
in the current shell so `cd`, `export`, functions, and aliases can affect the
parent session.

The wrapper rejects empty, multiline, control-character-polluted stdout even if
a faulty binary reports success.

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

## Adaptive local correction

Failed simple commands first pass through the reviewed semantic rules and a
version-aware adaptive engine. For only the executable involved in the failed
command, the engine tries a valid local cache, Usage KDL v2, then bounded
conventional `--help`. It can mechanically correct executable, subcommand, and
option typos, option placement, missing separators, grammar-valid duplicate
tokens, validated emitted recommendations, and contextual arguments.

Manifests are keyed by executable identity and locale under
`$XDG_CACHE_HOME/fxxkai/capabilities-v1` or
`~/.cache/fxxkai/capabilities-v1`. Cwd-specific results are never cached.
Discovery uses fixed argv, null stdin, controlled environment, and strict
deadline/output bounds. Failure or ambiguity simply continues to the existing
AI fallback once.

Bash and Zsh use static Usage/help evidence. When the failed invocation came
from Fish and static evidence has no qualified winner, Fish may evaluate
`complete -C` for that one command line. Like pressing Tab, this can execute
completion code installed on the machine. It is bounded, receives no fxxkai
credential variables, is never persisted, and can be disabled independently
with `adaptive_completions = false`.

Set `adaptive_enabled = false` (or
`FXXKAI_ADAPTIVE_ENABLED=false`) for the global rollback to the reviewed-rule
plus AI path. `adaptive_completions = false` keeps static adaptive discovery
while disabling dynamic Fish evaluation.

### Retained reviewed rules

The semantic rule set retained alongside the adaptive engine covers:

- executable and Git subcommand typos;
- Git's missing-upstream recommendation;
- nearby `cd` target typos and an explicit create-then-enter alternative;
- selected package-manager permission failures;
- a local program missing its executable bit;
- bounded exact suggestions emitted by Git, Cargo, Docker, apt, and npm.

Rules skip command substitutions, unsupported quoting, and complex command
chains rather than rewriting uncertain input. Output-dependent rules declare
that requirement centrally. Explanations use the current interaction language;
command text, qualification, ranking, and risk classification do not change
with language.

## AI and privacy boundaries

The adapter targets OpenAI-compatible Chat Completions and uses your own
provider credential (BYOK). It sends only a minimized projection: the active
mode, requested intent or failed command, exit status, shell/OS, home-redacted
working directory, relevant executable matches, package manager, and bounded
redacted error output.

It does not send the full environment, complete shell history, arbitrary file
content, or a directory listing. API keys, authorization-like lines, common
secret labels, and key-shaped tokens are redacted from diagnostics and model
context. Discovered Usage/help manifests, completion results, cache contents,
and raw local paths are not added to AI requests. Capability discovery itself
does not initiate network requests. Logging is off by default.

The model is asked to write candidate explanations and refusal reasons in the
effective interaction language. Command source text is explicitly kept
language-neutral and is never translated.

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

Prose, fenced code, refusals, truncation, unknown fields, duplicate fields, too
many candidates, oversized fields, control characters, multiline commands,
and shell-incompatible syntax are non-executable failures.

## Diagnostics

```sh
fxxkai doctor
```

Doctor checks:

- whether `fxxkai` is on `PATH`;
- whether the active shell is supported;
- installed, absent, conflicting, or edited integration state;
- configuration validity and redacted credential presence;
- configured preference, effective interaction language, and its source;
- adaptive/completion setting values and whether they came from defaults,
  config, or environment;
- availability of Usage, conventional-help, and Fish completion providers;
- a home/XDG-redacted capability-cache path and valid/invalid/temporary counts;
- availability of an enabled optional tmux provider.

## Build from source (contributors)

Source builds require the standard Rust toolchain defined by
`rust-version` in [`Cargo.toml`](Cargo.toml), plus runtime `curl`. Rustup is one
way to install Rust; mise is not required.

```sh
cargo build --release
install -d "$HOME/.local/bin"
install -m 755 target/release/fxxkai "$HOME/.local/bin/fxxkai"
```

Ensure the destination is on `PATH`, run `fxxkai doctor`, and install the
desired shell integration explicitly.

A source build or manually copied binary has no supported distribution receipt,
so `fxxkai uninstall` deliberately refuses to guess that it owns the
executable. Remove managed integrations with `fxxkai shell uninstall`, then
delete the binary manually after checking its exact path.

### Development checks

The contributor baseline uses standard Cargo commands:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
git diff --check
```

When Bash, Zsh, and Fish are installed, also syntax-check the generated
integration:

```sh
cargo run --quiet -- init bash | bash -n
cargo run --quiet -- init zsh | zsh -n
cargo run --quiet -- init fish | fish -n
```

The runtime has one focused parser dependency: `kdl` 6.7.x with default
features disabled, used only for local Usage KDL v2. It is Apache-2.0 licensed
and its Rust 1.95 MSRV is below this package's Rust 1.97.1 floor. The strict
in-tree JSON parser remains the cache and AI protocol boundary. Tests cover the
execution policy, local/adaptive rules, configuration and credential
permissions, localization, strict response decoding, loopback HTTP transport,
managed startup-file round trips, clean uninstall, and real installed-shell
smoke paths where those shells are available.

[`mise.toml`](mise.toml) is only an optional maintainer-local convenience for
installing the pinned Rust version and running the same Cargo checks:

```sh
mise install
mise run check
```

Contributors and CI do not require mise.

## Maintainer release candidate and publication

### Local release-candidate gate

This repository pins `dist` 0.32.0. Before any public action:

1. update the Cargo version and `CHANGELOG.md` together;
2. run the standard Cargo, generated-shell, POSIX bootstrap-installer, and
   clean-uninstall test suites;
3. verify generated release files and review the non-secret plan:

   ```sh
   dist generate --check
   dist plan
   ```

4. build every target available to the local or CI builders;
5. inspect archive membership, both license files, individual SHA-256 values,
   unified `sha256.sum`, generated installer verification, and Homebrew formula
   metadata;
6. record unavailable physical-platform checks and stop without pushing a
   branch or tag, creating a GitHub Release or Tap, storing a secret, or
   publishing a formula.

The local gate may prepare files but is intentionally non-publishing.

### Deferred publication

Publication is a separate task requiring fresh authorization. Its runbook is:

1. push the reviewed implementation branch and pass non-release CI;
2. create the public `NI7I3MN3HS/homebrew-tap`;
3. configure `HOMEBREW_TAP_TOKEN` with a fine-grained credential restricted to
   writing that Tap, without exposing it in source or logs;
4. confirm the release commit, Cargo version, and changelog, then create the
   annotated immutable tag `vX.Y.Z`;
5. push the tag once and let the generated workflow publish the GitHub Release,
   attestations, assets, and stable Homebrew formula;
6. inspect all four platform archives, installers, checksums, licenses, release
   notes, attestations, and formula, then run no-Rust curl and Homebrew lifecycle
   smoke tests on available hosts.

A failed workflow may be rerun only for the same immutable commit. Fix a
product or artifact defect with a new patch release; never move a published
tag or replace a published asset. Prerelease tags may create GitHub
prereleases, but they must not update the stable Homebrew formula.

## Architecture

- `context`, `output`: bounded local input acquisition
- `rules`: deterministic matching, qualification, and ranking
- `ai`, `json`: provider transport and strict response boundary
- `candidate`, `risk`, `policy`: centralized execution contracts
- `i18n`: locale resolution and the English/Simplified Chinese catalog
- `ui`, `protocol`, `workflow`: rendering, confirmation, and action
  authorization
- `shell`, `cli`, `uninstall`: parent-shell adapters, management commands, and
  fail-closed clean removal

The core workflow depends on AI and UI traits, so tests can prove call counts,
cancellation, and action-channel invariants without executing a candidate.
