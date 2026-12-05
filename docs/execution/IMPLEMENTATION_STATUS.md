# Estado de implementación

| Parte | Estado | Alcance |
| --- | --- | --- |
| Investigación competitiva y científica | IMPLEMENTED | Primer corte documentado. Pendientes en [próximos pasos](NEXT_ACTIONS.md). |
| Auditoría de fuente y revisión de licencias | IMPLEMENTED | Cuatro repositorios inspeccionados. Inteligencia propietaria. Pendientes de procedencia, historial y madurez. |
| Caracterización v2 | TESTED | Casos ejecutados según [validación](VALIDATION_REPORT.md). No equivale al oráculo completo. |
| Arquitectura, schema candidato y grafo de tareas | PLANNED | Decisiones propuestas, con criterios de reconsideración. |
| Observer Rust | EXPERIMENTAL | SQLite con registro WAL, recuperación tras una interrupción y una tabla de campos para consultas rápidas (esquema 2, actualización automática), replay idempotente y sumas por intervalo para contadores acumulativos. Exportación completa por streaming con `--all`. [Uso](../../crates/adk/README.md) |
| Consola Observer | EXPERIMENTAL | Resumen, Sesiones, Actividad, Consumo, Agentes y Ajustes consumen la API local. El detalle de sesión enlaza su línea de tiempo y consumo diario. Pendientes los intervalos de herramientas, los recursos, las traducciones y la verificación con lectores de pantalla. |
| Adaptador Codex | TESTED | Lee rollouts de Codex CLI 0.151.0 a 0.173.x con cursor transaccional, importa la carpeta de sesiones y las sesiones nuevas mientras la consola está abierta, y asigna cada sesión a su proyecto por nombre. Los totales de las ocho sesiones reales coinciden con el último acumulado que reporta Codex. |
| Adaptador Claude Code | EXPERIMENTAL | Lee transcripciones de Claude Code 2.1.209 a 2.1.x, incluidas las de subagentes, y cuenta cada respuesta de la API una sola vez. Con 60.205 respuestas reales, los totales difieren menos de un 0,02 % de un recuento independiente. |
| Recursos e instaladores | PLANNED | Sobrecarga medida con el almacén real en [validación](VALIDATION_REPORT.md). Pendientes la retención bajo carga, el uso prolongado y el paquete macOS. |
| Assurance Rust, Knowledge, Skills y eficiencia | PLANNED | Ver [tareas](TASKS.json). |
| Licencia para integrar código de Intelligence | BLOCKED | Requiere licencia compatible. |

La Fase 0 está abierta. Las verificaciones y limitaciones se registran en [VALIDATION_REPORT.md](VALIDATION_REPORT.md).
