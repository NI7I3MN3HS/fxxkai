# Design

## Target Structure

```text
src/risk/
├── mod.rs
├── lexer.rs
├── rules.rs
└── tests.rs
```

## Responsibilities

- `mod.rs`: public `RiskReason`, `RiskAssessment`, and `classify` orchestration.
- `lexer.rs`: private `Token`, shell-aware tokenization, and lexical failures.
- `rules.rs`: executable-position normalization and risk-reason matching.
- `tests.rs`: existing behavioral regression suite.

## Public Contract

`lib.rs` continues to declare `pub mod risk`; Rust resolves the directory module
after `src/risk.rs` is removed. Call sites require no import changes.

`classify` keeps fail-closed orchestration:

```text
lex error -> one high-risk lexical reason
lex success -> rule reasons
no reasons -> normal
one or more reasons -> high
```

## Dependency Direction

```text
mod.rs public types
  <- lexer.rs
  <- rules.rs

mod.rs -> lexer::lex -> rules::classify
```

The lexer exposes tokens only to its parent module; consumers outside `risk`
cannot depend on the internal syntax representation.

## Rollback

The change is a mechanical module move. Reverting the single refactor commit
restores `src/risk.rs` with no data migration or compatibility impact.
