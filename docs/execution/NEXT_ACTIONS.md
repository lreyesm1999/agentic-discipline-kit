# Próximos pasos

1. Ejecutar en local los competidores prioritarios para contrastar permisos, retención y recuperación (ADK3-001). Decidir si se repite la línea base pareada con más ejecuciones o se acepta la registrada (ADK3-004).
2. Confirmar con el titular la procedencia de las 25 skills de SkillMesh que citan fuentes privadas (ADK3-002). Medir la utilidad de las skills con evaluaciones pareadas.
3. Usar los vectores portables de `tests/vectors` como oráculo de regresión al portar el runtime (ADK3-003, ADK3-210).
4. Derivar intervalos de turnos y herramientas cuando alguna fuente emita su inicio y fin (ADK3-132). Probar la consola con un lector de pantalla real.
5. El job de Rust del CI ya está en `main` ([PR #50](https://github.com/lreyesm1999/agentic-discipline-kit/pull/50)). Repetir el uso prolongado con sesiones de Codex activas (ADK3-141). Una hora siguiendo sesiones reales no perdió eventos ni falló respuestas. Ejecutar las pruebas de almacenamiento en Windows nativo y con un disco realmente lleno (ADK3-112). Falta validar macOS en un equipo nativo (ADK3-140).
6. Profundizar la revisión de análisis semántico, productividad, calidad y optimización multiobjetivo antes de diseñar selección de contexto y Benchmark Lab.

No hay operación de publicación, retirada ni cambio del runtime legado en este checkpoint.
