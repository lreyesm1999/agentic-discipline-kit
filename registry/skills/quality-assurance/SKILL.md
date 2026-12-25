---
name: quality-assurance
description: "Verify release readiness through proportionate static, automated, integration, browser, accessibility, and manual checks."
disable-model-invocation: true
---

# Quality Assurance

Build a verification strategy from change risk and user impact. Do not equate a green unit test with complete validation or hide failures by weakening checks.

## Workflow

1. Review acceptance criteria, changed files, affected contracts, data flows, permissions, platforms, and known risks.
2. Inspect repository-required commands and existing CI rather than inventing alternate validation.
3. Select checks: static, focused tests, broader tests, integration, migration, browser, accessibility, security, performance, and manual acceptance.
4. Run the fastest high-signal checks first, fix or classify failures, then expand coverage according to blast radius.
5. Exercise success plus relevant loading, empty, invalid, denied, offline, timeout, retry, concurrent, and recovery states.
6. Record exact commands, environments, outcomes, skips, and residual risk.

## Evidence rules

- Use fresh results from the current code and configuration.
- Distinguish passing, failing, skipped, unavailable, and not applicable checks.
- Treat warnings as findings to classify, not automatically as success or failure.
- Reproduce CI-only failures with equivalent versions and commands before changing behavior.
- Do not claim production behavior from mocks alone when a real boundary is central to the change.
- Keep screenshots, logs, traces, and reports free of secrets and protected user data.

## Release decision

Recommend ready only when acceptance criteria are demonstrated and unresolved risk is within the user's stated tolerance. Mark blocked when a required check cannot run or a critical failure remains. Mark conditional when the remaining step is an explicit external check such as deployment or production migration.

## Handoff

Summarize coverage by risk, not by command count. Route missing automated coverage to `testing`, unexplained failures to `systematic-debugging`, and the final truthfulness gate to `completion-verification`.
