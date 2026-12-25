---
name: planning
description: "Create an executable implementation plan with ordered slices, dependencies, risks, validation, migration, and rollback."
disable-model-invocation: true
---

# Implementation Planning

Produce a plan another engineer or agent can execute without rediscovering the essential context. Plan only to the level justified by the task's risk and uncertainty.
Create an executable plan before non-trivial implementation. Break work into small verifiable steps, identify dependencies and risks, and define the test that proves every user-visible outcome.

Write the plan to a file the work can be executed against — `docs/plans/YYYY-MM-DD-<feature>.md` is a good default when the project has no convention of its own. A plan that lives only in a chat message cannot be resumed by the next session.

## Workflow

1. Restate the goal, user-visible acceptance criteria, constraints, and explicit non-goals.
2. Inspect the relevant code, tests, configuration, data model, deployment path, and repository instructions.
3. Describe current behavior and identify affected contracts, owners, dependencies, and trust boundaries.
4. Resolve discoverable questions through inspection. Record remaining assumptions and decisions that genuinely require the user.
5. Divide work into small ordered slices; give each slice an observable result and a validation command or manual check.
6. Include data migration, compatibility, rollout, telemetry, rollback, and documentation steps when applicable.

## Step quality

Write each step with the intended behavior, likely files or components, implementation boundary, and proof of completion. Avoid vague steps such as "update backend" or "add tests" without naming the behavior to change and the evidence to collect.

## Risk handling

- Put high-uncertainty or contract-defining work before dependent implementation.
- Separate required work from optional cleanup.
- Identify irreversible operations and provide a recovery or backup strategy.
- Call out external credentials, infrastructure, policy, or product decisions without assuming authority.
- Prefer a pilot or compatibility layer when a direct migration would create unnecessary blast radius.

## Completion gate

Check that every acceptance criterion is covered, every step has validation, dependencies are ordered, and failure or rollback paths are explicit. Hand implementation to `feature-delivery`; use `architecture` first when the unresolved question is structural rather than procedural.
1. Goal and non-goals.
2. Current behavior and affected boundaries.
3. Ordered implementation steps with validation after each slice.
4. Rollback and migration notes.
5. Final acceptance checks.

## Task granularity

Each step is one atomic action, not a work package. A step names the exact files it creates or modifies, relative to the repo root, and the command that proves it landed.

```markdown
### Task 1: <name>

Files: create `<path>`, modify `<path>`
1. Write the failing test
2. Run it, expect failure
3. Minimum implementation
4. Run it, expect pass
```

The test-first shape applies where a harness exists; for purely visual work substitute the check that actually proves it (a screenshot, a manual pass).

## Rules

- Name exact paths. "Update the auth module" is not a step; "add `email` to the Zod schema in `lib/validation.ts`" is.
- No vague verbs. "Validate the data" hides the decision — say which rule, in which file.
- Include the real code where it is short, detailed pseudo-code where it is long.
- End with the project's own verification command, not a generic "run tests".

Keep the project's route map, directory layout and business decisions in `.skillmesh/project-context.md`, not in the plan template.
