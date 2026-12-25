# Catálogo de skills

Una skill es un texto de guía para un agente. Este catálogo reúne skills opcionales, separadas de las 20 disciplinas de ADK (`skills/`).

- **Ninguna se instala sola.** Que una skill esté aquí no la instala: alguien tiene que elegirla. Una vez instalada, si puede activarse sola depende del agente (ver [Activación](#activación)).
- **Ninguna está medida.** No sabemos todavía si mejoran el resultado de un agente. Por eso `evaluation_results` está vacío en todas.
- **El texto externo no es de confianza** hasta que una persona lo lee y pasa las comprobaciones. Una skill no da permisos, no cambia estados de ADK y no cuenta como evidencia.

## Qué hay

| Archivo | Para qué sirve |
| --- | --- |
| `skills/<id>/` | Una carpeta por skill: `manifest.json`, `SKILL.md` y sus archivos |
| `skill.schema.json` | Reglas del manifiesto |
| `aliases.json` | Nombres antiguos que llevan a una skill del catálogo |
| `presets/` | Grupos de skills. Todavía no existe: todos los de SkillMesh piden skills que no están aquí |
| `NOTICE` | Avisos de licencia de terceros |

## Primer lote

`context-efficiency`, `graph-first-discovery`, `handoff`, `headroom-runtime`, `research`, `resolving-merge-conflicts`, `teach`, `to-questionnaire`, `triage`, `wait-what`, `wizard` y `writing-for-agents`.

`context-efficiency` necesita otras cuatro: `writing-for-agents`, `handoff`, `graph-first-discovery` y `headroom-runtime`.

El texto se copió sin adaptarlo, así que `context-efficiency` propone un comando que ADK no incluye, `skillmesh context audit`.

## Segundo lote

`codebase-design`, `decision-interview`, `domain-modeling`, `engineering-simplicity`, `prototype` y `to-spec`. `prototype` necesita `engineering-simplicity`.

## Tercer lote

Las 24 que citaban fuentes privadas: `api-design`, `api-documentation-generator`, `architecture`, `backend`, `coding-standards`, `completion-verification`, `design-evidence-loop`, `documentation`, `feature-delivery`, `frontend`, `git-worktrees`, `i18n-localization`, `mermaid-expert`, `nextjs-app-router`, `planning`, `prisma-data-modeling`, `prisma-ddd-expert`, `prisma-postgres-workflow`, `quality-assurance`, `security`, `testing`, `ui-design`, `ui-experience-forge` y `web-performance`.

- El titular confirmó el 2026-12-25 que son suyas y se pueden publicar. Se leyeron enteras y no contienen datos privados. En `sourceRepositories`, `private-project-redacted` ocupa el lugar de esas fuentes.
- Siete llevan un cambio en el texto: se quitaron referencias a archivos que no existen aquí. Cada manifiesto lo dice.
- Varias hablan de `.skillmesh/project-context.md`. En un proyecto con ADK, esas reglas van donde el proyecto guarde las suyas.
- `architecture`, `completion-verification`, `planning`, `quality-assurance`, `security` y `testing`, entre otras, tratan lo mismo que una disciplina de ADK. Son guía opcional: no sustituyen a la disciplina, a sus puertas ni a su evidencia.
- `i18n-localization` incluye un programa en Python. Nada lo ejecuta por su cuenta.

## Cuarto lote

`code-review`, `systematic-debugging`, `test-driven-development`, `to-tickets` y `wayfinder`. Otras skills del catálogo ya las mencionaban.

- `systematic-debugging` y `test-driven-development` siguen de cerca a las del mismo nombre en Superpowers (MIT). No hay frases copiadas, pero se anota como origen y se conserva su aviso. El commit anotado es el que se revisó, porque SkillMesh no guardó cuál consultó.
- `code-review` no sustituye a la revisión independiente de ADK. Se quitó una referencia a un archivo que no existe.

## Qué no está, y por qué

| Skills de SkillMesh | Motivo |
| --- | --- |
| `api-patterns` | Seis de sus archivos son texto de [`vudovn/ag-kit`](https://github.com/vudovn/ag-kit) (MIT), aunque su manifiesto no lo dice. Solo puede entrar con ese aviso |
| `workflow-bootstrap` | Solo sirve para instalar SkillMesh |
| `reference-to-threejs` | Remite a un archivo que ADK no incluye y desciende de un proyecto que falta revisar |
| `disciplined-delivery`, `evolution-hygiene` y `verification-engineering` | Repiten el ciclo, la evidencia y los verificadores de ADK, y piden comandos de SkillMesh que ADK no tiene |

El 2026-12-25 se comparó el texto de todas las skills de SkillMesh con doce colecciones públicas, en grupos de seis palabras seguidas. De las tres más grandes que citan las skills de interfaz solo se comparó una parte. Solo `api-patterns` tenía archivos copiados. En `i18n-localization` coincide el 7 % del script de comprobación con el de `vudovn/ag-kit`. No aparecer en esa comparación no prueba que un texto sea original.

## El manifiesto

El esquema acepta un manifiesto de SkillMesh 1.1.0 tal cual. Para entrar en este catálogo hacen falta además estos campos, todos obligatorios:

| Campo | Significado |
| --- | --- |
| `default_enabled` | Siempre `false` |
| `file_hashes` | SHA-256 de cada archivo, en UTF-8 y con saltos de línea LF. Falta `manifest.json`, que no puede contener su propio hash |
| `applicable_tasks` | Tareas para las que sirve |
| `supported_agents` | Agentes que declara el origen. ADK no lo ha probado. Igual que `compatibility.agents` |
| `risk_levels` | Perfiles de riesgo de ADK en los que se puede ofrecer |
| `estimated_context_size` | Tamaño en **bytes**, no en tokens. `entrypoint` es `SKILL.md`; `total` suma `references/`. No incluye las dependencias |
| `mandatory_conditions` | Condiciones que deben cumplirse para usarla. Vacío si su texto no pone ninguna |
| `provenance` | Origen, commit, licencia, cambios hechos y proyectos de los que desciende |
| `evaluation_results` | Vacío. El formato se decidirá con la primera medición |

`applicable_tasks`, `risk_levels` y `mandatory_conditions` se escribieron para ADK a partir del texto de cada skill. Son un juicio, no una medición.

Los archivos copiados solo tienen dos cambios, y los dos sirven para que el agente no active la skill por su cuenta. El texto de las skills no cambia.

## Activación

| Agente | Qué ajuste obedece | ¿Puede activar solo una skill de este catálogo? |
| --- | --- | --- |
| Claude Code | `disable-model-invocation: true` en `SKILL.md` | No, según su documentación |
| Cursor | `disable-model-invocation: true` en `SKILL.md` | No, según su documentación |
| Codex | `allow_implicit_invocation: false` en `agents/openai.yaml` | No, según su documentación. Ignora el ajuste de `SKILL.md` |
| Antigravity | Ninguno documentado | **Sí** |

Se consultó el 2026-12-24 y no se ha probado en los agentes. Un agente puede leer también carpetas de otro: Cursor lee `.claude/skills`, y Antigravity lee `.agents/skills`, la carpeta de Codex. Por eso `adk skills install` mira la carpeta de destino y avisa en el plan de cada caso que no queda desactivado.

`default_enabled: false` es una declaración del catálogo. Ningún agente la lee.

## Cómo entra una skill

1. Leer todos sus archivos completos. No se copia nada sin leer.
2. Comprobar que la licencia permite publicarla y añadir su aviso a `NOTICE` si hace falta.
3. Comprobar que no contiene claves, datos personales, rutas locales ni nombres de proyectos privados.
4. Copiarla en `skills/<id>/` y escribir el manifiesto. El id no puede empezar por `agentic-`, que está reservado.
5. Desactivar que se active sola: `disable-model-invocation: true` en `SKILL.md` y `allow_implicit_invocation: false` en `agents/openai.yaml`.
6. Comprobar que sus dependencias ya están en el catálogo.
7. Ejecutar `python -m pytest tests/test_skill_registry.py`.

La prueba no puede detectar información privada ni instrucciones dañinas. Esa revisión la hace una persona.
