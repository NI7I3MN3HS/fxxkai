# CI Quality Gate

## 1. Scope / Trigger

This contract applies when changing `.github/workflows/ci.yml`, `mise.toml`, the
Rust version, or any command in the repository quality gate.

## 2. Signatures

CI prepares and runs the Rust quality gate in this order:

```sh
mise install
mise exec -- rustup component add rustfmt clippy
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
```

## 3. Contracts

- `mise.toml` is the single source of truth for the Rust version.
- GitHub Actions must install `rustfmt` and `clippy` for the mise-selected
  toolchain after toolchain setup and before invoking either component.
- The same preparation and quality commands run on Ubuntu and macOS.
- Component setup must not silently select a Rust version outside
  `mise.toml`.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| `rustfmt` is missing | Install it before the Formatting step |
| `clippy` is missing | Install it before the Clippy step |
| Component installation fails | Fail CI before running partial quality checks |
| Either OS job fails | Keep the pull request quality gate failing |

## 5. Good / Base / Bad Cases

- Good: mise selects the pinned Rust toolchain, both components install, and
  every quality step runs on Ubuntu and macOS.
- Base: components already exist in a restored cache; the idempotent install
  command succeeds and CI continues.
- Bad: CI assumes a minimal Rust toolchain includes `rustfmt` or `clippy` and
  fails only when `cargo fmt` or `cargo clippy` starts.

## 6. Tests Required

- Parse the workflow as YAML and run `git diff --check` locally.
- Confirm `rustup component add` receives both `rustfmt` and `clippy`.
- Require successful GitHub Actions jobs on both `ubuntu-latest` and
  `macos-latest`.

## 7. Wrong vs Correct

Wrong:

```yaml
- name: Formatting
  run: mise exec -- cargo fmt --all -- --check
```

Correct:

```yaml
- name: Install Rust components
  run: mise exec -- rustup component add rustfmt clippy

- name: Formatting
  run: mise exec -- cargo fmt --all -- --check
```
