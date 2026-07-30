# Adaptive CLI Source Research

## Local code evidence

- `src/context.rs:152` scans `PATH` for executable names only.
- `src/rules.rs:18-102` defines nine compiled local rule kinds.
- `src/candidate.rs:13-180` owns candidate provenance, ranking,
  deduplication, and local qualification.
- `src/workflow.rs:50-136` evaluates qualified local candidates first, invokes
  AI once on fallback, applies source-independent risk classification, and
  authorizes one validated action.
- `src/policy.rs:21-39` defines the four local/AI and normal/high-risk
  confirmation combinations.
- `Cargo.toml` and `Cargo.lock` show that the crate currently has no third-party
  Rust dependencies.

## TheFuck audit

Baseline:
`nvbn/thefuck@c7e7e1d884d3bb241ea6448f72a989434c2a35ec`.

All 169 bundled rule modules were inspected through their match conditions,
candidate transformations, subprocess/file/history dependencies, and declared
side effects. The engineering classification by dominant mechanism was:

| Mechanism | Modules |
| --- | ---: |
| CLI grammar / installed capability | 18 |
| Explicit recommendation in error output | 41 |
| Dynamic machine or project state | 21 |
| Mechanical text transform | 23 |
| Semantic remediation or multi-step workflow | 66 |

The first four groups are plausible targets for generic engines and typed
adapters. The semantic group cannot be reconstructed from command syntax alone:
legal syntax does not select between pull/rebase/force, delete/retain, install/
change-environment, kill/change-port, or login/abort.

## Primary-source findings

### Usage specification

Source: <https://usage.jdx.dev/spec/>

Usage exposes a machine-readable command model. Commands, flags, and arguments
may declare `read`, `write`, or `destructive` effects. Missing effect metadata
is explicitly unknown and should be treated as requiring a decision rather
than safe. This makes Usage the strongest optional source but not a replacement
for local risk classification.

### Fish completions

Sources:

- <https://fishshell.com/docs/current/completions.html>
- <https://fishshell.com/docs/current/cmds/complete.html>

Fish completions encode command-specific short/long options, whether a value is
required, static and dynamic arguments, conditions, wrapped commands, and file
completion behavior. `complete -C <commandline>` asks Fish to produce candidates
for a command line. Conditions and argument expressions can execute shell code
and subprocesses, so evaluation must occur in a deadline/output-bounded child
process rather than being parsed or sourced in-process.

### clap

Source:
<https://docs.rs/clap_complete/latest/clap_complete/env/index.html>

`clap_complete` exposes environment-activated dynamic completion through
`COMPLETE=$SHELL <binary>`. The current dynamic interface is feature-gated and
documented as unstable, so it should be an optional probed adapter with
version/fingerprint-based cache invalidation rather than a hard dependency.

### Cobra

Source:
<https://cobra.dev/docs/how-to-guides/shell-completion/>

Cobra applications commonly expose a `completion <shell>` command and can
register dynamic flag/argument completion callbacks. Generated completion
scripts are useful discovery hints, but invoking them can transitively invoke
the target CLI or external systems, so the same subprocess bounds apply.

## Design consequences

1. Build a source-agnostic `ToolManifest`; do not couple correction operators
   to Fish, Usage, clap, or Cobra.
2. Discover lazily for the executable involved in the failed command.
3. Prefer machine-readable static sources, then bounded dynamic sources.
4. Record provenance, confidence, and freshness per manifest node.
5. Treat dynamic completion as contextual candidate evidence, not necessarily
   persistent grammar.
6. Keep semantic remediation and authorization separate from capability
   discovery.
