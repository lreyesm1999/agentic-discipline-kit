# Issues abiertas de los competidores prioritarios

Consulta: 2026-12-05 (UTC). Cierra la "clasificación individual por relevancia para ADK" que [GAP_CLOSURE.md](GAP_CLOSURE.md) dejaba abierta.

**Alcance.** Se consideran prioritarios los competidores directos de Observer (TraceRoost, TokenTelemetry, ccusage y el formato Agent Trail) y los más cercanos en orquestación y especificación (Zeroshot y SpecGov). AgentMeter y el visor Agent Trail no tienen issues abiertas. Omnigent, Agent Orchestrator, Vibe Kanban, Spec Kit, OpenSpec y agentgateway (de 112 a 1.006 issues abiertas cada uno) quedan fuera de la lectura individual; sus recuentos están en los [datos del corte](data/competitors-github-2026-12-05.json).

**Método.** Se leyeron el título, las etiquetas y el inicio del cuerpo de las 49 issues abiertas (sin PR) que devolvía `GET /repos/{r}/issues?state=open`. Las categorías son las del encargo: **permisos**, **retención**, **recuperación** y **pérdida de datos**. Se añaden **contabilidad** (recuentos dobles o ausentes) y **deriva de formato**, que afectan igual a un observador. La clasificación es una lectura del texto, no una reproducción de los fallos.

## Issues relevantes para ADK

