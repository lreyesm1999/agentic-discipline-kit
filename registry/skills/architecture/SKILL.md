---
name: architecture
description: "Plan a software change through explicit boundaries, data flow, risks, and reversible slices. Use when work crosses modules, services, or integrations."
disable-model-invocation: true
---

# Software Architecture

Design the smallest architecture that satisfies the requested behavior and the host repository's constraints. Base decisions on inspected code and configuration, not on a preferred pattern in isolation.

## Workflow

1. State the user-visible goal, non-goals, constraints, and measurable acceptance criteria.
2. Inspect the current boundaries, dependency direction, ownership, persistence, deployment, and failure paths that the change touches.
3. Describe the existing flow before proposing a new one. Mark assumptions and unresolved facts explicitly.
4. Compare viable options by complexity, coupling, migration cost, operability, security, and rollback difficulty.
5. Select the least complex option that preserves required invariants and repository conventions.
6. Split delivery into reversible slices with a validation signal after each slice.

## Boundary rules

- Keep transport, application, domain, and persistence concerns separate when the repository already distinguishes them.
- Put validation and authorization at trust boundaries; do not rely on UI restrictions for backend safety.
- Make dependencies point toward stable contracts. Introduce an abstraction only when it isolates a real source of variation or enables testing.
- Treat data migrations, background work, caching, retries, and external services as failure-bearing components with explicit ownership.
- Preserve compatibility unless the user authorizes a breaking change and a migration path exists.

## Required output

Provide the affected components, data/control flow, key decisions, rejected alternatives, risks, rollout or migration sequence, rollback path, and tests or telemetry that prove the design works.

## Stop conditions

Pause implementation when a missing product choice changes the contract, when the current code contradicts a key assumption, or when the change requires a destructive migration or new external authority. Ask only for the decision that cannot be recovered from the repository.

## Verification

Confirm that every acceptance criterion maps to an implementation slice and a test, check, or observable production signal. Revisit the design if validation requires hidden coupling or broad unrelated changes.
