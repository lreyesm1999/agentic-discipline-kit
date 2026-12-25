# Rendering and cache decisions

Classify each data source by user scope, freshness, mutation frequency, latency, and whether it can be shared safely. Prefer static or revalidated rendering for public data with a known freshness window; use request-time rendering for personalized, authorization-sensitive, or immediately consistent results.

Document the cache owner, key scope, lifetime, invalidation event, and stale behavior. A mutation should invalidate the narrowest affected data rather than a broad route tree. Never cache authorization decisions or user-specific data in a shared scope.

Verify the behavior using the installed Next.js version because cache defaults and APIs can change. Exercise first load, cached load, expiry or revalidation, mutation, invalidation, authorization changes, and failure recovery. Treat an unexplained fresh result during development as insufficient proof of production cache behavior.
