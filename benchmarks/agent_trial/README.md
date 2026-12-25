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

## Contextos

`context.txt` es lo que imprime `adk context --role backend-implementer` para una tarea creada con `agentic work start` y la petición, en una copia de `repo/`. Al crear la tarea se excluyeron los archivos que instala ADK, porque la versión 2.1.0 los confunde con el alcance de la petición. Un agente de verdad se encontraría hoy con esa pregunta.

## Ejecutarlo

`run.py` llama a un modelo y **gasta dinero o uso de la cuenta** con la que el agente tenga la sesión iniciada:

```
python benchmarks/agent_trial/run.py --model <identificador completo> --budget-usd <tope> --out <carpeta nueva>
python benchmarks/agent_trial/report.py <carpeta>
```

- Antes de cada ejecución se detiene si esta podría pasar del tope. Una que no informe de su coste cuenta como si hubiera gastado su límite.
- `--max-runs 2` sirve para conocer el coste antes de decidir.
- El agente no carga ajustes, skills, plugins ni servidores personales, y solo puede ejecutar `python -m pytest`. Esas pruebas ejecutan código que escribe el agente, sin aislamiento del sistema.
- `placebo.md` se recorta al tamaño de la skill.

Todavía no se ha ejecutado ningún agente con estas tareas.
