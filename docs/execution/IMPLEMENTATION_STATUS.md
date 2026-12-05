# Estado de implementación

| Parte | Estado | Alcance |
| --- | --- | --- |
| Investigación competitiva y científica | IMPLEMENTED | Huecos prioritarios cerrados con fuentes primarias; SpecGov identificado. Falta confirmar a qué SDLC se refiere el encargo. [Cierre](../research/GAP_CLOSURE.md) |
| Auditoría de fuente y revisión de licencias | IMPLEMENTED | Historial completo y procedencia por paquete de los cuatro repositorios. Inteligencia propietaria. Gitleaks no encontró secretos reales en el historial completo. Pendiente la verificación de firmas. [Procedencia](../migration/SOURCE_PROVENANCE.md) |
| Caracterización v2 | TESTED | 139 vectores JSON portables de autoridad, vigencia de evidencia y transiciones, con su ejecutor. Son el oráculo de regresión para portar el runtime. [Evidencia](evidence/ADK3-003.md) |
| Arquitectura, schema candidato y grafo de tareas | IMPLEMENTED | Arquitectura aprobada por el titular el 2026-12-05 ([decisiones](DECISION_LOG.md)). Falta la línea base pareada con y sin Observer. |
| Observer Rust | EXPERIMENTAL | SQLite con registro WAL, recuperación tras una interrupción y una tabla de campos para consultas rápidas (esquema 2, actualización automática), replay idempotente y sumas por intervalo para contadores acumulativos, con reinicios por proveedor y lecturas ambiguas del mismo instante reportadas. Copia antes de actualizar un almacén antiguo y escrituras sin espacio que no avanzan el cursor ([evidencia](evidence/ADK3-111-112.md)). Exportación completa por streaming con `--all`. [Uso](../../crates/adk/README.md) |
| Consola Observer | EXPERIMENTAL | Resumen, Sesiones, Actividad, Consumo, Agentes y Ajustes consumen la API local. El detalle de sesión enlaza su línea de tiempo y consumo diario. Teclado, semántica para lectores de pantalla y traducciones completas verificadas por tests ([evidencia](evidence/ADK3-131.md)). El detalle de sesión muestra tiempo, recursos y salud con consultas acotadas, y marca como desconocido lo que la fuente no establece ([evidencia](evidence/ADK3-132.md)). Codex y Claude Code no emiten duraciones de turnos ni herramientas. Pendiente una prueba con un lector de pantalla real. |
| Adaptador Codex | TESTED | Lee rollouts de Codex CLI 0.151.0 a 0.173.x con cursor transaccional, importa la carpeta de sesiones y las sesiones nuevas mientras la consola está abierta, y asigna cada sesión a su proyecto por nombre. Los totales de las ocho sesiones reales coinciden con el último acumulado que reporta Codex. |
| Adaptador Claude Code | EXPERIMENTAL | Lee transcripciones de Claude Code 2.1.209 a 2.1.x, incluidas las de subagentes, y cuenta cada respuesta de la API una sola vez. Con 60.205 respuestas reales, los totales difieren menos de un 0,02 % de un recuento independiente. |
| Recursos e instaladores | EXPERIMENTAL | Sobrecarga y una hora de uso prolongado medidas con el almacén real en [validación](VALIDATION_REPORT.md): sin eventos perdidos ni respuestas fallidas. Pendientes el paquete macOS, la firma del binario de Windows y una medición con sesiones de Codex activas. |
| Assurance Rust, Knowledge, Skills y eficiencia | PLANNED | Ver [tareas](TASKS.json). |
| Licencia para integrar código de Intelligence | BLOCKED | Requiere licencia compatible. |

La Fase 0 está abierta. Las verificaciones y limitaciones se registran en [VALIDATION_REPORT.md](VALIDATION_REPORT.md).
