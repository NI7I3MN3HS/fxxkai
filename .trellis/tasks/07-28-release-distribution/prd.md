# Release Distribution and Package Installation

## Goal

Prepare a reproducible, locally verified release candidate for fxxkai so the
project is ready to give macOS and Linux users no-Rust installation,
channel-owned updates, and clean removal of the binary, fxxkai-managed shell
integration, and fxxkai-owned configuration.

This task implements and validates the complete distribution machinery without
publishing it. Public GitHub Releases and Homebrew delivery begin only in a
later, explicitly authorized publication task after the local gate is stable.

## Background

- The current crate version is `0.1.0`.
- The CLI supports macOS, Linux, Bash, Zsh, and Fish.
- The repository has a quality CI workflow but no release workflow, tag,
  GitHub Release, package-manager manifest, or license file.
- Installation currently requires a local Cargo build and a manual binary copy.
- `src/shell.rs` already owns exact, fail-closed installation and removal of
  fxxkai-managed Bash, Zsh, and Fish integration.
- `src/config.rs` stores configuration, including an optional API key, under
  `$XDG_CONFIG_HOME/fxxkai/config.toml` or
  `~/.config/fxxkai/config.toml`.
- `mise.toml` is a maintainer-local convenience. Users and contributors must
  not be required to install mise.
- Tool research and the checksum gap found in the generated installer are
  recorded in [research/dist-packaging.md](./research/dist-packaging.md).
- The user has explicitly deferred all public release mutations until local
  implementation and tests are stable.

## Requirements

### R1. Release automation and version policy

- Pin `dist` 0.32.0 as the build and release orchestrator.
- Keep `Cargo.toml` at `publish = false`; binary distribution does not imply a
  crates.io release.
- Generate and version the GitHub release workflow through `dist`; do not
  maintain a parallel hand-written build matrix.
- Run formatting, Clippy, tests, shell syntax/smoke checks, and `dist plan`
  before release publication.
- Use standard Rust/Cargo commands in CI. CI must not depend on mise.
- A stable release is prepared on `main`, including the Cargo version and
  changelog, and may be tagged only after the quality gate passes.
- Stable release tags use annotated SemVer names of the form `vX.Y.Z`.
- Pushing a release tag is the publication action: `dist` automatically
  creates or undrafts the GitHub Release, uploads artifacts, and publishes the
  stable Homebrew formula.
- Published tags and release assets are immutable. A failed job may be rerun
  for the same commit; a defect in a published artifact or application is
  corrected with a new patch version, never by moving a tag or replacing an
  asset.
- SemVer prerelease tags may publish GitHub prereleases, but must not update the
  Homebrew formula.
- Enable GitHub artifact attestations for public release artifacts.
- The current task stops before creating or pushing a release tag, creating a
  GitHub Release or Homebrew Tap, storing a release secret, or publishing a
  formula. It prepares and tests those paths locally only.

### R2. Supported artifacts

- Produce one primary archive for each supported platform combination:
  - macOS x86_64;
  - macOS arm64;
  - Linux x86_64;
  - Linux arm64.
- The technical design owns the exact Linux libc target; each confirmed
  platform combination must remain represented by one documented primary
  artifact.
- Each archive contains the `fxxkai` binary and the applicable README,
  changelog, and license files.
- Generate a SHA-256 value for every archive and a unified `sha256.sum`.
- Host archives, checksums, the generated dist installer, and release notes on
  the corresponding GitHub Release.
- Host the project-owned curl bootstrap as a versioned release asset while
  keeping the latest stable release URL as the documented public entry point.
- A failed or interrupted install must not leave a partially written binary.

### R3. Curl install and update lifecycle

- Provide one HTTPS-only POSIX-shell command for macOS and Linux.
- The bootstrap detects the supported OS/CPU combination through the generated
  dist installer and installs the matching release archive.
- The default installs the latest stable release; an environment override can
  request an exact `vX.Y.Z` version.
- Default installation is user-writable and does not require `sudo`; the
  install location remains configurable.
- Archive checksum verification is mandatory. The bootstrap must:
  - use `sha256sum` when available;
  - use macOS `shasum -a 256` through a temporary compatibility shim;
  - abort when neither verifier is available;
  - abort on a mismatch;
  - clean temporary files on every exit path.
