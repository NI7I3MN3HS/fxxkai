# Implementation Plan

1. Add failing table-driven tests for whole-line headers, assignments,
   credential URLs, provider token shapes, boundaries, idempotence, false
   positives, and trailing newlines.
2. Add an AI request regression test covering secrets in Generate intent, Fix
   previous command, and error output.
3. Refactor the private `sk-` helper into bounded line/token classifiers while
   preserving `redact_sensitive` as the public entry point.
4. Update the backend privacy contract and README token-family wording.
5. Run formatting, Clippy, all tests, AI HTTP integration tests, shell smoke
   tests, and `git diff --check`.
6. Review the diff specifically for overbroad substring matching and accidental
   inclusion of test secrets in serialized requests.

## Risky Points

- Header/assignment boundary handling and mixed-case input.
- Token delimiters adjacent to quotes, commas, and shell punctuation.
- JWT matching that is too permissive.
- Exact-secret replacement interacting with later whole-line classification.
