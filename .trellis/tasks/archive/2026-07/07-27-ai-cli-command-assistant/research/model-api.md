# OpenAI-Compatible Model API Research

Research date: 2026-07-27

## Official OpenAI Sources

- Structured Outputs:
  https://developers.openai.com/api/docs/guides/structured-outputs
- API authentication:
  https://developers.openai.com/api/reference/overview#authentication
- Chat Completions create reference:
  https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create

## Findings

- OpenAI supports schema-constrained output with JSON Schema. Structured
  Outputs provide schema adherence, while the older JSON mode only guarantees
  valid JSON.
- OpenAI recommends Structured Outputs when the selected model supports them.
- Refusals are a separate response case and must not be treated as a valid
  command candidate.
- Even schema-valid output can be semantically wrong, so application-side
  validation remains necessary before downstream execution.
- API keys are bearer credentials and must be treated as secrets. Official
  guidance recommends loading them from environment variables or a secret
  management mechanism rather than hard-coding them.

## Compatibility Decision

Use Chat Completions as the MVP transport baseline because it is the most
widely implemented surface among services advertising “OpenAI-compatible”
APIs. Keep transport behind an internal provider interface so a future
Responses API adapter does not alter the command-generation pipeline.

Configuration:

```text
api_key
base_url     # API root, normally ending in /v1
model
structured_output = auto | required | disabled
timeout
```

Default `structured_output = auto` behavior:

1. request `response_format.type = json_schema`;
2. if the provider explicitly rejects that capability, retry once using a
   strict JSON-only prompt;
3. always parse and validate locally;
4. never interpret unparsed prose or fenced code as an executable command.

`required` fails safely instead of falling back. `disabled` is for compatible
providers that implement Chat Completions but not Structured Outputs.

## Candidate Response Contract

Generate the JSON Schema from the Rust response type to avoid schema/type
drift. The model response should contain only:

```text
status = ok | cannot_safely_answer
candidates[]
  command
  explanation
reason?       # used when no safe candidate can be produced
```

Risk and confirmation level are intentionally excluded from the trusted model
contract. The local risk engine independently classifies every command after
schema validation.

Additional validation:

- reject empty commands and NUL bytes;
- reject responses above bounded candidate/field lengths;
- cap the number of candidates;
- verify the candidate is compatible with the active Shell;
- treat refusals, truncated output, schema errors, and empty candidates as
  non-executable failures;
- redact API keys and request authorization headers from all diagnostics.

## Credential Handling

Recommended precedence:

1. `FXXKAI_API_KEY` environment variable;
2. user config file under the platform XDG config directory.

When a key is stored in the Unix config file, create or require owner-only
permissions (`0600`) and warn/fail safely when the file is group/world
readable. Never print the key, include it in debug logs, or copy the process
environment wholesale into model context.
