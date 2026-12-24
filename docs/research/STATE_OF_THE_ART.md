# Estado del arte

Corte: 2026-12-04. Las afirmaciones sobre capacidades se apoyan en documentación o código primario. Una integración documentada no equivale a interoperabilidad probada. La [matriz](COMPETITOR_FEATURE_MATRIX.md) recoge versiones y el [registro](RESEARCH_SOURCES.json) identifica fuentes y confianza.

## Conclusiones que cambian el diseño

- **Observabilidad (alta).** Los productos de telemetría local ya ofrecen sesiones, tokens, búsqueda y costes estimados. La oportunidad de ADK es enlazar señales observadas con obligaciones verificadas cuando exista una correlación explícita. El contrato debe distinguir contexto incompleto, atribución desconocida y coste estimado. [TokenTelemetry](https://tokentelemetry.com/docs/) · [TraceRoost](https://github.com/traceroost/core) · [OpenTelemetry GenAI](https://github.com/open-telemetry/semantic-conventions-genai)
- **Orquestación (alta).** Worktrees, ejecución de agentes y coordinación de PR ya tienen implementaciones específicas. La primera versión de ADK se limita a observar y deja la intervención a modos explícitos. [Vibe Kanban](https://github.com/BloopAI/vibe-kanban) · [Zeroshot](https://github.com/the-open-engine/zeroshot)
- **Requisitos (alta).** Spec Kit y OpenSpec ofrecen un punto de entrada de especificaciones y tareas. ADK debe priorizar trazabilidad y evidencia reproducible sobre la creación de otro conjunto de plantillas. [Spec Kit](https://github.com/github/spec-kit) · [OpenSpec](https://github.com/Fission-AI/OpenSpec)
- **Skills y contexto (alta en el diseño experimental, media en aplicabilidad).** Los resultados varían por tarea, agente y configuración. Comparar cada intervención con un control pareado que ejecute los mismos verificadores. [Referencias científicas](SCIENTIFIC_REFERENCES.md)

## Superficies nativas

| Agente | Evidencia documental | Decisión de adaptación |
| --- | --- | --- |
| Codex | App Server documenta el protocolo, hilos, aprobación y actualizaciones de tokens. [OpenAI](https://developers.openai.com/codex/app-server/) | App Server para sesiones gestionadas explícitamente. Evaluar observación de sesiones existentes sin apropiarse de su ciclo de vida. Los archivos locales requieren fixtures por versión. |
| Claude Code | Exportación OpenTelemetry de métricas y eventos y hooks de ciclo de vida. [Anthropic](https://code.claude.com/docs/en/monitoring-usage) | Probar exportación local opt-in o importación de agregados disponibles. No registrar conversaciones, argumentos ni contenido de prompts. |
| Cursor | Hooks, skills, MCP y controles nativos de sandbox. [Cursor](https://prod.cursor.com/changelog/2-5) | Probar hooks sólo con autorización. La cobertura de tokens sigue sin validar. |
| GitHub Copilot | La guía de VS Code documenta spans de extensión y runtime CLI. [VS Code](https://code.visualstudio.com/docs/agents/guides/monitoring-agents) | Registrar qué superficie emitió cada señal. Validar IDE y CLI por separado. |
| OpenCode | SDK y protocolo de eventos publicados. [OpenCode](https://opencode.ai/docs/build/sdk/) | Evaluar cliente de eventos de una sesión administrada por el usuario. Fijar versión de protocolo. |

Ninguna capacidad de la tabla se da por integrada. En caso de incompatibilidad, el adaptador debe informar de la cobertura disponible y dejar continuar al agente.

La comprobación local del 2026-12-04 generó el esquema de Codex CLI 0.151.0 y confirmó la presencia de ThreadListResponse, ThreadReadResponse y ThreadTokenUsageUpdatedNotification. Claude Code 2.1.251 también respondió a la comprobación de versión. Estas comprobaciones no abrieron sesiones ni emitieron métricas desde los agentes.
