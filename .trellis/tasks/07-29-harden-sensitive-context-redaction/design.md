# Design

## Boundary

Keep `config::redact_sensitive(input, exact_secrets)` as the single shared
entry point. AI request construction and curl diagnostics already call this
function, so no new redaction path is introduced.

## Classification Order

For every input:

1. Replace caller-supplied exact secrets globally.
2. Process each line independently.
3. Replace the complete line when it contains:
   - a recognized credential-bearing HTTP header;
   - a recognized secret assignment label;
   - a URL authority containing `user:password@host`.
4. Otherwise replace bounded provider-shaped tokens while preserving the rest
   of the line.
5. Restore the original trailing-newline state.

The output must be idempotent: existing redaction markers are safe input.

## Supported Whole-Line Signals

Header names are matched case-insensitively at token/line boundaries:

```text
Authorization
Proxy-Authorization
Cookie
Set-Cookie
X-API-Key
API-Key
```

Assignment labels include:

```text
api_key / apikey
access_token / auth_token
password / passwd
secret / client_secret
private_key
```

Assignments accept `=` or `:` after optional ASCII whitespace. Generic prose
containing words such as “token” or “secret” is not sufficient.

## Supported Token Shapes

Token-level replacement is deliberately bounded:

- OpenAI-style `sk-...`
- GitHub `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`
- GitLab `glpat-...`
- Slack `xoxb-`, `xoxp-`, `xoxa-`, `xoxr-`, `xoxs-`
- AWS access-key identifiers beginning `AKIA` or `ASIA`
- JWT-like three-segment values beginning `eyJ`

Every shape has a minimum length and accepted-character set. Short examples
such as `sk-test`, normal dotted versions, and ordinary identifiers remain
unchanged.

## Compatibility

- No configuration, CLI, JSON, or provider schema changes.
- No new dependencies.
- Non-sensitive line order and newline behavior remain stable.
- Redaction may intentionally remove more diagnostic text on a recognized
  credential line; this is the approved privacy-first trade-off.

## Failure and Rollback

Redaction is a pure transformation and cannot fail. A false positive removes
context but cannot authorize a command. Reverting the implementation and spec
commit restores previous behavior without migration.
