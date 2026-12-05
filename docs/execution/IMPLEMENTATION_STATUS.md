# Estado de implementación

| Parte | Estado | Alcance |
| --- | --- | --- |
| Investigación competitiva y científica | IMPLEMENTED | Primer corte documentado. Pendientes en [próximos pasos](NEXT_ACTIONS.md). |
| Auditoría de fuente y revisión de licencias | IMPLEMENTED | Cuatro repositorios inspeccionados. Inteligencia propietaria. Pendientes de procedencia, historial y madurez. |
| Caracterización v2 | TESTED | Casos ejecutados según [validación](VALIDATION_REPORT.md). No equivale al oráculo completo. |
| Arquitectura, schema candidato y grafo de tareas | PLANNED | Decisiones propuestas, con criterios de reconsideración. |
| Observer Rust | EXPERIMENTAL | SQLite, replay idempotente y sumas por intervalo para contadores acumulativos. Exportación completa por streaming con `--all`. [Uso](../../crates/adk/README.md) |
| Consola Observer | EXPERIMENTAL | Resumen, Sesiones, Actividad, Consumo, Agentes y Ajustes consumen la API local. El detalle de sesión enlaza su línea de tiempo y consumo diario. Pendientes los intervalos de herramientas, los recursos, las traducciones y la verificación con lectores de pantalla. |
| Adaptador Codex | EXPERIMENTAL | Lee rollouts de Codex CLI 0.151.0 a 0.173.x con cursor transaccional, importa la carpeta de sesiones y las sesiones nuevas mientras la consola está abierta, y asigna cada sesión a su proyecto por nombre. Falta comparar los tokens persistidos con los totales que reporta Codex. |
| Claude Code, recursos e instaladores | PLANNED | Adaptador Claude Code, sobrecarga de CPU, memoria y latencia, retención bajo carga y paquete macOS pendientes de calificación. |
| Assurance Rust, Knowledge, Skills y eficiencia | PLANNED | Ver [tareas](TASKS.json). |
| Licencia para integrar código de Intelligence | BLOCKED | Requiere licencia compatible. |

La Fase 0 está abierta. Las verificaciones y limitaciones se registran en [VALIDATION_REPORT.md](VALIDATION_REPORT.md).
