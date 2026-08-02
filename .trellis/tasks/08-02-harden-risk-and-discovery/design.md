# Technical Design

## Boundaries

The implementation touches three internal boundaries:

1. `src/command.rs` remains the owner of conservative assignment/wrapper prefix
   parsing.
2. `src/risk.rs` uses that grammar to identify executable positions inside its
   shell-aware token stream, then applies the existing risk tables.
3. `src/context.rs` selects full or targeted executable discovery from
   `InvocationMode`; `src/ai.rs` receives no schema change.

No public command, configuration, candidate, policy, protocol, or shell wrapper
contract changes.

## Risk-classification Data Flow

```text
command source
  -> existing fail-closed risk lexer
  -> command segments split at execution boundaries
  -> shared conservative prefix resolver
       leading assignments
       command/env/sudo/doas wrappers and supported options
  -> basename-normalize resolved wrappers + executable only
  -> existing category matchers
  -> wrapper-aware remote-download pipeline check
  -> unchanged RiskAssessment
```

### Shared prefix grammar

Extract a crate-private, decoded-word resolver from the existing
`ParsedInvocation` wrapper machinery. `ParsedInvocation::parse` must preserve
its current behavior, including rejection of leading assignments and unknown
wrapper syntax for adaptive auto-correction. The risk caller may opt into
leading-assignment handling and path-qualified wrapper-name normalization, but
must consume the same wrapper option grammar and return the indexes of wrappers
and the final executable.

This avoids copying the security-sensitive sudo/doas/env option tables. A risk
resolution error caused by ambiguous wrapper syntax maps to an existing
fail-closed reason rather than silently treating a later path as an argument.

### Segment handling

Treat `|`, `||`, `&&`, `;`, `&`, and subshell boundaries as command boundaries
for executable-position tracking. Redirection targets remain arguments, while
the existing operator scan continues to add `FileRedirection` or
`UnclassifiedShellSyntax` as today.

Keep the current category functions and public reason ordering unchanged. The
normalized word projection changes only resolved wrapper/executable values;
all other words retain their decoded value. This ports PR #1's useful
`rsplit('/')` basename behavior without normalizing ordinary path arguments.

Remote-pipe detection consumes the same resolved segment metadata. A pipeline
becomes `RemotePipeToInterpreter` only when an upstream resolved executable is
`curl`, `wget`, or `fetch` and a later pipe segment resolves to a supported
interpreter. Non-pipe control operators reset the direct-pipe relationship; if
the previous classifier already treated a remote-source chain reaching an
interpreter after `&&` or `||` as high, preserve a narrowly scoped fail-closed
high result without mislabeling it as a direct remote pipe.

Preserve original decoded words alongside the normalized projection so
`/dev/*` evidence cannot be lost. Leading redirections must exclude their
targets and attached unquoted numeric I/O descriptors before prefix resolution;
quoted or escaped numeric words remain ordinary command words.

## Mode-aware Discovery Data Flow

```text
FixPrevious
  -> enumerate the existing bounded executable inventory
  -> derive package manager from sorted inventory

Generate
  -> available_executables = []
  -> check only known package-manager filenames on bounded PATH directories
```

Port PR #4's `PACKAGE_MANAGERS`, explicit-PATH helpers, and mode dispatch where
they still match current code. The targeted lookup keeps the existing manager
preference order (`brew`, `apt`, `apt-get`, `dnf`, `yum`, `pacman`, `apk`) and
uses the existing executable-file predicate. Passing `PATH` explicitly keeps
unit tests isolated from process-global environment mutation.

The current adaptive and reviewed local engines read the executable inventory
only after a previous failed command exists; therefore Generate mode can safely
leave it empty. `ai::relevant_executables` already projects only the selected
package manager when no previous command exists. Add regression coverage so
future changes cannot accidentally make the optimization observable in the AI
request schema.

## Compatibility and Safety

- Risk changes are monotonic: path-qualified or ambiguous wrapper forms may be
  raised to high risk; no existing high-risk form may be downgraded.
- Fix-mode inventory contents, bounds, sorting, and adaptive consumers remain
  unchanged.
- Generate-mode provider JSON remains byte-for-byte equivalent for otherwise
  equivalent context.
- No persistent state or migration is introduced.
- The implementation remains dependency-free and supports Bash, Zsh, and Fish.

## Rollback

The risk-prefix integration and mode-aware discovery are independent internal
changes. Either can be reverted without data migration. If the shared resolver
refactor changes `ParsedInvocation` behavior, revert that portion and restore
the prior parser before attempting a risk-local alternative; never ship a
weakened adaptive parse boundary.
