# Análisis competitivo

Consulta: 2026-12-04. Confianza alta para ubicación y licencia confirmadas por el mantenedor o GitHub. Confianza media para clasificación funcional estática. No se ejecutaron comparativas de instalaciones, rendimiento o incidentes.

| Familia | Qué resuelve mejor hoy | Qué adoptar o evitar |
| --- | --- | --- |
| Orquestación | Zeroshot ofrece flujos ejecutables y registro de runs en SQLite. Omnigent abstrae múltiples harnesses. Vibe Kanban centra la experiencia en worktrees y revisión visual. Agent Orchestrator permite intercambiar runtimes, trackers y agentes. | Separar adaptador, sesión y vista. Diferir el lanzamiento de agentes y la gestión de PR hasta que la observabilidad aporte valor. |
| Observabilidad | TokenTelemetry cubre muchos proveedores. TraceRoost combina OTLP y archivos locales. AgentMeter ofrece análisis de consumo desglosado. Agent Trail distingue formato de intercambio y vistas históricas. ccusage ofrece informes agregados en terminal. | Medir cobertura por adaptador, validar duplicados y distinguir sesión real de atribución externa. Un primer dashboard puede ofrecer timeline y consumo con enlaces a los eventos. |
| Especificaciones | Spec Kit automatiza el flujo de artefactos. OpenSpec organiza cambios incrementales. SpecGov comprueba que los artefactos de especificación siguen gobernando el código mediante un grafo y políticas en CI. AI-SDLC propone un gate Definition-of-Ready. El SDLC de nombre exacto ofrece un blueprint de principios. | Usar trazabilidad basada en contratos ya existentes. Contrastar el grafo de artefactos de SpecGov con la trazabilidad de requisitos de ADK antes de diseñar otra. Evitar inferir un requisito normativo de una observación. |
| Intermediación | agentgateway ofrece un proxy de políticas y telemetría. OpenTelemetry GenAI publica vocabulario interoperable. | Usar convenciones versionadas al exportar. Observer funciona sin proxy en el camino crítico. |
| Evaluación | SkillsBench publica tareas y verificadores y NVIDIA SkillEvaluator combina comprobaciones estáticas y ejecución comparada. | Empezar con evaluaciones pareadas de skills de mayor valor esperado. Revisar requisitos de privacidad y credenciales antes de ejecutar evaluadores externos. |

El [detalle por proyecto](COMPETITOR_FEATURE_MATRIX.md) identifica fuentes, versiones, mantenimiento observable y coincidencias ambiguas. Los proyectos con disputas de identidad o metadatos incompletos no fundamentan decisiones de integración.
