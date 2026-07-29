# Backend Development Guidelines

> Best practices for backend development in this project.

---

## Overview

This directory contains the executable contracts and conventions for the Rust
CLI. Read the command-assistant contract before changing command generation,
shell integration, model transport, risk classification, or execution policy.

---

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [CLI Command Assistant Contract](./cli-command-assistant.md) | Cross-layer command, model, risk, Shell, and action protocol | Active |
| [CI Quality Gate](./ci-quality-gate.md) | Pinned Rust toolchain, required components, and cross-platform checks | Active |
| [Directory Structure](./directory-structure.md) | Module organization and file layout | To fill |
| [Database Guidelines](./database-guidelines.md) | ORM patterns, queries, migrations | To fill |
| [Error Handling](./error-handling.md) | Error types, handling strategies | To fill |
| [Quality Guidelines](./quality-guidelines.md) | Code standards, forbidden patterns | To fill |
| [Logging Guidelines](./logging-guidelines.md) | Structured logging, log levels | To fill |

---

## Pre-Development Checklist

1. Read [CLI Command Assistant Contract](./cli-command-assistant.md).
2. Read [CI Quality Gate](./ci-quality-gate.md) before changing GitHub Actions
   or `mise.toml`.
3. Trace changes through `context -> rules/ai -> candidate -> risk -> policy ->
   workflow -> protocol -> shell`.
4. Search before changing a config key, command signature, response field,
   risk rule, or shell integration constant.
5. Run the mise quality gate and the real-shell smoke tests.

---

**Language**: All documentation should be written in **English**.
