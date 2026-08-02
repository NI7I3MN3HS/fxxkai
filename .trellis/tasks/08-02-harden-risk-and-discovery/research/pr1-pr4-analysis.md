# PR #1 and PR #4 applicability on current main

## Evidence baseline

- Reviewed current `main` at `cb4d1b1` and the complete remote patches for
  [PR #1](https://github.com/NI7I3MN3HS/fxxkai/pull/1) and
  [PR #4](https://github.com/NI7I3MN3HS/fxxkai/pull/4).
- Both PR branches were created from the earlier `0308558` code line. PR #1 is
  conflicted with current `main`; PR #4 is stacked on the obsolete PR #2 branch.
  Neither branch should be merged wholesale.
- PR #1 CI stopped at formatting because its old workflow did not install
  `cargo-fmt`; Clippy and tests never ran. PR #4 CI passed on its old base.

## PR #1: reusable parts

The current classifier builds a flat lowercase word projection at
`src/risk.rs:79-85` and matches literal executable names at
`src/risk.rs:101-158`. The remote-pipe helper likewise checks only the first
literal word of each pipe segment at `src/risk.rs:296-328`.

PR #1 usefully introduces:

- an executable-position state across shell control operators;
- basename normalization with `rsplit('/')` only at executable positions;
- the same normalization for remote download and interpreter pipeline ends;
- focused positive tests for `/bin/rm`, `/usr/bin/git`, `tools/rm`, `./sed`,
  and `/usr/bin/curl | /bin/sh`;
- a negative test proving `printf '%s' /bin/rm` is not treated as executing
  `rm` merely because the argument looks like a path.

These pieces directly address a real current-main false negative and should be
ported where their assumptions remain valid.

## PR #1: gaps that must not be copied unchanged

PR #1 marks only the first word after a control boundary as the executable.
That still misses the real target behind:

- leading assignments: `MODE=test /bin/rm ...`;
- transparent wrappers: `env /bin/rm ...`, `command -- /bin/rm ...`;
- wrapper options with values: `sudo -u root /bin/rm ...`,
  `env -u NAME /bin/rm ...`;
- path-qualified wrappers: `/usr/bin/env /bin/rm ...`;
- equivalent wrapped source/interpreter positions in remote pipelines.

Current `src/command.rs:195-367` already owns conservative wrapper parsing for
`command`, `env`, `sudo`, and `doas`, including supported option/value forms.
Duplicating those tables in `risk.rs` would create a security-sensitive drift
point. Extract a crate-private decoded-word prefix resolver that both callers
can use. Preserve `ParsedInvocation::parse` semantics: adaptive local rules must
continue rejecting leading assignments, shell operators, and unknown wrapper
syntax. The risk caller may use a stricter mode that skips leading assignments,
normalizes path-qualified wrapper names, and maps ambiguous wrapper syntax to
the existing fail-closed reason.

Use resolved segment metadata for both category normalization and remote-pipe
detection. Keep ordinary arguments raw. Do not combine this fix with PR #5's
module refactor or a redesign of the broad category tables.

## PR #4: reusable parts

Current `CommandContext::collect` unconditionally calls full discovery at
`src/context.rs:131-132`. Discovery enumerates up to 128 directories, up to
4,096 entries per directory, and up to 8,192 unique commands at
`src/context.rs:152-184`.

PR #4 usefully introduces:

- one ordered `PACKAGE_MANAGERS` constant;
- `discover_for_mode` dispatch;
- explicit `PATH: Option<&OsStr>` inputs for deterministic unit tests;
- unchanged full discovery and sorted manager lookup for `FixPrevious`;
- an empty Generate inventory plus direct executable checks for the seven known
  package-manager names;
- tests for manager preference, executable permission, full Fix inventory, and
  unchanged Generate AI serialization.

This design remains valid after the adaptive-engine work on current `main`:

- reviewed rules return immediately when `previous_command` is absent;
- `adaptive::evaluate` returns immediately when `previous_command` is absent
  (`src/adaptive.rs:37-48`);
- Generate mode has no previous command;
- `ai::relevant_executables` returns only `package_manager` in that case
  (`src/ai.rs:407-425`).

Therefore Generate cannot consume the full executable inventory, while Fix
still requires it for reviewed and adaptive executable-typo candidates.

## PR #4: current-main adaptations

- Port the source changes, not the stale branch ancestry or task files.
- Retain current `CommandContext` fields and all adaptive consumers.
- Add missing-PATH coverage in addition to PR #4's tests.
- Verify Generate request bytes stay unchanged and Fix custom-executable
  discovery remains sorted and complete within the existing bounds.
- Keep the current executable-file predicate and manager preference order; do
  not add a cache or broader executable probing.

## Recommended implementation order

1. Lock current parser behavior with tests and extract the shared conservative
   prefix resolver.
2. Add risk segment metadata, basename normalization, wrapper/assignment cases,
   and wrapper-aware remote-pipe tests.
3. Port the mode-aware context discovery helpers and request-equivalence test.
4. Run focused parser/risk/context/AI tests followed by the complete mise gate,
   shell syntax/install smoke tests, and whitespace check.
