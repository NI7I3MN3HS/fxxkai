# Implementation Plan

1. Add regression tests for targeted package-manager discovery and Generate
   context without a full executable inventory.
2. Add a PATH-parameterized targeted package-manager helper.
3. Branch `CommandContext::collect` by invocation mode.
4. Run formatting, Clippy, unit/integration tests, shell smoke tests, and
   `git diff --check`.
5. Review the AI request diff to confirm its serialized schema is unchanged.

## Risk and Rollback

The main risk is changing package-manager detection precedence or executable
permission checks. Tests must cover multiple manager candidates and a
non-executable file. Rollback is confined to `context.rs`.
