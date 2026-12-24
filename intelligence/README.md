# Agentic Intelligence Kit, filtered import

Reference source for the parts of ADK 3 that were ported from Agentic Intelligence Kit, and
the oracle to compare them with. It is not part of the ADK package and nothing in ADK runs it.

- Do not edit or reformat these files. They are byte for byte those of the source commit,
  except for the modifications declared in
  [`provenance/intelligence-import.json`](../provenance/intelligence-import.json), which lists
  every file. `tests/test_intelligence_import.py` checks it.
- Licensed under this repository's [MIT licence](../LICENSE) by decision of the owner.
- The command line, network research on repositories, decision cards, benchmarks and documents
  of the source were left out. Some modules are here only because others import them.
- `research_providers.py` can reach the network if it is called. Its tests use a fake transport.

Run its tests from this folder, with `jsonschema` and `pytest` installed:

    PYTHONPATH=src python -m pytest tests
