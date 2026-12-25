---
name: testing
description: "Design or improve automated tests for observable behavior, boundaries, regressions, and failures without requiring a TDD workflow."
disable-model-invocation: true
---

# Software Testing

Test behavior at the lowest layer that provides confidence while preserving enough real integration to catch boundary defects. Treat tests as executable contracts, not implementation snapshots.

## Workflow

1. Convert acceptance criteria and invariants into a behavior matrix: success, boundaries, invalid input, permissions, failures, retries, and concurrency where relevant.
2. Inspect the existing harness, fixtures, helpers, test naming, isolation, and CI commands.
3. Choose unit tests for local decision logic, integration tests for real boundaries, contract tests for consumer/provider compatibility, and end-to-end tests for a few critical journeys.
4. Build the smallest representative fixture and make time, randomness, network, and identity controllable.
5. Assert externally meaningful outputs, state, effects, or interactions rather than private implementation details.
6. Run the focused test repeatedly, then the relevant broader suite.

## Reliability rules

- Make each test independent and restore mutated global, database, filesystem, clock, and environment state.
- Prefer deterministic waiting on observable conditions over fixed sleeps.
- Mock at owned boundaries; do not mock the unit under test or every layer between input and result.
- Use factories or builders with explicit differences instead of large opaque fixtures.
- Keep snapshots small and reviewable; use semantic assertions for business behavior.
- Prove a regression test fails against the faulty behavior before trusting it as protection.
- Do not weaken assertions, skip tests, or increase retries merely to make CI green.

## Failure diagnosis

Classify a failure as product defect, test defect, environment defect, or flaky signal using evidence. Capture seed, timing, platform, logs, and minimal reproduction. Route unresolved root-cause work to `systematic-debugging`.

## Completion

Report which behaviors and layers are covered, commands run, remaining untested risk, and any external system that was replaced with a fake. Use `quality-assurance` when the task is to verify the whole change rather than create tests.
