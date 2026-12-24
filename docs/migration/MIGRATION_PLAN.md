# Plan de migración

1. Fijar commits, oráculos y baseline. Cerrar los pendientes de Fase 0 documentados en [estado](../execution/IMPLEMENTATION_STATUS.md).
2. Construir Observer experimental independiente del legado. Validar importación, timeline, privacidad y exportación. Probar Codex y Claude Code reales antes de aceptar la fase.
3. Migrar el control plane en paralelo, comparando contratos, estados, riesgo, freshness, autoridad y datos. La implementación v2 conserva autoridad durante el replay.
4. Consolidar skills y compilación de contexto con procedencia y activación explícita. La reutilización de Intelligence depende de licencia.
5. Ejecutar experimentos pareados y medir calidad, tiempo, coste y consumo antes de recomendar optimizaciones.
6. Considerar gobernanza avanzada después de demostrar valor y estabilidad.

Cada fase exige demostración local y rollback. Los comandos y datos de v2 siguen disponibles mientras falte equivalencia. [Dependencias](../execution/DEPENDENCY_GRAPH.json)
