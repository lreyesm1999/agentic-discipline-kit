---
name: writing-for-agents
description: "Write or revise agent instructions, skills, policies, and handoff documents so scope, authority, triggers, resources, and verification are precise without wasting context. Use for AGENTS.md, SKILL.md, or comparable agent-facing material."
disable-model-invocation: true
---

# Writing for Agents

Write instructions that change decisions, not tutorials for capabilities the agent already has.

1. Define the intended task, activation boundary, authority, and observable outcome.
2. Preserve non-obvious invariants, safety limits, repository conventions, and stopping conditions.
3. Put compact discovery metadata first, shared workflow in the entrypoint, and conditional detail in linked references.
4. Keep project-specific facts in project context or overrides rather than global skills.
5. Remove duplicated rules, generic advice, speculative edge cases, and examples that do not clarify a real ambiguity.
6. Validate referenced paths, commands, frontmatter, metadata, and any deterministic helper scripts.

Use absolute language only where deviation creates a concrete risk. Instructions do not expand the user's authorization.