| Issue | Categoría | Qué describe | Lección para Observer |
| --- | --- | --- | --- |
| [TokenTelemetry #350](https://github.com/VasiHemanth/tokentelemetry/issues/350) | Pérdida de datos | Un error de lectura en un rollout de Codex se descarta por archivo, pero el resultado truncado se marca como autoritativo y reemplaza la fila durable. El autor reproduce un 98,75% de pérdida. | Un parseo parcial nunca puede sustituir un dato ya persistido. Marcar la cobertura parcial y conservar el valor anterior. |
| [TokenTelemetry #223](https://github.com/VasiHemanth/tokentelemetry/issues/223) | Pérdida de datos, retención | Un `except` genérico en el bucle de Hermes deja vacío el perfil y `mark_absent` poda sus sesiones del historial. | Una fuente ilegible no equivale a una fuente vacía. La ausencia no debe borrar el historial. |
| [TokenTelemetry #222](https://github.com/VasiHemanth/tokentelemetry/issues/222) | Pérdida de datos, retención | El mismo patrón en Cline: un error de SQLite pone a cero las sesiones y luego se podan. | Igual que #223. |
| [TokenTelemetry #346](https://github.com/VasiHemanth/tokentelemetry/issues/346) | Recuperación | Si no consigue el lock de caché entre procesos, devuelve capacidades vacías sin error y la vista de límites queda en blanco. | Un fallo de concurrencia debe aparecer como error o como cobertura desconocida, nunca como "cero". |
| [ccusage #2635](https://github.com/ccusage/ccusage/issues/2635) | Contabilidad | Un fork de sesión de omp en otro proyecto copia los transcritos de subagentes, y se cuentan dos veces. | La deduplicación ha de basarse en la identidad del evento de origen, no en la ruta del archivo. |
| [ccusage #2634](https://github.com/ccusage/ccusage/issues/2634) | Contabilidad | Si falta un antecesor en una cadena de forks, se deja de suprimir la copia y se duplica el consumo. | La supresión no puede depender de que el historial completo siga presente. |
| [ccusage #2636](https://github.com/ccusage/ccusage/issues/2636) | Contabilidad | Las entradas `model_usage` de omp, como títulos o jueces, no se cuentan. | Inventariar los tipos de evento por versión del agente y declarar los que no se cubren. |
| [Zeroshot #1404](https://github.com/the-open-engine/zeroshot/issues/1404) | Pérdida de datos | El consumo de tokens solo aparece al terminar el nodo. Si se pierde el controlador, se descarta el consumo ya reportado. | Persistir los incrementos de consumo según llegan. |
| [Zeroshot #1747](https://github.com/the-open-engine/zeroshot/issues/1747) | Recuperación | Un socket Unix en el workspace hace fallar el checkpoint y termina la ejecución. | Que un archivo desconocido no aborte una captura: omitirlo y registrarlo. |
| [Zeroshot #1355](https://github.com/the-open-engine/zeroshot/issues/1355) | Retención | El listado alojado falla cuando el historial supera 64 KiB. La decisión es paginar. | Paginar desde el principio cualquier listado que crece con la retención. |
| [TraceRoost #486](https://github.com/traceroost/core/issues/486) y [#427](https://github.com/traceroost/core/issues/427) | Deriva de formato | Las releases de Claude Code y Cursor CLI se revisan a mano porque la captura está desactivada en su CI. | Fixtures por versión de agente y un aviso automático de versión no verificada, como ya hace TraceRoost con [#487](https://github.com/traceroost/core/issues/487) y [#467](https://github.com/traceroost/core/issues/467). |
| [TraceRoost #335](https://github.com/traceroost/core/issues/335) | Deriva de formato | Lee la base de datos SQLite de OpenCode y los transcritos de Cursor porque sus exportaciones OpenTelemetry aún no son estables. | Coincide con la decisión de ADK de leer los archivos locales y declarar la cobertura. |
| [TokenTelemetry #277](https://github.com/VasiHemanth/tokentelemetry/issues/277) y [ccusage #222](https://github.com/ccusage/ccusage/issues/222) | Retención (multi-máquina) | Piden agregar el consumo de varias máquinas. | Demanda real de agregación multi-host. Fuera del alcance de Observer v1, pero conviene registrar el host de origen en cada evento. |

Ninguna issue abierta trata de **permisos** (accesos excesivos o cambios en la configuración de los agentes). El informe automático [TraceRoost #455](https://github.com/traceroost/core/issues/455) declara cero hallazgos críticos o altos en dependencias, secretos y configuración.

## Issues sin relación con estas categorías

- **TraceRoost:** [#487](https://github.com/traceroost/core/issues/487) y [#467](https://github.com/traceroost/core/issues/467), releases verificadas sin cambio de formato.
- **TokenTelemetry:** [#198](https://github.com/VasiHemanth/tokentelemetry/issues/198), [#145](https://github.com/VasiHemanth/tokentelemetry/issues/145), [#61](https://github.com/VasiHemanth/tokentelemetry/issues/61) y [#45](https://github.com/VasiHemanth/tokentelemetry/issues/45), funciones y documentación. [#225](https://github.com/VasiHemanth/tokentelemetry/issues/225) es un marcador de auditoría.
- **ccusage:** [#2561](https://github.com/ccusage/ccusage/issues/2561) y [#2075](https://github.com/ccusage/ccusage/issues/2075), adaptadores nuevos.
- **Agent Trail (formato):** las 14 abiertas son funciones, documentación o adaptadores: [#264](https://github.com/agent-trail/agent-trail/issues/264), [#238](https://github.com/agent-trail/agent-trail/issues/238), [#237](https://github.com/agent-trail/agent-trail/issues/237), [#224](https://github.com/agent-trail/agent-trail/issues/224), [#223](https://github.com/agent-trail/agent-trail/issues/223), [#76](https://github.com/agent-trail/agent-trail/issues/76), [#68](https://github.com/agent-trail/agent-trail/issues/68), [#67](https://github.com/agent-trail/agent-trail/issues/67), [#66](https://github.com/agent-trail/agent-trail/issues/66), [#64](https://github.com/agent-trail/agent-trail/issues/64), [#63](https://github.com/agent-trail/agent-trail/issues/63), [#35](https://github.com/agent-trail/agent-trail/issues/35), [#33](https://github.com/agent-trail/agent-trail/issues/33) y [#23](https://github.com/agent-trail/agent-trail/issues/23).
- **Zeroshot:** [#1750](https://github.com/the-open-engine/zeroshot/issues/1750), [#1748](https://github.com/the-open-engine/zeroshot/issues/1748), [#1746](https://github.com/the-open-engine/zeroshot/issues/1746), [#1744](https://github.com/the-open-engine/zeroshot/issues/1744), [#1719](https://github.com/the-open-engine/zeroshot/issues/1719), [#1704](https://github.com/the-open-engine/zeroshot/issues/1704), [#1675](https://github.com/the-open-engine/zeroshot/issues/1675), [#1582](https://github.com/the-open-engine/zeroshot/issues/1582) y [#1555](https://github.com/the-open-engine/zeroshot/issues/1555), sobre editor, grafo, validación, integraciones y entornos.
- **SpecGov:** [#52](https://github.com/paladini/specgov/issues/52), publicación en JSR.

## Conclusión

El riesgo dominante entre los observadores locales no es la pérdida en disco, sino el **error silencioso**:

- Un fallo de lectura o de lock se convierte en "cero" o "ausente" y acaba podando o reemplazando datos válidos (TokenTelemetry, ×4).
- La identidad basada en rutas o en el historial completo cuenta el mismo consumo dos veces, o no lo cuenta (ccusage, ×3).

Esto respalda dos invariantes ya planteados para Observer: un parseo parcial declara su cobertura y no reemplaza un dato persistido, y la identidad de un evento procede de la fuente (ver el [plan maestro](../execution/MASTER_PLAN.md)). Lo que no se cubre: no se reprodujo ningún fallo y no se leyeron las issues de los competidores grandes.
