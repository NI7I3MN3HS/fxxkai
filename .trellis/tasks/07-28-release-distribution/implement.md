# Release Distribution Implementation Plan

## Phase 1. Metadata, licensing, and dist initialization

- [ ] Add `LICENSE-MIT` and `LICENSE-APACHE` with the approved public identity.
- [ ] Add `CHANGELOG.md` and prepare the `0.1.0` release notes.
- [ ] Add Cargo authors, homepage, and `MIT OR Apache-2.0` metadata while
      retaining `publish = false`.
- [ ] Run pinned `dist 0.32.0` initialization in non-publishing mode.
- [ ] Configure `dist-workspace.toml` for:
  - [ ] GitHub CI;
  - [ ] the four approved macOS/musl targets;
  - [ ] shell and Homebrew installers;
  - [ ] SHA-256 and unified checksum output;
  - [ ] archive includes;
  - [ ] `NI7I3MN3HS/homebrew-tap`;
  - [ ] stable-only package-manager publication;
  - [ ] GitHub artifact attestations;
  - [ ] user-local install path with `FXXKAI_INSTALL_DIR` override.
- [ ] Explicitly mark the non-crates.io package as distributable.
- [ ] Generate `.github/workflows/release.yml` with `dist`; do not hand-edit it.
- [ ] Declare `scripts/install.sh` as the versioned
      `fxxkai-bootstrap.sh` extra release artifact.
- [ ] Inspect `dist plan` for exactly four primary archives and the required
      global artifacts.
- [ ] Inspect the generated installer and receipt from the pinned version,
      recording the exact no-PATH flags, receipt path/schema, install path,
      checksum path, and atomic replacement behavior in tests or comments.

## Phase 2. Verified curl bootstrap

- [ ] Add `scripts/install.sh` as a POSIX-shell entry point.
- [ ] Validate `FXXKAI_VERSION` as an exact stable `vX.Y.Z` when present.
- [ ] Resolve latest stable versus exact-version generated installer URLs.
- [ ] Enforce HTTPS-only curl transfers and HTTPS-only redirects.
- [ ] Allocate a private temporary directory and install cleanup traps before
      any download.
- [ ] Use `sha256sum` when available.
- [ ] Add the private `shasum -a 256` compatibility shim for stock macOS.
- [ ] Fail before installation when no supported checksum implementation is
      available.
- [ ] Disable generated-installer PATH and shell-dotfile mutation without
      disabling its managed receipt.
- [ ] Support the exact `FXXKAI_INSTALL_DIR` override and `~/.local/bin`
      default.
- [ ] Keep target selection and archive checksum data inside the generated
      installer.
- [ ] Add English and Simplified Chinese bootstrap messages and next steps.
- [ ] Print installed version/path, PATH guidance, shell integration, update,
      and uninstall instructions.
- [ ] Add hermetic script tests with stubbed curl/generated installer for:
  - [ ] latest stable URL;
  - [ ] exact version URL;
  - [ ] invalid version rejection;
  - [ ] GNU `sha256sum`;
  - [ ] macOS `shasum`;
  - [ ] missing verifier;
  - [ ] checksum mismatch;
  - [ ] interrupted download;
  - [ ] generated-installer failure;
  - [ ] paths containing spaces;
  - [ ] no PATH/startup-file mutation;
  - [ ] temporary-file cleanup;
  - [ ] Chinese and English output.

## Phase 3. Non-mutating uninstall plans

- [ ] Add `src/uninstall.rs` and export it from `src/lib.rs`.
- [ ] Define typed channel, options, plan, action, and error contracts.
- [ ] Add an injectable filesystem/process environment for hermetic tests.
- [ ] Extend `src/shell.rs` with a non-mutating exact uninstall-plan API.
- [ ] Make the shell plan reuse canonical managed markers and Fish content.
- [ ] Plan Bash, Zsh, and Fish before applying any change.
- [ ] Refuse startup-file symlinks, malformed markers, edited owned Fish
      content, and path/snapshot changes.
