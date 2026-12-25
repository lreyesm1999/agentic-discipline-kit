---
name: nextjs-app-router
description: "Implement or review Next.js App Router routes, layouts, components, handlers, actions, caching, metadata, and server-client boundaries."
disable-model-invocation: true
---

# Next.js App Router

Use the installed Next.js version and the repository's existing conventions as the authority. Verify framework behavior from local types or official documentation when version-sensitive.

## Workflow

1. Inspect the route segment, parent layouts, middleware or proxy, runtime, data layer, and neighboring loading, error, and not-found boundaries.
2. Classify the route by rendering needs, personalization, freshness, mutation, authorization, and runtime constraints.
3. Keep components server-side by default. Add `use client` only at the narrowest boundary that needs browser state, effects, events, or APIs.
4. Fetch and authorize data near the server component, action, or handler that owns it; never send secrets or excessive protected data to the client.
5. Choose caching, revalidation, and invalidation deliberately for each data source and mutation.
6. Add metadata, navigation recovery, and route-level tests appropriate to the behavior.

## Server actions and route handlers

- Treat both as public server entry points: validate input, authenticate, authorize the target resource, and return stable errors.
- Keep domain orchestration outside transport wrappers when the project has an application layer.
- Protect state changes against replay or duplicate submission and invalidate only the affected cache scope.
- Do not assume a hidden field, disabled control, or server-rendered page provides authorization.

## Rendering and state

Place loading boundaries where streaming partial UI is useful, error boundaries where recovery is possible, and not-found behavior where absence is a valid domain result. Avoid duplicating the same fetch across metadata and page rendering without understanding request memoization and cache behavior.

Use [rendering-and-cache.md](references/rendering-and-cache.md) when deciding between static, dynamic, revalidated, personalized, or mutation-driven data.

For products with multiple application areas or URL-owned interaction state, read [topology-and-url-state.md](references/topology-and-url-state.md).

## Verification

Run lint, types, tests, and production build. Exercise direct navigation, client navigation, refresh, unauthorized access, loading, error, not-found, stale-cache, post-mutation, and browser-back behavior for affected routes.
