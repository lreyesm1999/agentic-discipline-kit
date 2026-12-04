# Invariantes

| ID | Contrato a preservar | Oráculo v2 |
| --- | --- | --- |
| INV-01 | Igual clasificación y factores para las mismas entradas y pesos. | test_risk.py y test_v3_characterization.py |
| INV-02 | IDs, requisitos, pasos y errores de IR. | test_acceptance.py, test_feature_parsing.py y test_schema_loading.py |
| INV-03 | Validación y autorización antes de mutar contratos, políticas o tarea. | test_contract_rules.py, test_governance.py y test_integrity_rules.py |
| INV-04 | Titularidad temporal única por lease, aislamiento y reanudación desde checkpoint. | test_lease_lifecycle.py, test_parallel_safety.py, test_workspaces.py |
| INV-05 | Una tarea mediada termina con checkpoint y evidencia actual suficiente para cada obligación obligatoria. | test_assurance_completion_guards.py, test_proof_binding.py y test_assurance_properties.py |
| INV-06 | Derivar freshness desde inputs y tratar incertidumbre de dependencias conservadoramente. | test_verifier_inputs.py, test_proof_binding.py y test_context_evidence.py |
| INV-07 | El grafo mantiene procedencia, autoridad, vigencia y conflicto. | test_knowledge_records.py, test_impact_analysis.py y test_intelligence_bridge.py |
| INV-08 | Se preservan alcance de mutación, revisión y trazabilidad. | test_mutation_scope.py, test_mutation_gate.py, test_review_regressions.py y test_requirement_traceability_rules.py |
| INV-09 | Las superficies CLI, API y MCP mantienen sobres, errores y control de autoridad durante la convivencia. | test_cli_surface.py, test_api_dispatch.py, test_mcp_serve.py y test_v3_characterization.py |
| INV-10 | Observer deja seguir al agente. Governor sólo declara terminado lo que puede verificar y mediar. | Nuevo. Probar adaptador ausente, cola llena, evidencia ausente y repositorio limpio. |

Los oráculos residen en tests/ y tests/control/. Comparar los mismos inputs en ambos runtimes. Normalizar sólo campos no deterministas. Ejecutar también casos de caída y reintento.
