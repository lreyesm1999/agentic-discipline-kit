---
name: documentation
description: "Create or update verified technical documentation for behavior, setup, configuration, operations, migration, recovery, or engineering handoff."
disable-model-invocation: true
---

# Technical Documentation

Document the system that exists after the change. Treat commands, paths, flags, defaults, and limitations as claims that require verification.

## Workflow

1. Identify the audience and the decision or task the document must support.
2. Locate the repository's source of truth and update it instead of creating a competing document.
3. Derive behavior from code, configuration, tests, or a running system. Mark anything not directly verified.
4. Put prerequisites before procedures and present steps in the order a new reader must execute them.
5. Include expected results, common failure symptoms, recovery, rollback, and known limitations when operationally relevant.
6. Test commands in the documented environment or explain why they could not be run.

## Content rules

- Prefer concrete examples with placeholders over abstract descriptions.
- Use exact option, environment-variable, route, and file names, but never expose secret values or private customer data.
- Distinguish required settings from optional tuning and document safe defaults.
- Keep examples minimal enough to maintain and complete enough to execute.
- Link to canonical specifications or repository files rather than duplicating large unstable sections.
- Remove stale instructions made false by the change.

## Handoff checklist

Confirm that a reader can identify prerequisites, perform the main task, recognize success, diagnose common failures, and return to a safe state. Report which examples or commands were actually verified.

For document hierarchy, tables, code blocks, diagrams, and visual consistency, read [references/visual-structure.md](references/visual-structure.md).
