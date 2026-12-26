# Decisiones arquitectónicas

Corte: 2026-12-04. Propuestas para implementación incremental. El titular aprobó explícitamente esta arquitectura (ADR 001 a 015, objetivos de rendimiento y rollback por fase del [plan maestro](MASTER_PLAN.md)) el 2026-12-05, tras revisar un resumen en la conversación de trabajo (ADK3-004).

El 2026-12-05 el titular, dueño de Agentic Intelligence Kit (repositorio privado de su cuenta), decidió unirlo a ADK 3.0 y retirar después ese repositorio, que dejará de tener razón de ser. Esta decisión es la licencia escrita que exigía la auditoría (ADK3-002): el código, los fixtures y el texto de Intelligence pueden incorporarse a ADK bajo MIT en la Fase 3 (ADK3-310). La retirada del repositorio de origen se hará sólo cuando la integración esté verificada y con confirmación expresa del titular. Antes se conservará su historial, porque el pin `2be61585` es la referencia de procedencia. Las fuentes documentales se registran en [investigación](../research/RESEARCH_SOURCES.json).

El 2026-12-24 el titular precisó la decisión anterior:

- **Revisión.** Se integra la rama `codex/v1-intelligence` en `c888bb0799f16c50fe188d5c0deef50f2b59641b`, 49 commits por delante de `2be61585`. La licencia MIT decidida el 2026-12-05 la cubre.
- **Publicación.** ADK recibe solo código filtrado, con su registro de procedencia. El historial de Intelligence y el de SkillMesh no se publican.

Las secciones 12 a 14 del prompt maestro, que citan las tareas de la Fase 3, no están en `MASTER_PROMPT.md`: pertenecen al documento original de la misión (SHA-256 `f30bdf22023c30ca743d1d59e88a53ab4e84a25a11af974f495a2bff065f0c33`), conservado fuera del repositorio. Las referencias «Master prompt §N» de `TASKS.json` se leen contra ese documento.

**Titularidad de SkillMesh (2026-12-24).** El titular confirma que la empresa que figura en el aviso de copyright de SkillMesh es suya y autoriza publicar sus skills bajo la licencia MIT de este repositorio sin nombrarla. Los avisos de terceros se conservan en `registry/NOTICE`.

**Skills con fuentes privadas (2026-12-25).** El titular confirma que las 24 skills de SkillMesh que citaban proyectos privados son suyas y que se pueden publicar. Se incluyen sin nombrar esas fuentes.

**Solo Rust en la 3.0 (2026-12-25).** El titular decide que la 3.0 se publique sin Python. Cambia el ADR 001: Rust deja de ser un piloto en paralelo y pasa a ser la autoridad.

- **Producto.** `agentic` y `agentic-discipline` son dos ejecutables de `crates/cli`. PyPI se queda en la 2.1.0.
- **Paridad.** Cada pieza se compara con Python, y los dos programas de extremo a extremo (`crates/cli/tests/same_as_python.rs`).
- **Orden.** Primero se une la versión en Rust con Python todavía en el árbol. Después, y con permiso expreso del titular, se retira Python. Las pruebas de comparación toman entonces el Python del último commit que lo tuvo, así que no se pierden.
- **Coste.** macOS se queda sin forma de instalar que no sea compilar hasta que haya un ejecutable probado.

