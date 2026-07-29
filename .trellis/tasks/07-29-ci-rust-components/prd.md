# Install Rust CI components

## Goal

Make the existing GitHub Actions quality job install the Rust components that
its formatting and lint steps require.

## Requirements

- Keep Rust version selection in `mise.toml`.
- Install `rustfmt` and `clippy` for the mise-selected toolchain before the
  workflow invokes `cargo fmt` or `cargo clippy`.
- Apply the same setup on both Ubuntu and macOS runners.
- Do not change application behavior or the quality commands themselves.

## Acceptance Criteria

- [ ] The workflow installs `rustfmt` and `clippy` after mise selects Rust
      1.97.1 and before formatting begins.
- [ ] The existing formatting, Clippy, test, shell-syntax, and whitespace
      checks remain unchanged.
- [ ] GitHub Actions completes successfully on Ubuntu and macOS.
- [ ] The change is delivered through a branch and pull request separate from
      the executable-path risk-classifier fix.

## Constraints

- This is a lightweight CI-only task; no design document is required.
- The pull request title remains concise English; its description should use
  concise Chinese for quick team review.
