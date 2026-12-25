---
name: api-documentation-generator
description: "Generate or synchronize OpenAPI and human-readable REST API documentation from verified implementation behavior. Use after endpoint or contract changes, or when an API reference is incomplete or stale."
disable-model-invocation: true
---

# REST API Documentation

Keep executable OpenAPI and human-readable guidance aligned with the actual routes and schemas.

## Workflow

1. Identify the audience, deployed version, implementation source of truth, generated specification path, and existing documentation owner.
2. Inspect handlers, request and response models, authorization, status codes, error mapping, pagination, idempotency, and compatibility behavior.
3. Update code-owned OpenAPI metadata: operation identity, summary, parameters, bodies, responses, security, examples, and deprecation. Never document an unimplemented response as supported.
4. Update the maintained guide with purpose, authentication model, conventions, representative flows, safe placeholder examples, error behavior, and links to the generated reference.
5. Generate or load the specification through the repository's supported command and validate it. Check important examples and operations in the target documentation renderer when available.
6. Report verified behavior, unresolved mismatches, compatibility impact, and the exact generated artifact.

Use `research` for version-sensitive framework behavior, `api-patterns` for non-REST protocols or broader contract design, and `documentation` for structure and diagrams. Do not expose credentials or protected example data.
