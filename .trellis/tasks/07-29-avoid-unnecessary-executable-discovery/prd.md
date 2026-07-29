# Avoid unnecessary executable discovery

## Goal

Reduce command-generation startup work by avoiding a full PATH directory scan
when the invocation mode cannot use the resulting executable inventory.

## Background

- `CommandContext::collect` always calls `discover_executables`
  (`src/context.rs:115-149`).
- Discovery reads up to 128 PATH directories, up to 4,096 entries per
  directory, and accumulates up to 8,192 executable names
  (`src/context.rs:152-184`).
- Generate mode has no previous command. Its AI projection returns only the
  detected package manager and never consumes `available_executables`
  (`src/ai.rs:407-426`).
- Fix mode uses the full inventory for executable typo rules and relevant AI
  executable matches, so its behavior must remain unchanged.

## Requirements

- R1: Fix mode retains the existing full executable discovery behavior.
- R2: Generate mode does not enumerate PATH directory contents.
- R3: Generate mode still detects the first supported package manager by
  checking the known manager names directly on PATH.
- R4: Preserve the current package-manager preference order.
- R5: Do not introduce persistent caches, background processes, dependencies,
  or new configuration.
- R6: Keep `CommandContext` and the AI request schema compatible.

## Acceptance Criteria

- [x] Generate context contains no full executable inventory.
- [x] Generate context still identifies a supported executable package manager.
- [x] Fix context continues to expose executable names for local typo rules.
- [x] AI generation requests retain the same package-manager field and do not
      gain or lose any other field.
- [ ] Unit and integration tests pass on Ubuntu and macOS.

## Out of Scope

- Cross-invocation executable caches.
- Changing executable typo ranking.
- Optimizing Fix mode discovery.
- Benchmarking filesystem implementations across operating systems.
