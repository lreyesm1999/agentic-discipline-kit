# Evaluación de utilidad de las 53 skills de SkillMesh

Corte: 2026-12-05 (UTC), pin `3b5ee01527126d80dcf3c07f93082ecbef24b961` (v1.1.0). Responde a la "evaluación de utilidad de las 53 skills" que quedaba pendiente.

**Qué es y qué no es.** Es una evaluación **estática** de utilidad para ADK 3: solapamiento con las 20 disciplinas de ADK (`skills/01-…` a `20-…`), dependencia de un stack concreto y coste de contexto. **No** mide si una skill mejora el resultado de un agente. Eso exige la comparación pareada con el mismo modelo, tarea, harness y verificador que proponen [SkillsBench](https://arxiv.org/abs/2602.12670) y [SWE-Skills-Bench](https://arxiv.org/abs/2603.15401), y que el [plan de migración](MIGRATION_PLAN.md) sitúa en la fase 5. Ninguna disposición de esta tabla equivale a "útil" o "inútil" medido.

**Método.**
- Se leyeron `manifest.json` y `SKILL.md` de cada skill en el pin.
- El coste de contexto es la suma de caracteres del `SKILL.md` propio y de su cierre transitivo de `dependencies`, el mismo criterio que la auditoría del 2026-12-04. Son caracteres, no tokens.
- La equivalencia con una disciplina de ADK se asignó leyendo la `description` de cada skill. Es un juicio documentado, no una comparación automática.

**Disposiciones.**
- **CONSOLIDAR** (22): cubre una disciplina que ADK ya tiene. Según la [duplicidad](DUPLICATION_ANALYSIS.md) prevista, la autoridad de estados sigue en ADK y la skill solo aporta guía o verificaciones. Coincide con el registro único de skills.
- **CANDIDATA GENERAL** (15): no tiene equivalente en ADK y sirve en cualquier stack (depuración, worktrees, traspaso entre sesiones, eficiencia de contexto, investigación, documentación). Es la primera cola para la evaluación pareada. Su coste propio suma 23.328 caracteres.
- **OPCIONAL POR STACK** (16): solo es útil en un stack concreto (Next.js, Prisma, Three.js, i18n, Mermaid o APIs web). Se activaría por preset, nunca por defecto.

El conjunto completo suma 110.772 caracteres propios. `disciplined-delivery` arrastra 13 dependencias y alcanza 33.533 caracteres, el mayor contexto del catálogo, para reproducir el ciclo que ADK ya gobierna. Es el caso más claro de consolidación.

| Skill | Categoría | Caracteres con dependencias | Dependencias transitivas | Disciplina ADK equivalente | Disposición |
| --- | --- | ---: | ---: | --- | --- |
| `disciplined-delivery` | delivery | 33.533 | 13 | 01–20 (ciclo completo) | CONSOLIDAR |
| `verification-engineering` | quality | 13.118 | 5 | 12 y 19 | CONSOLIDAR |
| `feature-delivery` | delivery | 12.928 | 4 | 07 | CONSOLIDAR |
| `evolution-hygiene` | quality | 12.186 | 5 | 10 y 16 | CONSOLIDAR |
| `code-review` | quality | 11.548 | 4 | 17 | CONSOLIDAR |
| `completion-verification` | quality | 9.066 | 3 | 12 y 19 | CONSOLIDAR |
| `test-driven-development` | quality | 8.727 | 2 | 08 | CONSOLIDAR |
| `wayfinder` | planning | 8.672 | 3 | 05 | CONSOLIDAR |
| `to-tickets` | planning | 7.098 | 2 | 05 | CONSOLIDAR |
| `quality-assurance` | quality | 6.938 | 2 | 18 | CONSOLIDAR |
| `planning` | planning | 6.151 | 1 | 05 | CONSOLIDAR |
| `coding-standards` | engineering | 4.899 | 1 | 10 | CONSOLIDAR |
| `testing` | quality | 4.743 | 1 | 08 | CONSOLIDAR |
| `prototype` | engineering | 2.876 | 1 | 07 | CONSOLIDAR |
| `architecture` | engineering | 2.439 | 0 | 14 | CONSOLIDAR |
| `security` | security | 2.436 | 0 | 15 | CONSOLIDAR |
| `engineering-simplicity` | engineering | 1.815 | 0 | 10 | CONSOLIDAR |
| `workflow-bootstrap` | workflow | 1.729 | 0 | /init | CONSOLIDAR |
| `decision-interview` | planning | 1.520 | 0 | 01 | CONSOLIDAR |
| `codebase-design` | engineering | 1.241 | 0 | 14 | CONSOLIDAR |
| `domain-modeling` | planning | 1.232 | 0 | 02 | CONSOLIDAR |
| `to-spec` | planning | 1.014 | 0 | 02 | CONSOLIDAR |
| `systematic-debugging` | quality | 9.240 | 2 | — | CANDIDATA GENERAL |
| `context-efficiency` | performance | 7.980 | 4 | — | CANDIDATA GENERAL |
| `git-worktrees` | workflow | 2.367 | 0 | — | CANDIDATA GENERAL |
| `graph-first-discovery` | engineering | 2.000 | 0 | — | CANDIDATA GENERAL |
| `headroom-runtime` | performance | 1.914 | 0 | — | CANDIDATA GENERAL |
| `documentation` | documentation | 1.875 | 0 | — | CANDIDATA GENERAL |
| `writing-for-agents` | documentation | 1.144 | 0 | — | CANDIDATA GENERAL |
| `research` | documentation | 1.107 | 0 | — | CANDIDATA GENERAL |
| `resolving-merge-conflicts` | workflow | 1.045 | 0 | — | CANDIDATA GENERAL |
| `wizard` | workflow | 1.027 | 0 | — | CANDIDATA GENERAL |
| `handoff` | workflow | 1.009 | 0 | — | CANDIDATA GENERAL |
| `to-questionnaire` | planning | 947 | 0 | — | CANDIDATA GENERAL |
| `triage` | workflow | 921 | 0 | — | CANDIDATA GENERAL |
| `teach` | documentation | 896 | 0 | — | CANDIDATA GENERAL |
| `wait-what` | workflow | 666 | 0 | — | CANDIDATA GENERAL |
| `ui-experience-forge` | frontend | 26.424 | 7 | — | OPCIONAL POR STACK |
| `design-evidence-loop` | frontend | 18.191 | 5 | — | OPCIONAL POR STACK |
| `api-patterns` | engineering | 10.392 | 3 | — | OPCIONAL POR STACK |
| `web-performance` | performance | 9.549 | 3 | — | OPCIONAL POR STACK |
| `prisma-postgres-workflow` | backend | 9.129 | 3 | — | OPCIONAL POR STACK |
| `prisma-ddd-expert` | backend | 8.944 | 3 | — | OPCIONAL POR STACK |
| `ui-design` | frontend | 8.756 | 2 | — | OPCIONAL POR STACK |
| `api-documentation-generator` | documentation | 8.500 | 3 | — | OPCIONAL POR STACK |
| `i18n-localization` | frontend | 7.588 | 2 | — | OPCIONAL POR STACK |
| `prisma-data-modeling` | backend | 7.453 | 2 | — | OPCIONAL POR STACK |
| `nextjs-app-router` | frontend | 7.270 | 2 | — | OPCIONAL POR STACK |
| `api-design` | engineering | 5.044 | 1 | — | OPCIONAL POR STACK |
| `backend` | engineering | 4.853 | 1 | — | OPCIONAL POR STACK |
| `frontend` | engineering | 4.767 | 1 | — | OPCIONAL POR STACK |
| `reference-to-threejs` | frontend | 3.263 | 0 | — | OPCIONAL POR STACK |
| `mermaid-expert` | documentation | 3.174 | 1 | — | OPCIONAL POR STACK |

## Implicaciones

- **Procedencia antes que utilidad.** 9 de las 15 candidatas generales (`handoff`, `research`, `resolving-merge-conflicts`, `teach`, `to-questionnaire`, `triage`, `wait-what`, `wizard` y `writing-for-agents`) pertenecen al linaje `mattpocock/skills` (ver [procedencia](SOURCE_PROVENANCE.md)). Su incorporación debe conservar el aviso MIT del upstream.
- **Código ejecutable.** Solo `api-patterns` e `i18n-localization` traen scripts, y ambas son opcionales por stack.
- **Siguiente paso medible.** Evaluación pareada de las 15 candidatas generales, con y sin skill, sobre tareas con verificador ejecutable. Se registran la tasa de éxito, el tiempo, los tokens de entrada y salida, y la variación entre repeticiones.
