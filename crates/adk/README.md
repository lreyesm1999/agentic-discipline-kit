# Agentic Discipline Observer

Experimental local dashboard and CLI with an embedded web interface and a versioned SQLite store. Open the isolated sample with:

```sh
adk ui --demo
```

The demo opens your browser on a loopback address and displays three clearly labeled synthetic sessions. Search the stored history by event or session, filter by type and UTC date, or select a day in the activity chart. The event inspector keeps the filtered timeline visible while you inspect adjacent events and their provenance. Totals show the recorded measurements for the current selection. Ctrl+C stops the dashboard. Use `--no-open` to copy the printed address manually. The address grants access for that dashboard process, so keep it on your device.

## Install a release package

On Windows, extract the ZIP and run `./install.ps1` in PowerShell. This verifies the binary checksum, copies it to `%LOCALAPPDATA%\Programs\AgenticDiscipline\bin` and makes `adk` available in that PowerShell window. Open the demo with `adk ui --demo`.

On Linux, extract the archive and run `sh install.sh`. Then run `~/.local/bin/adk ui --demo`. The Unix installer also provides a packaging path for macOS builds. Validate each package on its target before distributing it.

To uninstall, use the original package and run `./install.ps1 -Uninstall` on Windows or `sh install.sh --uninstall` on Linux. The installer leaves a different executable in place and preserves the Observer data. Supply `-BinDir` or `--bin-dir` to select a different installation directory.

To update an installed version, stop its dashboard, uninstall with that version's package, then use the new installer. The data directory stays available to the replacement binary.

## Build a package

Build with Cargo and a native C compiler for bundled SQLite. After building, the executable has no Python, Node.js or database server requirement.

```sh
cargo build --locked --release --manifest-path crates/adk/Cargo.toml
python crates/adk/install/package.py --binary crates/adk/target/release/adk --target linux-x64 --out ./dist
```

The packaging helper takes the matching executable for the target and writes an archive and SHA-256 sidecar. The executable needs no Python, Node.js or database server at runtime. Python is only used to package the release and run the development benchmark.

## View your own events

The dashboard reads Observer data. Capture from live Codex and Claude Code sessions remains a later milestone. Choose a new data directory or reuse an existing Observer store.

```sh
adk --data-dir ./observer-data setup
adk --data-dir ./observer-data observe --input crates/adk/examples/events.jsonl
adk --data-dir ./observer-data ui
adk --data-dir ./observer-data status
adk --data-dir ./observer-data export --limit 100
```

Replaying the example reports zero inserts and two duplicates. Export emits events in ingestion order. The example is synthetic. An adapter must resolve cumulative provider counters and stable source IDs before reporting event-level usage.

Run the CLI demonstration and local startup benchmark with a release executable. The benchmark uses Python as a development tool.

```sh
python crates/adk/examples/benchmark.py crates/adk/target/release/adk
```

Import is atomic, up to 10,000 events and 16 KiB per line. Reusing an event ID with different canonical content rejects the batch. The 64 MiB SQLite size limit leaves room for temporary SQLite transaction files outside that limit. Export returns at most 1,000 rows per request, without a pagination cursor in this checkpoint. Counters accept nonnegative integers, and numeric measurements require metric, unit, method, coverage and provenance. Optional null fields are omitted on export.

Only use sanitized event identifiers and the supported attributes. The importer rejects unrecognized payload fields, but allowed identifier strings can still contain sensitive data. Default stores are under `%LOCALAPPDATA%\AgenticDiscipline\Observer` on Windows, `$XDG_DATA_HOME/adk` or `~/.local/share/adk` on Linux, and `~/Library/Application Support/AgenticDiscipline/Observer` on macOS. Keep the selected directory accessible only to local users who should see the events.

Rollback consists of stopping use of this executable and retaining its data directory for export. The CLI never rewrites legacy configuration or data. [Draft event schema](../../docs/execution/EVENT_V1_DRAFT.schema.json) · [Migration plan](../../docs/migration/MIGRATION_PLAN.md)
