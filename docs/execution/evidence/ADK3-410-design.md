# ADK3-410 — Protocolo de medición de la fase 4 (propuesta)

**Estado:** `PLANNED`. No se ha ejecutado nada de lo que sigue. Los ensayos con modelos esperan a que el titular apruebe un presupuesto.
**Pregunta:** ¿las piezas de ADK 3 mejoran el resultado de un agente, y a qué coste?

El protocolo se escribe antes de tener resultados para que no se pueda ajustar a ellos. Si cambia después de la primera ejecución, el cambio se anota con su motivo y los datos anteriores se conservan.

## Tres medidas, de la más barata a la más cara

| # | Pregunta | ¿Gasta tokens? | Qué decide |
| --- | --- | --- | --- |
| A | ¿Cuánto frena el Observer a un trabajo local? | No | Si se cumple el objetivo de ≤ 2 % |
| B | ¿Cuánto tarda y ocupa el contexto que ADK prepara? | No | Si merece la pena llevarlo a C |
| C | ¿Un agente resuelve más tareas, o gasta menos, con cada pieza? | **Sí** | Qué se recomienda, qué se deja opcional y qué se retira |

### A. Sobrecarga del Observer

La línea base de ADK3-004 no fue concluyente porque el tiempo de cada petición dependía de la red. Un trabajo local y repetible no tiene ese ruido ni gasta tokens.

- **Carga:** la compilación y las pruebas de un crate, con la caché en el mismo estado antes de cada ejecución. Durante la carga, un guion añade líneas sintéticas a una carpeta de transcripciones, al ritmo de una sesión real.
- **Brazos:** con y sin Observer, en parejas y con el orden de cada pareja al azar.
- **Medida:** cociente de tiempos por pareja, con intervalo de confianza del 95 % por remuestreo.
- **Decisión:** se cumple si el límite superior del intervalo es ≤ 1,02. No se cumple si el inferior es > 1,02. En otro caso, no es concluyente y se dice.
- **Tamaño:** 10 parejas de prueba para conocer la variación; con ella se calcula cuántas hacen falta, antes de empezar las definitivas. Las de prueba no se reutilizan.

**Ajustes fijados el 2026-12-25, tras el piloto y antes de medir:**

- La carga es cálculo puro (SHA-256 en todos los núcleos, unos 7 segundos). El piloto probó también una carga de pruebas con mucho disco: coincidió con otros trabajos en el mismo PC, dio cocientes de 0,59 a 5,86 y se descarta. Por eso el resultado no dirá nada de trabajos que dependan del disco.
- El piloto de cálculo tuvo 8 parejas, no 10. Su variación fue del 6,7 % por pareja.
- Se harán 100 parejas con la semilla 2026. El margen esperado es de ±1,3 puntos. No se amplían ni se quitan parejas al ver el resultado.
- El resultado es la media geométrica de los cocientes. El intervalo sale de 10.000 remuestreos de parejas.
- Condiciones: 300 sesiones antiguas, una sesión activa de unos 5 MB y 0,8 líneas nuevas por segundo de unos 2,3 KB.

No mide el efecto en la latencia de un modelo remoto. El Observer no interviene en esas peticiones: solo lee archivos.

### B. Coste del contexto

Por cada tarea de C: bytes obligatorios, bytes totales, elementos descartados por presupuesto y tiempo de preparación. Son bytes, no tokens.

### C. Ensayos con un agente

**Brazos.** Cada uno cambia una sola cosa respecto al primero.

| Brazo | Qué tiene el agente |
| --- | --- |
| Base | El repositorio y la petición |
| Contexto | Base y el contexto preparado por `adk context` |
| Skill | Base y una skill del catálogo, elegida antes de empezar |
| Placebo | Base y un texto del mismo tamaño que no ayuda a la tarea |

El placebo separa el efecto del contenido del efecto de recibir más texto. El Observer se mide en A y el control completo queda para después: cambia la forma de trabajar, y compararlo exige tareas más largas.

**Tareas.** Repositorios pequeños escritos para esto, con un commit fijado y sin código privado. Cada una lleva pruebas ocultas que el agente no ve y que se ejecutan después, en una copia limpia. Una tarea entra solo si sus pruebas fallan sin la solución de referencia y pasan con ella. Son sintéticas, y así se publicarán.

**Condiciones fijas.** Mismo modelo por su identificador completo, misma versión de la CLI, mismo esfuerzo, límite de tiempo y de gasto por ejecución. Sin configuración personal, servidores MCP ni skills ajenas al brazo. Una carpeta nueva por ejecución. Orden al azar por bloques, con la semilla anotada.

**Medida principal:** proporción de ejecuciones que pasan todas las pruebas ocultas.
**Secundarias:** tokens de entrada, de caché y de salida que informa la CLI, tiempo total, coste que informa la CLI y número de turnos. Un dato que la CLI no dé se publica como ausente, no como cero.

**Análisis.** Diferencias por pareja de tarea y repetición, con intervalo del 95 % por remuestreo **de tareas**, porque las repeticiones de una misma tarea no son independientes. Se publican todas las ejecuciones, también las fallidas y las que agotan el límite, que cuentan como no resueltas. Una ejecución solo se repite si falla la infraestructura, y se anota. No hay puntuación única: calidad, tokens y tiempo se enseñan por separado.

**Cuántas hacen falta.** Con un 30 % de parejas que dan resultados distintos, detectar una mejora de 20 puntos (potencia del 80 %, significación del 5 %) exige unas 57 parejas independientes; una de 10 puntos, unas 234. Un piloto de unas pocas tareas no puede demostrar una mejora pequeña.

| Etapa | Ejecuciones | Para qué sirve | Para qué no |
| --- | --- | --- | --- |
| C1, piloto | 4 brazos × 4 tareas × 2 = 32 | Comprobar el montaje y conocer coste y variación | Decir qué es mejor |
| C2, medición | Se decide con el coste y la variación de C1 | Responder a la pregunta, o decir que no se puede con ese gasto | — |

Reglas de parada: C1 se detiene al llegar al gasto aprobado, aunque falten ejecuciones. C2 no se amplía por haber quedado cerca de un resultado.

## Qué pasa con cada resultado

| Resultado | Consecuencia |
| --- | --- |
| Mejora la calidad sin que otra medida empeore | Se recomienda, y sigue siendo opcional |
| Misma calidad con menos tokens o tiempo | Se recomienda para ahorrar |
| Peor calidad | No se recomienda, y se publica |
| No concluyente | Sigue como experimental. No se presenta como mejora |

La fase 5 solo recibe lo que C demuestre que hace falta.

## Lo que no se podrá responder

- **Lecturas y consultas repetidas.** El Observer guarda tokens y tiempos, no qué herramientas usa el agente ni sobre qué archivos. El perfilador de la sección 15 del documento maestro necesita ese dato, y capturarlo cambia la política de privacidad. Requiere una decisión aparte.
- Otros modelos, agentes o tareas largas. Los resultados valen para lo medido.

## Decisiones del titular

1. Presupuesto máximo de C1 y con qué cuenta y agente se ejecuta.
2. Qué skill se prueba. Propuesta: `engineering-simplicity`, porque sirve en cualquier lenguaje y su efecto se puede comprobar con pruebas.
3. Si el Observer puede guardar, con permiso explícito, el nombre de la herramienta y una huella del archivo leído.
