# ADK3-210 — Diseño del primer corte: núcleo de dominio y protocolo MCP en Rust

**Tarea:** ADK3-210 «Migrate authoritative assurance and MCP» (Fase 2, riesgo HIGH).
**Aceptación:** sin regresión en estados, binding de evidencia, autoridad protegida ni contratos.
**Cortes hechos:** (1) el núcleo puro (sin I/O) y la capa de protocolo MCP; (2) el adaptador del store v2 sobre `rusqlite` (`crates/assurance-store`). Los dos se comprueban contra v2. La medición del repositorio y las herramientas MCP quedan para cortes posteriores (lista al final).

## Dónde vive el código

Crate nuevo `crates/assurance` (paquete `adk-assurance`, biblioteca), **independiente**, con su propio `Cargo.lock`, sin workspace.

- `crates/adk` (Observer, fase 1) ya tiene su `Cargo.lock` y sus comandos de build (`--manifest-path crates/adk/Cargo.toml`, `include_str!` de documentos). Un workspace movería el lock a la raíz y cambiaría esos comandos sin aportar nada a este corte.
- El núcleo no necesita nada del Observer ni de Tokio/Axum/rusqlite. Dependencias: `serde_json` (con `preserve_order` y `float_roundtrip`), `sha2`, `regex`; `proptest` solo en desarrollo.
- Separado del Observer, el núcleo se puede auditar y mutar por sí solo, y `crates/adk` (o el binario v3) lo consumirá como dependencia `path` cuando se integre; en ese momento sí conviene un workspace.

El store va en otro crate independiente, `crates/assurance-store` (`adk-assurance-store`), con su propio `Cargo.lock`. Depende de `adk-assurance` por `path` y de `rusqlite` 0.43 con `bundled` y `backup` (la misma versión que ya usa `crates/adk`). Así el núcleo sigue sin I/O, y el store se puede auditar y mutar por separado.

Ningún archivo de `crates/adk` cambia. No hay CI para crates en `.github/` (ruta protegida): añadir el job es un pendiente del dueño.

## Qué se portó (v2 → Rust)

| v2 (`src/agentic_discipline/…`) | Rust (`crates/assurance/src/…`) |
| --- | --- |
| `control/contracts.py` `TRANSITIONS`; `plane.py` `Plane.transition`, `Plane.ready` | `transitions.rs`: `TaskState`, `successors`, `dispose`, `ready`, `READY_SOURCES`, `DOCUMENTED_WORKFLOW` |
| `AGENTS.md` (orden de autoridad); `contracts.AUTHORITIES`; `knowledge.py` `Knowledge.claim`; `contracts.entity_contract` | `authority.rs`: `DOCUMENTED_AUTHORITY`, `may_override`, `Authority`, `decide_claim`, `apply_claim` |
| `contracts.relative_path`; política de `adopt`; `verification.check_changes` | `paths.rs` |
| `contracts.redact`/`safe_data` | `secrets.rs` |
| `plane.py` `Plane.readiness` | `readiness.rs` (sobre hechos ya leídos) |
| `verification.fresh`, `completion_proof`, `complete`, `binding` (ensamblado); `assurance/resolver.py` `artifact_intact`, `outcome_matches`, `run_consistent`, `matches`, `current_for`, `resolve`, `debt` | `evidence.rs` |
| `evidence.py` `append_evidence`, `verify_ledger`, `_record_hash` | `ledger.rs` (sobre registros ya leídos) |
| `contracts.encode`/`digest`, igualdad y `strip` de Python | `json.rs` |
| `control/mcp.py` `Session`, bucle `serve` | `mcp.rs`: `Session::receive`, `Session::handle_line`, trait `ToolBackend` |

Todo lo que v2 mide (huellas de archivos, bytes de artefactos, filas del store, resultado de `check_changes`, si un artefacto es un enlace) entra como argumento. No hay lectura de archivos, reloj, procesos ni red en la biblioteca.

| `control/store.py` `Store` (abrir y adoptar, `transaction`, `knowledge_version`, `bump`, `get`, `list`, `put`, `event`, `audit`, `history`, `entities_at`, `timeline`, `backup`) | `crates/assurance-store/src/lib.rs` |

