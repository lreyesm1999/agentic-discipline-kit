# Procedencia de fuentes y restricciones de licencia

Corte: 2026-12-05 (UTC). Complementa la [auditoría de repositorios](EXISTING_CAPABILITIES.md) y cierra el historial completo y la procedencia por paquete de ADK3-002. Lo que no pudo comprobarse aparece como pendiente, no como superado. La evidencia resumida está en [ADK3-001-002](../execution/evidence/ADK3-001-002.md).

## Método

- Lectura de objetos Git en cada commit fijado: `git rev-list`, `git log`, `git ls-tree`, `git show` y `git fsck --full`. No se ejecutó código de ningún repositorio salvo la batería de pruebas propia de LatticeLog, descrita en la [calificación](LATTICELOG_QUALIFICATION.md).
- SkillMesh y Agentic Intelligence Kit se clonaron con historial completo, sin checkout, en una carpeta temporal fuera del repositorio. ADK y LatticeLog se leyeron desde sus checkouts locales sin modificarlos.
- Las licencias de dependencias de terceros se tomaron del registro primario (crates.io para Rust, campo `license` de los lockfiles npm v3) y las de fuentes externas de GitHub desde su API REST.
- Los nombres, correos y rutas de autores se omiten. Las etiquetas de proyectos privados se sustituyen por `private-project-redacted` en los datos publicados.

## Inventario fijado e historial completo

| Repositorio | Commit fijado | Commits hasta el pin (merges) | Primer y último commit | Integridad del historial | Licencia del repositorio |
| --- | --- | --- | --- | --- | --- |
| Agentic Discipline Kit | `2a78554fef098e278a9966a2abe3d6518a500d97` | 318 (37) | 2026-08-28 → 2026-11-23 | Raíz única `775b2c9`, clon completo, `fsck --full` exit 0 | MIT. `LICENSE` blob `5ac90b2f`, un solo cambio en la historia. pyproject `license = "MIT"`. |
| Agentic Intelligence Kit | `2be61585cbc40348ed691de2659ce342da8391d6` | 10 (0) | 2026-09-23 → 2026-09-23 | Raíz única `73be79c`, clon completo, `fsck --full` exit 0 | Propietaria. `LICENSE` blob `5044e3ee`: todos los derechos reservados salvo licencia escrita aparte. pyproject `LicenseRef-Proprietary`. |
| SkillMesh | `3b5ee01527126d80dcf3c07f93082ecbef24b961` (tag `v1.1.0`) | 35 (5) | 2026-08-02 → 2026-08-29 | Raíz única `6df4214`, clon completo, `fsck --full` exit 0 | MIT. `LICENSE` blob `9c6d1c67`, un solo cambio. Repositorio privado. |
| LatticeLog | `830bc093129b5c92c8c807cee6d80dbe9180425b` (origin/main) | 87 (0) | 2026-11-18 → 2026-12-02 | Raíz única `2e99ff5`, clon completo, `fsck --full` exit 0 | MIT. `LICENSE` blob `93083ed6`, un solo cambio. |
| LatticeLog, rama de trabajo | `565b78834f68d2129459fc922be8e4d0ca672800` | 91 (1) | 2026-11-18 → 2026-12-02 | Misma raíz que origin/main | Igual que arriba |

Correcciones respecto al corte del 2026-12-04:

- **ADK.** El pin `2a78554` no es el commit del tag `v2.1.0` (`d9c1529`), sino nueve commits posteriores. El pyproject sigue declarando la versión 2.1.0. La etiqueta "v2.1.0" del inventario debe leerse como "versión declarada 2.1.0".
- **Intelligence.** `2be61585` es `main`, la revisión auditada en su día. La que se integra es `codex/v1-intelligence` en `c888bb0799f16c50fe188d5c0deef50f2b59641b` (59 commits), bajo MIT por decisión del titular ([decisiones](../execution/DECISION_LOG.md)). Se publica solo código filtrado, nunca el historial.
- **SkillMesh.** El checkout local de inspección estaba en `4cb7b95`, que no contiene el pin; el 2026-12-24 ya está en `3b5ee01`. El pin existe en el remoto y coincide con el tag `v1.1.0`. Toda reproducción debe partir del remoto o de un clon completo, no de ese checkout.
- **Intelligence.** El 2026-12-24 la copia local es un repositorio Git con la rama integrada. La nota anterior, según la cual no lo era, ya no vale.

