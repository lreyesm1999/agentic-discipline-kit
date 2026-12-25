---
name: backend
description: "Implement or revise backend behavior. Use for services, application use cases, persistence, jobs, integrations, observability, or server-side state."
disable-model-invocation: true
---

# Backend Engineering

Implement behavior around explicit domain and application boundaries. Follow the repository's architecture and keep transport, policy, orchestration, and persistence responsibilities visible.

## Workflow

1. Trace the request or event from entry point through authorization, domain logic, persistence, side effects, and response.
2. State the invariant being protected and the transaction or consistency boundary that protects it.
3. Validate untrusted input at entry, authorize the specific resource and action, then pass typed data inward.
4. Implement the smallest use-case change and isolate vendor, framework, and persistence details behind existing boundaries.
5. Handle expected domain failures distinctly from transient infrastructure and unexpected failures.
6. Add observability at actionable boundaries and tests at the lowest level that proves the behavior.

## Data and concurrency

- Use database constraints for invariants the database can enforce.
- Keep multi-step atomic state changes in one transaction when supported.
- Define behavior for duplicate requests, retries, stale writes, and concurrent updates.
- Avoid holding transactions open across slow external calls; use an outbox, durable job, or compensating action when atomicity crosses systems.
- Bound queries, batches, uploads, and fan-out work; prevent unbounded memory or database load.

## External effects

Set explicit timeouts and retry only safe transient failures with bounded backoff. Preserve idempotency for jobs, messages, payments, notifications, and webhooks. Record enough correlation context to diagnose failure without logging secrets or protected data.

## Error contract

Map domain failures to stable public errors at the transport boundary. Do not expose stack traces, SQL, vendor payloads, or internal identifiers. Preserve the original cause for internal diagnostics.

## Verification

Cover success, validation, authorization, not-found, conflict, dependency failure, retry, and concurrency-sensitive paths as applicable. Run focused unit tests, integration tests across persistence or transport boundaries, and the repository's static checks. Report any external dependency that remained simulated.