## El store (segundo corte)

- **Mismo archivo, mismo esquema y mismos bytes.** `SCHEMA` es el de v2, sentencia por sentencia. También son iguales los pragmas (`foreign_keys=ON`, `journal_mode=WAL`, `busy_timeout=5000`, espera de 5 s), las versiones aceptadas (`1` y `2`) y los códigos de error en el orden de `store.py`. Los rechazos son `ControlError` con el código de v2: `SCHEMA_VERSION`, `NOT_ADOPTED`, `INVALID_PATH`, `NESTED_TRANSACTION`, `TRANSACTION_REQUIRED`, `VERSION_CONFLICT`, `NOT_FOUND`, `INVALID_LIMIT`, `ALREADY_EXISTS` y `SECRET_REJECTED` (vía `safe_data`).
- **Payload y auditoría.** El payload se guarda con `encode`, y la cadena de eventos usa `digest` sobre `{seq, timestamp, actor, action, payload, previous_hash}`. Las dos funciones son las del núcleo, ya probadas byte a byte contra v2.
- **Entradas del mundo inyectables.** El reloj (`time.time()`) y el generador de ids (`uid`) se pueden inyectar. Por defecto se usan el reloj del sistema y `randomblob(16)` de SQLite, con los bits de versión y variante de `uuid4().hex`. Las pruebas cruzadas inyectan los mismos valores en los dos runtimes; el oráculo hace lo mismo en v2 con `setattr` y restaura los originales al terminar.
- **Transacciones.** `transaction(|store| …)` hace `BEGIN IMMEDIATE`, después `COMMIT`, o `ROLLBACK` si el cierre falla. También hace `ROLLBACK` si hay pánico, y luego el pánico sigue su curso.

## Cómo se comprueba

1. **Vectores ADK3-003** (`tests/vectors.rs`): lee los mismos JSON de `tests/vectors/` (sin editarlos) y reproduce los 139 casos con un intérprete por `kind`. `documented_order` además relee `AGENTS.md`. Los casos `lifecycle` de `evidence_binding` y los `changed_path` de `path_policy` necesitan un modelo del mundo (archivos, ejecución del verificador, fila de evidencia, obligación de contrato): el modelo está en el test y los veredictos salen de los predicados portados.
2. **Propiedades** (`tests/properties.rs`, proptest): forma de la tabla (terminales, alcanzabilidad, COMPLETED solo desde VERIFYING), `dispose` solo produce estados terminales permitidos, `ready` = conjunto fijo filtrado por readiness, orden documentado estricto, invariantes de claims en secuencias (CANONICAL solo con elegibilidad y sin conflicto de rango ≥, REJECTED solo bajo CANONICAL superior, nunca se toca un claim de rango mayor, **como mucho un valor canónico por sujeto y predicado**), `relative_path` idempotente, `repr` de floats que hace ida y vuelta, digest independiente del orden de claves, frescura, cadena del ledger.
3. **Diferencial** (`tests/differential.rs` + `scripts/assurance_oracle.py`): genera peticiones con semilla, el oráculo las responde llamando a v2 real (Plane adoptado en un temporal, `create_task`, `transition`, `ready`, `knowledge.claim`, `readiness`, `relative_path`, `encode`, `safe_data`, tablas) y se comparan una a una.
4. **Conformidad MCP** (`tests/mcp_conformance.rs`): sesiones generadas de líneas JSON-RPC (handshake, notificaciones, ids de todos los tipos, params inválidos, métodos desconocidos, mensajes de 1 MiB y 1 MiB + 1, JSON roto) pasan por `mcp.serve` de v2 y por `Session::handle_line`; se comparan las líneas de salida exactas. Ambos lados usan el catálogo real `api.SCHEMAS` y el mismo stub de `api.call`.

