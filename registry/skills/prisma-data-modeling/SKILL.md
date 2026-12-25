---
name: prisma-data-modeling
description: "Design Prisma schemas, relations, constraints, indexes, migrations, and transactions. Use for persisted-data changes and integrity or query issues."
disable-model-invocation: true
---

# Prisma Data Modeling

Model domain invariants first, then express the parts enforceable by the target database and Prisma version. Inspect generated migrations before applying them.

## Workflow

1. Identify data ownership, lifecycle, cardinality, optionality, uniqueness, tenant scope, retention, and deletion behavior.
2. Inspect the existing schema, migrations, generated client usage, raw queries, seeds, and production deployment process.
3. Design fields, relations, constraints, indexes, defaults, and referential actions around real query and mutation patterns.
4. Generate a migration, read the SQL, and classify locks, rewrites, scans, destructive changes, and compatibility risks.
5. Use an expand-backfill-switch-contract sequence when old and new application versions may overlap or existing rows need transformation.
6. Update queries, transactions, tests, seeds, fixtures, and operational documentation.

## Modeling rules

- Enforce stable invariants with database uniqueness, foreign keys, checks, or application validation appropriate to the database.
- Represent money, measurements, timestamps, time zones, enums, and identifiers without silent precision or compatibility loss.
- Index actual filter, join, sort, and uniqueness paths; avoid speculative indexes that increase write cost.
- Choose referential actions intentionally. Do not cascade-delete valuable history by default.
- Include tenant or ownership fields in uniqueness and authorization-sensitive lookups where isolation requires them.
- Avoid nullable transition states unless the migration or domain genuinely needs them.

## Transactions and concurrency

Keep invariants that span writes inside an appropriate transaction. Define behavior for retries, deadlocks, unique conflicts, stale updates, and external side effects. Do not hold a database transaction open across slow network calls.

## Verification

Validate and format the schema, inspect migration SQL, apply it to a representative database, test rollback or recovery strategy, and run integration tests for constraints, authorization scope, transactions, and key query plans. Never run a destructive production migration without explicit authorization and backup or recovery evidence.
