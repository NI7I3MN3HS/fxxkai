# Implementation Plan

1. Add failing risk regression tests for direct path-qualified executables,
   leading assignments, supported wrappers/options, path-qualified wrappers,
   remote download pipelines, unsupported-wrapper fail-closed behavior, and
   ordinary path arguments.
2. Extract a crate-private shared execution-prefix resolver from
   `src/command.rs`, preserving every existing `ParsedInvocation` behavior and
   test while allowing the risk caller to request leading-assignment and
   path-wrapper handling.
3. Port PR #1's executable-position basename normalization into `src/risk.rs`
   using resolved segment metadata. Reuse the same metadata for remote-pipe
   detection and leave the existing category tables/public API intact.
4. Add command-parser unit tests proving the shared refactor does not expand the
   adaptive parser's accepted syntax and correctly reports risk-only prefix
   positions.
5. Port the valid PR #4 discovery pieces into `src/context.rs`: one package
   manager constant, explicit-PATH helpers, mode dispatch, full Fix inventory,
   and targeted Generate lookup.
6. Add context tests for manager preference, executable permissions, missing
   PATH, empty Generate inventory, and unchanged Fix discovery. Add or retain an
   AI request regression proving serialization does not depend on the full
   inventory in Generate mode.
7. Run focused checks while iterating:
   - `mise exec -- cargo test risk::tests`
   - `mise exec -- cargo test command::tests`
   - `mise exec -- cargo test context::tests`
   - `mise exec -- cargo test ai::tests`
8. Run the complete project quality gate:
   - `mise exec -- cargo fmt --all -- --check`
   - `mise exec -- cargo clippy --all-targets --all-features -- -D warnings`
   - `mise exec -- cargo test --all`
   - generate and syntax-check Bash, Zsh, and Fish integration through the
     repository's existing smoke coverage
   - `sh scripts/tests/install.sh`
   - `git diff --check`
9. Review the final diff for monotonic risk behavior, wrapper-grammar reuse,
   unchanged public contracts, stale PR-only files, and accidental changes to
   unrelated adaptive/discovery behavior.

## Risky Files and Review Gates

- `src/command.rs`: any parser acceptance change can widen automatic local
  correction. Existing parser tests are a hard gate.
- `src/risk.rs`: argument/executable confusion could create false positives or
  security bypasses. Positive and negative segment tests are mandatory.
- `src/context.rs`: Generate optimization must not remove the manager signal or
  alter Fix-mode inventory semantics.
- `src/ai.rs`: test-only changes are expected; request shape and production
  serialization should remain unchanged.

## Rollback Points

- Revert risk normalization if executable positions cannot be resolved without
  changing the adaptive parser contract.
- Revert mode dispatch if any Fix consumer loses inventory entries or Generate
  request bytes change unexpectedly.
- Do not compensate for a failed check by weakening fail-closed behavior or
  deleting an existing assertion.
