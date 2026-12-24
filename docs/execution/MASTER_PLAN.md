# Plan maestro de Agentic Discipline 3.0

El runtime Rust convive con Agentic Discipline 2.1 durante el trabajo de equivalencia. El primer producto experimental se instala localmente como adk y empieza en Observer. Los objetivos de sobrecarga son hipótesis que deben medirse en la plataforma de destino.

## Arquitectura objetivo

Un binario y un crate inicial. Módulos de dominio, adaptadores, persistencia, CLI y servidor web. La CLI y el servidor dependen del modelo canónico, no del formato de cada agente. Los adaptadores convierten señales de entrada y declaran versión, capacidades, fuente y cobertura. Una cola acotada separa observación y persistencia cuando haya ingestión continua. El primer backend candidato es SQLite incorporado. La web embebida lee proyecciones acotadas y puede consumir SSE cuando se justifique la actualización continua.

El [borrador de esquema canónico](EVENT_V1_DRAFT.schema.json) admite sesiones y trazas incompletas. El ID se deriva de una identidad estable de la fuente, o de adaptador, fichero y posición estable si la fuente carece de ID. Una repetición exacta es idempotente. Una misma identidad con contenido distinto genera un conflicto visible. Los timestamps de origen y recepción conservan semánticas distintas. La clasificación UNKNOWN admite ausencia de valor. Nunca se extrapola coste, facturación o consumos parciales sin indicar método y cobertura.

Los grafos de código, conocimiento y evidencia tendrán tipos de nodos, enlaces y política de vigencia separados. Sólo comparten identificadores explícitos con procedencia. El ledger de evidencias es independiente de la retención de telemetría. Los hashes detectan cambios frente a un estado de referencia confiable bajo el mismo usuario. Un proceso con acceso equivalente al estado puede alterar también esa referencia.

## Primer corte ejecutable propuesto

1. Crear una base de datos en un directorio explícito del usuario con setup idempotente. Crear archivos nuevos con permisos restringidos cuando la plataforma lo permita.
2. Importar un fixture sintético de eventos desde una entrada solicitada por el usuario. Validar esquema, límites, procedencia e idempotencia antes de persistir. Persistir una lista de atributos tipados y aprobados. Excluir conversaciones, prompts, rutas sensibles y credenciales.
3. Consultar y exportar una timeline paginada. Probar UI local embebida en loopback con validación de Host, autenticación local, CSP y API de lectura. Limitar orígenes y mantener mutaciones en CLI en este corte.
4. Incorporar adaptadores reales de Codex y Claude Code con capacidades documentadas, degradación y fixtures anonimizados. Instalar y medir en un host limpio de cada plataforma inicialmente soportada.

## Orden de la consola

1. Construir el marco común, navegación, estados y temas claro y oscuro.
2. Conectar Resumen, Sesiones, Actividad, Consumo, Agentes y Ajustes a lecturas autenticadas del Observer. Mantener la demostración aislada.
3. Incorporar diagnósticos, perfiles de herramientas y salud cuando haya señales verificables.
4. Incorporar obligaciones, evidencias y trazabilidad cuando Assurance pueda emitir decisiones autoritativas.
5. Integrar Conocimiento, Contexto, Skills, Benchmark Lab e inspección de MCP conforme estén operativos.

Las capacidades que no tengan fuente de datos permanecen fuera de la navegación. Los indicadores de consumo señalan la cobertura y permiten abrir los eventos de origen.

## Criterios de aceptación

| Fase | Evidencia de salida | Rollback |
| --- | --- | --- |
| 0. Investigación | Fuentes primarias, inventario, oráculo reproducible, baseline, licencias y riesgos | Revertir el corte de documentación y fixtures |
| 1. Observer | Demostración local con dos agentes reales, compatibilidad, privacidad, resiliencia e instalación medidas | Detener Observer y retirar solamente sus archivos de instalación documentados |
| 2. Assurance | Igualdad diferencial, prueba de autoridad, migración reversible y conformidad MCP | Restaurar v2 y el snapshot previo |
| 3. Knowledge y Skills | Registro versionado, imports con licencia y procedencia, pruebas de rollback y contexto obligatorio | Desactivar el modo y restaurar lockfile y datos |
| 4. Efficiency | Experimentos pareados con calidad, tiempo y coste, entradas reproducibles y límites | Revocar cada optimización individualmente |
| 5. Gobernanza avanzada | Caso de uso medido, pruebas adversariales defensivas y autorización explícita para operaciones mediadas | Revocar integración y volver a modo Observer |

## Protocolo de rendimiento

Conservar CPU, OS, arquitectura, versión, commit, agente, fixture y comando. Medir CLI p50/p95, RSS, CPU en reposo, tamaño de binario, runtime, instalación y latencia añadida en ensayos repetidos. Comparar el mismo flujo con y sin Observer, registrando la variabilidad y fallos. Repetir por adaptador, persistencia y dashboard. Objetivos iniciales: RAM ≤50 MB, CPU en reposo ≤0,5%, sobrecarga ≤2%, cero tokens adicionales en Observer, binario ≤50 MB, CLI p95 ≤100 ms, runtime p95 ≤1 s e instalación ≤60 s. No comparar la latencia del control plane Python con un comando Observer que haga menos trabajo.

[Decisiones](DECISION_LOG.md) · [Riesgos](RISK_REGISTER.md) · [Migración](../migration/MIGRATION_PLAN.md)
