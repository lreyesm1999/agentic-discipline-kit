# Oportunidades técnicas

- **Sesión a resultado.** Correlacionar sólo con identificadores comprobables. La vista debe mostrar evidencia caducada y casos sin atribución. Aceptación: una sesión sintética puede reconstruirse con huecos explícitos. [OpenTelemetry GenAI](https://github.com/open-telemetry/semantic-conventions-genai)
- **Almacenamiento sustituible.** Medir SQLite incorporado para inserción idempotente, consultas simples y restauración. Mantener un contrato de persistencia pequeño. Evaluar LatticeLog con las mismas pruebas de cola parcial, compactación y recuperación. [SQLite WAL](https://www.sqlite.org/wal.html) · [SQLite Backup](https://www.sqlite.org/backup.html)
- **Prueba incremental conservadora.** Vincular los resultados a contenido, configuración, verificador, contrato, política y entorno. Medir selección contra replay completo. [Ekstazi](https://users.ece.utexas.edu/~gligoric/papers/GligoricETAL15Ekstazi.pdf)
- **Evaluación pareada de contexto y skills.** Mantener fija la tarea, modelo, harness y verificador. Publicar resultados por configuración y dejar el mecanismo desactivable. [SkillsBench](https://arxiv.org/abs/2602.12670) · [SWE-Skills-Bench](https://arxiv.org/abs/2603.15401)

Consulta: 2026-12-04. Confianza media en las decisiones de diseño. Aceptación, rendimiento e interoperabilidad requieren pruebas locales.
