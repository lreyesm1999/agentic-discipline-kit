---
name: api-design
description: "Design or review API contracts and integration boundaries. Use for HTTP, REST, RPC, GraphQL, webhooks, events, schemas, errors, compatibility, or authorization."
disable-model-invocation: true
---

# API Contract Design

Design from consumer behavior and domain invariants before choosing handler or transport details. Preserve compatibility unless a breaking change and migration are explicitly authorized.

## Workflow

1. Identify consumers, use cases, trust level, latency needs, retry behavior, and ownership.
2. Inspect existing naming, versioning, authentication, envelope, pagination, error, and observability conventions.
3. Define operations, inputs, outputs, state transitions, side effects, and consistency expectations.
4. Specify validation, authentication, object-level authorization, tenant scope, rate or size limits, and sensitive-field handling.
5. Define stable machine-readable errors and transport status without leaking internal details.
6. Address pagination, filtering, sorting, idempotency, concurrency control, retries, timeouts, and webhook verification where relevant.
7. Add contract examples and tests before or alongside implementation.

## Contract rules

- Use domain terms consistently and avoid exposing persistence entities as accidental public contracts.
- Read the real domain definition before assuming a polymorphic shape; validate its discriminator before accessing variant data.
- Distinguish omitted, null, empty, and default values intentionally.
- Make timestamps, time zones, currency, precision, identifiers, and enum evolution explicit.
- Return only fields the caller is authorized to see through an explicit response type; do not spread persistence records or rely on clients to discard protected data.
- Use cursors when ordering can change during pagination; document stability and limit bounds.
- Require an idempotency strategy for retryable state-changing operations.
- Version through compatible extension first; use a migration window for unavoidable breaking changes.

## Required output

Provide operation definitions, representative request/response/error examples, authorization matrix, compatibility notes, side effects, retry/idempotency behavior, and a test matrix.

## Verification

Test success, malformed input, missing identity, insufficient permission, cross-tenant access, not-found behavior, conflicts, limits, retries, and compatibility with existing consumers. Confirm generated or published documentation matches runtime behavior.
