---
name: prisma-ddd-expert
description: "Apply domain boundaries over Prisma in TypeScript while keeping entities, invariants, use cases, and repository contracts independent of the ORM. Use when a Prisma-backed feature needs domain-first modeling rather than direct CRUD."
disable-model-invocation: true
---

# Prisma Domain Boundaries

Keep business behavior independent of Prisma while using `prisma-data-modeling` for schema and migration mechanics.

## Workflow

1. Define domain language, identities, value semantics, invariants, transitions, and failure behavior before editing persistence.
2. Inspect the repository's existing domain, application, and infrastructure boundaries. Preserve them unless their concrete cost justifies a reviewed change.
3. Keep domain types free of Prisma, framework, transport, and generated-client imports. Use explicit mapping at the repository adapter.
4. Define repository contracts around use-case needs, not a generic mirror of every model operation.
5. Evolve the Prisma schema and migration additively where possible. Review uniqueness, foreign keys, indexes, nullability, defaults, historical data, and rollback before applying changes.
6. Test invariants without a database, repository adapters against the real database boundary, and migrations against representative data.

Use branded or value-object IDs only when they prevent a demonstrated category error. Do not introduce a dependency-injection framework or layered directory tree solely to imitate DDD terminology.
