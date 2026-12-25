---
name: ui-design
description: "Design or refine web UI hierarchy, responsive behavior, component states, interaction, and visual consistency within the product design system."
disable-model-invocation: true
---

# UI Design

Design inside the product's established visual language. Make the primary task clear before adding decoration, density, or new component variants.

## Workflow

1. Identify users, primary task, information priority, device constraints, content variability, and required states.
2. Inspect existing tokens, typography, spacing, grids, components, icons, motion, and nearby screens.
3. Establish hierarchy and reading order with semantic regions before styling details.
4. Reuse existing primitives and variants; introduce a new token or component only when the concept recurs or the existing system cannot express it safely.
5. Design default, hover, focus, active, selected, disabled, loading, empty, error, overflow, and permission-limited states.
6. Validate responsive reflow, content expansion, keyboard and pointer interaction, contrast, and reduced motion.

## Composition rules

- Give each screen one visually dominant task and keep secondary actions discoverable without competing with it.
- Use spacing, alignment, type scale, and contrast to express hierarchy before borders and decoration.
- Preserve familiar control behavior and visible labels; do not trade comprehension for visual minimalism.
- Design with representative long names, localization, missing images, validation messages, and real data density.
- Keep touch targets usable and avoid hover-only disclosure for required actions.
- Use motion to explain continuity or state change, not to delay the user.

## Responsive decisions

Choose breakpoints from content pressure rather than device labels. Reflow structure instead of shrinking everything, preserve action reachability, and avoid hiding essential information without an accessible alternative.

## Required output

Describe layout, hierarchy, components and variants, state behavior, responsive changes, accessibility requirements, and any new design-system decision. For implemented UI, provide screenshots or rendered evidence at representative widths when tooling permits.

## Verification

Compare against the consumer project's design system and neighboring screens. Check zoom, contrast, focus visibility, keyboard order, screen-reader labels, text expansion, error recovery, narrow viewport, and reduced-motion behavior.
1. Use semantic structure and accessible labels.
2. Use tokens and shared components before adding one-off styles.
3. Check responsive behavior, contrast, focus and keyboard navigation.
4. Provide loading, empty and error states.
5. Validate visual consistency against the consumer project's local design system.

## Colour and tokens

Read the project's defined tokens before reaching for a utility class. Never hard-code a raw palette value (`bg-blue-600`, `#3b82f6`) where a semantic token exists — a hard-coded colour is invisible to theming and drifts the moment the palette moves. If no token fits the need, that is a gap in the design system worth naming, not a licence to inline a hex.

## Layout

- Size components against their container rather than the viewport where the component can appear in more than one context; container queries express this directly.
- Keep border radii, spacing steps and elevation on the system's scale. Inconsistent radii read as sloppiness faster than almost anything else.
- A dialog should feel like a surface over the page, not a second page. Full-bleed modals lose the user's place; cap the width and let long content scroll inside.

## Translucent and layered surfaces

Any text over a blurred, translucent or image-backed surface needs its contrast checked against the actual worst-case backdrop, not the design mock. Backdrop blur helps but does not guarantee the ratio.

Keep the project's design language, token file paths and brand direction in `.skillmesh/project-context.md`.
