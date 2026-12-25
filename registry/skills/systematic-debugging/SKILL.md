---
name: systematic-debugging
description: "Find the root cause of reproducible bugs, failing builds or tests, performance anomalies, and unexpected behavior before changing code."
disable-model-invocation: true
---

# Systematic Debugging

Treat every error, trace, log, diff, and user report as evidence rather than diagnosis. Change code only after a hypothesis explains the observed behavior and survives a focused attempt to disprove it.

**The rule: no fix is proposed before the root cause is investigated.** A quick patch hides the underlying problem and costs more than it saves.

1. Capture the complete symptom, expected behavior, environment, timing, input, identity, data state, and recent relevant changes.
2. Reproduce with the smallest reliable command or interaction. Record whether the failure is deterministic, intermittent, or environment-specific.
3. Trace the actual path through callers, state transitions, boundaries, configuration, and side effects. Compare a working and failing case when possible.
4. Identify the earliest point where actual state diverges from expected state.
5. State one falsifiable root-cause hypothesis and run the smallest experiment that can disprove it.
6. Repeat with independent hypotheses until evidence identifies the cause.
7. Add a regression test, apply one focused fix, and verify the original symptom plus relevant broader checks.

## Evidence discipline

- Change one variable per experiment and preserve useful logs, seeds, timestamps, and versions.
- Prefer inspecting values at boundaries over adding broad logging everywhere.
- Check environmental differences such as time zone, locale, dependency version, feature flag, cache, database schema, permissions, and concurrency.
- Do not confuse correlation with cause or stop at the first suspicious line in a stack trace.
- Remove temporary diagnostics or ensure permanent telemetry is safe and actionable.

## Intermittent failures

Measure frequency and capture the failing seed or schedule. Replace fixed sleeps with condition-based synchronization, control clocks and randomness, and inspect shared mutable state. Do not mask flakiness by raising retries without understanding the failure.

## Stop conditions

After several evidence-based hypotheses fail, summarize what was reproduced and ruled out, identify the smallest missing artifact or access, and request it. Do not stack speculative patches.

## Completion

Report root cause, causal evidence, focused fix, regression protection, commands run, and remaining uncertainty. A symptom disappearing once is not sufficient evidence of completion.
## Phase 1 — Root cause

1. Read the complete failure: full stack trace, HTTP status, the exact error text. Warnings often name the fix.
2. Reproduce it with the smallest reliable steps. Not reproducible is itself the finding — gather more data, do not guess.
3. Review what changed recently: `git diff`, recent commits, dependency bumps, environment or config.
4. Trace the data flow backwards through the call tree to where the wrong value is produced or mutated.

## Phase 2 — Pattern analysis

Compare the broken path against working code in the same codebase — another route, another caller, the sibling component that behaves. Note every difference, however small. The reference implementation usually names the defect faster than reading the broken one.

## Phase 3 — Hypothesis

1. State one falsifiable hypothesis in a sentence: the cause is X, because Y.
2. Make the smallest change that validates it, moving one variable. Never mix a refactor into a diagnostic change.
3. Disproved? Form a new hypothesis. Do not stack patches on top of failed attempts.

## Phase 4 — Fix

1. Fix the confirmed root cause only. No drive-by cleanup in the same change.
2. Where a test harness exists, capture the defect as a failing test first.
3. Verify the original symptom is gone, then the regression test, then the project's build and broader checks.

**Circuit breaker: after three failed hypotheses, stop.** Three misses is a signal the problem is structural, not local. Report what was ruled out and discuss the design rather than continuing to patch.

## Red flags

Each of these means stop and return to Phase 1:

- "A quick fix for now, I'll investigate later."
- "Let me just try changing X and see."
- Proposing code before reading the actual error output.
- Offering several candidate fixes in one batch.
- "It's urgent, the process is overhead here." It is not — this is what prevents the thrashing.
