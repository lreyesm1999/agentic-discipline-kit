---
name: engineering-simplicity
description: "Reduce unnecessary code, dependencies, layers, and process while preserving required behavior and evidence. Use for simplification, over-engineering reviews, or explicit complexity reduction; never use it to bypass safety or quality gates."
disable-model-invocation: true
---

# Engineering Simplicity

Make the solution smaller only after identifying what must remain true. Simplicity means fewer concepts and failure surfaces, not fewer protections.

## Workflow

1. State the required behavior, compatibility promises, safety boundaries, and verification that must survive.
2. Inventory the cost surface: code, abstractions, dependencies, configuration, services, state, agent instructions, and operating steps.
3. Prefer, in order: deletion, direct composition, an existing project convention, a standard-library capability, or a maintained dependency already in use.
4. Compare the simplest viable options by behavioral risk, migration cost, observability, and rollback.
5. Apply the smallest reversible change and verify the preserved behavior through existing tests or the nearest observable boundary.
6. Record anything intentionally deferred with a concrete trigger for reconsideration; do not create speculative extension points.

## Boundaries

- Do not trade authorization, data integrity, accessibility, compatibility, or recovery for fewer lines of code.
- Do not remove a gate because it is inconvenient. Challenge a gate only with measured evidence and explicit approval.
- Do not introduce a new framework to remove a small local inconvenience.
- Stop when further reduction would hide ownership, weaken diagnostics, or make expected variation harder to support.

For repository-wide audits, focused diff reviews, or debt decisions, read [references/modes.md](references/modes.md).
