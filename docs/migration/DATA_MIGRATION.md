# Migración de datos

Estado: PLANNED.

| Origen | Conversión prevista | Verificación |
| --- | --- | --- |
| Control plane SQLite y artefactos | Hacer snapshot consistente, leer una copia y traducir a un destino versionado. Mantener IDs, versiones y bindings. | Integridad, conteos por tipo, hashes y decisión de completitud. |
| Intelligence | Evaluar un formato de intercambio cuando haya licencia y autorización de datos. | Authority, procedencia, freshness y conflictos con fixtures sintéticos. |
| SkillMesh | Leer configuración y lockfile, mapear aliases y producir plan con hashes. | Dry-run, colisión, rollback y archivos ajenos. |
| Telemetría | Mantener separada del estado gobernado. Conservar ID y timestamps. | Reimportar y confirmar idempotencia. Mostrar pérdidas y colisiones. |

Transaccionar cambios del destino. Registrar versión y huella de origen. Una caída conserva el destino anterior o deja una importación incompleta identificable. Una evidencia incompatible se registra como pendiente o stale. Volver a un snapshot verificado y al runtime anterior como rollback. [SQLite Backup API, consultada el 2026-12-04](https://www.sqlite.org/backup.html)
