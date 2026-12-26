XTASK = cargo run --quiet --locked --manifest-path crates/xtask/Cargo.toml --
CLI = cargo run --quiet --locked --manifest-path crates/cli/Cargo.toml --bin agentic-discipline --

.PHONY: oracle test check manifest build doctor

# The last version in Python, which the tests compare with. Its dependencies go to the
# interpreter that runs it (`ADK_ORACLE_PYTHON`, by default `python3`).
oracle:
	$(XTASK) oracle

test:
	$(XTASK) test

check: test
	$(XTASK) check
	$(CLI) doctor

manifest:
	$(XTASK) manifest

build:
	cargo build --release --locked --manifest-path crates/cli/Cargo.toml

doctor:
	$(CLI) doctor
