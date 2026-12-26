# Contributing

Thank you for improving Agentic Discipline Kit.

## Development setup

You need [Rust](https://rustup.rs) and Git. The programs are the crates of `crates/`, each a
project of its own.

Many tests compare a crate with the last version written in Python, so they also need Python
3.12. That version is not in the tree: `make oracle` takes it from the history into `.oracle/`.

```bash
make oracle
python3 -m pip install ./.oracle   # its dependencies; ADK_ORACLE_PYTHON names another interpreter
pre-commit install
make check
```

To check only some crates:

```bash
cargo run --manifest-path crates/xtask/Cargo.toml -- test gates cli
```

## Branches

Use short topic branches:

```text
feat/acceptance-adapter-go
fix/integrity-parser
docs/risk-policy
```

## Commits

Use Conventional Commit-style messages where practical:

```text
feat: add Go acceptance adapter
fix: detect disabled mutation scope
docs: clarify critical release policy
test: cover requirement graph edge case
```

## Pull requests

A PR should be focused and should explain:

- problem and intent;
- behavior changed;
- tests/evidence;
- risk;
- compatibility impact;
- whether protected contracts changed.

Do not mix unrelated refactoring into behavioral changes.

## Tests

All changes to deterministic tooling should include tests. Bug fixes should add a regression test
where practical.

Run:

```bash
make check
```

before opening a PR. If files were added, removed or changed, stage them and run
`make manifest`.

## Protected framework contracts

Changes under `policies/`, `schemas/`, `AGENTS.md`, or the semantics of a `SKILL.md` should receive
extra review because they change how downstream agents are governed.

## Security

Do not open public issues for vulnerabilities. Follow `SECURITY.md`.
