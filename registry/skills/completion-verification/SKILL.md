---
name: completion-verification
description: "Run the final evidence gate before declaring a task, fix, feature, migration, build, deployment, or review complete."
disable-model-invocation: true
---

# Completion Verification

Verify the current state, not the intended state or an earlier run. This skill is a final truthfulness gate; use `quality-assurance` first when new validation work still needs to be designed.

## Gate

1. Re-read the latest user request, acceptance criteria, and any follow-up changes.
2. Inspect the final diff and repository status for missing, accidental, generated, secret, or unrelated files.
3. Map every acceptance criterion to fresh evidence: test output, build, static check, rendered behavior, API response, migration result, deployment status, or direct inspection.
4. Re-run the smallest decisive checks after the final edit, then required broader checks proportionate to risk.
5. Confirm configuration, documentation, generated artifacts, lockfiles, and migrations agree with the implementation.
6. Identify external actions or environments that remain outside the available evidence.

## Claim language

- Say **complete** only when all requested work is done and required evidence passes.
- Say **implemented, pending X** when code is ready but deployment, approval, credentials, migration, or external verification remains.
- Say **partially complete** when a scoped portion works and clearly name the unfinished acceptance criteria.
- Say **blocked** only when the missing dependency prevents meaningful progress; provide the exact next action.
- Never turn warnings, skipped checks, stale CI, or unverified assumptions into a passing result.

## Regression and safety check

Verify that the fix addresses the original symptom, the regression test protects the failure mode, sensitive data is absent from the diff and logs, and destructive or external actions stayed within authorization.

## Final handoff

Lead with the user-visible outcome. List material files or components changed, exact validation results, known limitations, and only the safest relevant next step. Keep the report concise enough to audit.
