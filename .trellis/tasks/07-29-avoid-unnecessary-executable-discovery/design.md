# Design

## Boundary

The optimization stays inside `context.rs`. Callers continue to construct the
same `CommandContext`, and the AI JSON contract remains unchanged.

## Data Flow

```text
FixPrevious
  -> enumerate executable inventory
  -> derive package manager from sorted inventory

Generate
  -> leave executable inventory empty
  -> check known package-manager paths directly
```

## Implementation

Add a helper that accepts a PATH value and checks each supported package manager
name against each PATH directory with the existing executable-file predicate.
`CommandContext::collect` selects full or targeted discovery based on
`InvocationMode`.

The helper accepts an explicit PATH value so unit tests do not mutate the
process-global environment.

## Compatibility

- No public type or CLI argument changes.
- No request-schema changes.
- Fix mode remains byte-for-byte equivalent at the context boundary.
- Generate mode already projects only `package_manager`, so the full inventory
  removal is not observable to the provider.

## Trade-offs

This deliberately avoids a persistent cache. Each CLI invocation is a new
process, and a correct cache would require invalidation against PATH plus
directory contents. Targeted checks solve the proven Generate-mode waste with
far less complexity.
