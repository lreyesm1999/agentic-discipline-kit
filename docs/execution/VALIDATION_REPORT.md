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
