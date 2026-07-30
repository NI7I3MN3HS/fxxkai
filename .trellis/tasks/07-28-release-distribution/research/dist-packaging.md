# dist Packaging Research

Research date: 2026-07-28.

## Decision

Use `dist` 0.32.0 as the single build and release orchestrator. Keep project
code around it limited to the fxxkai-specific install bootstrap, clean
uninstall behavior, localized guidance, and release validation.

Primary sources:

- <https://axodotdev.github.io/cargo-dist/>
- <https://axodotdev.github.io/cargo-dist/book/reference/config.html>
- <https://axodotdev.github.io/cargo-dist/book/workspaces/simple-guide.html>
- <https://axodotdev.github.io/cargo-dist/book/installers/shell.html>
- <https://axodotdev.github.io/cargo-dist/book/installers/usage.html>
- <https://axodotdev.github.io/cargo-dist/book/installers/homebrew.html>
- <https://axodotdev.github.io/cargo-dist/book/installers/updater.html>
- <https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html>
- <https://axodotdev.github.io/cargo-dist/book/supplychain-security/attestations/github.html>

## Capabilities Used

- `dist init` and `dist generate` own the generated GitHub release workflow.
- A pushed announcement tag such as `v0.1.0` plans, builds, hosts, publishes,
  and announces one GitHub Release.
- `cargo-dist-version` pins the release tool used by CI.
- `dist = true` can distribute a Cargo package whose manifest retains
  `publish = false`.
- Supported targets include x86_64 and arm64 for both Apple Darwin and Linux
  GNU/musl.
- The shell installer selects a target archive and embeds that archive's
  checksum.
- Homebrew publishing targets a separate `homebrew-tap` repository and needs a
  credential with write access to that repository.
- SHA-256 archive files, a unified `sha256.sum`, Homebrew formula hashes, and
  GitHub artifact attestations are supported.
- Stable releases can publish to Homebrew while prereleases remain GitHub-only
  by leaving `publish-prereleases = false`.
- The supported target list includes static
  `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` artifacts.
- `dist generate --check` compares generated output without writing, which
  makes generated-workflow drift enforceable in pull-request CI.
- Generated installers accept an app-branded install-directory override,
  support a no-PATH-mutation switch without entering unmanaged mode, and write
  an updater receipt beneath the application's configuration root. The exact
  0.32.0 names and receipt schema still need to be pinned by generated-artifact
  tests before application cleanup consumes them.

## Verified Shell-installer Gap

The official `cargo-dist-installer.sh` from the 0.32.0 GitHub Release was
downloaded to a temporary directory and inspected without execution.

Its generated archive cases contain baked SHA-256 values and call
`verify_checksum`. For SHA-256, that function checks only for `sha256sum`; when
the command is absent it prints a warning and continues without verification.
Stock macOS provides `shasum` but not GNU `sha256sum`, so the unmodified
generated installer does not meet fxxkai's requirement to fail closed when a
checksum cannot be verified.

The public curl entry point therefore needs a small POSIX bootstrap that:

1. requires `sha256sum` or macOS `shasum`;
2. creates a temporary `sha256sum` compatibility shim around
   `shasum -a 256` when necessary;
3. downloads the versioned/generated dist installer over TLS;
4. runs it with PATH/dotfile mutation disabled;
5. fails if no supported checksum implementation is available;
6. removes all temporary files on success, failure, or interruption.

The generated dist installer remains the component that selects, downloads,
verifies, and atomically installs the target archive. The bootstrap must not
reimplement the target matrix or carry release checksums.

The same gap also affects dist's generated GitHub Release body: it normally
advertises the generated installer directly. The package is therefore hidden
from that stock body with `display = false`. A supported custom dist host job
publishes the immutable plan's `announcement_changelog` instead, verifies that
it names `fxxkai-bootstrap.sh`, rejects the stock installer pipeline, and must
succeed before stable Homebrew publication.

## Installation and Update Ownership

- Curl installation uses the bootstrap and the generated dist shell installer.
- Curl updates rerun the same curl command, optionally with a pinned version.
  The experimental standalone updater is not required.
- Homebrew installation and updates use the generated formula and normal
  `brew install` / `brew upgrade` ownership.
- The installer must not silently edit startup files. Users explicitly opt
  into the existing `fxxkai shell install <shell>` command.
- A project-owned `fxxkai uninstall [--keep-config]` command is needed because
  dist does not implement fxxkai's cross-shell and configuration cleanup
  policy.

## Homebrew Prerequisites

Before the first stable release:

1. create the public repository `NI7I3MN3HS/homebrew-tap`;
2. give the release workflow a fine-grained credential restricted to writing
   that repository;
3. store it as the release repository secret expected by the generated dist
   workflow;
4. validate the generated formula with `brew audit`/`brew install` on macOS and
   Linux where practical.

The default repository `GITHUB_TOKEN` cannot be assumed to write to a
different repository.

## Alternatives Considered

### GoReleaser

GoReleaser has current Rust support through `cargo zigbuild` and broader native
Linux package generation through nFPM. It is a better fit only if deb, rpm,
apk, or Arch packages become first-release requirements. It adds GoReleaser,
Zig, and cargo-zigbuild setup that the current scope does not need.

Sources:

- <https://goreleaser.com/customization/builds/builders/rust/>
- <https://goreleaser.com/customization/package/nfpm/>

### cargo-packager

`cargo-packager` creates desktop/native formats such as DMG, AppImage, deb,
Pacman, NSIS, and MSI. It does not replace GitHub Release orchestration,
Homebrew publishing, or the curl channel for this single-binary CLI.

Source: <https://github.com/crabnebula-dev/cargo-packager>

### release-plz, cargo-binstall, and mise Ubi

- release-plz owns version/changelog/tag/crates.io automation, not binary
  packaging.
- cargo-binstall and mise Ubi consume existing release assets; they do not
  create them.
- mise remains an optional maintainer-local development convenience and is not
  a user installation channel or contributor prerequisite.

## Local Repository Evidence

- `Cargo.toml` is version `0.1.0`, has `publish = false`, and currently lacks a
  license field.
- The release profile already enables LTO, one codegen unit, and stripping.
- `.github/workflows/ci.yml` currently installs and invokes Rust through mise;
  it must be converted to a standard Rust/Cargo quality gate so contributors
  are not required to use mise.
- `mise.toml` pins Rust 1.97.1 and remains available for the maintainer.
- `src/shell.rs` already owns exact, fail-closed Bash/Zsh/Fish integration
  inspection and removal.
- `src/config.rs` owns the XDG configuration path and secret-bearing
  `config.toml`.
- `README.md` and `README.zh-CN.md` already exist and must present matching,
  clearly separated user-install and developer-build sections.
