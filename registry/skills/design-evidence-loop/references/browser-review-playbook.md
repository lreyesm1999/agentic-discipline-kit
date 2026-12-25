# Browser review playbook

Use this playbook only for the surface affected by the change. Follow the consumer repository's commands, test data policy, artifact location, and browser tooling.

## Prepare

1. Identify the target route, primary user task, required states, test account or fixtures, and acceptance criteria.
2. Run the repository's required lint, type, build, and focused test commands.
3. Start the real application or an authorized preview. Record the URL, relevant diff or revision, environment, and browser.
4. Keep screenshots, logs, traces, network data, and DOM snapshots free of secrets and protected user data.
5. Treat scan exclusions and browser-review waivers as scoped project data. Record the exact route, region, rule, reason, owner, and expiry; an exclusion for one detector must not silently suppress contrast, accessibility, console, or network review in another stage.

## Exercise the running UI

### Smoke and runtime

- Load the target route and confirm its primary content appears.
- Inspect relevant console errors, page exceptions, and failed critical requests.
- Distinguish failures introduced by the change from known environmental noise; report both honestly.

### Primary flow and states

- Complete the main task using role- or label-based interaction.
- Exercise applicable navigation, CTA, form, dialog, menu, tab, filter, destructive confirmation, and recovery behavior.
- Check loading, empty, partial, error, success, disabled, permission-limited, long-content, offline, and retry states when relevant.

### Responsive behavior

Choose breakpoints from content pressure. When the project has no explicit matrix, use these review defaults:

- mobile: `390 x 844`;
- tablet: `768 x 1024`;
- laptop: `1366 x 768`;
- desktop: `1440 x 900`.

Add `360 x 800` when the layout is tight or narrow-mobile support matters. At each applicable width, check global overflow, reflow, navigation, first fold, primary action, forms, tables, dialogs, menus, touch targets, long values, and logical DOM order. Responsive behavior must preserve priority, legibility, interaction, and context rather than merely shrink desktop.

### Accessibility

- Inspect semantic landmarks, heading order, roles, accessible names, labels, alt text, and error announcements.
- Traverse the primary flow by keyboard; verify visible focus, logical order, focus trapping and return, escape behavior, and reachable controls.
- Run the project's automated accessibility scan when available, but do not equate a clean scan with complete accessibility.
- Review meaning that automation cannot judge: label clarity, alt quality, reading order, color dependence, error comprehension, and action wording.

## Review the evidence

### Visual hierarchy

Review each screenshot, then compare viewports. Inspect hierarchy, alignment, spacing rhythm, typography, density, reading width, grouping, primary-action prominence, clipping, data alignment, token usage, icon consistency, and responsive composition.

Flag generic generated-UI patterns only when observable and harmful: purposeless gradients or glow, excessive pills, nested card stacks, redundant borders and shadows, inconsistent radii, filler metrics, symmetrical sections without information priority, and multiple actions with equal visual weight. Prefer removing an element when its removal loses neither information nor function.

### UX clarity

Judge the user's ability to complete the primary task: next action, navigation context, wording, feedback, state visibility, recovery, destructive actions, cognitive load, and information priority. Prioritize task impact over aesthetic preference.

### Consistency

Apply `same function -> same representation` across routes, states, and breakpoints. Compare buttons, inputs, headings, tables, dialogs, alerts, navigation, spacing, icon size, radii, empty states, and wording. When two or more accidental variants share a cause, propose a token or component correction.

## Capture efficient evidence

Prefer structured DOM, accessibility, console, network, and interaction evidence when it answers the question. Use screenshots at meaningful checkpoints: initial desktop, narrow viewport, important post-interaction state, and final state after repair.

Record at minimum:

- route, environment, relevant diff or revision, browser, and viewports;
- executed actions, expectations, and observed results;
- screenshot locations plus console, network, DOM or ARIA summaries;
- findings tied to observable evidence;
- checks unavailable or intentionally skipped.

An intentional skip is evidence of reduced coverage, not a pass. Surface it in the gate result and keep unrelated review stages active.

Use Playwright Test or the project's equivalent for durable smoke, interaction, responsive, accessibility-structure, and stable-region visual checks. Never update a visual baseline only because it failed; require an intentional reviewed change. Retain traces for diagnosable failures according to project policy.
