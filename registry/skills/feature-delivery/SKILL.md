---
name: feature-delivery
description: "Deliver a user-visible feature as a verified vertical slice across the necessary UI, API, data, tests, documentation, and rollout layers."
disable-model-invocation: true
---

# Feature Delivery

Own the requested outcome from inspected current behavior through verified implementation. Coordinate narrower skills without duplicating their detailed procedures.

## Workflow

1. Confirm the user-visible outcome, acceptance criteria, constraints, non-goals, and authorization for external or destructive actions.
2. Inspect repository instructions, current flow, contracts, data ownership, UI states, tests, configuration, and deployment implications.
3. Use `architecture` for structural decisions and `planning` when sequencing is non-trivial; keep the plan proportional to risk.
4. Implement the smallest coherent vertical slice that reaches a real user or consumer boundary.
5. Cover validation, authorization, loading, empty, error, retry, observability, migration, and rollback behavior relevant to the slice.
6. Use `testing` or `test-driven-development` for behavioral coverage, then use `quality-assurance` for layered checks.
7. Update affected documentation and use `completion-verification` before claiming the feature is done.

## Scope control

- Preserve unrelated user changes and avoid broad cleanup unless it is required for the feature.
- Prefer repository patterns and existing components over new frameworks or parallel abstractions.
- Separate optional improvements from acceptance-critical work.
- Stop for a missing product decision only when different answers would materially change behavior or data.
- Do not publish, deploy, merge, migrate production data, or contact external parties unless the user's authorization covers that action.

## Slice quality

A slice is complete when it has an observable entry point, persists or returns meaningful behavior where needed, handles expected failure, and can be validated independently. Do not label disconnected scaffolding as a delivered feature.

## Handoff

Report the outcome, key decisions, affected contracts, validation evidence, migrations or configuration, known limits, and the safest remaining next step. Distinguish completed code from actions awaiting external access or user choice.