| ADR | Problema y alternativas | Decisión y evidencia | Consecuencia, coste, riesgo y reconsideración |
| --- | --- | --- | --- |
| 001 Rust | Portabilidad. Empaquetar Python o migrar. | Rust en paralelo según la misión, con oráculo v2. Desde el 2026-12-25, solo Rust. | Coste de portar semántica. Revaluar el orden al medir paridad y rendimiento. |
| 002 Monolito modular | Varias responsabilidades. Microservicios, crates múltiples o módulos. | Un crate inicial inspirado en la separación encontrada en ADK y LatticeLog. | Despliegue sencillo. Extraer crate cuando aparezca una frontera real de reutilización. |
| 003 SQLite | Persistencia local. JSONL, dependencia externa o SQLite. | SQLite candidato inicial por transacciones y backup local. | WAL, límites de escrituras y recuperación aún requieren validación. Reevaluar tras benchmarks de consultas, lotes y restauración. |
| 004 LatticeLog | Formato y código existentes. Acoplar piloto, usar sidecar o evaluar backend alternativo. | Mantener independiente y evaluar una implementación del contrato de almacenamiento. | Coste de batería cruzada. Reconsiderar cuando haya evidencia de durabilidad y versión estable. |
| 005 Eventos | Fuentes incompatibles. Usar OTLP como modelo interno o envolverlo. | Evento canónico versionado, con mapeo OpenTelemetry por adaptador. | Coste de mantener mapeos, riesgo de pérdida semántica. Ampliar sólo con fixtures reales. |
| 006 Adaptadores | Agentes cambian de formato. Logs privados, hooks, API o exportaciones. | Priorizar interfaz documentada y usar permisos explícitos, degradación y cobertura. | Cada versión exige pruebas. Retirar adaptación incompatible antes de habilitar captura amplia. |
| 007 MCP | Interoperabilidad. CLI únicamente o servidor MCP. | Conservar MCP v2 y caracterizar un servidor nuevo en Fase 2. | Coste de conformidad y autorización. Empezar en stdio y verificar versión y límites. [MCP](https://modelcontextprotocol.io/specification/2025-11-25) |
| 008 Web embebida | Uso sin runtimes externos. SPA completa o estáticos pequeños. | Activos locales mínimos para la timeline inicial. Comparar alternativas sólo cuando las vistas requieran más. | Menor peso inicial. Medir accesibilidad, carga y tamaño creciente. |
| 009 Grafos | Riesgo de confundir conocimiento con prueba. Grafo único o proyecciones tipadas. | Tres grafos lógicos con IDs relacionados. | Coste de enlazar dominios. Introducir motores externos sólo si SQLite queda corto. |
| 010 Assurance | Reducir trabajo repetido manteniendo garantías. Greedy sin restricciones o selección por cobertura. | Evidencia suficiente más barata bajo obligaciones obligatorias y política vigente. | El mapa de dependencias puede ser incompleto. Ante incertidumbre verificar todo el alcance afectado. |
| 011 Seguridad local | Perfil de un solo usuario. API abierta en loopback o acceso autenticado. | Loopback, autenticación, validación Host, CSP, límites y auditoría de autoridad. | No aísla frente a procesos del mismo usuario. Reconsiderar aislamiento respaldado por SO si se necesita. |
| 012 Portabilidad | Distribuir sin Python ni Node. Gestores o artefactos nativos. | Probar binarios nativos primero y empaquetadores como pasos posteriores. | Coste de CI por target. Ampliar targets sólo con instalación verificada. |
| 013 Benchmarks | Ahorros difíciles de atribuir. Antes/después no controlado o ensayos pareados. | Ensayos pareados con calidad, coste y tiempo por configuración. | Varianza LLM y cambios de proveedor. Publicar protocolo y muestras, repetir con nuevas versiones. |
| 014 Privacidad | Los logs de agente pueden contener secretos. Redactar después o minimizar antes. | Allowlist tipada antes de persistir, retención acotada y exportación revisable. | Menos detalle en la timeline. Cualquier captura adicional requiere opt-in y nuevas pruebas. |
| 015 Modos | Evitar interferencia. Intervención única o capacidades crecientes. | Observer por defecto, Optimizer reversible y Governor explícito. | Probar transiciones y fallos de cada modo. Diferir funciones que no demuestren utilidad. |

Evaluación de stack pendiente de lockfile y artefactos. Candidatos para el primer corte: Clap, Serde y rusqlite con SQLite incorporado, luego Tokio y Axum para el servidor local cuando requiera concurrencia. FTS5, Tree-sitter, notify, sysinfo y librerías de visualización pueden incorporarse cuando un caso probado lo justifique. Cada dependencia adoptada exige revisión de licencia, alertas, mantenimiento, tamaño y rendimiento medidos. Las versiones quedan por decidir. [Clap](https://docs.rs/clap/) · [Serde](https://serde.rs/) · [rusqlite](https://docs.rs/rusqlite/) · [Tokio](https://tokio.rs/) · [Axum](https://docs.rs/axum/)
