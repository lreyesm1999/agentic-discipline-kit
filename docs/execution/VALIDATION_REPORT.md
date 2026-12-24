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
- La medición de sobrecarga de esta entrega se repitió tras las mejoras de la sección siguiente, que reemplazó su artefacto.

| Herramienta y comando | Código | Hora UTC | Artefacto bajo TEMP, carpeta adk3-upstream-audit | SHA-256 del artefacto |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T18:35:02.878723931Z | `observer-claude-rust.txt` | `79979d04d8b51b9144c2f8b73a6cf387a575cd8be576a330553db9cadde67aba` |
| Clippy `cargo clippy --locked --all-targets --manifest-path crates/adk/Cargo.toml -- -D warnings` | 0 | 2026-12-05T18:35:15.959999166Z | `observer-claude-clippy.txt` | `8950be1e8f4499f41b8e38ef15f09a0e2671be53a43aa5dec4d794320908881d` |
| Rustfmt `cargo fmt --check --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T18:35:16.510951014Z | `observer-claude-fmt.txt` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

Playwright con Chromium sobre Windows ejecutó `crates/adk/tests/browser.cjs` contra el binario Linux y terminó con «Observer browser checks passed.»

## Rendimiento del Observer en WSL y Windows

- Esquema 2 del almacén: una tabla `facts` guarda los campos que el dashboard filtra, agrupa y suma, copiados de cada evento al insertarlo. Las consultas ya no analizan el JSON de cada evento ni leen las cargas que no muestran. Un almacén de esquema 1 se actualiza la primera vez que se abre. Con los 255.678 eventos reales tardó 1,5 s en WSL y 10 s en Windows, y el archivo pasó de 231 MB a 302 MB.
- Mismo resultado: el binario del commit `af3547e`, sobre el almacén de esquema 1, y el nuevo, sobre una copia actualizada, devolvieron exactamente lo mismo en 11 rutas de la API, con filtros por proyecto, sesión, origen, tipo, fecha, errores y búsqueda de texto.
- Seguidores: una carpeta se vuelve a listar solo cuando cambia su contenido. Las carpetas y los archivos sin cambios durante 10 minutos se revisan una vez por minuto, así que una sesión nueva en una carpeta inactiva puede tardar hasta un minuto en aparecer.
- Medición con los datos reales, el dashboard en marcha y los dos seguidores activos. El primer cálculo es la primera petición tras arrancar el dashboard, sin respuestas en caché. En Windows se usó el binario nativo sobre una copia del almacén, siguiendo las mismas carpetas.

| Medida | WSL2, Linux x64 | Windows 11 nativo | Objetivo |
| --- | --- | --- | --- |
| Binario release | 6,2 MB | 5,9 MB | ≤ 50 MB |
| `adk status`, 50 ejecuciones, p95 | 4,8 ms | 21,0 ms | ≤ 100 ms |
| API sin cambios en el almacén, 20 peticiones, p95 | ≤ 0,6 ms | 1,5 ms | ≤ 1 s |
| Primer cálculo del Resumen | 0,38 s, antes 1,87 s | 0,59 s | ≤ 1 s |
| Primer cálculo de sesiones ordenadas por eventos | 0,18 s, antes 0,57 s | 0,32 s | ≤ 1 s |
| Primer cálculo de una búsqueda de texto | 0,58 s, antes 1,59 s | 0,93 s | ≤ 1 s |
| Memoria del dashboard | 10 a 17 MB | 14 a 22 MB | ≤ 50 MB |
| CPU en reposo durante 120 s | 0,11 %, antes 0,90 % | 0,09 % | ≤ 0,5 % |

- Windows: las pruebas, compiladas para `x86_64-pc-windows-gnullvm` y ejecutadas en Windows nativo, pasaron todas en 4 de 4 ejecuciones (26 pruebas).
- Entorno: en WSL, la primera ejecución de un binario recién enlazado falló 3 veces de unas 8 con memoria corrupta, y `rustc` terminó con SIGSEGV dos veces. No hay código `unsafe` en el paquete. El mismo día Windows se detuvo con pantallas azules de códigos distintos (`0x0A`, y antes `0x1E`, `0x50` y `0x20001`), la máquina virtual de WSL se cayó tres veces y Git Credential Manager terminó con `AccessViolationException`. El patrón apunta a memoria inestable en el equipo de pruebas, no al Observer; la causa no está confirmada.
- Pendiente: medir en macOS. La prueba de navegador con el esquema 2 pasó (ver [uso prolongado](#uso-prolongado-del-observer)).

| Herramienta y comando | Código | Hora UTC | Artefacto bajo TEMP, carpeta adk3-upstream-audit | SHA-256 del artefacto |
| --- | --- | --- | --- | --- |
| Cargo `cargo test --locked --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T19:52:15.688032149Z | `observer-perf-rust.txt` | `66dc805a1ee951dc304133ad958a00b09d538c6355bce4cbb9854aa828f98e0d` |
| Clippy `cargo clippy --locked --all-targets --manifest-path crates/adk/Cargo.toml -- -D warnings` | 0 | 2026-12-05T19:52:31.350160434Z | `observer-perf-clippy.txt` | `bca834d21215b3598bc62cc8b33d89bbc2393e5922deaf142b0b13c60a1ed3c5` |
| Rustfmt `cargo fmt --check --manifest-path crates/adk/Cargo.toml` | 0 | 2026-12-05T19:52:32.090762130Z | `observer-perf-fmt.txt` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| Python `same.py`, binario de `af3547e` frente al nuevo sobre copias del almacén real | 0 | 2026-12-05T19:52:32.556773201Z | `observer-perf-same.txt` | `e24e522526604422f763227e419a3715e250b71f06c30f6beb9fb2b8fc08bac3` |
| Python `measure.py` con el binario release en WSL y el dashboard en el puerto 8787; hora de escritura | 0 | 2026-12-05T19:51:38.324523800Z | `observer-claude-overhead.json` | `86c24b1f6ebf28e5fec0812ddde28c71c7a178e72e7c2dabdea3a9af0e0cd007` |
| PowerShell `measure-windows.ps1` con el binario nativo de Windows; hora de escritura | 0 | 2026-12-05T19:49:27.386353400Z | `observer-windows-overhead.json` | `71b24f53cc69d4105526ac51873d95b519f2ba758ea5d87254a951bd2453c008` |
| Pruebas compiladas para Windows y ejecutadas en Windows nativo; hora de escritura | 0 | 2026-12-05T19:52:11.022823000Z | `observer-windows-tests.txt` | `65209201ba45f22be41f4081877f81b6b0993e9752ff65115c0acde9d31e6eae` |


