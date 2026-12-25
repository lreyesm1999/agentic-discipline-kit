---
name: code-review
description: "Review a scoped change for correctness, security, regressions, maintainability, and verification evidence, or assess review feedback before applying it."
disable-model-invocation: true
---

# Code Review

Review the requested diff in the context of actual callers, contracts, tests, and repository rules. Prioritize actionable defects over summaries or stylistic preference.

## Workflow

1. Establish the change goal, base and head, scope, non-goals, checks already run, and any repository review instructions.
2. Inspect the diff, then read enough surrounding code and call paths to understand changed behavior.
3. Trace input validation, authorization, state transitions, persistence, concurrency, errors, cleanup, compatibility, and user-visible states affected by the patch.
4. Verify tests cover the risky behavior and would fail if the suspected defect occurred.
5. Reproduce or reason through each finding with a concrete input and consequence.
6. Report findings in descending severity with tight file and line references.

## Finding quality

Each finding must state the violated behavior or invariant, the conditions that trigger it, the impact, and a direction for repair. Distinguish blocking, important, and optional issues.

Do not report:

- Style preferences already handled by automated tooling.
- Hypothetical problems without a reachable path or violated requirement.
- Existing unrelated defects unless the patch materially worsens them.
- Missing abstractions whose only benefit is speculative future reuse.
- A test gap without explaining the regression it would fail to catch.

## Review feedback

Validate reviewer suggestions against the current code and requirements before implementing them. Clarify ambiguous feedback, explain technically unsafe suggestions, and address accepted items one at a time with focused verification.

## Outcome

If no actionable findings remain, say so and list residual validation gaps. Do not manufacture findings to fill a review. Separate code correctness from merge policy, approvals, CI status, and deployment readiness.
