---
name: security
description: "Review or implement safe handling of identity, permissions, secrets, untrusted input, files, and dependencies across trust boundaries."
disable-model-invocation: true
---

# Application Security

Model the concrete threat surface of the requested change. Do not reduce security review to checking for obvious secrets or generic best practices.

## Workflow

1. Identify protected assets, actors, entry points, trust boundaries, and the least privilege each actor needs.
2. Trace untrusted input from entry to validation, authorization, storage, logging, rendering, and outbound calls.
3. Enforce authentication and object-level authorization on the server for every sensitive operation.
4. Review secret acquisition, storage, rotation, transmission, logging, and failure behavior.
5. Check injection, path traversal, unsafe deserialization, request forgery, data leakage, replay, race, and denial-of-service risks relevant to the flow.
6. Add focused negative tests for unauthorized, malformed, cross-tenant, expired, replayed, and oversized input where applicable.

## Safety rules

- Never print, commit, return, or place real credentials in fixtures. Refer to environment-variable names without revealing values.
- Validate paths after resolving them and keep file operations inside the authorized root.
- Parameterize database operations and encode output for its destination context.
- Use established cryptographic libraries and secure platform primitives; do not design custom cryptography.
- Redact sensitive fields from logs and errors while preserving correlation data for diagnosis.
- Pin or lock dependencies according to repository policy and investigate reachable high-severity findings before forcing upgrades.
- Fail closed when identity, policy, tenant scope, signature, or security configuration cannot be verified.

## Escalation conditions

Stop before destructive operations, permission expansion, credential rotation, production access, or disabling a protection unless the user explicitly authorizes the exact action. For a suspected live compromise, preserve evidence and report the containment decision required.

## Verification

Report the reviewed boundaries, tests run, unresolved exposure, and any external control that could not be verified.
