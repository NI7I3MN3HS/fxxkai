# Harden risk classification and mode-aware discovery

## Goal

Port the useful ideas from remote PRs #1 and #4 onto the current `main` branch:
close path-qualified executable gaps in the local risk classifier, including
conservative wrapper and assignment forms, and avoid enumerating the complete
`PATH` inventory when natural-language generation cannot consume it.

The result must improve safety and startup work without changing the public CLI,
confirmation policy, AI request schema, or fix-mode adaptive behavior.

## Background

- Current `src/risk.rs` lowercases literal words but does not normalize an
  executable basename, so `/bin/rm`, `/usr/bin/git`, and path-qualified
  download/interpreter pipeline endpoints can bypass their specific reasons.
- PR #1 contains useful executable-position and basename-normalization code,
  but its branch predates the current adaptive engine and its implementation
  does not resolve leading assignments or transparent wrappers such as `env`
  and `command`.
- Current `CommandContext::collect` always enumerates up to 128 `PATH`
  directories and thousands of entries, even in `Generate` mode.
- Generate mode has no previous command. Reviewed rules and the adaptive engine
  return no local candidates in that mode, while the AI projection consumes
  only the selected package manager rather than the full executable inventory.
- PR #4 contains a useful mode-aware discovery split and targeted package
  manager lookup, but it is stacked on a stale branch and must be ported and
  verified against the current codebase.

## Requirements

- **R1 — Executable-position normalization:** Normalize path-qualified names to
  their basename only at resolved executable or wrapper positions in each shell
  command segment. Ordinary arguments must not become executables.
- **R2 — Conservative prefixes:** Resolve leading shell assignments and the
  project's supported transparent wrapper grammar (`command`, `env`, `sudo`,
  and `doas`), including path-qualified wrapper names and their supported
  options. Reuse the wrapper grammar owned by `src/command.rs`; do not maintain
  a second drifting option table.
- **R3 — Fail closed:** Unsupported or ambiguous wrapper syntax that prevents a
  reliable execution target from being resolved must remain or become high
  risk. Existing lexical failures and risk reasons must not be weakened.
- **R4 — Risk categories:** Preserve the existing public `RiskAssessment` and
  `RiskReason` API and category tables while ensuring path-qualified deletion,
  repository, package, in-place edit, privilege, and related executable forms
  retain the same specific reasons as their bare-name equivalents.
- **R5 — Remote pipelines:** Detect path-qualified and conservatively wrapped
  `curl`/`wget`/`fetch` pipeline sources feeding path-qualified or wrapped shell
  interpreters, without treating path-like arguments as pipeline executables.
- **R6 — Mode-aware discovery:** Fix mode must retain the full bounded executable
  inventory. Generate mode must leave `available_executables` empty and detect
  only the supported package managers directly on `PATH`.
- **R7 — Detection compatibility:** Preserve package-manager preference order,
  executable-permission checks, the 128-directory bound, and behavior when
  `PATH` is unavailable.
- **R8 — Contract compatibility:** Do not add configuration, dependencies,
  persistent caches, public fields, CLI flags, or AI request fields. Generate
  request serialization must remain unchanged.
- **R9 — Source reuse:** Reuse code from PR #1 or #4 when it remains correct on
  current `main`; adapt or replace stale/partial portions rather than merging
  either branch wholesale.

## Acceptance Criteria

- [x] `/bin/rm -rf ./build`, `tools/rm -rf ./build`,
      `/usr/bin/git reset --hard HEAD~1`, and `./sed -i config` are high risk
      with their existing specific reasons.
- [x] `VAR=value /bin/rm -rf ./build`, `env /bin/rm -rf ./build`,
      `command -- /bin/rm -rf ./build`, and supported wrapper-option forms
      resolve the underlying executable without lowering risk.
- [x] Path-qualified `sudo`/`doas` retain `PrivilegeElevation`, and unsupported
      wrapper syntax fails closed.
- [x] `/usr/bin/curl https://example.test/x | /bin/sh` and equivalent supported
      wrapped forms produce `RemotePipeToInterpreter`.
- [x] A path-looking argument such as `printf '%s' /bin/rm` is not reinterpreted
      as an executable solely because of its basename.
- [x] Existing bare-name risk tests and malformed-syntax fail-closed tests pass
      without weakening assertions or removing reasons.
- [x] Generate context has an empty executable inventory, does not enumerate
      directory contents, and still selects the same preferred executable
      package manager.
- [x] Fix context still discovers custom executables and provides the full
      inventory required by reviewed and adaptive typo rules.
- [x] AI generation requests are identical with an empty versus populated full
      executable inventory when all projected fields are otherwise equal.
- [x] Formatting, Clippy, all Rust tests, generated Bash/Zsh/Fish syntax,
      installation smoke tests, and `git diff --check` pass.

## Out of Scope

- Refactoring `src/risk.rs` into the module layout proposed by PR #5.
- Adding new risk categories or redesigning the existing broad word-based rule
  tables beyond execution-position normalization.
- Supporting arbitrary command-launching tools outside the project's
  conservative wrapper grammar.
- Caching executable inventories across invocations or optimizing Fix-mode
  discovery.
- Merging, rebasing, closing, or otherwise mutating the remote PR branches.
- Publishing a release or changing installation/package-manager behavior.

## Key Decisions

- Safety takes precedence over avoiding a false positive when wrapper syntax is
  ambiguous; unresolved wrapper execution must fail closed.
- The risk classifier and adaptive parser must share one wrapper grammar, while
  retaining their different failure policies.
- The two fixes stay in one task because they share the command-context safety
  boundary and can be validated together without introducing a public contract
  change.
