# Validación de Fase 0 y del prototipo Observer

El corte se ejecutó el 2026-12-04 en America/Panama sobre la base v2 2a78554fef098e278a9966a2abe3d6518a500d97. El host usó Windows 10 Pro x64, Intel Core i9-14900KF, Python 3.12.2 y Node.js 26.13.1. Los tiempos UTC de cierre y los hashes se registran en [evidence/RUNS.json](evidence/RUNS.json).

## Referencia de v2

- **Suite de referencia:** 2.419 aprobadas, 40 omitidas, 419,81 s, exit 0. Conserva las omisiones del host. Fue recolectada antes de añadir la nueva caracterización.
- **Caracterización:** 5 aprobadas, exit 0. Fija tres niveles de riesgo, trazabilidad de IR y la respuesta status de CLI/API v2. [Pruebas](../../tests/test_v3_characterization.py)
- **Integridad:** el comando legado devuelve PASS, sin hallazgos y sin tests retirados. El estado de los archivos nuevos se revisó además mediante lint y validación de documentos.
- **Benchmark:** 1.000 archivos sintéticos y 2.000 entidades. Mediana de status 117,091 ms, checkpoint 123,416 ms y consulta de conocimiento 6,809 ms. Adopción 9.603,099 ms en una muestra. La verificación ejecutó un proceso real y registró exit 0. Al editar el archivo de entrada, apareció una obligación pendiente y la decisión cambió a EXPAND_VERIFICATION. Es una referencia del control plane legado, medida en un host de trabajo con carga concurrente. [Datos crudos](evidence/v2-control-benchmark.json)

## Auditorías independientes del runtime legado

- **Intelligence:** 10 pruebas locales del checkout auditado. Son evidencia de comportamiento local, no de compatibilidad o permiso de redistribución.
- **SkillMesh:** 49 pruebas Vitest y 6 pruebas Python de scripts. El inventario local comprobó las 53 clausuras de dependencias y archivos declarados. 18 paquetes referencian fuentes privadas y dos incluyen código ejecutable para revisión. Ningún paquete declara licencia en el frontmatter. El mayor contexto de entrada con sus dependencias alcanzó 33.533 caracteres. La utilidad y el coste real en tokens necesitan experimentos.
- **LatticeLog:** 77 pruebas de la revisión 830bc093 en el perfil server-pilot, exit 0 con Rust/Cargo 1.100.1 en Ubuntu WSL2 x64. Incluye pruebas de índice, lectura de segmentos, importación, MCP local y reinicio del servicio. Aún faltan las pruebas de capacidad, durabilidad y compatibilidad bajo carga que ADK exigiría para adoptarlo como backend.
- **Historial Git de ADK:** Gitleaks v8.30.1 revisó 281 commits y retornó 1 por tres coincidencias de generic-api-key. Las tres eran valores de 64 dígitos hexadecimales en mapas de huellas SHA-256 de artefactos v2. Se registran como falsos positivos de esas reglas, sin publicar los valores examinados.

## Límites

Las cifras no miden sobrecarga, memoria, arranque o portabilidad de Observer. La fase requiere ampliar oráculos compartidos, verificar versiones e instalaciones reales y cerrar las fuentes de investigación y licencias pendientes. El preflight operó en FULL desde el módulo Python del repositorio debido a que el lanzador global no resolvía el paquete. La derivación inicial incluyó un archivo protegido fuera del alcance y se sustituyó por un contrato explícito de caracterización.

El control plane ejecutó el verificador de caracterización con resultado PASS. Rechazó el cierre de la tarea porque la obligación de preservación de datos PO-b46cac878e8d6dc1 sigue en estado UNKNOWN. El checkpoint se conserva y la obligación se mantiene pendiente hasta disponer de una prueba de migración real.

Tras añadir el prototipo en su propia tarea, el alcance del contrato histórico de Fase 0 excluía el nuevo crate. Su intento de reverificación devolvió SCOPE_EXCEEDED. La ejecución directa posterior volvió a pasar los cinco casos de caracterización. Observer tiene su propia evidencia de integración en el control plane.

## Observer experimental

