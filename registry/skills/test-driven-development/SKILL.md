---
name: test-driven-development
description: "Implement behavior through a focused red-green-refactor loop using an existing automated test harness."
disable-model-invocation: true
---

# Test-Driven Development

Use TDD to discover and protect behavior, not as a ritual for configuration, generated code, prototypes, or changes without a viable automated harness.

## Prepare

1. Read the acceptance criterion and identify one externally observable behavior.
2. Locate the nearest existing test style and the smallest layer that proves the behavior.
3. Confirm the baseline suite passes or record pre-existing failures before adding a test.

## Red

1. Add one behavior-specific test with the minimum representative setup.
2. Run only that test and confirm it fails because the behavior is missing or wrong.
3. If it fails from setup, syntax, imports, or environment, repair the test until it demonstrates the intended gap.

## Green

1. Implement the smallest production change that satisfies the test without special-casing test data.
2. Run the focused test and nearby regression tests.
3. Keep the implementation direct; postpone cleanup and additional behavior until green.

## Refactor

1. Improve names, duplication, boundaries, or design only while all relevant tests remain green.
2. Re-run after each meaningful refactor.
3. Repeat the cycle for the next acceptance example or boundary.

## Test quality

Assert public results, persisted state, emitted events, or user-observable effects. Mock only hard boundaries, control nondeterminism, and ensure the regression test would fail if the defect returned.

## Stop conditions

Pause TDD when the required contract is undecided, the harness cannot represent the behavior without disproportionate work, or an integration spike is needed to learn the boundary. Report the constraint and switch to `testing` after the contract or harness is established.

## Completion

Show evidence of the red and green states when available, list focused and regression commands, and use `completion-verification` before claiming the overall change is complete.
**No production code without a test that already failed.** A test you never watched fail proves nothing: it may be passing for a reason unrelated to the behavior you meant to capture.

## Red, green, refactor

1. **Red.** Write one focused test with a behavior-specific name. Run it and read the failure. Confirm it fails because the behavior is missing — not from a bad import, a typo, or a build that never ran.
2. **Green.** Write the minimum production code that makes it pass. Nothing the test does not demand; extra capability belongs to the next test.
3. Run the focused test and the relevant regression suite.
4. **Refactor.** Only from green: simplify, rename, extract duplication. Never add behavior or a new branch during a refactor. Re-run after each small step.

Wrote the implementation first and are now backfilling the test? Delete it and start from red. A test written against code that already exists asks "what does this do", which is the question the code already answered.

Prefer tests of real observable behavior. Mock only boundaries that cannot be exercised reliably.

## Rationalizations

- *"Too small to test."* Simple code breaks too, and the test costs less than the debugging it prevents.
- *"I'll build it and QA it manually."* Manual passes suffer post-build blindness, leave no artifact in CI, and are not repeatable against the next regression.
- *"I'll write the same tests afterwards."* A test written after the fact encodes the implementation you happened to produce. Writing it first forces the interface question — how should this be used — while it is still cheap to answer.

## Red flags

- Production code with no failing test behind it.
- Elaborate mocks built to reach green without understanding the real dependency.
- Checking behavior by eye in a terminal instead of through the harness.

Any of these means stop, remove the untested work, and start from red.
