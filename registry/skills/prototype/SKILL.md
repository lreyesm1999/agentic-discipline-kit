---
name: prototype
description: "Build a deliberately bounded experiment to answer a specific technical, interaction, or state-model question. Use when evidence from a disposable slice is more valuable than debating a full production design."
disable-model-invocation: true
---

# Prototype

Treat the prototype as an experiment with a question, boundary, and stopping condition.

1. State the uncertainty and the observable result that would answer it.
2. Choose the smallest realistic surface needed for valid evidence; fake unrelated dependencies explicitly.
3. Keep production credentials, irreversible operations, and live customer data out of the experiment.
4. Instrument the relevant behavior and record results, including negative or inconclusive outcomes.
5. Stop when the question is answered. Separate reusable findings from disposable code.
6. Before production adoption, identify missing security, reliability, accessibility, migration, performance, and operational work.

A successful prototype proves only its stated question. It is not production-ready evidence by default.
