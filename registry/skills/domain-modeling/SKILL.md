---
name: domain-modeling
description: "Define domain language, invariants, entities, value concepts, boundaries, and lifecycle rules before persistence or transport details dominate the design. Use when business meaning is ambiguous, spread across modules, or being recorded in durable context or architecture decisions."
disable-model-invocation: true
---

# Domain Modeling

Build a shared language that explains the business behavior without mirroring database or API shapes by default.

## Workflow

1. Collect terms from requirements, existing code, interfaces, and operational language; mark conflicting meanings.
2. Define actors, concepts, identities, value semantics, states, transitions, invariants, and failure rules.
3. Group concepts by ownership and change cadence. Draw a boundary only where language, policy, lifecycle, or authority meaningfully differs.
4. Map external inputs and persistence models into the domain at explicit boundaries.
5. Test the model against realistic scenarios, invalid transitions, concurrency, and historical data.
6. Record unresolved terms and assumptions rather than embedding them invisibly in code.

Avoid entities without behavior, universal base classes, and abstractions created only to imitate a methodology.