## Uso prolongado del Observer

ADK3-141. El dashboard, con el binario release que registra la causa de cada lectura fallida, siguió durante 60 minutos las carpetas reales de Codex y Claude Code sobre una copia del almacén real, mientras varias sesiones de Claude Code trabajaban en paralelo. Un muestreador consultó cada minuto la CPU y la memoria del proceso, `/api/v1/context` y `/api/v1/sessions`, y el retraso entre la última escritura de un archivo de sesión y la última señal que muestra el dashboard. Al terminar, esperó 90 s, importó desde cero las dos carpetas en un almacén limpio y comparó los identificadores de evento.

| Medida | Resultado | Objetivo |
| --- | --- | --- |
| Duración y muestras | 60 min, 59 muestras, 737 eventos nuevos | — |
| Eventos perdidos frente a una importación desde cero | 0 de 259.528 | 0 |
| Respuestas HTTP fallidas | 0 | 0 |
| CPU media del proceso, con ingestión activa | 0,39 % (p50 0,1 %, p95 0,9 %) | ≤ 0,5 % en reposo |
| Memoria | 13,4 MB (pico 16,1 MB) | ≤ 50 MB |
| `/api/v1/context` y `/api/v1/sessions`, p95 | 155 ms y 197 ms | ≤ 1 s |
| Retraso de Claude Code, p50 y p95 | 8,4 s y 36,1 s | — |

