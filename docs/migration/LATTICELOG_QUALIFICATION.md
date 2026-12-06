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

Entorno: Ubuntu en WSL2 (kernel 6.18.58.1), x86_64, 32 CPU lógicas y Rust/Cargo 1.99.1. El árbol del pin se exportó con `git archive` (tar SHA-256 `5dedb5c737d8593c446765bc302797b622d60a55d1c330548936c319eb745177`) al sistema de archivos Linux, sin pasar por `/mnt/c`. Todas las órdenes se ejecutaron en `tools/llog-scan-rust` con `cargo test --locked --features server-pilot`. Dos intentos anteriores murieron por reinicios de la instancia WSL compartida y no produjeron resultados.

| Ejecución | Exit | Fin (UTC) | Resultado | SHA-256 del log |
| --- | --- | --- | --- | --- |
| Batería completa | 0 | 2026-12-05T21:45:34Z | 77 aprobadas y 0 fallidas: lib 30, cli 15, block_index 10, crash 2, golden 4, native_local 9, native_service 3 y native_tools 4 | `0575dbfe9b2cddf4a4aebc4d312bfe3446fe611c2eaf650bfb1ff783170aed9c` |
| `--test crash`, repetición 1 a 10 | 0 ×9, **101 ×1** | 21:45:42Z → 21:46:53Z | 19 de 20 casos aprobados. En la repetición 7 falló `a_killed_collector_keeps_every_durable_batch_and_repeats_none` | ronda 7: `dce946257e88ce14f36e5c505884b2fe4a2d43c6f983e4023fb80eaad71d7fc9` |
| `--test golden` | 0 | tras las repeticiones | 4 aprobadas: proyecciones de referencia para todas las versiones, códecs y compresiones, rechazo de segmentos corruptos o truncados, filtrado y lectura indexada frente a lectura completa | `096a91f2ed6fb0827b7c2db8518811dd0c3a5d313ce3449eaff7e04c998b54b2` |
| Filtro `crash_tests` (unitarias del servidor) | 0 | tras las repeticiones | 6 aprobadas: corte en cualquier byte, cola de ceros o basura, segmento abierto continuado o recuperado, cada paso del sellado interrumpido, daño seguido de bloques completos, y rotación con reinicios sin repetir ni perder lotes | `d21321a7f1217cfa770f7cd0c37b7b3445bd88b06233549f75eac52f6ca631f6` |

Hashes de las rondas aprobadas de `crash`: 1 `be6d9d8a…`, 2 `af128167…`, 3 `5b411832…`, 4 `eba32df4…`, 5 `d8aa4403…`, 6 `e457129d…`, 8 `0b41d981…`, 9 `eb8ed490…` y 10 `9c434110…`. Los logs están en la carpeta temporal de WSL de esta sesión, fuera del repositorio. Los hashes permiten contrastar una copia, pero los logs no se persistieron.

**Fallo intermitente, 1 de 10.** `tests/crash.rs:64` entró en pánico con `the collector did not start: ""`: un arranque de `latticelog-server` cerró su stdout sin anunciar la dirección. El test descarta el stderr del servidor (`Stdio::null()`), así que la causa no puede determinarse con esta evidencia. Las hipótesis compatibles son el rechazo del almacén al reabrirse tras un kill (el contrato lo prevé ante un bloque dañado seguido de uno completo), un conflicto de lock o puerto y la contención del host compartido. Distinguirlas exige capturar el stderr en una reproducción, lo que implica cambiar el test de LatticeLog y queda fuera del alcance de esta tarea. Esa ronda motivó la recalificación que sigue. Las rondas aprobadas no detectaron pérdida ni duplicado de lotes confirmados.

**Recalificación con stderr capturado (2026-12-05T22:28Z–22:32Z).** En una copia temporal del mismo pin, fuera del repositorio, se cambió una sola línea de `tests/crash.rs`: la 54 envía el stderr del colector a un archivo por ronda en lugar de `/dev/null` (SHA-256 del archivo modificado `460de146557a21816ed3bacb0bcafbb320962155de37d58b8ae73e7f577b5285`). Después se repitió `cargo test --locked --features server-pilot --test crash` hasta un fallo o 30 aprobaciones, en el mismo entorno y con Rust 1.99.1.

