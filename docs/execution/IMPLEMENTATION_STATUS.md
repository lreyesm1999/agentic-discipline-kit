# Estado de implementación

| Parte | Estado | Alcance |
| --- | --- | --- |
| Investigación competitiva y científica | IMPLEMENTED | Primer corte documentado. Pendientes en [próximos pasos](NEXT_ACTIONS.md). |
| Auditoría de fuente y revisión de licencias | IMPLEMENTED | Cuatro repositorios inspeccionados. Inteligencia propietaria. Pendientes de procedencia, historial y madurez. |
| Caracterización v2 | TESTED | Casos ejecutados según [validación](VALIDATION_REPORT.md). No equivale al oráculo completo. |
| Arquitectura, schema candidato y grafo de tareas | PLANNED | Decisiones propuestas, con criterios de reconsideración. |
| Observer Rust | EXPERIMENTAL | CLI local de importación explícita, SQLite y exportación. Seis tests de integración y una demostración sintética en Linux x64 bajo WSL2. [Uso](../../crates/adk/README.md) |
| Dashboard e instaladores por usuario | EXPERIMENTAL | `adk ui` abre la vista local embebida. Paquetes x64 probados en Windows nativo y Ubuntu bajo WSL2. macOS sigue por validar. |
| Adaptadores y sobrecarga de Observer | PLANNED | Captura real de Codex y Claude Code, retención bajo carga y medición de CPU, memoria y latencia. |
| Assurance Rust, Knowledge, Skills y eficiencia | PLANNED | Ver [tareas](TASKS.json). |
| Licencia para integrar código de Intelligence | BLOCKED | Requiere licencia compatible. |

La Fase 0 está abierta. Las verificaciones y limitaciones se registran en [VALIDATION_REPORT.md](VALIDATION_REPORT.md).
