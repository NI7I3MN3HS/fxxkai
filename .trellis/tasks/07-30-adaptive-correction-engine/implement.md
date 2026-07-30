# Adaptive Command Correction Implementation Plan

## Preconditions

- The final PRD/design/implementation summary is approved in a fresh user
  message.
- `implement.jsonl` and `check.jsonl` contain real curated spec/research
  entries.
- The task is started only after that approval.
- Preserve unrelated work from the active release/distribution task.

## Phase 1: Contracts and conservative command parsing

- [x] Add `src/command.rs` by extracting and tightening the token/span logic
      currently private to `src/rules.rs`.
- [x] Reject unsupported shell operators and ambiguous quoting instead of
      attempting partial rewrites.
- [x] Resolve only the documented direct/`command`/`env`/`sudo`/`doas` forms.
- [x] Add round-trip and single-span replacement tests for Bash, Zsh, and Fish
      quoting; add negative tests for pipelines, redirects, substitutions,
      chains, newlines, and malformed quotes.
- [x] Introduce structured `LocalSource` provenance in `src/candidate.rs`.
- [x] Update `policy.rs`, `workflow.rs`, `ui.rs`, and `i18n.rs` to use
      `CandidateSource::is_local()` with no confirmation-count change.
- [x] Keep all existing local-rule and workflow tests green before proceeding.

## Phase 2: Capability model, probe runner, and cache

- [x] Add `src/capability.rs` with bounded `ToolManifest`, `CommandSpec`,
      `OptionSpec`, `ArgumentSpec`, `Effect`, evidence, completeness, and
      executable/source fingerprint types.
- [x] Add the reviewed `kdl` 6.x dependency with default features disabled;
      record license/MSRV impact and avoid using it at the AI JSON boundary.
- [x] Add `src/probe.rs` with an injectable fixed-argv runner, null stdin,
      controlled environment, deadline handling, output draining/capping, and
      child termination.
- [x] Add fixture-process tests for timeout, output overflow, non-zero status,
      invalid UTF-8, attempted stdin reads, and secret-environment removal.
- [x] Add `src/cache.rs` using the existing strict JSON parser plus a bounded
      codec and atomic owner-only writes.
- [x] Implement XDG cache resolution, marker validation, symlink refusal,
      executable/source fingerprint validation, corruption fallback, and cache
      schema isolation.
- [x] Test collisions, stale executable metadata, dependency changes, locale
      changes, malformed/duplicate/unknown fields, permissions, and concurrent
      atomic writers.

## Phase 3: Deterministic discovery adapters

- [x] Add `src/discovery.rs` and a provider result type that distinguishes
      found, unsupported, timeout, malformed, oversized, and spawn failures.
- [x] Implement current Usage KDL v2 parsing for bounded `cmd`, `alias`, `flag`,
      `arg`, `choices`, global/required/value metadata, and effects.
- [x] Reject or mark incomplete external includes, mounts, scripts, and dynamic
      choices without executing them.
- [x] Implement conventional `--help` parsing with controlled locale/pager,
      current-path-only traversal, depth/process/node/option/string limits, and
      fail-closed conflict handling.
- [x] Merge evidence strongest-first and preserve provenance/confidence at the
      owning node.
- [x] Add versioned fixture CLIs showing that two executable fingerprints
      produce different command trees and corrections.
- [x] Add malformed/localized/non-conventional help fixtures that remain
      incomplete instead of creating guessed commands.

## Phase 4: Contextual Fish completion

- [x] Add `src/completion.rs` with an injected contextual-provider trait.
- [x] Invoke Fish with fixed source and pass the failed command line as argv,
      never string interpolation.
- [x] Parse escaped candidate and optional tab-separated description with
      strict count/length/control-character limits.
- [x] Do not cache cwd-specific results.
- [x] Test static subcommands, dynamic project candidates, descriptions,
      spaces/quotes/leading dashes, timeout, non-zero status, oversized output,
      malformed output, missing Fish, and disabled completion.

## Phase 5: Generic adaptive correction

- [x] Add `src/adaptive.rs` with evidence extraction and the eight named
      mechanical operators from `design.md`.
- [x] Require complete grammar/context validation for every introduced command
      or option token.