- Las seis pruebas de integración ejecutaron el binario contra SQLite real. Cubrieron replay exacto, conflicto con rollback, entrada sobredimensionada, rechazo de campos fuera del esquema, archivo existente y dos importadores concurrentes. Cargo fmt, Clippy y compilación release pasaron en Linux x64 bajo WSL2.
- El fixture sintético insertó dos eventos, reimportó los dos como duplicados y exportó ambos. El binario release sin recortar midió 3.493.400 bytes. En 40 procesos de status tras cinco calentamientos, p50 fue 0,650 ms y p95 fue 0,752 ms. El escenario mide arranque del proceso y consulta local con dos registros. Aún faltan sobrecarga de agentes, RSS, CPU en reposo, instalación y portabilidad. [Demostración](evidence/observer-demo.json)
- La consulta OSV de 64 paquetes versionados de crates.io devolvió cero advisories al corte. Cargo metadata mostró licencias permisivas o alternativas permisivas, con términos de terceros por conservar al distribuir. La consulta cubre el lockfile Rust. La revisión de componentes C embebidos y la SBOM quedan pendientes.
- El control plane completó la tarea de integración en CHEC-0b0ff32ca2fa4235b4e0502bbadbb1ee. Se sustituyó el primer contrato de Observer porque había asignado capacidad unit a una prueba que lanza procesos reales. El contrato sucesor exigió evidencia integration y añadió concurrencia como criterio explícito.

## Dashboard e instalación de adk 3.0.0-alpha.2

- En Chrome sobre Windows nativo, la demo mostró tres sesiones y dieciocho eventos sintéticos. Se comprobó la selección de una sesión con seis eventos y la apertura del detalle de procedencia y consumo.
- Diez pruebas de integración pasaron en Ubuntu x64 bajo WSL2. Cubren autenticación y origen local de la API, navegación paginada, lectura durante una transacción de escritura, cantidades exactas, protección de archivos ajenos e importación atómica.
- Los paquetes x64 de Windows y Linux pasaron instalación por usuario, repetición de la instalación, arranque y desinstalación dejando intacto el almacén. La prueba de Windows se ejecutó con el binario nativo, y la de Linux en Ubuntu bajo WSL2. El paquete de macOS sigue pendiente de verificación en un equipo nativo.
- La tarea de dashboard e instalación quedó completada en CHEC-e38ba8c50da34b24aeb573907f56dac0. La integración con sesiones reales y las mediciones de sobrecarga permanecen en ADK3-120 y ADK3-140.

## Consola Observer y lector de Codex en la rama WIP