Los cuatro historiales tienen una sola raíz y no son superficiales. Las identidades de autor son la dirección noreply del titular y, en ADK y LatticeLog, la de Dependabot, y ADK y LatticeLog incluyen trailers `Co-Authored-By` de agentes (288 y 158). Ninguno de esos hechos transfiere titularidad a terceros. Los commits firmados son 29/318 en ADK, 10/10 en Intelligence, 7/35 en SkillMesh y 69/87 en LatticeLog. El 2026-12-24 se comprobó la firma de cada commit con el veredicto que publica la API de GitHub, que la contrasta con las claves registradas en las cuentas:

| Repositorio y pin | Commits | Firma válida | Sin firma | Firma inválida |
| --- | ---: | ---: | ---: | ---: |
| ADK `2a78554` | 318 | 29 | 289 | 0 |
| Intelligence `2be6158` | 10 | 10 | 0 | 0 |
| SkillMesh `3b5ee01` | 35 | 7 | 28 | 0 |
| LatticeLog `830bc09` | 87 | 69 | 18 | 0 |
| LatticeLog `565b788` | 91 | 69 | 22 | 0 |

Los pins de ADK, Intelligence y LatticeLog `830bc09` están firmados. Los de SkillMesh (`3b5ee01`) y la rama de trabajo de LatticeLog (`565b788`) no lo están: su autenticidad se apoya en el hash fijado y en el control de la cuenta, no en una firma. Un commit sin firmar no indica alteración.

## Procedencia por paquete

### Agentic Discipline Kit

Una sola dependencia de ejecución, `jsonschema>=4.23`. Las dependencias de desarrollo no se distribuyen. El árbol fijado no contiene directorios vendorizados ni lockfiles de terceros. El runtime Rust nuevo de este repositorio tiene su propia revisión OSV y de licencias en el [informe de validación](../execution/VALIDATION_REPORT.md).

### Agentic Intelligence Kit

Un paquete Python (`agentic-intelligence-kit` 0.1.0) con dependencia de ejecución `jsonschema>=4.23`. El repositorio de origen lleva una licencia propietaria; el titular decidió el 2026-12-05 incorporarlo a ADK bajo MIT ([decisión](../execution/DECISION_LOG.md)).

**Retirado con Python (2026-12-25).** La carpeta `intelligence/` ya no está en el árbol: su código está portado a `crates/knowledge` y `crates/assurance-plane`, y el original queda en el historial (`xtask oracle`). Lo que sigue describe el import tal como se hizo.

**Import filtrado (2026-12-24).** `intelligence/` contiene 63 archivos de `c888bb0` (árbol `47bb46f7`), elegidos con una lista de permitidos: los módulos que la fase 3 porta o usa como oráculo, los que estos importan y las pruebas que los cubren. No se empaqueta ni se ejecuta en ADK. [`provenance/intelligence-import.json`](../../provenance/intelligence-import.json) da la ruta, el blob, el SHA-256 y el destino de cada archivo, y las categorías excluidas.

- 57 archivos son idénticos a su blob. En `research_providers.py` se quitó un comentario que silenciaba al comprobador de tipos, que ADK no admite. En cinco archivos de pruebas se quitaron nueve pruebas que necesitan la línea de comandos, no importada, y las importaciones que quedaron sin uso.
- Gitleaks 8.30.1 sobre los archivos importados: 0 hallazgos. Una búsqueda propia de correos, rutas absolutas, IP, identificadores de sesión, nombres de usuario y nombres de otros proyectos del titular solo encontró valores de prueba reservados (`example.org`, direcciones de bucle local y privadas).
- El historial completo se guarda fuera del repositorio en un `git bundle` privado. Aquí solo consta su SHA-256.
- `tests/test_intelligence_import.py` comprueba los hashes, que no haya archivos sin declarar y que el paquete de ADK no incluya la carpeta.

### SkillMesh: 53 paquetes de skills

Datos por paquete: [skillmesh-packages.json](provenance/skillmesh-packages.json). Fuentes externas declaradas: [skillmesh-external-sources.json](provenance/skillmesh-external-sources.json).