- [x] Implement length-scaled edit distance, adjacent transposition, stable
      ordering, unique-winner margin, and alias handling.
- [x] Preserve untouched source bytes and `--option=value` values.
- [x] Enforce the auto-eligibility invariant before constructing a qualified
      local candidate.
- [x] Add adversarial error-output tests proving that quoted arbitrary commands,
      extra executables, shell operators, remote text, and multi-command plans
      cannot enter the local auto-execution path.
- [x] Add positive/negative tests representing the TheFuck capability,
      emitted-output, dynamic-state, and mechanical categories without
      command-specific vocabulary modules.

## Phase 6: Local-engine integration and compatibility

- [x] Add `src/local.rs` to combine existing reviewed rules and adaptive
      candidates before one deterministic dedup/rank pass.
- [x] Update `workflow.rs` to call the local engine and preserve exactly one AI
      fallback for absent, ambiguous, or low-confidence local results.
- [x] Map Usage write/destructive effects to a risk-raising hint; never allow
      read/unknown metadata to lower local classification.
- [x] Add parity tests for executable typo, Git/Cargo/Docker subcommand typo,
      exact output, duplicate token, cd/path behavior, high-risk local
      confirmation, and AI fallback.
- [x] Replace the current over-broad duplicate-token match with
      grammar-validated deletion.
- [x] Remove a hard-coded vocabulary path only after its adaptive replacement
      has parity and regression coverage; retain semantic rules.

## Phase 7: Configuration, diagnostics, lifecycle, and documentation

- [x] Add backward-compatible `adaptive_enabled` and
      `adaptive_completions` settings plus dedicated environment overrides.
- [x] Update config init/show/set/unset validation and English/Chinese output.
- [x] Extend `doctor` with adaptive source, provider, and redacted cache
      diagnostics.
- [x] Extend `UninstallPlan` preflight/preview/apply/rollback to include the
      verified owned capability-cache root regardless of `--keep-config`.
- [x] Add unsafe-marker, symlink, unknown-entry, snapshot-change, cancellation,
      keep-config, and rollback tests for cache removal.
- [x] Update the backend command-assistant contract, English README, Chinese
      README/usage sections, config examples, troubleshooting, privacy notes,
      Fish behavior, and uninstall ownership documentation.
- [x] Ensure generated Bash/Zsh/Fish integration remains byte-identical unless
      a separately justified change is needed.

## Phase 8: Full verification and review

- [x] Run targeted unit and integration suites throughout implementation.
- [x] Run the complete quality gate:

```sh
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --all-targets --all-features -- -D warnings
mise exec -- cargo test --all
git diff --check
```

- [x] Run real Bash, Zsh, and Fish smoke tests when each shell is installed.
- [x] Audit subprocess invocations for fixed argv, timeout/output bounds,
      credential environment, cwd, and fallback.
- [x] Audit every `CandidateSource` match for exhaustive local/AI handling.
- [x] Audit all new config keys across defaults, parser, environment, show,
      init, doctor, i18n, README, tests, and uninstall.
- [x] Audit cache ownership across create/read/rebuild/uninstall/rollback.
- [x] Confirm no capability/help/completion data is added to AI requests.
- [x] Confirm normal/high local and AI confirmation counts are unchanged.
- [x] Dispatch the Trellis check agent for spec, cross-layer, security, and
      regression review; resolve all verified findings.

## Risky files and rollback points

| Area | Risk | Rollback point |
| --- | --- | --- |
| `candidate.rs`, `policy.rs`, `workflow.rs` | Accidental confirmation or AI-call-count change | Complete Phase 1 compatibility tests before discovery work |
| Shared command parser | Quoting damage or shell injection | Unsupported syntax skips adaptive; retain original rules |
| Probe runner | Hung child, memory growth, secret leakage | Provider-level kill switch and injected fixture tests |
| Cache/uninstall | Removing unrelated data | Marker, exact root, symlink/snapshot preflight, rollback |
| `rules.rs` cleanup | Lost existing correction | Delete vocabulary only after parity tests |
| Config/i18n | Drift across public surfaces | Search every key/message and run CLI E2E |

Global rollback is `adaptive_enabled=false`, which retains the previous
reviewed-rule-plus-AI path. Dynamic provider rollback is
`adaptive_completions=false`.