- [ ] Preserve unrelated startup bytes and unrelated `fuck` definitions.
- [ ] Plan exact backups without overwriting an existing backup.
- [ ] Resolve the configuration path through the existing config owner.
- [ ] Decode and validate the pinned dist receipt at one strict boundary.
- [ ] Add a small project receipt only if the generated receipt cannot prove
      the installed executable path and channel safely.
- [ ] Enumerate only exact owned config/receipt/cache filenames.
- [ ] Fail preflight on an unknown entry, symlink, path escape, mismatched
      receipt, or unsupported installation channel.
- [ ] Recognize curl installation only when receipt and canonical executable
      agree.
- [ ] Recognize Homebrew only when its fixed metadata query proves formula
      ownership of the current executable.
- [ ] Keep manual/source/Cargo/copied binaries unsupported and fail closed with
      actionable guidance.

## Phase 4. Uninstall CLI, localization, and apply

- [ ] Add `fxxkai uninstall [--keep-config]` to CLI parsing and help.
- [ ] Decode argv before strict config loading and route uninstall through
      best-effort locale selection so malformed owned config remains removable.
- [ ] Keep strict config/language loading unchanged for every other command.
- [ ] Reject every other uninstall flag or positional argument with usage exit
      code `2`.
- [ ] Render the complete exact path/action preview in English and Chinese.
- [ ] Add one ordinary default-cancel confirmation without fixed-phrase
      matching.
- [ ] Keep confirmation UI separate from candidate authorization policy.
- [ ] Ensure unavailable/non-interactive TTY cancels before mutation.
- [ ] Revalidate the complete plan snapshot immediately before apply.
- [ ] Apply shell changes with existing private backups.
- [ ] Remove exact receipts/cache entries.
- [ ] Remove `config.toml` and its stored key by default.
- [ ] Preserve `config.toml` and its key only with `--keep-config`.
- [ ] Remove only directories that are empty after exact owned-file removal.
- [ ] Never delete shell backups, unknown entries, environment variables, or
      external secrets.
- [ ] For curl installs, unlink the recognized current executable last.
- [ ] For Homebrew installs, directly spawn
      `brew uninstall --formula fxxkai` with fixed argv last.
- [ ] Add rollback of already-applied shell/config changes when a later
      pre-binary step or Homebrew removal fails.
- [ ] Report both the primary error and exact rollback recovery details.
- [ ] Keep command-action stdout protocol and all existing `fuck` behavior
      unchanged.

## Phase 5. Uninstall verification

- [ ] Unit-test plan construction with all state combinations.
- [ ] Prove cancellation makes no filesystem or process mutation.
- [ ] Prove unavailable TTY makes no mutation.
- [ ] Prove a bad state in the third shell prevents changes to the first two.
- [ ] Prove Bash/Zsh unrelated bytes are identical after managed removal.
- [ ] Prove exact Fish owned-file removal and modified-file refusal.
- [ ] Prove symlink refusal for startup, config, receipt, and executable paths.
- [ ] Prove unknown files cause a fail-closed no-op.
- [ ] Prove default removal deletes config and the stored API key.
- [ ] Prove `--keep-config` preserves config bytes and permissions.
- [ ] Prove shell backups are retained.
- [ ] Prove curl self-removal targets only the receipt-matched executable.
- [ ] Prove a receipt mismatch and unsupported copied binary never self-delete.
- [ ] Prove Homebrew detection rejects a prefix mismatch.
- [ ] Prove Homebrew uses fixed argv without a shell.
- [ ] Prove Homebrew failure triggers rollback.
- [ ] Add CLI E2E coverage for help, preview, confirmation, cancellation,
      success, failures, localization, and exit codes.
- [ ] Run real Bash, Zsh, and Fish uninstall smoke tests in temporary homes.

## Phase 6. CI and documentation

