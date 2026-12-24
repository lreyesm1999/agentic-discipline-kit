# ADK3-210 — Diseño del primer corte: núcleo de dominio y protocolo MCP en Rust

**Tarea:** ADK3-210 «Migrate authoritative assurance and MCP» (Fase 2, riesgo HIGH).
**Aceptación:** sin regresión en estados, binding de evidencia, autoridad protegida ni contratos.
**Este corte:** el núcleo puro (sin I/O) y la capa de protocolo MCP, comprobados contra v2. El almacenamiento, la medición del repositorio y las herramientas MCP quedan para cortes posteriores (lista al final).

## Dónde vive el código

Crate nuevo `crates/assurance` (paquete `adk-assurance`, biblioteca), **independiente**, con su propio `Cargo.lock`, sin workspace.

- `crates/adk` (Observer, fase 1) ya tiene su `Cargo.lock` y sus comandos de build (`--manifest-path crates/adk/Cargo.toml`, `include_str!` de documentos). Un workspace movería el lock a la raíz y cambiaría esos comandos sin aportar nada a este corte.
- El núcleo no necesita nada del Observer ni de Tokio/Axum/rusqlite. Dependencias: `serde_json` (con `preserve_order` y `float_roundtrip`), `sha2`, `regex`; `proptest` solo en desarrollo.
- Separado del Observer, el núcleo se puede auditar y mutar por sí solo, y `crates/adk` (o el binario v3) lo consumirá como dependencia `path` cuando se integre; en ese momento sí conviene un workspace.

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

## Cómo se comprueba

1. **Vectores ADK3-003** (`tests/vectors.rs`): lee los mismos JSON de `tests/vectors/` (sin editarlos) y reproduce los 139 casos con un intérprete por `kind`. `documented_order` además relee `AGENTS.md`. Los casos `lifecycle` de `evidence_binding` y los `changed_path` de `path_policy` necesitan un modelo del mundo (archivos, ejecución del verificador, fila de evidencia, obligación de contrato): el modelo está en el test y los veredictos salen de los predicados portados.
2. **Propiedades** (`tests/properties.rs`, proptest): forma de la tabla (terminales, alcanzabilidad, COMPLETED solo desde VERIFYING), `dispose` solo produce estados terminales permitidos, `ready` = conjunto fijo filtrado por readiness, orden documentado estricto, invariantes de claims en secuencias (CANONICAL solo con elegibilidad y sin conflicto de rango ≥, REJECTED solo bajo CANONICAL superior, nunca se toca un claim de rango mayor, **como mucho un valor canónico por sujeto y predicado**), `relative_path` idempotente, `repr` de floats que hace ida y vuelta, digest independiente del orden de claves, frescura, cadena del ledger.
3. **Diferencial** (`tests/differential.rs` + `scripts/assurance_oracle.py`): genera peticiones con semilla, el oráculo las responde llamando a v2 real (Plane adoptado en un temporal, `create_task`, `transition`, `ready`, `knowledge.claim`, `readiness`, `relative_path`, `encode`, `safe_data`, tablas) y se comparan una a una.
4. **Conformidad MCP** (`tests/mcp_conformance.rs`): sesiones generadas de líneas JSON-RPC (handshake, notificaciones, ids de todos los tipos, params inválidos, métodos desconocidos, mensajes de 1 MiB y 1 MiB + 1, JSON roto) pasan por `mcp.serve` de v2 y por `Session::handle_line`; se comparan las líneas de salida exactas. Ambos lados usan el catálogo real `api.SCHEMAS` y el mismo stub de `api.call`.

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

## Estado y reversibilidad

Este corte **no guarda estado**: v2 y su SQLite (`.agentic/control/state.db`, tabla `records` con `kind`, `payload` JSON y `version`) siguen siendo la autoridad. Plan para que siga siendo reversible:

1. El adaptador de almacenamiento (siguiente corte) leerá y escribirá **el mismo esquema y el mismo JSON** con `rusqlite`. `encode`/`digest` ya son byte a byte iguales a v2 (diferencial), así que los hashes de checkpoints, bindings y ledger que escriba Rust los verifica v2 y viceversa.
2. Modo sombra: Rust calcula sus veredictos junto a v2 sin escribir y se registran las discrepancias; solo con cero discrepancias se le da la autoridad a Rust.
3. Volver a v2 = dejar de usar el binario Rust. No hay migración de datos que deshacer mientras el esquema sea el de v2.

## Qué falta de ADK3-210

**Almacenamiento y medición (necesarios antes que las herramientas MCP):**
- Adaptador del store v2 (`store.py`: transacciones, `put` con versión esperada, `knowledge_version`, `bump`, auditoría) sobre `rusqlite`.
- Medición: `discovery.files`/`allowed`/`fingerprint`/`link_fingerprint`/`line_counts`, `validate_inputs`, `binding` completo (incluye `intelligence_snapshot`), `changed_paths`, `workspace_root`.
- `proof_current` e `invalidate`, `Knowledge.apply`/`link`/`resolve_claim`, leases (`join`, `authenticate`, `claim`, `heartbeat`, `release`, expiración), `checkpoint`, `resume`, `context`.
- Ejecución de verificadores (`verify`, `quality.run_gate`, redacción de salida) y el compilador de obligaciones (`assurance/compiler.py`, `planner.py`, `registry.py`, `service.py`, `migration.py`); hoy `resolve` recibe las obligaciones ya compiladas.

**MCP (decisión 007: conservar v2, servidor nuevo en stdio):**
- Portado: capa de protocolo, handshake, límites y envelopes, con conformidad contra v2.
- Falta: catálogo `api.SCHEMAS`/`READ_ONLY`/`LOCAL_ONLY` en Rust y validación JSON Schema 2020-12 de argumentos (v2 usa `jsonschema.Draft202012Validator`; hará falta una crate y su revisión de licencia); el despacho `api.call` (unas 40 herramientas) sobre el store; el binario stdio (`adk mcp`) que alimente `handle_line`; pruebas de conformidad con herramientas reales y de autorización (tokens de sesión, herramientas solo locales).

**Verificadores pedidos por la tarea aún sin cubrir:** pruebas de fallo (escrituras interrumpidas, store bloqueado, artefactos que desaparecen durante la verificación) y de recuperación (reapertura tras caída, expiración de leases, `active_run` colgado) — requieren el adaptador de almacenamiento.

**Fuera de alcance por instrucción:** `TASKS.json`, `NEXT_ACTIONS.md`, `IMPLEMENTATION_STATUS.md`, `VALIDATION_REPORT.md`, `MANIFEST.json` (no regenerado) y CI en `.github/`.
