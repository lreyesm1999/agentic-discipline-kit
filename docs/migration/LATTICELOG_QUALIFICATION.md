# Calificación de LatticeLog

Corte: 2026-12-05 (UTC). Amplía la calificación del 2026-12-04 (77 pruebas `server-pilot`, exit 0) con los criterios de los documentos de ADK: durabilidad y restauración bajo carga ([próximos pasos](../execution/NEXT_ACTIONS.md)), cola parcial, compactación y recuperación ([oportunidades](../research/TECHNICAL_OPPORTUNITIES.md)), y tramas válidas, corruptas, duplicadas y lectura cruzada ([compatibilidad](COMPATIBILITY_MATRIX.md)). Revisión medida: `830bc093129b5c92c8c807cee6d80dbe9180425b`, tree `a3a06d65e38f4394b3159e5a6594f6a32eaac066`.

## Contrato declarado por LatticeLog

[specs/durability.md](https://github.com/lreyesm1999/LatticeLog/blob/830bc093129b5c92c8c807cee6d80dbe9180425b/specs/durability.md) declara, para el motor nativo, lo siguiente:

- Un lote confirmado con `FsyncConfirmed` sobrevive a la muerte del proceso sin duplicarse, y un reenvío recibe `duplicate`.
- Un segmento activo cortado en cualquier byte conserva sus bloques completos y aparta el resto en `recovered/`.
- Un sellado interrumpido se completa en la siguiente apertura.
- Un bloque dañado seguido de uno completo impide abrir el almacén para escritura.

Indica como límites que los cortes de energía se simulan modificando archivos y que un último bloque dañado de un segmento abierto no se distingue de una escritura sin terminar.

Correspondencia con los criterios de ADK:

| Criterio de ADK | Prueba de LatticeLog | Cubierto por |
| --- | --- | --- |
| Durabilidad bajo carga y caída del proceso | `tests/crash.rs::a_killed_collector_keeps_every_durable_batch_and_repeats_none`: cuatro productores, kill real y rotación de segmentos | Repetición ×10, abajo |
| Reintento idempotente y duplicados | mismo test: el reenvío devuelve `duplicate` | ídem |
| Cola parcial y recuperación | `server/crash_tests.rs`: corte en cualquier byte, cola de ceros o basura, cabecera ausente | `crash_tests` |
| Indexación interrumpida | `tests/crash.rs::a_killed_indexing_pass_neither_loses_nor_repeats_lines` | Repetición ×10 |
| Tramas válidas y corruptas, lectura cruzada v0.1–v0.3 | `tests/golden.rs` sobre `tests/GoldenFiles` | `golden` |
| Compactación y retención | `server/rewrite_tests.rs` (compactación de un segmento fragmentado), `tests/native_local.rs` y `tests/native_tools.rs` (retención y backup desde la CLI) | Batería completa. **No cubierto bajo caída**: el contrato de durabilidad no incluye una compactación interrumpida. |

## Batería ejecutada

RESULTADOS_PENDIENTES

## Servicio local medido mediante MCP de solo lectura

El servidor MCP `latticelog` de esta sesión sirve el almacén del usuario mediante el servicio instalado. Solo se registran agregados: los nombres de fuentes, las rutas y el contenido de los eventos son datos privados y se omiten.

- `list_sources`: 8 fuentes, todas con `status: ok` y `partial: false`, y ninguna advertencia. Suman 14.921.045 registros y 622.274.805 bytes, es decir 41,7 bytes por registro en promedio. Por fuente, el rango va de 4,5 bytes por registro en un log migrado de 1,76 M registros a 268 en una fuente de 2 registros. Tres fuentes son migraciones de logs de texto y concentran el 99,6% de los registros.
- `get_overview` sobre la fuente migrada de 1.762.702 eventos: la suma por severidad coincide exactamente con el total (`counts_from_index_only: false`). La agrupación de errores cubrió 10.000 de 25.498 eventos de error, y la respuesta lo declara con `exhaustive: "no"` y `truncated: true`. La cobertura incompleta se informa, no se oculta. Es el comportamiento que ADK exige a sus adaptadores.
- No se midió la latencia de las llamadas MCP: la herramienta no expone tiempos y la medición desde el cliente incluiría el transporte de la sesión.

## Decisión

Lo medido no cambia la [decisión 004](../execution/DECISION_LOG.md): mantener LatticeLog independiente y evaluar una implementación del contrato de almacenamiento. Para adoptarlo como backend de Observer faltan pruebas de compactación y retención interrumpidas por una caída, fallos de energía reales (requiere inyección en VM) y una versión estable de la biblioteca.
