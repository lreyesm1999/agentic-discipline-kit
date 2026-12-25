---
name: handoff
description: "Create a compact continuation record for another agent or session. Use when work must pause, context is near its limit, or responsibility moves while preserving decisions, repository state, evidence, and next actions."
disable-model-invocation: true
---

# Handoff

Capture only what the next worker needs to continue safely without repeating completed discovery.

Include:

- objective, scope, and acceptance boundary;
- confirmed facts and important assumptions;
- decisions with reasons and rejected alternatives that still matter;
- current branch, relevant files, completed changes, and preserved user changes;
- tests or commands run with observed results;
- blockers, risks, and permissions still required;
- the next executable steps in dependency order.

Link to durable artifacts instead of pasting long logs. Never include secrets, credentials, private keys, raw tokens, or unnecessary personal data. Distinguish completed work from proposed work and do not claim a check passed without evidence.
