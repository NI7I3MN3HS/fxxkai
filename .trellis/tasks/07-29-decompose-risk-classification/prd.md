# Decompose risk classification

## Goal

Separate risk tokenization, classification rules, and regression tests into
focused internal modules without changing any public API or classification
result.

## Background

- `src/risk.rs` currently contains the public risk types, custom lexer,
  orchestration, all rule tables, and tests in one 537-line file.
- `workflow.rs`, `candidate.rs`, `ui.rs`, and `i18n.rs` depend on the public
  `risk::classify`, `RiskAssessment`, or `RiskReason` contract.
- PR1 adds path-qualified executable handling and must remain intact.
- Unknown or unparseable syntax must continue to fail closed as high risk.

## Requirements

- R1: Preserve `risk::classify(&str) -> RiskAssessment`.
- R2: Preserve every public `RiskReason` variant and its ordering.
- R3: Move lexical concerns into an internal lexer module.
- R4: Move command/rule matching into an internal rules module.
- R5: Move regression tests into a dedicated test module.
- R6: Preserve all existing normal/high classifications and reason sets.
- R7: Do not add, remove, or reinterpret risk categories in this PR.

## Acceptance Criteria

- [x] All current risk tests pass without assertion changes.
- [x] Workflow, policy, CLI, AI HTTP, and shell tests pass.
- [x] Path-qualified executable regression cases from PR1 remain covered.
- [x] `src/risk/mod.rs` exposes the same public symbols as `src/risk.rs`.
- [x] Internal lexer and rule modules are not public API.
- [x] The diff contains no intentional behavior change.

## Out of Scope

- New risky-command patterns.
- Changing confirmation policy.
- Sharing the local-rule parser with the risk lexer.
- Replacing the custom lexer with an external crate.
- Performance optimizations.