- El retraso máximo, 1.621 s en una sola muestra, no fue una pérdida: la comparación final no encontró eventos ausentes. La medida compara la hora de escritura del archivo con la última señal, así que crece cuando una sesión escribe en su transcripción sin nuevas respuestas de la API, por ejemplo mientras ejecuta una herramienta larga. Es la explicación probable; no se comprobó qué archivo fue.
- Un 503 apareció una vez, a los 6 minutos de un primer intento con el binario anterior, que no registraba la causa. No se repitió en 114 minutos de muestreo con el binario nuevo, repartidos en tres intentos; dos de ellos se cortaron a los 28 y 26 minutos por caídas de WSL y de la sesión de trabajo. La causa sigue sin conocerse; el binario nuevo la escribirá en su salida de error si vuelve a ocurrir.
- No hubo sesiones de Codex durante la medición, así que no hay retraso medido para Codex.
- La medición en Windows nativo no se hizo: Microsoft Defender puso en cuarentena el `adk.exe` release recién compilado como `Trojan:Win32/Sabsik.FL.A!ml`, una detección heurística habitual en binarios sin firmar. No se creó ninguna exclusión. Para distribuir el binario en Windows hará falta firmarlo o comunicar el falso positivo. El 2026-12-24 el binario release se volvió a compilar, con y sin datos de versión, y Defender (inteligencia 1.467.151.0) no detectó ninguno de los dos; el que lleva los datos se empaquetó, se instaló con `install.ps1` y abrió la demo. El binario sigue sin firmar.
- Windows nativo: las pruebas compiladas para `x86_64-pc-windows-gnullvm` pasaron todas (39). Las cuatro que limitan el tamaño de archivo con `ulimit` sólo existen en Unix.
- CI: el job `rust` del [PR #50](https://github.com/lreyesm1999/agentic-discipline-kit/pull/50) ejecuta fmt, clippy y las pruebas en `ubuntu-latest` y `windows-latest`. Pasó en una rama de prueba que combinaba ese PR con este, y el PR se fusionó en `main` el 2026-12-05 con el bypass de administrador, autorizado por el titular, porque cambia una ruta protegida.

| Herramienta y comando | Código | Hora UTC | Artefacto en TEMP, carpeta adk3-upstream-audit | SHA-256 |
| --- | --- | --- | --- | --- |
| Python `sustain.py` (copiado como `observer-sustain.py`), 60 min contra el dashboard en el puerto 8788 | 0 | 2026-12-05T23:29:35Z | `observer-sustain-60m.json` | `5a2d03d6454e811fa331712d3db7c220f28b4ec6713aff8438d11eec9a04a241` |
| Script del muestreador | — | 2026-12-05T23:34:05Z | `observer-sustain.py` | `761087fb786517c93c11a255f961a51f5a079a5276226659a26928de996d70c9` |
| Pruebas compiladas para Windows y ejecutadas en Windows nativo | 0 | 2026-12-05T22:04:37Z | `observer-windows-tests-2.txt` | `912282939b3cc9f5284da783a3b01a0f37e7fd5ff2654d9bb327bd0d3a6d1d8f` |
| Playwright con Chromium `node crates/adk/tests/browser.cjs`, binario de WSL | 0 | 2026-12-05T22:30:12Z | `observer-404-browser.txt` | `f907e4a01e135652651b0faf3e35ee05970a0c240fb769dbe81b09a53b0bced9` |
| GitHub Actions, job `rust` en la rama de prueba | 0 | 2026-12-05T21:09Z | [ejecución 47569530428](https://github.com/lreyesm1999/agentic-discipline-kit/actions/runs/47569530428) | — |

## Línea base pareada con y sin Observer

ADK3-004. La misma petición mínima a Codex (`codex exec`, CLI 0.151.0, modelo `gpt-5.6-luna` con razonamiento bajo, respuesta de una palabra) se ejecutó 8 veces en bloques con Observer, sin, sin y con, dos por bloque. Con Observer, el dashboard seguía las carpetas reales de Codex y Claude Code. Cada petición usó unos 15.300 tokens de entrada, en parte en caché, y 5 de salida.

| Brazo | Ejecuciones correctas | Tiempo total, mediana | Todas las ejecuciones |
| --- | --- | --- | --- |
| Con Observer | 4 de 4 | 4,13 s | 14,32; 4,01; 4,60; 4,13 s |
| Sin Observer | 4 de 4 | 3,80 s | 10,88; 5,14; 3,79; 3,80 s |

- La mediana con Observer es un 8,7 % mayor, pero la dispersión dentro de cada brazo, dominada por la latencia de la API, es varias veces mayor que esa diferencia. Con 4 ejecuciones por brazo el resultado no es concluyente en ningún sentido: no demuestra ni refuta el objetivo de sobrecarga ≤ 2 %. El consumo de CPU medido del Observer, 0,39 % de media durante una hora, sugiere que su efecto local es pequeño, pero eso no sustituye a la medida pareada.
- Resolver una diferencia del 2 % con esta variabilidad exige muchas más ejecuciones. Se limitó a 8 para no gastar demasiados tokens, como pidió el titular.
- Claude Code no se pudo usar: la CLI 2.1.251 del PATH tenía la sesión OAuth caducada.

| Herramienta y comando | Código | Hora UTC | Artefacto en TEMP, carpeta adk3-upstream-audit | SHA-256 |
| --- | --- | --- | --- | --- |
| PowerShell `baseline.ps1 -PerBlock 2` con `codex exec` | 0 | 2026-12-05T23:41:58Z | `observer-paired-baseline.json` | `8cbaf076713142164716231c8772e01c57d812df29c11c5e3ca9cbc3f0aa21b8` |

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