5. **Store: contrato** (`crates/assurance-store/tests/store/contract.rs`). Repite una a una las aserciones de `tests/control/test_store_records.py`: apertura, esquema, pragmas, versiones, esquema fallido sin restos, enlace simbólico, transacciones, filas, revisiones, búsqueda, conflictos, `timeline`, `backup` y `uuid4`.
6. **Store: fallos y recuperación** (`faults.rs`):
   - escritura interrumpida a mitad (falla `search` después de `records` y `revisions`) sin dejar nada;
   - pánico dentro de la transacción;
   - 4 escritores concurrentes desde la misma versión (exactamente un ganador y 3 `VERSION_CONFLICT`);
   - un bloqueo corto que se espera y uno largo (> 5 s) que falla limpio y deja reintentar;
   - auditoría append-only y 8 manipulaciones de la cadena, todas detectadas como `AUDIT_CORRUPT`;
   - una imagen de caída (base + WAL con commits sin checkpoint y una escritura sin commit), que conserva lo confirmado y descarta lo demás;
   - reapertura tras una transacción abandonada.
7. **Store entre runtimes** (`cross_runtime.rs`, nuevas operaciones del oráculo `store` y `store_read`). Se generan guiones con semilla: transacciones con fallo o anidadas, `put` con ids falsy, generados o repetidos, versiones esperadas, secretos, eventos, `bump` y lecturas, con datos Unicode, floats extremos y enteros de 64 bits. Cada guion se ejecuta en Rust y en el `Store` real de v2. Se comparan byte a byte cada resultado y una instantánea completa: lecturas, `timeline` por actor y las tablas crudas, hashes incluidos. Después, cada runtime lee la base del otro, y cada uno **extiende** la base del otro mientras el otro extiende una copia idéntica. Así se comprueba que la cadena de hashes continúa entre runtimes. El test exige además que los guiones alcancen todos los códigos de rechazo.

El oráculo exige Python ≥ 3.11 con `src/` y `jsonschema`; si no arranca, el test falla (desconocido ≠ PASS).

## Peculiaridades de v2 reproducidas a propósito

- **Hallazgo 1** (`evidence-row-forged-to-pass`): `completion_proof` confía en el `result` de la fila y acepta una fila falsificada; `complete` la rechaza con `PROOF_DEBT` porque `resolve` → `outcome_matches` compara con el artefacto hasheado. Se conserva así: el rechazo vive en la completitud, no en el predicado 2.0. Cerrar la brecha en el predicado es una decisión de producto pendiente.
- **Hallazgo 3**: `ready` acepta READY → READY y usa su propio conjunto de origen (`READY_SOURCES`), no la tabla.
- **Hallazgo 4**: dos claims `human` con valores distintos quedan ambos CONFLICTING y bloquean la readiness.
- **Hallazgo 5**: sin `inputs`, el verificador fija `.`; cualquier cambio en el repositorio invalida la evidencia (el modelo del test lo refleja).
- **Hallazgo 6**: `.github/` solo protegido en `.github/workflows`.
- `conflicts` de un claim antiguo se reconstruye en v2 con un `set`: su orden no es contractual; Rust solo informa las actualizaciones.
- Semántica Python que el diferencial obligó a copiar: `str.strip` trata U+001C–U+001F como espacio (Rust no); `re` con IGNORECASE hace coincidir `i` con `İ`/`ı` y `\s` incluye U+001C–U+001F; `json.dumps` con `ensure_ascii` escapa también U+007F y usa pares sustitutos; `repr(float)` (exponente a partir de 1e16 y por debajo de 1e-4); `True == 1 == 1.0` en bindings; lectura exacta de floats subnormales (proptest encontró que `serde_json` sin `float_roundtrip` los redondea mal).

## Diferencias conocidas (no alcanzables por los vectores; documentadas, no ocultas)