- [ ] Replace CI's mise dependency with standard Rust/Cargo setup.
- [ ] Keep `mise.toml` for optional maintainer-local development.
- [ ] Preserve macOS and Linux quality jobs.
- [ ] Install and exercise Zsh/Fish where available.
- [ ] Add bootstrap installer tests.
- [ ] Add pinned `dist` installation for release-plan checks.
- [ ] Add `dist generate --check` and `dist plan` to pull-request CI.
- [ ] Keep `git diff --check`.
- [ ] Update `README.md` and `README.zh-CN.md` in lockstep.
- [ ] Put no-Rust user installation before source development instructions.
- [ ] Document curl install, exact-version install, and rerun-to-update.
- [ ] Document Homebrew install and upgrade.
- [ ] Document explicit Bash/Zsh/Fish integration.
- [ ] Document clean uninstall, `--keep-config`, and package-only Homebrew
      removal.
- [ ] Document PATH, verifier, unsupported-channel, receipt, and rollback
      troubleshooting.
- [ ] Use standard Rust/Cargo commands as the contributor baseline.
- [ ] Label mise as optional maintainer convenience only.
- [ ] Add maintainer release documentation for version/changelog preparation,
      quality gates, `dist plan`, generated-file checks, tagging, tap
      credentials, failed-job retry, and patch-release recovery.
- [ ] Update `.trellis/spec/backend/cli-command-assistant.md` with the public
      uninstall signature and fail-closed ownership/confirmation contract.

## Phase 7. Local release candidate gate

- [ ] Run:

  ```sh
  cargo fmt --all -- --check
  cargo clippy --all-targets --all-features -- -D warnings
  cargo test --all
  git diff --check
  ```

- [ ] Run generated Bash, Zsh, and Fish syntax checks.
- [ ] Run all bootstrap tests under POSIX `sh`.
- [ ] Run `dist generate --check`.
- [ ] Run `dist plan` and archive its reviewed non-secret summary in the task.
- [ ] Build every target supported by the available local/CI builders.
- [ ] Inspect archive membership and both license files.
- [ ] Verify individual SHA-256 files and unified `sha256.sum`.
- [ ] Confirm generated installer checksum enforcement through both supported
      verifier paths.
- [ ] Confirm no user/contributor documentation requires mise.
- [ ] Confirm the local worktree contains no unintended files and record the
      exact remaining remote/physical-platform checks without pushing.
- [ ] Run an independent Trellis implementation check and resolve all findings.

## Phase 8. Local handoff

- [ ] Reconcile every acceptance criterion in `prd.md` with evidence.
- [ ] Confirm English/Chinese command examples against local fixtures and the
      planned future URLs, clearly marking publication as pending.
- [ ] Confirm no credential appears in git history, logs, task artifacts, or
      release assets.
- [ ] Record final local test, artifact-plan, installer, uninstall, and
      Homebrew-formula evidence.
- [ ] Stop without pushing a branch/tag or creating a GitHub Release, Tap,
      secret, or formula publication.
- [ ] Run the Trellis finish workflow after the local release-candidate
      lifecycle is verified.

## Deferred Publication Runbook

This is not part of the current task. Create a new task and obtain fresh user
authorization before executing any item:

1. push the reviewed implementation branch and run non-release CI;
2. create the public `NI7I3MN3HS/homebrew-tap` repository with a README;
3. create and store the restricted `HOMEBREW_TAP_TOKEN` without exposing it;
4. confirm the release commit and Cargo/changelog version are `0.1.0`;
5. create and push the annotated `v0.1.0` tag once;
6. wait for the generated release workflow;
7. verify all four archives, installers, checksums, licenses, notes, and
   attestations;
8. verify the published formula and run no-Rust curl/Homebrew lifecycle smoke
   tests on available macOS/Linux hosts;
9. rerun a failed workflow only for the immutable commit, or prepare a new
   patch version for any artifact defect.
