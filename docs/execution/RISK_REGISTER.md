# Riesgos

| ID | Riesgo y disparador | Contención | Evidencia para cerrar |
| --- | --- | --- | --- |
| R01 | Licencia propietaria de Intelligence | No incorporar implementación, plantillas ni fixtures sin licencia compatible | Aprobación escrita y revisión o especificación pública para una vía independiente |
| R02 | Procedencia individual de SkillMesh | Auditar manifiestos y dependencias antes de incorporar cada paquete | Inventario por paquete y revisión de licencia |
| R03 | Fallo, corrupción o carrera en almacenamiento | Transacciones, restauración, deduplicación y presión acotada | Pruebas de caída, backup, replay y concurrencia |
| R04 | Casos de autoridad o freshness divergentes | Oráculo v2 y fail-closed ante incertidumbre | Pruebas diferenciales reproducibles |
| R05 | Superficie web local accesible a orígenes externos | Loopback, Host, autenticación, CSP y API mínima | Pruebas defensivas de límites, inputs y orígenes |
| R06 | Entrada o fixture sensible | Esquema allowlist, límites de memoria, anonimización previa y capturas opt-in | Verificación de ausencia de valores sintéticos sensibles y revisión del artefacto |
| R07 | Adaptadores rotos por formato | Compatibilidad por versión, fixtures, error visible y fail-open | Pruebas en versiones documentadas y reinicio tras pérdida parcial |
| R08 | Sesgo en coste, actividad o atribución | Metadatos de medida y retención de UNKNOWN | Verificador de cobertura, casos deduplicados y escenarios sin atribución |
| R09 | Evidencias o scripts de origen no confiable | Separar confianza de integridad, permisos mínimos y rutas acotadas | Prueba defensiva de cambios fuera de alcance, entradas de tamaño extremo y restore |
| R10 | Falsa portabilidad o mejoras prematuras | Medir en hosts limpios y repetir condiciones | Reporte por artefacto, proveedor y arquitectura |
| R11 | Template TypeScript como gate por defecto del runtime Python | Usar un verificador de caracterización específico y conservar los gates de release | Revisar configuración del propio repo sin modificar políticas protegidas en este corte |
