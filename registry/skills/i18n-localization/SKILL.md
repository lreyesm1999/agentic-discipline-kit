---
name: i18n-localization
description: "Implement or review localization, locale routing, messages, formatting, pluralization, fallbacks, metadata, text expansion, and RTL behavior."
disable-model-invocation: true
---

# Internationalization and Localization

Treat language, formatting, direction, and regional behavior as functional requirements. Follow the project's translation system and supported-locale policy; keep product-specific locale rules in `.skillmesh/project-context.md`.

## Workflow

1. Inspect locale detection, routing, catalogs, namespaces, fallbacks, server/client loading, and translation validation.
2. Inventory changed user-visible strings, metadata, notifications, validation messages, alt text, and accessibility announcements.
3. Use stable semantic message keys and complete messages; never concatenate translated fragments or encode layout in translations.
4. Format dates, time zones, numbers, currency, units, lists, names, and relative time with locale-aware platform APIs.
5. Apply plural and select rules with named interpolation values and translator context where meaning is ambiguous.
6. Verify fallback, missing-key, plural boundaries, text expansion, localized metadata, direct navigation, and RTL behavior.

## Contract rules

- Separate language from currency, country, time zone, and legal or business rules. Do not infer one from another without an explicit product contract.
- Store canonical values and localize only at input/output boundaries.
- Keep interpolation values separate from trusted markup and escape untrusted content for the render context.
- Preserve meaning, tone, placeholders, and accessible labels; do not assume equal word order or length.
- Never use translated display text as a program identifier, URL key, database enum, or analytics event name.
- Keep server and client catalogs aligned without shipping every locale to every client route.
- Define whether untranslated content falls back, blocks release, or is intentionally hidden.

## RTL and resilient layout

Use logical CSS properties and direction-aware icons. Exercise mixed-direction content, navigation, tables, forms, focus order, truncation, charts, and keyboard behavior rather than only flipping text alignment. Design components for expansion instead of encoding language-specific widths.

## Optional audit

The bundled checker compares JSON catalogs and reports heuristic hard-coded-text candidates in JSX/TSX, Vue, and Python. It is not an AST parser or a translation verdict. Scripts ship inert; run it only with authorization:

```bash
python "<skill-directory>/scripts/i18n_checker.py" <project-root> --json
```

Use `--base-locale <locale>`, `--exclude <directory>`, `--max-files <n>`, and `--fail-on error|warning|never` to make the scope explicit. Review every candidate against actual user visibility.
