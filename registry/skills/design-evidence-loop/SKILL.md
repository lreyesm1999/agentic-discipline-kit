---
name: design-evidence-loop
description: "Build or review web UI through visual direction, real-browser evidence, a quantified scorecard, and bounded repair cycles. Use for responsive, accessibility, UX, or visual validation."
disable-model-invocation: true
---

# Design Evidence Loop

Turn an intent into a testable visual system and prove the running experience. Preserve the consumer project's identity; extract transferable properties from references rather than imitating brands or copying layouts.

## Establish direction

1. Read the project context, existing `DESIGN.md` if present, tokens, components, and nearby screens. Local rules take precedence.
2. If direction is absent or incomplete, write a concise project-local `DESIGN.md` using [references/design-context-template.md](references/design-context-template.md). Record audience, product lane, voice, hierarchy, token decisions, component rules, motion intent, and anti-patterns.
3. Treat each reference as evidence, not a template. Name the properties to adopt—density, contrast, type behavior, composition, interaction rhythm—and the elements that must remain distinct.
4. Choose a primary task, information order, content density, and responsive structure before choosing decoration.

## Build deliberately

1. Use `ui-design` and the local system for semantic structure, tokens, responsive behavior, and all interaction states.
2. Use existing primitives first. Add a token or variant only when it represents a recurring decision.
3. Design real states: loading, empty, error, permission-limited, overflow, long localized content, keyboard focus, and reduced motion.
4. Remove decoration that carries neither meaning nor function. Treat gratuitous gradients, glows, nested cards, pills, borders, shadows, fake metrics, and repeated icon headings as findings when they weaken the product hierarchy.

## Gather browser evidence

Read [references/browser-review-playbook.md](references/browser-review-playbook.md), then use the consumer project's browser stack against the actual running application. When `playwright-cli` is available, prefer its accessibility snapshots and element refs for deterministic interaction; otherwise use the installed Playwright harness or browser tooling.

1. Run repository-required static checks, start the application, and exercise the primary flow at narrow, standard, and wide content-driven viewports.
2. Capture screenshots only after the UI reaches a stable observable state; use accessibility snapshots or role-based locators for interactions.
3. Check keyboard navigation, focus return, labels, contrast, text expansion, network/error recovery, console errors, and failed requests relevant to the flow.
4. Classify every statement as `VERIFIED`, `INFERRED`, or `NOT CHECKED`; never turn source inspection into a browser claim.
5. Convert an observed defect into the smallest durable automated check at the proper layer. Do not use arbitrary sleeps or screenshot-only assertions for behavior.

## Evaluate and score

Apply [references/ui-quality-gate.md](references/ui-quality-gate.md). Review evidence across five lenses: functional behavior, responsive behavior, accessibility, visual hierarchy, and UX clarity. Compare equivalent components and states for design consistency and product realism.

For each finding, record severity, viewport or state, region, observable evidence, user impact, and the smallest coherent fix. Do not inflate a cosmetic preference into a blocker or invent defects that the evidence does not show.

## Converge deliberately

Run at most three automatic repair cycles unless the user explicitly requests more:

1. Fix every blocker and critical, then the highest-impact major findings.
2. Group symptoms by root cause; prefer one token, primitive, state, or layout correction over many local patches.
3. Run the fastest affected checks first, then repeat the complete browser review and score.
4. Keep functionality, accessibility, and intentional baselines intact. Never silence a test, hide an error, invent fallback data, or update a visual baseline merely to obtain `PASS`.
5. Stop early on `PASS`. If evidence or score does not improve, revise the root-cause hypothesis instead of accumulating cosmetic changes.

After the limit, report the remaining findings and distinguish technical constraints, product decisions, and checks that were unavailable.

## Report the gate

Do not call the UI ready until the quality gate returns `PASS`. Report the initial and final score, repair cycles, design decisions, commands and viewports checked, evidence location, resolved findings, unresolved risks, and any proposed update to the project-local `DESIGN.md`.
