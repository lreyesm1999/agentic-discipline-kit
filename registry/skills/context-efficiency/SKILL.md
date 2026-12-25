---
name: context-efficiency
description: "Coordinate token-efficient agent work across skill discovery, graph retrieval, runtime compression, and handoffs. Use when context size, tool-output volume, or repeated instructions are slowing work."
disable-model-invocation: true
---

# Context efficiency

Optimize the layer causing waste while preserving authority and evidence. Measure before adding machinery.

## Route the pressure

- **Always-loaded skill metadata or instructions:** run `skillmesh context audit`; shorten discovery descriptions, remove duplication, and move branch-specific reference behind explicit pointers using the writing-for-agents guidance.
- **Broad codebase exploration:** use graph-first discovery to retrieve a symbol neighborhood and verify the decisive source rather than scanning the repository.
- **Large JSON, logs, search results, or tables:** apply the Headroom runtime policy when the external runtime is available; otherwise narrow the producing query or summarize deterministically.
- **Long conversation history:** create a handoff that preserves goal, decisions, evidence, current state, and next actions.
- **Verbose final responses:** use `engineering-simplicity` only when the project or user opts into that response style.

## Invariants

Preserve system and user instructions, active managed skills, code being changed, exact error evidence, security findings, and irreversible-operation details. Keep references retrievable whenever semantic compression omits them. Fail open when an optimization layer is unavailable.

## Verification

Record the relevant baseline and result: discovery characters, entrypoint characters, payload size, retrieved evidence, or handoff size. Character-to-token estimates are directional and must be labeled approximate. The work is complete when the target layer is smaller, critical information remains verifiable, and failure falls back to the unoptimized path.
