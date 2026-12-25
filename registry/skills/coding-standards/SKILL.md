---
name: coding-standards
description: "Apply maintainable naming, structure, typing, dependency, and error-handling conventions while implementing, refactoring, or reviewing code."
disable-model-invocation: true
---

# Coding Standards

Treat the host repository as the primary style authority. Improve code without inventing a parallel architecture or expanding the requested scope.

## Workflow

1. Read the repository instructions, formatter, linter, compiler settings, nearby code, and relevant tests.
2. Identify the responsibility and public contract of each changed module before editing it.
3. Prefer the smallest cohesive change that follows established naming, error, dependency, and testing patterns.
4. Make invalid states difficult to represent with types, validation, constraints, or narrow interfaces.
5. Run the repository's formatter and focused static and behavioral checks.

## Design rules

- Use meaningful domain names; avoid vague containers such as `utils`, `helpers`, `manager`, or `data` when a precise responsibility exists.
- Keep functions focused on one level of abstraction and use early returns to make exceptional paths visible.
- Pass dependencies explicitly when hidden global state would make behavior hard to test or reason about.
- Prefer a maintained standard or library capability when it is proportionate; write custom code for core domain behavior or when no credible fit exists.
- Preserve the distinction between expected domain failures and unexpected operational failures.
- Remove duplication only after the shared concept is stable. Do not create an abstraction for coincidental similarity.
- Add comments for constraints and non-obvious reasons, not for syntax that the code already expresses.
- Keep public contracts typed or documented and avoid weakening types to bypass a compiler or test failure.

## Refactoring gate

Refactor inside the requested change only when it reduces the risk of that change, enables the required behavior, or removes duplication introduced by it. Record larger cleanup as follow-up work instead of mixing it into the patch.

## Review checklist

Confirm responsibility, naming, dependency direction, failure handling, input validation, testability, concurrency implications, and consistency with nearby modules. Report any deliberate deviation from repository conventions and why it is safer.

Keep the project's directory layout, import aliases and stack-specific idioms in `.skillmesh/project-context.md`.
