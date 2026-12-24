# Portable v2 characterization vectors (ADK3-003)

Language-neutral input → expected-verdict pairs that pin how the v2 runtime
(`agentic_discipline`) behaves. `tests/test_portable_vectors.py` replays every file
against the Python implementation; a v3 port (ADK3-210) replays the same files with
its own interpreters to show that nothing regressed.

Every file is JSON with:

| key | meaning |
| --- | --- |
| `format` | `adk-vectors/1` |
| `suite` | stable suite name, used in test ids |
| `kind` | which interpreter runs the cases |
| `source` | the v2 code the verdicts were taken from |
| `description` | what the cases mean and how to run them |
| `cases` | list of `{id, input, expected}`; ids are unique within a file |

Refusals are written as `{"error": "<ControlError code>"}`; message wording is not
part of the contract, except for ledger errors, whose messages are the verdict.

| file | kind | covers |
| --- | --- | --- |
| `authority/documented_order.json` | `documented_order` | the 8-level authority order and the workflow chain stated in `AGENTS.md` (documented, not enforced in v2 code) |
| `authority/claim_disposition.json` | `claim_sequence` | authority ranks and how conflicting claims become CANONICAL, CANDIDATE, CONFLICTING, REJECTED or SUPERSEDED; readiness blocked by conflicts |
| `authority/path_policy.json` | `path_policy` | default protected paths, path normalisation and refusal, changes to protected paths |
| `freshness/evidence_binding.json` | `evidence_binding` | evidence freshness (binding equality and artefact hash) and whether completion accepts stale, tampered or forged proof |
| `freshness/ledger.json` | `ledger` | hash-chained evidence ledger verification |
| `workflow/task_transitions.json` | `task_transitions` | the task state table, owner dispositions and re-admission to READY |

Characterization records what v2 does, not what it should do. A case such as
`evidence-row-forged-to-pass` (the 2.0 proof predicate accepts an edited evidence
row; full completion refuses it) is a recorded fact for the port to decide on, not
an endorsement.