- Pasaron 13 pruebas de integración Rust, Clippy y la compilación de Windows x64. Los casos cubren cantidades exactas, orden de origen, línea base previa a filtros, replay con otra hora de recepción, conflictos, privacidad y reanudación de un rollout. Los cinco casos de caracterización v2 volvieron a pasar.
- Playwright en Chromium sobre Windows verificó las seis vistas, el detalle de sesión, la búsqueda, los filtros, la paginación, la navegación por teclado del inspector, la exportación JSONL y la persistencia de tema y densidad. La prueba comprobó una vista de 390 px, pausa durante una nueva importación y recuperación después de interrumpir la API. Mientras la vista estaba en pausa solamente se leyó la revisión para detectar los nuevos eventos. Las capturas de escritorio y móvil se reproducen con `crates/adk/tests/browser.cjs`.
- En Windows, el binario nuevo exportó los dos eventos de un almacén escrito con el binario anterior 3.0.0-alpha.3. El hash del archivo SQLite permaneció igual durante esa lectura. Otra prueba inició el lector con `--follow`, anexó un registro parcial, confirmó que se ignoró hasta completar la línea y reinició el proceso sin volver a insertar eventos.
- Una ejecución aislada de Codex CLI 0.151.0 produjo un rollout real y se detuvo por límite de uso. Observer persistió un evento de sesión seudonimizado y el checksum del archivo fuente permaneció igual. La captura contenía cero muestras de tokens. La prueba de equivalencia de tokens queda pendiente hasta que un turno real complete. [Implementación de replay de Codex 0.151.0](https://github.com/openai/codex/blob/rust-v0.151.0/codex-rs/app-server/src/request_processors/token_usage_replay.rs)
- Integridad reportó cero hallazgos y cero pruebas retiradas. OSV reportó cero coincidencias para las 108 entradas versionadas de crates.io del lockfile. Se conserva el alcance de cada verificación en el [registro de ejecuciones](evidence/RUNS.json).

La consola y el adaptador permanecen experimentales. El repositorio protege los workflows de CI y el control plane requiere revisión de los cambios en esa ruta. Se mantiene pendiente el workflow Rust junto con Claude Code, la sobrecarga del runtime, la validación prolongada y las verificaciones de accesibilidad con lectores de pantalla.

## Rollouts reales de Codex

- El lector acepta rollouts de Codex CLI 0.151.0 a 0.173.x después de comprobar que los registros `session_meta` y `token_count` tienen la misma forma en ese intervalo. Rechaza otras versiones con un error explícito.
- `adk observe-codex --sessions-dir` importa una vez cada rollout de la carpeta de sesiones, y `adk ui --watch-codex` incorpora las sesiones nuevas mientras la consola está abierta. Cada sesión se asigna a su proyecto por el nombre del repositorio o de la carpeta de trabajo, sin conservar rutas ni URLs remotas.
- Con las sesiones locales del autor, Observer importó 11 rollouts con 11 eventos de sesión y 13.888 observaciones de consumo. Nueve líneas superaron el límite de 1 MiB por registro y se descartaron según lo previsto. Todavía no se ha comparado la suma persistida con el acumulado final que reporta cada rollout.

| Herramienta y comando | Código | Hora UTC | Artefacto bajo TEMP, carpeta adk3-upstream-audit | SHA-256 del artefacto |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T16:18:29.257421407Z | `observer-codex-rollouts-rust.txt` | `3d8ffd20fc328c76ad7a820019900f3aa83aef338d882d1e1ae661d8cc34ba39` |
| Clippy `cargo clippy --locked --all-targets --manifest-path crates/adk/Cargo.toml -- -D warnings` | 0 | 2026-12-05T16:18:30.212513201Z | `observer-codex-rollouts-clippy.txt` | `2230466a470e2645b36d567d4acdcf732ca159feb274adfaeb8b8770d51b1e21` |

## Claude Code y totales de Codex con datos reales

- Lector de Claude Code: acepta transcripciones de las versiones 2.1.209 a 2.1.x. Con las transcripciones locales del autor, 60.205 respuestas de la API quedaron registradas una sola vez cada una, aunque Claude Code las escribe en varios registros y las sesiones reanudadas las copian. Frente a un recuento independiente en Python, la diferencia fue del −0,0135 % en tokens de entrada, del −0,0101 % en salida, del −0,0136 % en lecturas de caché y del −0,0018 % en escrituras de caché. La diferencia corresponde a la sesión que seguía escribiendo durante la comparación y a 48 respuestas cuyas copias no coinciden.
- Totales de Codex: Observer omitía la primera observación de cada serie acumulativa. Ahora, cuando un rollout abre un hilo nuevo, registra una línea base en cero marcada como `INFERRED`. Los rollouts reanudados, que traen `history_base`, siguen sumando sobre el acumulado anterior. Las ocho sesiones reales coinciden exactamente con el último total que reporta Codex en entrada, salida, entrada en caché y razonamiento.
- Recuperación: una prueba mata una importación con datos parcialmente guardados y la reanuda. El resultado coincide en eventos y totales con una importación sin interrupción. El almacén usa WAL, y una apertura de solo lectura recupera el journal que deja un proceso detenido.
- Importación continua: un archivo que no se puede leer en ese momento, o un almacén bloqueado, se reintenta en el siguiente recorrido en lugar de descartarse. Lo motivó un fallo transitorio de acceso de WSL a `/mnt/c` que había detenido la importación de todos los rollouts.
- Proyectos: cada transcripción de Claude Code se asigna a la carpeta donde empieza. Los worktrees bajo `.claude/worktrees` y `.codex/worktrees` cuentan como su repositorio.
- Entorno: los reinicios de WSL dejaron binarios recién compilados sin cabecera ELF y artefactos incrementales corruptos. Antes de ejecutar las pruebas se eliminaron, y las pruebas se repitieron.
- Sobrecarga, medida con el almacén real de 255.538 eventos: binario Linux x64 en WSL2, transcripciones leídas a través de `/mnt/c` y dashboard con los dos importadores en seguimiento.

| Medida | Resultado | Objetivo |
| --- | --- | --- |
| Binario release | 6,2 MB | ≤ 50 MB |
| `adk status`, 50 ejecuciones | p50 4,0 ms, p95 4,6 ms | p95 ≤ 100 ms |
| API del dashboard sin cambios en el almacén, 20 peticiones por ruta | p95 ≤ 0,5 ms | p95 ≤ 1 s |
| Primer cálculo tras un cambio: Resumen, sesiones, contexto y filtro por proyecto | 1,9 s, 0,6 s, 0,8 s y 0,8 s | p95 ≤ 1 s |
| Memoria residente del dashboard | 10 a 17 MB | ≤ 50 MB |
| CPU en reposo del dashboard durante 120 s | 0,9 % | ≤ 0,5 % |

- Dos objetivos no se cumplen. Con los ~255.000 eventos, el Resumen tarda 1,9 s en calcularse la primera vez después de cada evento nuevo. La CPU en reposo queda en 0,9 %: incluye importar la sesión activa y comprobar cada 5 s el tamaño y la fecha de unos 290 archivos a través del sistema de archivos 9p de WSL. Por separado, el seguimiento de Codex consume 0,3 %. Sigue pendiente medir con el binario nativo de Windows. Antes de estas mejoras, el Resumen tardaba 17 s y la CPU en reposo era del 3,5 %. Las mejoras fueron el registro WAL, una caché de respuestas por revisión del almacén, el estado de las sesiones calculado en una sola pasada y omitir los archivos que no cambian.

| Herramienta y comando | Código | Hora UTC | Artefacto bajo TEMP, carpeta adk3-upstream-audit | SHA-256 del artefacto |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T18:35:02.878723931Z | `observer-claude-rust.txt` | `79979d04d8b51b9144c2f8b73a6cf387a575cd8be576a330553db9cadde67aba` |
| Clippy `cargo clippy --locked --all-targets --manifest-path crates/adk/Cargo.toml -- -D warnings` | 0 | 2026-12-05T18:35:15.959999166Z | `observer-claude-clippy.txt` | `8950be1e8f4499f41b8e38ef15f09a0e2671be53a43aa5dec4d794320908881d` |
| Rustfmt `cargo fmt --check --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T18:35:16.510951014Z | `observer-claude-fmt.txt` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| Python `measure.py` con el binario release y el dashboard en el puerto 8787 | 0 | 2026-12-05T18:35:16.741921573Z | `observer-claude-overhead.json` | `6978208d743a80a70394efa954e4a5811e2405bd5b1ebbee7ee41be8513c0ab9` |

Playwright con Chromium sobre Windows ejecutó `crates/adk/tests/browser.cjs` contra el binario Linux y terminó con «Observer browser checks passed.»


## Revisión visual de la consola Observer

- Se comparó el Resumen anterior y el nuevo en Chromium para Windows a 1280 y 1440 píxeles, en claro y oscuro, con la demostración y con el almacén vacío. Las sesiones recientes con datos quedaron dentro del primer viewport de escritorio. También se verificó la ausencia de desbordamiento horizontal en la vista móvil a 390 píxeles.
- Playwright verificó el selector de series del Resumen, los estados vacíos, la selección de la sesión, sus pestañas y el inspector fijo. Cubrió también el gráfico de una sola observación, el ordenamiento y los flujos de filtros, exportación, pausa y reconexión.
- Pasaron 13 pruebas de integración Rust, Clippy y la compilación de Windows x64. La prueba de sesiones verifica los cursores para orden por incorporación, recuento de eventos e identificador. [Registro de ejecuciones](evidence/RUNS.json)

## Vistas del proyecto

La consola muestra el plan y la evidencia incluidos en la compilación. Actividad y Consumo reciben telemetría del almacén en uso. El Gantt representa dependencias por pasos. Los estados, las obligaciones y los resultados de salida se muestran como registros de sus respectivas fuentes.

| Herramienta y comando | Código | Hora UTC | Artefacto bajo TEMP, carpeta adk3-upstream-audit | SHA-256 del artefacto |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T00:46:57.8467263Z | `observer-workspace-rust.txt` | `c8ca387647eca0fad7abe9787f4c59b66a330271408e5e14b438b904c949f7a5` |
| Cargo y llvm-mingw `cargo build --release --locked -j 2 --target x86_64-pc-windows-gnullvm --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T00:48:17.5606931Z | `observer-workspace-windows.txt` | `6b6b6da4744b35fd97d659088c60460b5f18fe20380515af63f7dd39e7b5b674` |
| Playwright con Chromium `node crates/adk/tests/browser.cjs` | 0 | 2026-12-05T00:48:30.6344120Z | `observer-workspace-browser.txt` | `5b5f2495d2cbc756a7ccd9f5f7a256af45b38ece0d9888c7df5d19d460a20141` |

La suite Rust verificó la autenticación del plan y la proyección de evidencias. Chromium recorrió las nuevas vistas, desplegó una fase del Gantt, abrió el historial de una tarea y comprobó el desglose por adaptador. Con un fixture local se verificó que una tarea recibe el evento con su ID exacto y excluye eventos con un identificador de prefijo similar.

## Pulido de componentes

En Chromium para Windows se inspeccionaron las tarjetas, filtros y tablas del Resumen, el tablero Kanban en ambos temas, el detalle de tarea y el inspector de eventos. La suite recorrió los estados de carga y del almacén vacío, los flujos del inspector y la navegación con una anchura de 390 píxeles. Las capturas de escritorio se tomaron a 1280 y 1440 píxeles. En el inspector, las propiedades se desplazan dentro del panel y las acciones ocupan un bloque propio.

| Herramienta y comando | Código | Hora UTC | Artefacto en TEMP, carpeta adk3-upstream-audit | SHA-256 |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T00:59:05.9750446Z | `observer-componentes-rust.txt` | `25f81749f1f9b049b6713edd6ff618dcb4609a0a8118405b1f4b955b1247f87d` |
| Cargo y llvm-mingw `cargo build --release --locked -j 2 --target x86_64-pc-windows-gnullvm --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T00:59:09.9061744Z | `observer-componentes-windows.txt` | `7abeb4dc96b77a9edefcce95dcd27c38007363db5f8688e51d26650f76d40945` |
| Playwright con Chromium `node crates/adk/tests/browser.cjs` | 0 | 2026-12-05T00:59:23.0444685Z | `observer-componentes-browser.txt` | `5b5f2495d2cbc756a7ccd9f5f7a256af45b38ece0d9888c7df5d19d460a20141` |

## Navegación, búsqueda y recuperación

Chromium para Windows comprobó la búsqueda rápida mediante teclado, la recuperación del foco al cerrar el diálogo o volver de una ficha, los filtros de tareas tras recargar y la restauración de filtros y paginación de Actividad al usar Atrás. También verificó el restablecimiento de una consulta vacía, el reintento tras una desconexión y el cierre del menú móvil al elegir una página.

| Herramienta y comando | Código | Hora UTC | Artefacto en TEMP, carpeta adk3-upstream-audit | SHA-256 |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T01:15:30.8396262Z | `observer-ux-rust.txt` | `5cb4a7ff7980e9899ddf4c56699ee391db1ed59f8841fa420bcd43122e69b687` |
| Cargo y llvm-mingw `cargo build --release --locked -j 2 --target x86_64-pc-windows-gnullvm --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T01:15:34.9301518Z | `observer-ux-windows.txt` | `de18e8ec92e919476317afd0d32ae4a6f0f53cf9b696af804d61a7ccda28c853` |
| Playwright con Chromium `node crates/adk/tests/browser.cjs` | 0 | 2026-12-05T01:15:48.2121805Z | `observer-ux-browser.txt` | `5b5f2495d2cbc756a7ccd9f5f7a256af45b38ece0d9888c7df5d19d460a20141` |
