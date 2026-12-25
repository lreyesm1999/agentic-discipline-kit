# Auditoría de repositorios

Corte: 2026-12-04. El código localizado es evidencia de implementación. Las ejecuciones se enumeran en el [informe de validación](../execution/VALIDATION_REPORT.md). El historial completo, la procedencia por paquete y las restricciones de licencia de cada pin están en [procedencia de fuentes](SOURCE_PROVENANCE.md), y la calificación ampliada de LatticeLog en [su informe](LATTICELOG_QUALIFICATION.md).

| Repositorio | Revisión examinada | Licencia |
| --- | --- | --- |
| Agentic Discipline Kit | 2a78554fef098e278a9966a2abe3d6518a500d97, versión declarada 2.1.0, nueve commits después del tag v2.1.0 | MIT |
| Agentic Intelligence Kit | 2be61585cbc40348ed691de2659ce342da8391d6 | Propietaria según LICENSE; MIT al integrarse en ADK, desde `c888bb0`, por decisión del titular |
| SkillMesh | 3b5ee01527126d80dcf3c07f93082ecbef24b961, v1.1.0 | LICENSE MIT, repositorio privado |
| LatticeLog | 830bc093129b5c92c8c807cee6d80dbe9180425b, referencia local de origin/main, y 565b78834f68d2129459fc922be8e4d0ca672800, rama de trabajo | MIT |

**Discipline.** Codebase-memory situó el camino de verificación en control/verification.py, y Plane.checkpoint y assurance.resolver.resolve como puntos de preservación. Control mantiene contratos, política, leases, checkpoints, workspaces, pruebas y proyecciones de conocimiento. acceptance.py, requirements.py y risk.py cubren IR, trazabilidad y clasificación. integrity.py y quality.py cubren protección y gates, incluido alcance diferencial de mutación. La CLI, la API y MCP stdio tienen contratos observables distintos.

**Intelligence.** Se localizaron grafo y procedencia, compilación de contexto, firewall, contradicciones, impacto, ranking de preguntas, presupuestos y exportación. El presupuesto funciona como lógica local. La revisión no confirmó adaptadores de investigación externa ni proveedores LLM ejecutables. Cualquier reutilización de implementación, fixtures o plantillas requiere una licencia compatible. El puente de ADK ya tiene sus propias pruebas.

**SkillMesh.** El checkout tiene 53 paquetes. El motor TypeScript implementa presets, aliases, dependencias, resolución de conflictos, lockfiles, overrides, varios destinos, plan, respaldo, restauración tras errores y auditoría de contexto por estimación de caracteres. Falta calificar recuperación tras terminar el proceso entre escrituras y concurrencia. La licencia del repositorio no acredita por sí sola la procedencia de cada paquete.

**LatticeLog.** llog-scan expone biblioteca Rust y binarios con funciones piloto. El código contiene catálogo, índices, registros, lectura, recuperación, backup, reescritura, consola, MCP, exportación OTLP e instaladores. Hay muestras .llog válidas y corruptas. No se ha calificado la biblioteca interna como dependencia estable. Para toda integración usar el [plan de migración](MIGRATION_PLAN.md) y mantener el ciclo de LatticeLog independiente.