- Los 53 manifiestos declaran `skillmesh-original-synthesis`. Ningún manifiesto ni frontmatter declara una licencia propia, por lo que rige el MIT del repositorio. El esquema rechaza bloques `upstream`.
- 26 paquetes declaran únicamente síntesis original. 18 citan además auditorías privadas (`private-audit-01` a `-07`) y otros 7 citan proyectos privados del titular, sin solapamiento. Estas etiquetas no son resolubles desde el repositorio. La procedencia de esos 25 paquetes depende de la declaración del titular. Los dos restantes citan fuentes públicas: `disciplined-delivery` (ADK, MIT) y `headroom-runtime` (`headroomlabs-ai/headroom`, Apache-2.0).
- Dos paquetes incluyen código ejecutable (`api-patterns` e `i18n-localization`, scripts Python con pruebas).
- **Linaje de paquetes vendorizados.** El commit `bfce8d1` (2026-08-07) vendorizó 25 skills de `mattpocock/skills` (MIT, upstream v1.2.3) con la licencia original por directorio. 15 de los paquetes actuales nacieron en ese commit y se reescribieron después: `codebase-design`, `domain-modeling`, `handoff`, `prototype`, `research`, `resolving-merge-conflicts`, `teach`, `to-questionnaire`, `to-spec`, `to-tickets`, `triage`, `wait-what`, `wayfinder`, `wizard` y `writing-for-agents`. La similitud de caracteres de su `SKILL.md` actual con la versión vendorizada oscila entre 0,056 y 0,322 (difflib). Indica reescritura sustancial, pero no constituye un dictamen sobre obra derivada. La familia `ponytail` (MIT, `a7b7a03`) no tiene descendientes en el árbol actual.
- Las diez fuentes externas del registro de revisión tienen hoy licencias MIT o Apache-2.0 en GitHub, salvo la documentación de Playwright, que no es un repositorio. La licencia consultada es la de la rama por defecto actual, no la de la revisión revisada.

### LatticeLog

Datos: [latticelog-crates-licenses.json](provenance/latticelog-crates-licenses.json).

| Paquete | Versión | Licencia declarada | Publicación |
| --- | --- | --- | --- |
| `llog-scan` (tools/llog-scan-rust) | 0.1.0 | MIT | `publish = false` |
| `latticelog` (sdks/rust) | 0.1.0-alpha.1 | MIT | — |
| `latticelog` (sdks/python) | 0.1.0a1 | MIT | — |
| `latticelog` (sdks/typescript) | 0.1.0-alpha.1 | MIT | — |
| `latticelog-console-tests` | — | sin campo | `private: true` |

- Los dos lockfiles Rust resuelven 171 crates únicos, todos desde crates.io y ninguno desde Git. Las 171 sumas de control del lockfile coinciden con las de crates.io. Todas las licencias son permisivas o tienen una alternativa permisiva.
- Términos que generan obligaciones al distribuir binarios: ISC (`rustls-webpki`, `untrusted`), `Apache-2.0 AND ISC` (`ring`), BSD-3-Clause (`subtle`), `MIT AND BSD-3-Clause` (`matchit`), Zlib (`zlib-rs`), Unicode-3.0 (`unicode-ident`) y CDLA-Permissive-2.0 (`webpki-roots`, `webpki-root-certs`). `r-efi` ofrece LGPL-2.1-or-later solo como alternativa. Elegir MIT o Apache-2.0 evita esa opción.
- Lockfiles npm: el SDK TypeScript fija 64 paquetes (41 MIT, 21 Apache-2.0, 2 ISC) y las pruebas de consola 3 (Apache-2.0). No se encontraron paquetes sin licencia.

## Restricciones de licencia para ADK 3

| Origen | Puede incorporarse a ADK (MIT, público) | Condición |
| --- | --- | --- |
| ADK v2 | Sí | Conservar `LICENSE` y avisos. |
| LatticeLog | Sí, como dependencia o copia | Conservar el aviso MIT. Si se distribuyen binarios con sus crates, incluir los textos ISC, BSD-3-Clause, Zlib, Unicode-3.0 y CDLA-Permissive-2.0 y los avisos Apache-2.0 aplicables. |
| SkillMesh | Sí en lo licenciado como MIT | Conservar el aviso MIT. Para los 15 paquetes con linaje `mattpocock/skills`, conservar también el aviso MIT del upstream: cumple la licencia aunque haya duda sobre la obra derivada. Los 25 paquetes con fuentes privadas requieren que el titular confirme que no contienen texto de terceros ni secretos antes de publicarse. |
| Agentic Intelligence Kit | Sí, desde el 2026-12-05 | El titular decidió incorporarlo a ADK 3.0 bajo MIT ([decisión](../execution/DECISION_LOG.md)). Registrar el pin de origen en cada archivo incorporado. |

## Garantías de preservación

- Cada pin es reproducible desde un clon completo, y el tree hash está en la [evidencia](../execution/evidence/ADK3-001-002.md). Un cambio de autoridad debe referirse al commit, no a la rama ni a un checkout local.
- Las cuatro historias pasan `git fsck --full`. Ninguna se reescribirá. Si hiciera falta retirar algo antes de publicar, se haría en commits nuevos y se registraría.
- El texto vendorizado retirado de SkillMesh sigue en su historial con su licencia MIT original. Publicar ese historial cumple la licencia mientras los `LICENSE` históricos sigan presentes.

## Pendiente

