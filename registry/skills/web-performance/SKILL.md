---
name: web-performance
description: "Measure and improve web performance, loading, rendering, responsiveness, asset delivery, and Core Web Vitals with before-and-after evidence."
disable-model-invocation: true
---

# Web Performance

Optimize the largest user-visible bottleneck supported by reproducible measurements. Preserve correctness, accessibility, security, and maintainability while improving performance.

## Workflow

1. Define the target route, device and network profile, user population, interaction, and success threshold.
2. Capture a stable baseline using available field data first and repeatable lab traces second.
3. Attribute cost to network, server response, rendering, JavaScript execution, layout, images, fonts, or third parties.
4. Form one falsifiable hypothesis, make one focused change, and re-measure under the same conditions.
5. Keep improvements that move the target metric without unacceptable regressions elsewhere.
6. Add a budget, test, monitoring signal, or documented check that detects recurrence.

## Optimization rules

- Reduce work before scheduling or caching it: remove unused code, requests, data, and rendering first.
- Prioritize critical content and interactions; defer non-critical work without creating late layout shifts or inaccessible controls.
- Serve correctly sized compressed images with dimensions and deliberate priority.
- Limit client JavaScript and hydration to interactive boundaries; split by user path rather than arbitrary file size.
- Cache only data with defined freshness, invalidation, privacy, and variation rules.
- Treat third-party scripts as product dependencies with measurable cost, ownership, and failure behavior.
- Avoid benchmark-only changes that make the tested path faster while shifting cost to real users.

## Evidence

Select LCP, INP, CLS, TTFB, resource, and JavaScript diagnostics. Record environment, sample count, baseline, result, variance, and trade-offs.

## Verification

Re-run the same measurement, relevant functional tests, accessibility checks, and production build. Check cold and warm navigation, representative data, cache misses, slow devices, and error paths. Report field impact as unconfirmed until real-user telemetry supports it.

Lab numbers are not field numbers. A local audit indicates direction; real user metrics decide.

Keep performance budgets, third-party decisions and device targets in `.skillmesh/project-context.md`.