- The installer must not silently modify `PATH` or any shell startup file.
  Shell integration remains an explicit
  `fxxkai shell install <bash|zsh|fish>` action.
- Curl-installed users update by rerunning the same verified install command.
- fxxkai-owned bootstrap messages and README instructions are available in
  Simplified Chinese and state the installed version, location, PATH follow-up,
  shell-integration step, update command, and uninstall command.

### R4. Homebrew lifecycle readiness

- Configure `dist` to generate a formula intended for the future public
  `NI7I3MN3HS/homebrew-tap` repository, without creating or writing that
  repository in this task.
- Support both Homebrew on macOS and Homebrew on Linux using the confirmed
  target artifacts.
- Document standard install and update commands using
  `brew install NI7I3MN3HS/tap/fxxkai` and `brew upgrade fxxkai`.
- The formula version and SHA-256 values must match the stable GitHub Release.
- Homebrew owns formula files and package binaries; fxxkai owns its explicit
  shell integration and application configuration.

### R5. Clean uninstall

- Add the public management command:

  ```text
  fxxkai uninstall [--keep-config]
  ```

- Before mutation, render the exact owned paths/actions and request an ordinary
  confirm/cancel interaction whose default is cancel. Confirmation must not
  require or match a fixed phrase.
- Preflight Bash, Zsh, and Fish integration before deleting application state.
  Symlinks, edited markers, malformed managed content, or other unsafe states
  must fail closed before destructive cleanup.
- Remove only exact fxxkai-managed Bash/Zsh blocks and the exact fxxkai-owned
  Fish integration file. Preserve unrelated bytes and keep the existing backup
  behavior.
- By default, remove:
  - the supported installation channel's owned binary/release files;
  - known fxxkai install receipts and cache files;
  - the fxxkai configuration file and a stored API key;
  - now-empty fxxkai-owned directories.
- `--keep-config` explicitly preserves the configuration file and stored API
  key while removing the executable, receipts/cache, and shell integration.
- Never delete unknown files from an fxxkai directory, unrelated startup-file
  content, shell backups, externally managed secrets, or `FXXKAI_*`
  environment variables written in user-owned files.
- Curl and Homebrew installations must both have a documented one-command
  clean-uninstall path. Package-manager removal must use fixed arguments and
  must not shell-evaluate constructed commands.
- Cancellation and preflight failure leave the binary, configuration, and
  shell integration unchanged.
- Corrupt or otherwise unloadable fxxkai configuration must not prevent the
  user from invoking uninstall and removing that owned configuration.

### R6. Licensing and package metadata

- License the public repository as `MIT OR Apache-2.0`.
- Add the standard `LICENSE-MIT` and `LICENSE-APACHE` texts with
  `NI7I3MN3HS` as the copyright identity where required.
- Set Cargo license, authors/homepage metadata required by release archives and
  Homebrew while retaining `publish = false`.
- Include both license files in distributed archives and reference the SPDX
  expression consistently in both READMEs.

### R7. User and developer documentation

- Keep `README.md` and `README.zh-CN.md` semantically aligned.
- Separate the user-install section from the developer-source-build section.
- User installation must not require Rust, Cargo, or mise and must cover:
  - verified curl install and update;
  - Homebrew install and update;
  - version pinning;
  - Bash, Zsh, and Fish integration;
  - default clean uninstall and `--keep-config`;
  - checksum/tooling and PATH troubleshooting.
- Developer setup uses standard Rust/Cargo commands as the baseline.
- Document mise only as an optional maintainer-local convenience.
- Add maintainer release instructions covering version/changelog preparation,
  the quality gate, `dist plan`, tag creation, automatic publication, Homebrew
  credentials, failed-job retry, and patch-release recovery.

## Acceptance Criteria

- [ ] AC1: The generated release workflow and ordinary CI definition contain
      release-plan drift checks, and local `dist generate --check` detects a
      deliberately stale generated file.
- [ ] AC2: Local `dist plan` describes exactly four primary archives, the
      generated installer, versioned bootstrap, `sha256.sum`, individual
      SHA-256 data, release notes, license files, Homebrew publication job, and
      GitHub attestations without publishing them.
