# Matriz competitiva

Consulta: 2026-12-04. Versiones de GitHub Releases cuando se identificaron. La columna actividad recoge el último push observado y no implica soporte comercial ni frecuencia de releases. Confianza alta para metadatos confirmados y media para capacidades inspeccionadas estáticamente. Una raya indica un dato pendiente.

| Proyecto y fuente primaria | Licencia | Release observada | Último push | Capacidad relevante |
| --- | --- | --- | --- | --- |
| [Zeroshot](https://github.com/the-open-engine/zeroshot) | MIT | v17.6.2 | 2026-12-04 | Orquestación local, grafo de ejecución, historial SQLite, distribución por npm |
| [Omnigent](https://github.com/omnigent-ai/omnigent) | Apache-2.0 | v0.24.0 | 2026-12-04 | Meta-harness, múltiples agentes y políticas |
| [Vibe Kanban](https://github.com/BloopAI/vibe-kanban) | Apache-2.0 | v0.1.47.1795936102 | 2026-12-01 | Worktrees, gestión de sesiones y revisión |
| [Agent Orchestrator](https://github.com/OrchestratorInc/agent-orchestrator) | Apache-2.0 | v0.15.9 | 2026-12-04 | Plugins de runtime, agente y seguimiento |
| [TokenTelemetry](https://github.com/VasiHemanth/tokentelemetry) | MIT | — | 2026-12-03 | Dashboard local, adaptadores para archivos existentes |
| [TraceRoost](https://github.com/traceroost/core) | MIT | v1.3.1 | 2026-12-04 | OTLP y captura desde logs. Su documentación advierte pérdida si el receptor está apagado. |
| [AgentMeter](https://github.com/LyleMi/AgentMeter) | Apache-2.0 | v0.4.0 | 2026-09-26 | Métricas de uso y sesiones con archivos multiplataforma |
| [Agent Trail, formato](https://github.com/agent-trail/agent-trail/blob/main/spec.md) | Apache-2.0 | — | 2026-07-12 | Formato y adaptadores. La especificación explicita límites de confianza. |
| [Agent Trail, visor](https://github.com/softaworks/agent-trail) | MIT | v1.4.0 | 2026-01-28 | Navegación local de historial, búsqueda y SSE |
| [ccusage](https://github.com/ccusage/ccusage) | MIT | v20.1.2 | 2026-12-04 | Informes CLI de consumo sobre datos locales |
| [SDLC, coincidencia candidata](https://github.com/mschwar/SDLC/blob/main/agentic-sdlc-blueprint.md) | MIT | — | 2026-11-12 | Blueprint, CLI Python y pruebas. El nombre aportado admite homónimos. |
| SpecGov | — | — | — | Sin fuente primaria inequívoca en la búsqueda inicial. |
| [GitHub Spec Kit](https://github.com/github/spec-kit) | MIT | v1.4.7 | 2026-12-04 | CLI, constitución, especificaciones y tareas |
| [OpenSpec](https://github.com/Fission-AI/OpenSpec) | MIT | v2.3.0 | 2026-12-04 | Especificaciones organizadas por cambio |
| [agentgateway](https://github.com/agentgateway/agentgateway) | Apache-2.0 | v1.8.1 | 2026-12-04 | Proxy MCP/A2A y LLM |
| [OpenTelemetry GenAI](https://github.com/open-telemetry/semantic-conventions-genai) | Apache-2.0 | v0.1.0 | 2026-12-04 | Convenciones, no un backend ni un adaptador |
| [SkillsBench](https://github.com/benchflow-ai/skillsbench) | Apache-2.0 | v1.1 | 2026-12-04 | Benchmark con verificadores y condiciones de comparación |
| [NVIDIA SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator) | Apache-2.0 | v1.4.0 | 2026-12-04 | Check estático, compatibilidad y evaluación en vivo |

El estudio de issues aún debe distinguir incidencias vigentes de PR abiertas y clasificar los fallos por relevancia para ADK. No se han verificado los permisos efectivos, políticas de retención ni recuperación ante caída de los competidores mediante ejecución local.

La inspección de árboles y manifiestos identificó un núcleo Rust con entrega por npm en Zeroshot, crates Rust y paquetes web en Vibe Kanban, Python y web en Omnigent, Go y frontend web en AgentMeter, y backend Go más paquetes de integración en Agent Orchestrator. TraceRoost separa la extensión, distribución standalone y paquetes comunes. ccusage tiene superficies tanto Rust como JavaScript. Spec Kit utiliza Python y OpenSpec TypeScript. El árbol de agentgateway contiene crates Rust y un controlador Go. Esas distribuciones no informan por sí solas de consumo, durabilidad ni instalación efectiva.
