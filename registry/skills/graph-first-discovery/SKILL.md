---
name: graph-first-discovery
description: "Navigate unfamiliar code with an available knowledge graph before text search. Use when locating symbols, tracing callers or callees, mapping architecture, or reducing broad repository scans."
disable-model-invocation: true
---

# Graph-first discovery

Use the codebase graph as a compact index. Retrieve the smallest connected slice that can answer the question, then verify decisive details in source.

## Workflow

1. Check whether a code graph is available and sufficiently current for the repository state. Treat missing or stale coverage as a fallback signal, not a blocker.
2. For broad architecture questions, request the architecture summary once. For a named concept, start with symbol search.
3. Trace inbound paths to find callers and ownership; trace outbound paths to find dependencies and effects.
4. Fetch snippets only for the symbols that affect the answer or change. Keep the symbol name and file location with every conclusion.
5. Use text search for string literals, error messages, configuration, generated files, documentation, or anything the graph did not index.
6. Confirm the final path in source before editing. If graph results and source disagree, source wins and the graph is stale.

## Query discipline

- Begin with one precise symbol or concept and widen only after an empty result.
- Prefer call paths over unrelated snippets when explaining behavior.
- Avoid requesting the whole graph when a symbol neighborhood is enough.
- Stop discovery once the responsible component, its callers, and its relevant dependencies are established.

When the provider exposes operations such as `search_graph`, `trace_path`, `get_code_snippet`, or `get_architecture`, use them in that order according to the question. Provider names may differ; follow the capability, not the label.

## Fallback report

State briefly when graph coverage was unavailable or stale and which narrower fallback located the evidence. Do not present graph absence as a product failure.
