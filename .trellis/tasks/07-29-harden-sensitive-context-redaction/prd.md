# Harden sensitive context redaction

## Goal

Prevent credentials embedded in failed commands, natural-language intents,
captured output, or curl diagnostics from being sent to an AI provider or
rendered in operational errors, while retaining useful non-sensitive context.

## Background

- `minimized_context_json` applies `redact_sensitive` to intent, previous
  command, and error output before request construction (`src/ai.rs:363-393`).
- Curl transport errors pass through the same redactor (`src/ai.rs:217-225`).
- The current redactor removes exact configured secrets, whole lines containing
  a small label set, and `sk-`-prefixed tokens (`src/config.rs:715-775`).
- Current regression coverage contains one combined Authorization/`sk-` case
  (`src/config.rs:827-836`).
- The application deliberately avoids reading unrelated environment variables.

## Requirements

- R1: Continue replacing every exact secret supplied by the caller.
- R2: Recognize credential-bearing HTTP headers and common secret assignment
  labels case-insensitively.
- R3: Recognize a bounded, documented set of common provider token shapes
  without adding a general entropy detector.
- R4: Apply identical behavior to AI context fields and sanitized curl
  diagnostics through the existing shared redaction entry point.
- R5: Preserve non-sensitive lines, line order, and trailing-newline behavior.
- R6: Redaction must be deterministic, idempotent, dependency-free, and must
  never inspect unrelated process environment variables.
- R7: Tests must cover each accepted secret family, delimiters, mixed case,
  false-positive examples, and all AI-bound context fields.

## Acceptance Criteria

- [x] Exact secrets never appear in redacted output.
- [x] Supported credential headers and assignments do not expose their values.
- [x] Supported provider-shaped tokens are removed when embedded in otherwise
      useful text.
- [x] Ordinary words, short identifiers, command flags, and safe URLs remain
      unchanged.
- [x] Applying redaction twice produces the same output as applying it once.
- [x] AI request tests prove secrets from intent, previous command, and error
      output are absent from the serialized request.
- [x] Existing config, AI HTTP, CLI, and formatting checks pass.

## Out of Scope

- Reading the full environment to discover possible secrets.
- General-purpose PII detection.
- Statistical or entropy-based secret detection.
- Encrypting captured output or changing the AI transport.
- Logging new request or response content.

## Key Decisions

- Privacy-first line handling: replace the complete line when it contains a
  recognized credential header, secret assignment, or credential-bearing URL
  authority.
- Preserve useful surrounding text for bounded provider-token shapes by
  replacing only the token.
- Do not use entropy scoring or redact generic words such as `token` unless
  they appear in a recognized assignment/header form.
