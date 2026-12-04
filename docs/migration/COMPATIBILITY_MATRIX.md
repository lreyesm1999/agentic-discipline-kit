# Compatibilidad

| Superficie | Evidencia actual | Criterio de migración |
| --- | --- | --- |
| agentic y agentic-discipline | Definidos en pyproject. El ejecutable global de este host no resolvió el paquete. | Conservar las entradas Python. Probar la interfaz Rust en paralelo. |
| API y MCP v2 | Implementados. Ver cobertura de ejecución en [validación](../execution/VALIDATION_REPORT.md). | Comparar negociación, errores, JSON y límites de escritura. |
| Control plane y evidencias | SQLite y artefactos locales. | Snapshot restaurable y equivalencia antes de cambiar autoridad. |
| SkillMesh | Catálogo y lockfile v1. | Reproducción de aliases, dependencias, overrides, conflictos y rollback. |
| LatticeLog | Fixtures .llog v0.1–v0.3 en checkout. | Validar tramas válidas, corruptas, duplicadas y lectura cruzada. |
| Agentes | Capacidades documentadas en [estado del arte](../research/STATE_OF_THE_ART.md). | Probar versiones fijadas en sesiones reales y fixtures anonimizados. |
| Plataformas | Este corte usa Windows x64. | CI nativa en Windows, macOS y Linux, x64 y ARM64 según artefacto. |
