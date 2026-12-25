---
name: codebase-design
description: "Improve module boundaries, interfaces, dependency direction, locality, and navigability in an existing codebase. Use for focused structural design or a repository-wide architecture assessment backed by inspected code."
disable-model-invocation: true
---

# Codebase Design

Improve the structure that developers and agents must understand, change, and verify.

## Workflow

1. Map the affected entrypoints, ownership boundaries, data flow, dependencies, and tests from repository evidence.
2. Identify the concrete cost: scattered behavior, unstable interfaces, cycles, hidden state, duplicated policy, or difficult verification.
3. Compare small structural options by coupling, cohesion, migration cost, compatibility, observability, and rollback.
4. Prefer deep modules with narrow contracts and related behavior kept together. Add an abstraction only when it isolates real variation or policy.
5. Implement in reversible slices and run the nearest tests after each boundary change.
6. For an audit, rank findings by recurring cost, confidence, blast radius, and validation effort; do not rewrite the repository from a preferred pattern.

Preserve public behavior unless a breaking change and migration are explicitly authorized.
