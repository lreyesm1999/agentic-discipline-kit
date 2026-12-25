---
name: to-tickets
description: "Turn a specification or approved plan into independently reviewable vertical-slice tickets with explicit dependencies, acceptance evidence, and rollback boundaries. Use when work must be distributed across agents or sessions."
disable-model-invocation: true
---

# To Tickets

Each ticket should deliver or prove one coherent behavior. Include purpose, scope, exclusions, requirement or acceptance links, affected boundaries, implementation notes only where necessary, verification, migration or rollback, and blocking edges.

Prefer tracer bullets that cross the necessary layers over horizontal tickets that leave behavior untestable. Keep research and decision tickets separate from implementation when they block the design. Avoid duplicate ownership, hidden shared prerequisites, circular dependencies, and tickets whose only result is "continue working." Publish tickets externally only when the destination and mutation are authorized.
