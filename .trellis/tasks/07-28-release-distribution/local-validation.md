# Local Release-Candidate Validation

Validation date: 2026-07-29 (Asia/Shanghai).

## Outcome

The local `0.1.0` release candidate is complete for source, packaging,
installation fixtures, clean uninstall, localization, and generated release
automation. No branch, tag, GitHub Release, Homebrew Tap, formula, or secret
was published.

The public repository already exists at `NI7I3MN3HS/fxxkai`, remains public,
and has no remote tags or Releases. A read-only repository search found no
`NI7I3MN3HS/homebrew-tap`.

## Validation environment

```text
macOS 26.5.1 (25F80), arm64
rustc 1.97.1 / cargo 1.97.1, selected through mise
cargo-dist 0.32.0
Bash 3.2.57, Zsh 5.9, Fish 4.8.1
Homebrew 6.0.12
```

mise was used only to select the maintainer's local Rust toolchain. CI,
contributors, binary users, installers, and uninstallers do not depend on
mise.

## Commands and results

### Rust and shell quality gate

```sh
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

Results:

- formatting passed;
- Clippy passed with warnings denied;
- 85 library unit tests passed;
- 5 loopback HTTP integration tests passed;
- 12 CLI end-to-end tests passed;
- 4 Bash/Zsh/Fish shell smoke tests passed;
- documentation tests and whitespace checks passed.

Generated integrations were also emitted from the real binary and accepted by
`bash -n`, `zsh -n`, and `fish -n`.

### Verified bootstrap

```sh
sh scripts/tests/install.sh
```

All 10 hermetic cases passed. They cover:

- unsafe and receipt-ambiguous install paths;
- invalid and prerelease version overrides;
- latest install and atomic rerun-to-update;
- exact stable version selection;
- GNU `sha256sum` and macOS `shasum -a 256`;
- missing verifier and checksum mismatch;
- interrupted download and generated-installer failure;
- disabled user `.curlrc`, no PATH/startup-file mutation, and cleanup;
- all four macOS/Linux x86_64/arm64 target-selection paths;
- execution of each installed fixture's `fxxkai --version`;
- English and Simplified Chinese output.

### dist plan and generated artifacts

The pinned binary was used for:

```sh
dist generate --check
DIST_BIN=dist sh scripts/tests/dist.sh
dist build --artifacts=local --target=aarch64-apple-darwin --print=linkage
```

The release-contract script passed and additionally proved that
`dist generate --check` rejects a deliberately stale generated workflow before
restoring the exact original bytes.

Stable and prerelease plans contain exactly these primary archives:

```text
fxxkai-x86_64-apple-darwin.tar.xz
fxxkai-aarch64-apple-darwin.tar.xz
fxxkai-x86_64-unknown-linux-musl.tar.xz
fxxkai-aarch64-unknown-linux-musl.tar.xz
```

They also contain individual SHA-256 data, unified `sha256.sum`,
`fxxkai-installer.sh`, versioned `fxxkai-bootstrap.sh`, `fxxkai.rb`, both
licenses, stable-only Homebrew publication, and host-phase GitHub
attestations.

The package is hidden from cargo-dist's stock Release body because that body
would advertise a generated installer which can skip SHA-256 verification on
stock macOS. The generated workflow instead calls the supported
`update-release-notes.yml` host job. That job publishes the immutable plan's
changelog, requires `fxxkai-bootstrap.sh`, rejects the stock installer
pipeline, binds the notes to the triggering tag, and must succeed before
Homebrew publication.

The final real arm64 macOS archive:

- verified against its individual SHA-256 file;
- contains `fxxkai`, both READMEs, `CHANGELOG.md`, `LICENSE-MIT`, and
  `LICENSE-APACHE`;
- executes as `fxxkai 0.1.0`;
- renders the Simplified Chinese help;
- links only `/usr/lib/libSystem.B.dylib`.

Other targets were validated with cargo-dist's hermetic `lies` artifacts and
plan/build contracts; their physical builds are deferred below.

### Homebrew formula

The generated formula passed:

- Ruby syntax;
- version, homepage, description, and `MIT OR Apache-2.0` metadata checks;
- exact four-platform Release URL checks;
- exact archive SHA-256 matching;
- macOS/Linux and x86_64/arm64 branch checks.

The future publication workflow runs Homebrew's own `brew style --fix` before
committing the formula. The same `Formula/fxxkai.rb` layout and exclusions were
replayed locally in a temporary directory; all 13 generated formatting
offenses were corrected, the second style pass reported no offenses, and Ruby
syntax still passed. No Tap or package was installed.

### Clean uninstall

Unit tests cover exact dist and Homebrew ownership detection, fixed Homebrew
argv, rollback, three-shell preflight, unrelated-byte preservation, default
config/key deletion, `--keep-config` byte/mode preservation, unknown entries,
receipt mismatch, changed snapshots, and symlink refusal for parents, config,
receipt, and executable.

A real pseudo-terminal test copied the current binary into an isolated install
directory, installed Bash/Zsh/Fish integration, created a pinned dist receipt
and malformed secret-bearing config, then answered the Chinese ordinary
confirmation with `y`. It proved that:

- the complete Chinese preview and one confirmation were shown;
- the receipt-matched binary self-removed last;
- the receipt, malformed config, and stored key were removed;
- exact Bash/Zsh/Fish integration was removed;
- unrelated Bash/Zsh bytes remained unchanged;
- five shell backups were retained.

The same isolated path returned cancellation code `130` and made no mutation
when a controlling terminal was unavailable.

### Documentation and credentials

Executable shell-command blocks in `README.md` and `README.zh-CN.md` are
aligned, excluding the intentionally translated natural-language example.
Both clearly mark curl/Homebrew publication as pending, separate user install
from source development, cover Fish, and state that mise is optional.

A high-confidence credential-pattern scan excluding `.git` and `target` found
no API key, GitHub token, or Google-style key. No release secret was read or
created.

## Acceptance reconciliation

| Criterion | Evidence |
| --- | --- |
| AC1 | Current generated workflow passes; deliberate drift is rejected. |
| AC2 | Stable plan has exactly four archives and all required global artifacts, notes, licenses, Homebrew job, and attestations. |
| AC3–AC5 | Ten no-Rust bootstrap fixtures cover four targets, verification, exact versions, atomic update/failure, and execution; real host archive executes. |
| AC6–AC7 | Formula syntax/style/metadata/URL/SHA and ownership contracts pass; prerelease plan cannot publish Homebrew. |
| AC8–AC10 | Unit, shell, CLI, unavailable-TTY, and real pseudo-terminal tests cover default removal, keep-config, cancellation, unsafe states, fixed argv, and rollback. |
| AC11 | Cargo metadata, all planned archives, and the real host archive carry both license files and the SPDX expression. |
| AC12 | English/Chinese docs and copyable command blocks are aligned; mise is optional. |
| AC13 | Formatting, Clippy, all Rust tests, three shell parsers, bootstrap tests, dist plan/build/generated checks, formula checks, and whitespace pass. |
| AC14 | This report records local and deferred evidence; remote audit shows zero tags/Releases and no Tap. |

## Explicitly deferred publication checks

These require a separate task and fresh authorization:

1. commit and push the reviewed work, then observe non-release GitHub CI;
2. physically build/run macOS x86_64 and Linux x86_64/arm64 artifacts on their
   release runners;
3. create `NI7I3MN3HS/homebrew-tap`;
4. configure a restricted `HOMEBREW_TAP_TOKEN`;
5. create and push the immutable annotated `v0.1.0` tag;
6. inspect the live GitHub Release, assets, notes, SHA-256 files, and
   attestations;
7. run live no-Rust curl and Homebrew install/update/uninstall lifecycles.

There is intentionally no artificial public version for an upgrade test.
Hermetic fixtures prove update behavior now; the next real stable release will
provide the first live stable-to-stable upgrade.
