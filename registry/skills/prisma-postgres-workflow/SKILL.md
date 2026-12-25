---
name: prisma-postgres-workflow
description: "Operate Prisma Client Python with PostgreSQL through reviewed schema changes, generated-client synchronization, repository mapping, and safe migration evidence. Use only for Python services using Prisma."
disable-model-invocation: true
---

# Prisma Python and PostgreSQL

Keep the Prisma schema, generated Python client, repository mappings, and deployed database compatible without treating a development shortcut as a production migration plan.

## Workflow

1. Confirm the pinned Prisma Python tooling, schema path, database ownership, approved environment, and repository commands without reading credential files.
2. Model the change with `prisma-data-modeling`. Review constraints, indexes, relation actions, nullability, defaults, existing rows, and compatibility with older application versions.
3. Generate the client with the repository's pinned command and update repositories, mappers, validation models, and tests in the same change.
4. Use the project's migration mechanism for shared or production databases. Treat `db push` as a local-development operation only when repository policy explicitly permits it and the target is confirmed disposable.
5. Apply PostgreSQL or TimescaleDB extensions through reviewed migration artifacts with ownership and rollback, not undocumented follow-up commands.
6. Verify generation drift, focused unit tests, database integration behavior, migration on representative data, and rollback or forward-repair strategy.

Do not print connection strings, infer an environment from a URL, apply destructive schema changes without explicit authorization, or let generated ORM types become the public API contract.
