# Architecture

Agentic Discipline Kit separates **reasoning roles** from **measurement roles**.

## Control plane

The control plane is composed of:

- `AGENTS.md`
- `MASTER_PROMPT.md`
- `skills/`
- `policies/`

These files define authority, workflow states, role boundaries, and stop conditions.

## Evidence plane

The evidence plane contains deterministic outputs:

- test reports
- coverage metrics
- CRAP metrics
- mutation reports
- architecture violations
- security findings
- integrity findings
- evidence hashes

An LLM can summarize this evidence, but it must not manufacture it.

## Contract plane

Protected contracts live under:

```text
specs/
acceptance/
architecture/
policies/
```

Production-code agents are intentionally lower-authority than these contracts.

## Traceability plane

The requirement graph creates typed edges between:

```text
Requirement
→ Specification
→ Acceptance
→ Task
→ Test
→ Code
→ Evidence
```

This helps detect dropped requirements and orphaned implementation.

## Review isolation

For high-risk changes, the reviewer should reconstruct intent from the protected contracts before
reading the implementation diff. The implementer's explanatory summary should not be treated as
review evidence.

## Assurance plane

The `agentic` control plane adds a layer above verification that asks a different question
from "did the gates pass?":

```text
Change
→ Proof obligations      the claims this change must keep true
→ Evidence routes        the cheapest sufficient proof for each claim
→ Current evidence       real executions, bound to what each claim depends on
→ Assurance state        VERIFIED / FAILED / UNKNOWN / STALE / CONFLICTED / WAIVED
→ Decision               CONTINUE / REPAIR / EXPAND / BLOCK / ESCALATE / HUMAN / COMPLETE
```

A task completes only when no mandatory obligation is open, with one exception: work of LOW or
STANDARD risk that comes from a request completes with a claim that nothing in the project can
prove, and the claim stays on the task as `pending_proof`. The obligation set may grow
when the real diff reaches further than the contract declared; it never shrinks without an
audited waiver. See [Agentic Discipline 2.1](v2.1/README.md) and its
[architecture](v2.1/ARCHITECTURE.md).
