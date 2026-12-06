# Matriz competitiva

Consulta: 2026-12-04, actualizada el 2026-12-05 para SpecGov, SDLC, Spec Kit, Vibe Kanban y las columnas sin dato. Versiones de GitHub Releases cuando se identificaron. La columna actividad recoge el último push observado y no implica soporte comercial ni frecuencia de releases. Confianza alta para metadatos confirmados y media para capacidades inspeccionadas estáticamente. Una raya indica un dato pendiente.

| Proyecto y fuente primaria | Licencia | Release observada | Último push | Capacidad relevante |
| --- | --- | --- | --- | --- |
| [Zeroshot](https://github.com/the-open-engine/zeroshot) | MIT | v17.6.2 | 2026-12-04 | Orquestación local, grafo de ejecución, historial SQLite, distribución por npm |
| [Omnigent](https://github.com/omnigent-ai/omnigent) | Apache-2.0 | v0.24.0 | 2026-12-04 | Meta-harness, múltiples agentes y políticas |
| [Vibe Kanban](https://github.com/BloopAI/vibe-kanban) | Apache-2.0 | v0.1.48.1796459290 | 2026-12-05 | Worktrees, gestión de sesiones y revisión |
| [Agent Orchestrator](https://github.com/OrchestratorInc/agent-orchestrator) | Apache-2.0 | v0.15.9 | 2026-12-04 | Plugins de runtime, agente y seguimiento |
| [TokenTelemetry](https://github.com/VasiHemanth/tokentelemetry) | MIT | sin releases | 2026-12-03 | Dashboard local, adaptadores para archivos existentes |
| [TraceRoost](https://github.com/traceroost/core) | MIT | v1.3.1 | 2026-12-04 | OTLP y captura desde logs. Su documentación advierte pérdida si el receptor está apagado. |
| [AgentMeter](https://github.com/LyleMi/AgentMeter) | Apache-2.0 | v0.4.0 | 2026-09-26 | Métricas de uso y sesiones con archivos multiplataforma |
| [Agent Trail, formato](https://github.com/agent-trail/agent-trail/blob/main/spec.md) | Apache-2.0 | sin releases | 2026-07-12 | Formato y adaptadores. La especificación explicita límites de confianza. |
| [Agent Trail, visor](https://github.com/softaworks/agent-trail) | MIT | v1.4.0 | 2026-01-28 | Navegación local de historial, búsqueda y SSE |
| [ccusage](https://github.com/ccusage/ccusage) | MIT | v20.1.2 | 2026-12-04 | Informes CLI de consumo sobre datos locales |
| [SDLC, candidato por nombre exacto](https://github.com/mschwar/SDLC/blob/main/agentic-sdlc-blueprint.md) | MIT | sin releases | 2026-11-12 | Vault de quince principios, `sdlc-cli.py`, hooks de commit y workflow de PR. Identidad del encargo sin confirmar. |
| [AI-SDLC, candidato por dominio](https://github.com/ai-sdlc-framework/ai-sdlc) | Apache-2.0 | ai-sdlc-plugin-v0.50.0 | 2026-12-04 | Motor de decisiones y gobernanza del tramo contrato → entrega, con gate Definition-of-Ready. Identidad del encargo sin confirmar. |
| [SpecGov](https://github.com/paladini/specgov) | MIT | v0.1.0 (tags hasta v1.0.0-rc.2) | 2026-11-16 | Gobernanza Git-native de artefactos de especificación. Detecta Spec Kit, OpenSpec, Kiro y TLC, construye un grafo de artefactos y aplica políticas de cadena completa en modo consultivo o estricto, local y sin red. Única coincidencia exacta del nombre. |
| [GitHub Spec Kit](https://github.com/github/spec-kit) | MIT | v1.4.8 | 2026-12-04 | CLI, constitución, especificaciones y tareas |
| [OpenSpec](https://github.com/Fission-AI/OpenSpec) | MIT | v2.3.0 | 2026-12-04 | Especificaciones organizadas por cambio |
| [agentgateway](https://github.com/agentgateway/agentgateway) | Apache-2.0 | v1.8.1 | 2026-12-04 | Proxy MCP/A2A y LLM |
| [OpenTelemetry GenAI](https://github.com/open-telemetry/semantic-conventions-genai) | Apache-2.0 | v0.1.0 | 2026-12-04 | Convenciones, no un backend ni un adaptador |
| [SkillsBench](https://github.com/benchflow-ai/skillsbench) | Apache-2.0 | v1.1 | 2026-12-04 | Benchmark con verificadores y condiciones de comparación |
| [NVIDIA SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator) | Apache-2.0 | v1.4.0 | 2026-12-04 | Check estático, compatibilidad y evaluación en vivo |

El [recuento de issues del 2026-12-05](data/competitors-github-2026-12-05.json) separa issues de PR abiertas mediante la búsqueda de GitHub y fija el commit HEAD consultado de cada proyecto. Omnigent (1.006 issues, 643 con etiqueta bug) y Agent Orchestrator (458 y 228) concentran el volumen. TraceRoost, ccusage y TokenTelemetry tienen 10 o menos. Los recuentos por palabras clave de pérdida, corrupción o caída son coincidencias de texto, no defectos clasificados. La clasificación individual por relevancia para ADK sigue pendiente. No se han verificado los permisos efectivos, políticas de retención ni recuperación ante caída de los competidores mediante ejecución local.

La inspección de árboles y manifiestos identificó un núcleo Rust con entrega por npm en Zeroshot, crates Rust y paquetes web en Vibe Kanban, Python y web en Omnigent, Go y frontend web en AgentMeter, y backend Go más paquetes de integración en Agent Orchestrator. TraceRoost separa la extensión, distribución standalone y paquetes comunes. ccusage tiene superficies tanto Rust como JavaScript. Spec Kit utiliza Python y OpenSpec TypeScript. El árbol de agentgateway contiene crates Rust y un controlador Go. Esas distribuciones no informan por sí solas de consumo, durabilidad ni instalación efectiva.
