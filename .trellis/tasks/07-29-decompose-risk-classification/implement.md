# Implementation Plan

1. Capture the current risk test result as the behavioral baseline.
2. Create `src/risk/` and move public types/orchestration to `mod.rs`.
3. Move `Token` and `lex` into `lexer.rs`.
4. Move executable normalization and category matching into `rules.rs`.
5. Move tests verbatim into `tests.rs`.
6. Run formatting, Clippy, all tests, shell smoke tests, and `git diff --check`.
7. Review every public reference to `risk` and compare test names/counts before
   and after the move.

## Risky Points

- Visibility between parent and child modules.
- Preserving `BTreeSet` ordering of reasons.
- Accidentally changing executable-position state while moving code.
- Git representing the move as delete/add; behavioral review must use tests,
  not similarity percentage alone.
