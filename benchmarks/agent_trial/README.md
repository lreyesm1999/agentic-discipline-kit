# Tareas del ensayo con agentes

Cuatro tareas pequeñas para la parte C de [la propuesta de medición](../../docs/execution/evidence/ADK3-410-design.md). Son sintéticas y se escribieron para esto.

| Tarea | Qué pone a prueba |
| --- | --- |
| `split-bill` | Encontrar una regla del repositorio que la petición no repite |
| `stale-session` | Corregir la causa sin romper lo que depende del comportamiento actual |
| `rename-page` | Un cambio en varios módulos que debe mantener una garantía escrita |
| `lost-orders` | Arreglar un fallo silencioso sin volver a esconderlo |

En cada una, `repo/` es lo que recibe el agente, `request.md` es la petición, `hidden/` son las pruebas que no ve y `solution/` es la solución de referencia.

`python benchmarks/agent_trial/check_tasks.py` comprueba, sin usar ningún modelo, que las pruebas visibles pasan con el repositorio tal cual, que las ocultas fallan sin la solución y que todas pasan con ella.

Todavía no se ha ejecutado ningún agente con estas tareas.
