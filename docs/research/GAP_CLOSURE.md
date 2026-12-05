# Cierre de brechas de investigación (ADK3-001)

Corte: 2026-12-05 (UTC). Recorre las brechas que declaraban los dossiers del 2026-12-04 e indica cuáles se cierran con fuente primaria, cuáles quedan sin resolver y por qué. La evidencia está en [ADK3-001-002](../execution/evidence/ADK3-001-002.md).

## Identidad de SpecGov y SDLC

Ambos nombres provienen del encargo original de la versión 3.0, que no está en el repositorio. [MASTER_PROMPT.md](../../MASTER_PROMPT.md) es el prompt de la versión 2 y no menciona ninguno de los dos. La identidad se infiere por nombre y dominio, no por una cita del encargo.

| Nombre | Resultado | Fuente primaria | Confianza |
| --- | --- | --- | --- |
| SpecGov | **Resuelto.** [paladini/specgov](https://github.com/paladini/specgov), MIT, TypeScript. Release v0.1.0 (2026-06-28), tags hasta `v1.0.0-rc.2` (`f37d658`) y HEAD `5a59b90`. Paquete npm [`specgov`](https://www.npmjs.com/package/specgov) 0.1.0, cuyo campo `repository` apunta al mismo repositorio. | README, árbol y metadatos de GitHub. Registro npm. | Alta para la identidad del proyecto. Media para que sea el proyecto al que se refería el encargo: es la única coincidencia exacta en GitHub, y la otra (`SpecGovernor`) no tiene descripción ni licencia. |
| SDLC | **Resuelto por el titular el 2026-12-05.** El titular no se refería a un producto concreto: "SDLC" se toma como el término genérico, ciclo de vida del desarrollo de software. Los dos candidatos se conservan como referencias comparativas: [mschwar/SDLC](https://github.com/mschwar/SDLC) (MIT, sin releases, HEAD `64bf5ea`) y [ai-sdlc-framework/ai-sdlc](https://github.com/ai-sdlc-framework/ai-sdlc) (Apache-2.0, HEAD `d49277d`). | Respuesta del titular, README y metadatos de GitHub de ambos. | Alta. |

**Qué aporta SpecGov a ADK.** Según su README, detecta flujos de Spec Kit, OpenSpec, Kiro y TLC sin configuración. Normaliza los artefactos (intención, requisitos, especificación, plan, diseño, tareas y evidencia) en un grafo e informa de cadenas incompletas o de código modificado sin artefacto que lo gobierne. Funciona en local, sin cuenta ni red, en modo consultivo o estricto. Es el competidor más cercano a la trazabilidad requisito → código → evidencia de ADK. No se ha ejecutado: su comportamiento real, rendimiento y tasa de falsos positivos están sin medir.

**AI-SDLC** se presenta como el motor de decisiones del tramo contrato → entrega, complementario de Spec Kit, con un gate Definition-of-Ready. Cita METR 2025 y DORA 2024 como motivación. Esas cifras deben verificarse en sus fuentes primarias, y METR ya está en las [referencias científicas](SCIENTIFIC_REFERENCES.md).

## Estado de las brechas declaradas

| Brecha (dossier de origen) | Estado | Detalle |
| --- | --- | --- |
| Identidad de SpecGov ([matriz](COMPETITOR_FEATURE_MATRIX.md)) | Cerrada | Ver arriba. |
| Identidad de SDLC ([matriz](COMPETITOR_FEATURE_MATRIX.md)) | Cerrado | Término genérico, según el titular. Los dos candidatos quedan como referencias. |
| Versiones sin dato en la matriz | Cerrada | TokenTelemetry y el formato Agent Trail no publican releases. Spec Kit pasó a v1.4.8 y Vibe Kanban a v0.1.48. |
| Separar issues vigentes de PR abiertas ([matriz](COMPETITOR_FEATURE_MATRIX.md)) | Cerrada en recuento | [Datos](data/competitors-github-2026-12-05.json): 19 repositorios con issues abiertas, PR abiertas, etiqueta bug y coincidencias de texto sobre pérdida o caída, más el commit HEAD consultado. |
| Clasificar fallos por relevancia para ADK | Cerrada para los competidores prioritarios | [COMPETITOR_ISSUES.md](COMPETITOR_ISSUES.md) clasifica una a una las 49 issues abiertas de TraceRoost, TokenTelemetry, ccusage, el formato Agent Trail, Zeroshot y SpecGov. Los competidores grandes siguen solo con recuento. |
| Permisos efectivos, retención y recuperación de competidores | Abierta | Requiere ejecución local en un entorno aislado. Este corte solo usa documentación. TraceRoost ya documenta pérdida con el receptor apagado. |
| Revisión de productividad, análisis semántico y optimización multiobjetivo ([referencias](SCIENTIFIC_REFERENCES.md)) | Abierta, no prioritaria para la salida de Fase 0 | Condiciona el Benchmark Lab, no Observer. |
| Cobertura de tokens de Cursor y señales IDE/CLI de Copilot ([estado del arte](STATE_OF_THE_ART.md)) | Abierta | Requiere sesiones reales autorizadas. |

## Límites

Los metadatos de GitHub y los recuentos de búsqueda cambian a diario. Todo dato fechado se refiere al commit HEAD registrado. Las licencias se toman de la detección de GitHub en la rama por defecto. Una licencia distinta en una release concreta no se detectaría.