- ~~Escaneo de secretos con Gitleaks~~: hecho el 2026-12-05, ver la sección siguiente.
- Verificación criptográfica de las firmas de commits.
- Confirmación del titular sobre el contenido de los 25 paquetes de SkillMesh con fuentes privadas . La licencia de Intelligence quedó resuelta el 2026-12-05.
- Revisión de componentes C embebidos (`ring`, `zlib-rs`) y SBOM firmada al distribuir.

## Escaneo parcial de secretos (2026-12-05)

**Parcial, no es Gitleaks.** Un script propio recorre `git log -p --all -U0 --no-textconv` y examina solo las líneas añadidas de cada diff, en todas las refs locales. Busca claves de acceso de AWS y asignaciones de su secreto, tokens de GitHub, claves de Anthropic, OpenAI, Google, Slack y Stripe live, bloques `PRIVATE KEY`, y asignaciones entre comillas a nombres como key, secret, token, password, auth o credential cuyo valor tenga al menos 20 caracteres y entropía de Shannon de al menos 4,0. Nunca imprime valores: de cada coincidencia registraría repositorio, commit, ruta, regla, longitud y un prefijo del SHA-256 del valor. Resultado: [secret-scan-2026-12-05.json](provenance/secret-scan-2026-12-05.json).

| Repositorio | Refs escaneadas | Commits | Líneas añadidas | Coincidencias |
| --- | --- | --- | --- | --- |
| ADK (checkout principal, HEAD `8f67b84`) | `--all` locales | 356 | 108.425 | 0 |
| LatticeLog (checkout local) | `--all` locales | 103 | 131.157 | 0 |
| SkillMesh (clon completo) | `--all`, incluye remotas | 39 | 167.496 | 0 |
| Intelligence (clon completo) | `--all`, incluye remotas | 52 | 18.746 | 0 |

**Control positivo.** En un repositorio sintético con siete credenciales falsas sembradas y una contraseña de baja entropía, el script detectó las siete y descartó la contraseña.

**Qué no cubre.** Asignaciones sin comillas, valores de menos de 20 caracteres o de entropía menor que 4,0 (los digests hexadecimales tienen como máximo 4,0, de modo que los tres falsos positivos de Gitleaks en ADK quedan fuera por diseño), archivos binarios, contenido codificado o partido entre líneas, objetos no alcanzables desde una ref, y formatos de proveedores fuera de la lista. Cero coincidencias no prueba la ausencia de secretos. El escaneo con Gitleaks se hizo después, con autorización del titular (sección siguiente).

## Escaneo de secretos con Gitleaks (2026-12-05)

Gitleaks 8.30.1 con la configuración por defecto, instalado con autorización del titular. Cada repositorio se clonó con `git clone --mirror` en una carpeta temporal fuera del repositorio: ADK y LatticeLog desde sus checkouts locales, y SkillMesh e Intelligence desde GitHub, incluidas las refs `refs/pull/*`. Comando: `gitleaks git <espejo>.git --log-opts="--all" --redact --report-format json --report-path <repo>-gitleaks.json --no-banner`. Los informes crudos contienen identidades de autor y se conservan fuera del repositorio. Resumen sin valores: [gitleaks-2026-12-05.json](provenance/gitleaks-2026-12-05.json).

| Repositorio | Commits escaneados | Exit | Hallazgos | Disposición |
| --- | ---: | ---: | ---: | --- |
| ADK | 319 | 1 | 3 | Falsos positivos. `generic-api-key` en `docs/v2/evidence/validation.json` (commits `e41440d1`, línea 48, y `0f40dfeb`, línea 43) y `docs/v2/evidence/dogfood.json` (`0f40dfeb`, línea 50). Son los mismos digests SHA-256 de mapas de huellas de artefactos ya descritos en la [validación](../execution/VALIDATION_REPORT.md). |
| Intelligence | 52 | 0 | 0 | — |
| LatticeLog | 102 | 1 | 1 | Falso positivo. `generic-api-key` en `tests/LatticeLog.Tests/TlsTests.cs`, línea 19 (commit `cef5426f`): la coincidencia es el nombre de tipo `X509Certificate2` tras el elemento de tupla `Password`. El certificado del test se genera en ejecución con `RSA.Create`. El archivo pertenece al motor .NET retirado y no existe en el pin `830bc093`. |
| SkillMesh | 37 | 0 | 0 | — |

Gitleaks cuenta los commits que aportan diff, por eso sus cifras son menores que las de `git rev-list --all`. Resultado: **ningún secreto real detectado** con las reglas por defecto en el historial completo de los cuatro repositorios. El escaneo parcial con expresiones regulares tampoco encontró nada, y no detectó estos cuatro casos porque excluye por diseño los valores de entropía menor que 4,0.