- `py_repr` no escapa caracteres no imprimibles fuera de los de control (solo afecta a mensajes de error del ledger y a `str()` de predicados no textuales).
- `mentions` (restricciones normativas en readiness) aproxima `\w` de Python con `char::is_alphanumeric`.
- `outcome_matches` usa `serde_json`: no acepta `NaN`/`Infinity` ni JSON en UTF-16/BOM, que `json.loads` sí.
- El ledger muestra la ruta del artefacto tal cual; v2 la pasa por `pathlib.Path`.
- MCP: `serde_json` rechaza `NaN`/`Infinity`, enteros de más de 64 bits y anidamiento > 128, que v2 decodifica; Rust responde -32700.
- `resolve` compara filas de evidencia con igualdad estructural donde v2 usa `==` de dict.
- Store: un `id` verdadero que no es texto (número, lista…) se rechaza con `INVALID_ID`. v2 lo enlazaría tal cual en SQLite. Ningún llamador de v2 lo hace.
- Store: un payload guardado que no es JSON, o que es JSON pero no un objeto, da `StoreError::Json`. v2 lanza `JSONDecodeError`/`TypeError`. Lo mismo pasa con `NaN`/`Infinity`, que `json.loads` aceptaría. En los dos runtimes es un fallo y no un veredicto.
- Store: si un `ROLLBACK` falla, Rust conserva el error original. En v2, la excepción del `ROLLBACK` reemplaza a la original.
- Store: los enteros que no caben en 64 bits dentro de un payload se leen como float (`serde_json` sin `arbitrary_precision`). v2 los conserva.

## Estado y reversibilidad

v2 y su SQLite (`.agentic/control/state.db`) siguen siendo la autoridad: ningún comando usa todavía el store Rust. Plan para que siga siendo reversible:

1. **Hecho (segundo corte).** El adaptador lee y escribe **el mismo esquema y el mismo JSON** con `rusqlite`. Las pruebas cruzadas comprueban que v2 lee, audita (`PASS`) y extiende una base escrita por Rust, y al revés, con tablas idénticas byte a byte. No hay migración: el archivo es el mismo.
2. Modo sombra: Rust calcula sus veredictos junto a v2 sin escribir y se registran las discrepancias; solo con cero discrepancias se le da la autoridad a Rust.
3. Volver a v2 = dejar de usar el binario Rust. No hay migración de datos que deshacer mientras el esquema sea el de v2.

## Qué falta de ADK3-210

**Almacenamiento y medición (necesarios antes que las herramientas MCP):**
- ~~Adaptador del store v2 sobre `rusqlite`~~ (hecho, segundo corte). Falta usarlo desde las capas superiores (`Knowledge`, leases, `Plane`), que hoy siguen solo en v2. La tabla `edges` existe, pero `Knowledge.link` aún no está portado.
- Medición: `discovery.files`/`allowed`/`fingerprint`/`link_fingerprint`/`line_counts`, `validate_inputs`, `binding` completo (incluye `intelligence_snapshot`), `changed_paths`, `workspace_root`.
- `proof_current` e `invalidate`, `Knowledge.apply`/`link`/`resolve_claim`, leases (`join`, `authenticate`, `claim`, `heartbeat`, `release`, expiración), `checkpoint`, `resume`, `context`.
- Ejecución de verificadores (`verify`, `quality.run_gate`, redacción de salida) y el compilador de obligaciones (`assurance/compiler.py`, `planner.py`, `registry.py`, `service.py`, `migration.py`); hoy `resolve` recibe las obligaciones ya compiladas.

**MCP (decisión 007: conservar v2, servidor nuevo en stdio):**
- Portado: capa de protocolo, handshake, límites y envelopes, con conformidad contra v2.
- Falta: catálogo `api.SCHEMAS`/`READ_ONLY`/`LOCAL_ONLY` en Rust y validación JSON Schema 2020-12 de argumentos (v2 usa `jsonschema.Draft202012Validator`; hará falta una crate y su revisión de licencia); el despacho `api.call` (unas 40 herramientas) sobre el store; el binario stdio (`adk mcp`) que alimente `handle_line`; pruebas de conformidad con herramientas reales y de autorización (tokens de sesión, herramientas solo locales).

**Verificadores pedidos por la tarea.**
- Cubiertos en el store: escrituras interrumpidas, store bloqueado, escritores concurrentes, manipulación, reapertura tras caída y transacción abandonada.
- Aún sin cubrir: artefactos que desaparecen durante la verificación, expiración de leases y `active_run` colgado. Necesitan `verify` y los leases en Rust.

**Fuera de alcance por instrucción:** `TASKS.json`, `NEXT_ACTIONS.md`, `IMPLEMENTATION_STATUS.md`, `VALIDATION_REPORT.md`, `MANIFEST.json` (no regenerado) y CI en `.github/`.
