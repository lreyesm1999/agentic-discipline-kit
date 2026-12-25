---
name: headroom-runtime
description: "Reduce oversized tool outputs with an optional Headroom runtime. Use when JSON, logs, search results, or tables consume substantial context and important details must remain recoverable."
disable-model-invocation: true
---

# Headroom runtime

Apply runtime compression only to bulky, structured tool results. Headroom is an optional external capability; the skill remains useful as a routing policy when the executable is absent.

## Safe path

1. Confirm that the payload is a large tool result such as JSON, logs, search results, traces, or tables. Leave instructions, user messages, managed skill files, source code being edited, and security-critical evidence intact.
2. Check runtime availability with `headroom --version`. If it is missing, continue without compression and report the optional opportunity. Installation, proxy startup, or environment changes require explicit user authorization.
3. Redact secrets and private identifiers before any cache or compression boundary.
4. Prefer deterministic or cache-oriented compression first. Use lossy semantic compression only when the workflow exposes retrieval of omitted evidence.
5. Keep stable identifiers, error codes, timestamps, totals, schema keys, and source locations needed to reconstruct or verify the result.
6. On compression, cache, or retrieval failure, bypass the layer and return the original result. Optimization must not block the underlying task.
7. Compare the result against an uncompressed sample: size reduction, retained critical fields, retrieval accuracy, latency, and failure behavior.

Read [the integration policy](references/policy.md) before configuring a proxy, cache, learning workflow, or output shaper.

## Completion

Report what was compressed, the approximate reduction, what remains recoverable, and whether the runtime was bypassed. Never claim token savings from character counts as exact billing data.
