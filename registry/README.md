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

## Qué no está, y por qué

| Skills de SkillMesh | Motivo |
| --- | --- |
| `api-patterns` | Seis de sus archivos son texto de [`vudovn/ag-kit`](https://github.com/vudovn/ag-kit) (MIT), aunque su manifiesto no lo dice. Solo puede entrar con ese aviso |
| `workflow-bootstrap` | Solo sirve para instalar SkillMesh |
| `reference-to-threejs` | Remite a un archivo que ADK no incluye |
| Las que citan fuentes privadas, y las que dependen de ellas | Esperan a que el titular confirme que su texto se puede publicar |

El 2026-12-25 se comparó el texto de todas las skills de SkillMesh con siete colecciones públicas, en grupos de seis palabras seguidas. Solo `api-patterns` tenía archivos copiados. En `i18n-localization` coincide el 7 % del script de comprobación con el de `vudovn/ag-kit`. No aparecer en esa comparación no prueba que un texto sea original.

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