- [ ] AC3: Hermetic no-Rust installer tests cover the macOS x86_64, macOS arm64,
      Linux x86_64, and Linux arm64 selection paths and end by executing the
      installed fixture's `fxxkai --version`; a locally buildable host archive
      is also installed and executed end to end.
- [ ] AC4: Curl installation rejects a checksum mismatch and rejects an
      environment with neither `sha256sum` nor `shasum`; the macOS path is
      proven to verify with `shasum`.
- [ ] AC5: Local release fixtures prove that rerunning the curl command upgrades
      the binary without leaving a partial executable and that an exact-version
      override installs the requested stable fixture.
- [ ] AC6: The locally generated Homebrew formula passes available syntax,
      style, metadata, URL, and SHA-256 validation without writing a public Tap;
      install/upgrade/uninstall process ownership is covered by hermetic tests.
- [ ] AC7: Stable and prerelease `dist plan` fixtures prove that prereleases are
      marked correctly and do not schedule stable Homebrew formula publication.
- [ ] AC8: `fxxkai uninstall` presents one ordinary confirmation, removes all
      supported-channel binary files, exact managed Bash/Zsh/Fish integration,
      receipts/cache, configuration, and a stored API key, and leaves unrelated
      content unchanged.
- [ ] AC9: `fxxkai uninstall --keep-config` removes the application and shell
      integration but preserves a reusable configuration file and stored key.
- [ ] AC10: Cancellation, unavailable TTY, edited managed shell content,
      symlinked startup paths, and unknown files fail closed without unintended
      deletion; malformed owned configuration remains safely removable.
- [ ] AC11: Cargo metadata and every release archive consistently carry
      `MIT OR Apache-2.0` and both license files.
- [ ] AC12: English and Chinese READMEs provide matching, copyable install,
      update, shell-integration, uninstall, troubleshooting, and developer-build
      instructions; users and contributors are not required to use mise.
- [ ] AC13: Formatting, Clippy, unit/integration tests, real-shell smoke tests,
      installer tests, `dist plan`, generated-file checks, and
      `git diff --check` pass.
- [ ] AC14: A local release-candidate report records all commands, test results,
      locally inspected artifacts, unsupported physical target checks, and
      remaining publication prerequisites; no public tag, release, Tap, formula,
      or secret is created.

## Constraints

- Product support remains macOS and Linux only.
- The command-safety stdout protocol and existing `fuck` behavior must not
  change.
- Installer/uninstaller logic must preserve the existing fail-closed shell
  mutation contract.
- No Homebrew-managed Rust toolchain is introduced.
- mise remains optional and maintainer-local.
- `Cargo.toml` remains `publish = false`.
- Release secrets must never appear in source, logs, command output, release
  assets, or task artifacts.

## Out of Scope

- Any public release mutation in the current task: pushing a release tag,
  creating a GitHub Release or public Homebrew Tap, setting a release secret,
  or publishing a formula.
- Windows artifacts or Windows package-manager channels.
- apt, dnf, pacman, apk, or other native Linux repositories.
- crates.io publication, cargo-binstall metadata, or mise Ubi as a user
  installation channel.
- Automatic edits to user PATH or shell startup files during binary
  installation.
- Replacing published tags or artifacts in place.

## Deferred Publication Gate and Risks

- A later publication task requires the separate public
  `NI7I3MN3HS/homebrew-tap` repository and a fine-grained Actions credential
  restricted to writing that repository.
- `dist` generates the release workflow; custom edits to generated output can
  be overwritten and therefore must be expressed through supported
  configuration or separate stable scripts.
- The upstream 0.32.0 shell installer skips SHA-256 verification when GNU
  `sha256sum` is missing. The fxxkai bootstrap must enforce the macOS
  compatibility shim and fail-closed behavior described in R3.
- Homebrew formula uninstall cannot be assumed to remove user configuration;
  the documented clean path must run fxxkai-owned cleanup while the binary is
  still available.
- A release tag is a public, externally visible mutation. After the local gate
  passes, the user must explicitly authorize a separate pre-publication or
  publication task before any branch push, Tap/secret setup, tag, or release.
- The future initial publication uses only the meaningful `v0.1.0` release.
  Hermetic fixtures and release plans cover upgrade and prerelease policy now;
  a live stable-to-stable upgrade is verified with the next real release rather
  than artificial public versions.