| Resultado | Exit | Fin (UTC) | Evidencia |
| --- | --- | --- | --- |
| Compilación del test modificado | 0 | 22:28Z | `build.log` `6187add5360d91c391b1c68e83b5d696b0c8bb7e07e06a226b60a6613779cde6` |
| 30 rondas: 30 aprobadas y 60 de 60 casos, de 6,4 a 13,8 s por ronda | 0 ×30 | 22:32:17Z | `runs.txt` `8d706a16d6f9cbe4e39ea31e8cd49d82b5c2c1031c670a74a64346a047a82cca`. Logs concatenados `b2b3c41996945266a115417057c2edb9dce696c74e0e04dc085b9511feb8c588` |

**El fallo no se reprodujo.** Los 30 archivos de stderr quedaron vacíos: el colector no escribe nada en stderr en un arranque normal. En total, contando las dos tandas, el test pasó en 39 de 40 rondas. La ronda que falló coincidió con una inestabilidad del host: la instancia WSL compartida se reinició varias veces entre las 21:15Z y las 22:27Z, y, según la sesión coordinadora, la máquina registró bugchecks de Windows (no verificado en esta sesión). Su causa sigue sin determinarse. La explicación más probable es la contención o el reinicio del host, pero esta evidencia no la demuestra. Para ADK, la reapertura del colector tras un kill queda **calificada con una reserva**: 39 de 40 en este host, y ninguna pérdida ni duplicado de lotes confirmados en las rondas completadas. Si vuelve a fallar, el stderr capturado mostrará la causa.

**Bajo carga.** La carga que se ejerció es la del propio test: cuatro productores, lotes de 20 eventos y segmentos de 512 KiB con rotación, repetida diez veces. Las cifras de capacidad (7,6 M de eventos, 44 ensayos y cero pérdidas) proceden del [informe de group commit](https://github.com/lreyesm1999/LatticeLog/blob/830bc093129b5c92c8c807cee6d80dbe9180425b/reports/durable-ingest-group-commit.md) de LatticeLog y no se han reproducido aquí.

## Servicio local medido mediante MCP de solo lectura

El servidor MCP `latticelog` de esta sesión sirve el almacén del usuario mediante el servicio instalado. Solo se registran agregados: los nombres de fuentes, las rutas y el contenido de los eventos son datos privados y se omiten.

- `list_sources`: 8 fuentes, todas con `status: ok` y `partial: false`, y ninguna advertencia. Suman 14.921.045 registros y 622.274.805 bytes, es decir 41,7 bytes por registro en promedio. Por fuente, el rango va de 4,5 bytes por registro en un log migrado de 1,76 M registros a 268 en una fuente de 2 registros. Tres fuentes son migraciones de logs de texto y concentran el 99,8% de los registros.
- `get_overview` sobre la fuente migrada de 1.762.702 eventos: la suma por severidad coincide exactamente con el total (`counts_from_index_only: false`). La agrupación de errores cubrió 10.000 de 25.498 eventos de error, y la respuesta lo declara con `exhaustive: "no"` y `truncated: true`. La cobertura incompleta se informa, no se oculta. Es el comportamiento que ADK exige a sus adaptadores.
- No se midió la latencia de las llamadas MCP: la herramienta no expone tiempos y la medición desde el cliente incluiría el transporte de la sesión.

## Decisión

Lo medido no cambia la [decisión 004](../execution/DECISION_LOG.md): mantener LatticeLog independiente y evaluar una implementación del contrato de almacenamiento. Para adoptarlo como backend de Observer faltan pruebas de compactación y retención interrumpidas por una caída, fallos de energía reales (requiere inyección en VM) y una versión estable de la biblioteca.
