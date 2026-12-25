---
name: frontend
description: "Implement or revise accessible, responsive browser UI. Use for components, forms, navigation, client state, data flow, or other visible web behavior."
disable-model-invocation: true
---

# Frontend Engineering

Build the requested behavior inside the consumer project's component, styling, state, routing, and testing conventions. Optimize for clear interaction and resilient states, not for a single ideal screenshot.

## Workflow

1. Identify the user goal, supported devices, permissions, data sources, and acceptance states.
2. Inspect neighboring components, tokens, primitives, routes, analytics, localization, and tests before creating new patterns.
3. Define the state matrix: initial, loading, partial, empty, success, validation error, permission error, network error, and retry or recovery.
4. Choose semantic HTML and existing components first; add client state only for behavior that cannot remain derived or server-owned.
5. Implement keyboard, focus, label, announcement, pointer, and responsive behavior with the primary flow.
6. Test observable behavior and integration contracts rather than internal component details.

## Interaction rules

- Keep primary actions identifiable and prevent duplicate submission while preserving useful feedback.
- Associate errors with fields, summarize them when needed, and move focus deliberately after failed submission or route changes.
- Preserve user input across recoverable failures unless security or business rules require clearing it.
- Avoid using color, hover, icons, or animation as the only carrier of meaning.
- Respect reduced motion, zoom, text expansion, localization, and narrow viewports.
- Do not expose secrets or protected server data in browser bundles, HTML, logs, or analytics.

## Data boundaries

Represent server state, URL state, form state, and ephemeral UI state separately. Cancel or ignore stale asynchronous responses, define optimistic rollback, and render only actions the current authorization context permits while still enforcing authorization on the server.

## Verification

Run formatter, lint, types, focused component or integration tests, and the relevant browser flow. Manually verify keyboard order, focus, labels, loading, empty, error, disabled, small-screen, and reduced-motion states when automation does not prove them.
