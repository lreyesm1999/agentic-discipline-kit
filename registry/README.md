# Catálogo de skills

Una skill es un texto de guía para un agente. Este catálogo reúne skills opcionales, separadas de las 20 disciplinas de ADK (`skills/`).

- **Ninguna está activa por defecto.** Que una skill esté aquí no la instala ni la activa: alguien tiene que elegirla.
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

El texto se copió sin adaptarlo, así que nombra dos cosas que ADK no incluye:

- `context-efficiency` propone el comando `skillmesh context audit`.
- `context-efficiency` y `headroom-runtime` mencionan la skill `engineering-simplicity`, solo para quien ya la use.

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

El único cambio en los archivos copiados es `allow_implicit_invocation`, que pasa de `true` a `false` en `agents/openai.yaml`. Ese ajuste solo lo lee Codex; en otros agentes, una skill instalada puede activarse sola.

## Cómo entra una skill

1. Leer todos sus archivos completos. No se copia nada sin leer.
2. Comprobar que la licencia permite publicarla y añadir su aviso a `NOTICE` si hace falta.
3. Comprobar que no contiene claves, datos personales, rutas locales ni nombres de proyectos privados.
4. Copiarla en `skills/<id>/` y escribir el manifiesto. El id no puede empezar por `agentic-`, que está reservado.
5. Comprobar que sus dependencias ya están en el catálogo.
6. Ejecutar `python -m pytest tests/test_skill_registry.py`.

La prueba no puede detectar información privada ni instrucciones dañinas. Esa revisión la hace una persona.
