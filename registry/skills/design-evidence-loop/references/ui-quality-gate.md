# UI quality gate

Treat this as a reusable default. Explicit product acceptance criteria and stricter local policy take precedence.

## Evidence states

Label every conclusion:

- `VERIFIED`: directly demonstrated by a current browser, command, or artifact.
- `INFERRED`: reasoned from available structure or evidence but not directly exercised.
- `NOT CHECKED`: unavailable, out of scope, unsafe to exercise, or not run.

Do not turn `INFERRED` into `VERIFIED`. If required gate evidence is `NOT CHECKED`, return `NOT VERIFIED`, not `PASS`.

## Finding severity

- `blocker`: prevents the primary task, risks data loss or security, or makes an essential flow unusable with the required input mode.
- `critical`: seriously breaks a required state, viewport, accessibility path, or user recovery and has no reasonable workaround.
- `major`: materially harms clarity, consistency, responsiveness, or efficiency without blocking completion.
- `minor`: localized polish issue with limited task impact.

Record severity, viewport or state, region, problem, observable evidence, user impact, and minimal coherent fix.

## Scorecard

Score only from current evidence, up to 100 points:

| Category | Points | Inspect |
| --- | ---: | --- |
| Functional correctness | 20 | Load, interaction, navigation, states, error and recovery behavior |
| Responsive behavior | 15 | Reflow, overflow, narrow/tablet/wide usability, long content |
| Accessibility | 15 | Semantics, names, keyboard, focus, contrast, announcements |
| Visual hierarchy | 15 | Priority, composition, typography, density, primary action |
| UX clarity | 15 | Task clarity, feedback, wording, state visibility, recovery |
| Design consistency | 10 | Tokens, components, spacing, iconography, variants, wording |
| Product realism | 10 | Useful content, functional decoration, task-appropriate density |

Apply direct penalties without reducing a category below zero:

- each reproducible class of relevant console error: `-5`;
- global horizontal overflow at a target viewport: `-8`;
- unusable primary action on mobile: `-10`;
- essential control without an accessible name: `-10`.

## Fidelity sub-gate

When an approved comp or visual reference defines the surface, add three mandatory rows to the evidence matrix:

- **TYPE:** display lettering character, width, weight, contrast, and terminals.
- **MATERIAL:** whether the medium is actually rendered rather than replaced by flat CSS or clean vector styling.
- **GROUND:** page-field value and temperature, sampled from interior pixels when tooling allows; measure the net on-screen value when a texture or tile covers a base token.

Record named color roles and their measured values when the brief or comp supplies them. Compare like with like (patch average to patch average, gradient end to gradient end) and treat a few render or compression digits as noise. A color that is observably warmer, cooler, darker, or lighter than its authority is a fidelity finding even when the layout matches.

A blocker or critical finding fails the gate regardless of the numeric score. Do not award a confident numeric category score without enough evidence; mark the score provisional and the gate `NOT VERIFIED`.

## Gate outcome

Return `PASS` only when every applicable condition is verified:

- required build, type, lint, and focused checks have no failures introduced by the change;
- the primary flow completes in the running UI;
- the change causes no relevant console errors or failed critical requests;
- target viewports have no global horizontal overflow and remain usable on mobile and desktop;
- primary controls work by keyboard with visible, logical focus;
- there are zero blocker and zero critical findings;
- total score is at least `85/100` and every applicable category earns at least 75% of its available points.

Return `FAIL` when observed evidence violates a required condition. Return `NOT VERIFIED` when a required condition could not be checked.

Document an exception only when product or technical ownership accepts the reason, the exception does not conceal a defect, and the remaining risk is explicit.
