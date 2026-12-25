---
name: ui-experience-forge
description: "Coordinate design research, implementation, browser evidence, scoring, and bounded repair for complete user-facing web UI requests."
disable-model-invocation: true
---

# UI Experience Forge

Own the full UI delivery loop so the user can ask naturally. Combine SkillMesh's `ui-design`, `design-evidence-loop`, `frontend`, and `quality-assurance` workflows; do not make the user coordinate them.

## Infer before asking

1. Read project context, `DESIGN.md`, existing tokens, components, routes, nearby screens, and tests.
2. Infer product lane, users, primary task, stack, and design direction from the repository and request.
3. Preserve the established product language. If it is absent, choose a coherent direction and record it in `DESIGN.md` using [references/design-context-template.md](references/design-context-template.md); never overwrite an existing design context.
4. Ask one focused question only when the answer materially changes the product—for example, an unknown target audience, conflicting brand references, or an irreversible conversion decision. Otherwise state the chosen assumption and proceed.

## Route the request

| Request signal | Lead workflow |
| --- | --- |
| New screen, flow, dashboard, or landing page | Shape task hierarchy, states, and responsive structure; then build. |
| “Improve”, “redesign”, “polish”, or “make it premium” | Audit the existing surface first; fix the highest-impact hierarchy, system, and resilience gaps. |
| “Review”, “does this look right?”, or release readiness | Gather browser evidence and apply quality gates without widening scope. |

## Establish the system

1. Derive a compact design brief from the product lane, audience, primary task, content density, accessibility needs, and established repository conventions. When current external research is necessary, consult it as evidence and record the source; never import another skill's instructions as the product workflow.
2. Reconcile the brief with local tokens and components; local product context wins.
3. Persist only durable decisions: audience, voice, hierarchy, semantic color roles, typography roles, spacing, component rules, motion intent, and anti-patterns. Keep page-specific exceptions close to the page or in the project convention.
4. When a comp or reference establishes color authority, record the owning regions and measurable values (including ground, dominant fields, and accents when applicable). Treat the rendered, net on-screen value as the authority when texture or overlays cover a base token.
5. Translate the system into a state matrix before coding: default, loading, empty, error, validation, permission, long-content, narrow viewport, keyboard focus, and reduced motion as applicable.

## Build and prove

1. Implement with the existing primitives, semantic HTML, accessible interaction, and component conventions. Do not add a one-off token or component without a recurring need.
2. Use `design-evidence-loop` to run its browser review playbook and quantified UI quality gate at content-driven narrow, standard, and wide viewports.
3. Prefer Playwright accessibility snapshots and role-based interactions when available. Verify the critical path, keyboard order, focus behavior, labels, console output, and relevant failed network requests; avoid arbitrary sleeps.
4. Save concise evidence and unresolved risk using [references/ui-evidence-template.md](references/ui-evidence-template.md) in the project's established evidence location. Do not commit screenshots, recordings, or user data unless the project explicitly expects them.
5. When the gate fails, repair all blockers and criticals plus the highest-impact major findings by root cause, then rerun focused checks and the complete review. Stop on `PASS` or after three automatic repair cycles unless the user requests more.
6. Turn repeatable defects into the smallest appropriate automated check. Never silence failures or update visual baselines merely to pass. Use `quality-assurance` for the final readiness decision.

## Ready criteria

Do not call a UI task done until the `design-evidence-loop` gate returns `PASS`: no blockers or criticals, score at least 85/100, a clear primary task and hierarchy, consistency with the recorded system, complete resilient states, semantic and keyboard-accessible interaction, responsive content reflow, and a critical browser path without relevant console or network failures. Use `NOT VERIFIED` when required browser evidence could not be gathered.

Report the assumption made, design decisions, files changed, initial and final score, repair cycles, commands and viewports verified, evidence location, and remaining risk.
